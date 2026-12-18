//! Self-service registration, verification, resend, and password recovery.
//!
//! This module owns every write on the unauthenticated path. Three properties
//! shape it:
//!
//! - a token is stored as a digest only, and a consumed token can never be
//!   replayed: consumption is a conditional UPDATE inside the transaction that
//!   performs the effect, so a losing request changes nothing;
//! - the administrator fence is not widened. No path here can create an
//!   administrator, change a role, or reach an administrator route; the audit
//!   actor is the reserved literal REGISTRATION_ACTOR, which matches no user
//!   id;
//! - every unauthenticated budget fails closed. The throttle denies at
//!   capacity instead of evicting a live bucket, and a refusal happens before
//!   a password is hashed.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use getrandom::fill as fill_random;
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::db::domains::registration as registration_db;
use crate::db::domains::registration::{
    InvitationAcceptOutcome, InvitationIssueOutcome, LocalOutcome,
};
use crate::db::{Database, DatabaseError};
use crate::email::{Mailer, OutboundMessage};
use crate::identity::{IdentityError, UserSummary};

/// The reserved audit actor for a self-service write.
///
/// It is deliberately not a user id and must never become one: an audit row
/// whose actor reads as this literal was performed by the public path, and a
/// row with a real id was performed by that administrator.
pub const REGISTRATION_ACTOR: &str = "registration";

/// How many peer buckets the unauthenticated throttle may hold.
pub const REGISTRATION_BUCKET_LIMIT: usize = 2048;

/// The window each bucket counts over.
pub const REGISTRATION_WINDOW: Duration = Duration::from_secs(15 * 60);

/// Lifetime of a pending registration and of its verification token.
pub const PENDING_TTL_HOURS: i64 = 24;

/// Lifetime of a recovery token.
pub const RECOVERY_TTL_MINUTES: i64 = 60;

/// Shortest interval between two resends for one address.
pub const RESEND_COOLDOWN_SECONDS: i64 = 60;

/// Shortest interval between two recovery mails for one member.
pub const RECOVERY_COOLDOWN_SECONDS: i64 = 60;
const MAX_INVITATION_TTL_SECONDS: u64 = 30 * 24 * 60 * 60;

/// Longest subject and body this module will build.
const VERIFICATION_SUBJECT: &str = "Confirm your EggPool account";
const RECOVERY_SUBJECT: &str = "Reset your EggPool password";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RegistrationError {
    #[error("username is not valid")]
    InvalidUsername,
    #[error("email address is not valid")]
    InvalidEmail,
    #[error("password is not valid")]
    InvalidPassword,
    #[error("that username is already taken")]
    UsernameTaken,
    #[error("that email address is already registered")]
    EmailTaken,
    #[error("the registration is already complete")]
    AlreadyComplete,
    #[error("that link is not valid or has expired")]
    TokenInvalid,
    #[error("password recovery is unavailable")]
    RecoveryUnavailable,
    #[error("registration storage is unavailable")]
    Database,
    #[error("registration is not available")]
    Unavailable,
    #[error("email delivery is unavailable")]
    VerificationUnavailable,
    #[error("invitation lifetime is invalid")]
    InvalidInvitationTtl,
    #[error("a live invitation already exists")]
    InvitationAlreadyActive,
    #[error("the invitation profile is unavailable")]
    InvitationProfileUnavailable,
    #[error("invitation mail delivery is unavailable")]
    InvitationDeliveryUnavailable,
    #[error("invitation mail delivery failed")]
    InvitationDeliveryFailed,
}

impl From<DatabaseError> for RegistrationError {
    fn from(_error: DatabaseError) -> Self {
        // A database diagnostic can carry a statement or a bound value, so it
        // is never rendered into a public response.
        Self::Database
    }
}

impl From<IdentityError> for RegistrationError {
    fn from(error: IdentityError) -> Self {
        match error {
            IdentityError::InvalidUsername => Self::InvalidUsername,
            IdentityError::InvalidPassword => Self::InvalidPassword,
            _ => Self::Database,
        }
    }
}

/// What a registration request produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvitationSummary {
    pub id: String,
    pub address: String,
    pub invited_by: String,
    pub created_at: String,
    pub expires_at: String,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvitationPreview {
    pub address: String,
    pub profile_name: Option<String>,
}

#[derive(Debug, Clone)]
pub enum RegisterOutcome {
    /// Verification is required: a pending row and a token exist, and no user
    /// does yet.
    Pending,
    /// Verification is off: the member exists now.
    Created(UserSummary),
}

/// One issued token.
///
/// The raw value exists only in memory: it is placed in the link that is
/// emailed and never written to a table or a log.
#[derive(Debug, Clone)]
pub struct IssuedToken {
    raw: String,
    selector: String,
    digest: String,
}

impl IssuedToken {
    /// Generate 32 bytes of entropy as a 64-character hexadecimal token.
    fn generate() -> Result<Self, RegistrationError> {
        let mut bytes = [0_u8; 32];
        fill_random(&mut bytes).map_err(|_| RegistrationError::Unavailable)?;
        let raw = bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        // The selector is a stable lookup prefix; the digest covers the whole
        // token, so a stolen selector alone proves nothing.
        let selector = raw[..16].to_owned();
        let digest = sha256_hex(&raw);
        Ok(Self {
            raw,
            selector,
            digest,
        })
    }

    pub fn raw(&self) -> &str {
        &self.raw
    }

    pub fn selector(&self) -> &str {
        &self.selector
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }
}

fn sha256_hex(value: &str) -> String {
    Sha256::digest(value.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Normalize an address for uniqueness and lookup.
///
/// Trimming and ASCII-lowercasing the whole address is deliberate: the local
/// part is case-sensitive by RFC, but an operator-facing deployment must not
/// admit two accounts whose addresses differ only by case.
pub fn normalize_email(value: &str) -> Result<String, RegistrationError> {
    let trimmed = value.trim();
    if !crate::config::is_email_address(trimmed) {
        return Err(RegistrationError::InvalidEmail);
    }
    Ok(trimmed.to_ascii_lowercase())
}

/// One unauthenticated action with its own per-peer budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThrottleAction {
    Register,
    Resend,
    Recover,
    Reset,
    Invite,
}

impl ThrottleAction {
    /// Requests admitted per peer per window.
    pub const fn limit(self) -> u32 {
        match self {
            Self::Register => 5,
            Self::Resend => 10,
            Self::Recover => 5,
            Self::Reset => 10,
            Self::Invite => 5,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Register => "register",
            Self::Resend => "resend",
            Self::Recover => "recover",
            Self::Reset => "reset",
            Self::Invite => "invite",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThrottleVerdict {
    Admitted,
    Exceeded,
    AtCapacity,
}

struct Bucket {
    started: Instant,
    count: u32,
}

impl std::fmt::Debug for Bucket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bucket")
            .field("count", &self.count)
            .finish()
    }
}

/// A bounded, fail-closed per-peer budget for the unauthenticated routes.
///
/// The sign-in limiter evicts the oldest bucket at capacity, which is the wrong
/// behavior here: eviction would let an attacker displace a live bucket and
/// reset their own budget. This limiter denies a key it has no room for.
#[derive(Debug, Default)]
pub struct RegistrationThrottle {
    buckets: Mutex<BTreeMap<String, Bucket>>,
}

impl RegistrationThrottle {
    pub fn new() -> Self {
        Self::default()
    }

    /// Count one attempt and answer whether it is admitted.
    ///
    /// An absent peer address cannot be bucketed, so it is admitted: the
    /// listener always has a peer, and refusing here would break a deployment
    /// behind an unusual transport without protecting anything.
    pub fn check(&self, action: ThrottleAction, peer: Option<IpAddr>) -> ThrottleVerdict {
        let Some(peer) = peer else {
            return ThrottleVerdict::Admitted;
        };
        let now = Instant::now();
        let key = format!("{}:{peer}", action.as_str());
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        buckets.retain(|_, bucket| now.duration_since(bucket.started) < REGISTRATION_WINDOW);
        match buckets.get_mut(&key) {
            Some(bucket) => {
                if bucket.count >= action.limit() {
                    ThrottleVerdict::Exceeded
                } else {
                    bucket.count += 1;
                    ThrottleVerdict::Admitted
                }
            }
            None => {
                if buckets.len() >= REGISTRATION_BUCKET_LIMIT {
                    return ThrottleVerdict::AtCapacity;
                }
                buckets.insert(
                    key,
                    Bucket {
                        started: now,
                        count: 1,
                    },
                );
                ThrottleVerdict::Admitted
            }
        }
    }

    /// How many buckets are currently retained. Test and diagnostic only.
    pub fn retained(&self) -> usize {
        self.buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }
}

/// The registration service a published generation and the router share.
#[derive(Clone)]
pub struct RegistrationService {
    database: Database,
    mailer: Option<Arc<dyn Mailer>>,
    base_url: String,
    configured_verification: bool,
    throttle: Arc<RegistrationThrottle>,
    delivery_failures: Arc<AtomicU64>,
    mail_permits: Arc<tokio::sync::Semaphore>,
    email_summary: Option<String>,
}

impl std::fmt::Debug for RegistrationService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegistrationService")
            .field("base_url", &self.base_url)
            .field("mail_configured", &self.mailer.is_some())
            .field("configured_verification", &self.configured_verification)
            .finish()
    }
}

impl RegistrationService {
    pub fn new(
        database: Database,
        mailer: Option<Arc<dyn Mailer>>,
        base_url: impl Into<String>,
        configured_verification: bool,
        throttle: Arc<RegistrationThrottle>,
    ) -> Self {
        Self {
            database,
            mailer,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            configured_verification,
            throttle,
            delivery_failures: Arc::new(AtomicU64::new(0)),
            mail_permits: Arc::new(tokio::sync::Semaphore::new(crate::email::MAIL_CONCURRENCY)),
            email_summary: None,
        }
    }

    /// Attach the secret-free email summary the operator page renders.
    pub fn with_email_summary(mut self, summary: Option<String>) -> Self {
        self.email_summary = summary;
        self
    }

    /// Host, port, TLS mode, and sender. Never the credential or a path.
    pub fn email_summary(&self) -> Option<&str> {
        self.email_summary.as_deref()
    }

    pub fn throttle(&self) -> &Arc<RegistrationThrottle> {
        &self.throttle
    }

    /// Sends attempted that failed since this process started.
    pub fn delivery_failures(&self) -> u64 {
        self.delivery_failures.load(Ordering::Relaxed)
    }

    /// Whether outbound mail can be attempted.
    pub fn mail_configured(&self) -> bool {
        self.mailer.is_some()
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Whether the configured baseline requires verification.
    pub fn configured_verification(&self) -> bool {
        self.configured_verification
    }

    /// The effective verification policy.
    ///
    /// The stored override wins when it is present and NULL inherits the
    /// configured baseline. An unreadable row is the configured baseline: the
    /// setting is a policy preference, not an authorization gate, and refusing
    /// the whole surface on a read error would be a denial of service.
    pub async fn effective_verification(&self) -> bool {
        match self.stored_verification().await {
            Ok(Some(value)) => value,
            _ => self.configured_verification,
        }
    }

    async fn stored_verification(&self) -> Result<Option<bool>, RegistrationError> {
        registration_db::stored_verification(&self.database)
            .await
            .map_err(Into::into)
    }

    /// Persist the verification override. None stores the inherit marker.
    pub async fn set_verification_override(
        &self,
        value: Option<bool>,
        actor_id: &str,
    ) -> Result<(), RegistrationError> {
        let stored = value.map(i64::from);
        registration_db::set_verification_override(&self.database, stored, actor_id.to_owned())
            .await?;
        Ok(())
    }

    /// Count pending registrations that have not expired.
    pub async fn pending_count(&self) -> Result<i64, RegistrationError> {
        Ok(registration_db::pending_count(&self.database).await?)
    }

    /// Issue an address-bound invitation and synchronously deliver its link.
    ///
    /// The row and issue audit commit before SMTP. A failed send is counted,
    /// logged only by a fixed error category, and compensated by deleting the
    /// undelivered row in a second transaction.
    pub async fn issue(
        &self,
        actor: &str,
        address: &str,
        profile_id: Option<&str>,
        ttl: Duration,
    ) -> Result<String, RegistrationError> {
        if ttl.as_secs() == 0 || ttl.as_secs() > MAX_INVITATION_TTL_SECONDS {
            return Err(RegistrationError::InvalidInvitationTtl);
        }
        let mailer = self
            .mailer
            .clone()
            .ok_or(RegistrationError::InvitationDeliveryUnavailable)?;
        let address = address.trim().to_owned();
        let normalized_address = normalize_email(&address)?;
        let token = IssuedToken::generate()?;
        let id = random_hex(16)?;
        let (selector, digest) = split_token(token.raw());
        let link = format!("{}/site/invite?token={}", self.base_url, token.raw());
        let body = format!(
            "You have been invited to join EggPool.\n\nOpen this link to accept your invitation:\n\n{link}\n\nThe link expires automatically and can be used once.\n"
        );
        let message = OutboundMessage::new(&address, "Your EggPool invitation", body)
            .map_err(|_| RegistrationError::Unavailable)?;
        let profile_id = profile_id
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let ttl_modifier = format!("+{} seconds", ttl.as_secs());
        let actor = actor.to_owned();
        let outcome = registration_db::issue_invitation(
            &self.database,
            registration_db::InvitationIssue {
                id: id.clone(),
                selector,
                digest,
                address,
                normalized_address,
                profile_id,
                actor,
                ttl_modifier,
            },
        )
        .await?;

        match outcome {
            InvitationIssueOutcome::AddressTaken => return Err(RegistrationError::EmailTaken),
            InvitationIssueOutcome::AlreadyActive => {
                return Err(RegistrationError::InvitationAlreadyActive);
            }
            InvitationIssueOutcome::ProfileUnavailable => {
                return Err(RegistrationError::InvitationProfileUnavailable);
            }
            InvitationIssueOutcome::Issued => {}
        }
        let _permit = self
            .mail_permits
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| RegistrationError::InvitationDeliveryUnavailable)?;
        if let Err(error) = mailer.send(&message).await {
            self.delivery_failures.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(category = %error, "invitation email delivery failed");
            let deleted =
                registration_db::delete_issued_invitation(&self.database, id.clone()).await?;

            if deleted != 1 {
                return Err(RegistrationError::Database);
            }
            return Err(RegistrationError::InvitationDeliveryFailed);
        }
        Ok(id)
    }

    /// List the recent invitation records for the operator page.
    pub async fn list_invitations(&self) -> Result<Vec<InvitationSummary>, RegistrationError> {
        Ok(registration_db::list_invitations(&self.database).await?)
    }

    /// Resolve a currently usable token for the acceptance form. No credential
    /// material is returned to the caller; only the read-only address and the
    /// selected profile label are projected.
    pub async fn invitation_preview(
        &self,
        raw_token: &str,
    ) -> Result<InvitationPreview, RegistrationError> {
        if !well_formed_invitation_token(raw_token) {
            return Err(RegistrationError::TokenInvalid);
        }
        let (selector, digest) = split_token(raw_token);
        registration_db::invitation_preview(&self.database, selector, digest)
            .await?
            .ok_or(RegistrationError::TokenInvalid)
    }

    /// Revoke one still-live invitation and audit the administrator action.
    pub async fn revoke(&self, actor: &str, invitation_id: &str) -> Result<(), RegistrationError> {
        let actor = actor.to_owned();
        let invitation_id = invitation_id.to_owned();
        let revoked =
            registration_db::revoke_invitation(&self.database, actor, invitation_id).await?;

        if revoked {
            Ok(())
        } else {
            Err(RegistrationError::TokenInvalid)
        }
    }

    /// Accept an invitation without allowing the caller to choose its address.
    pub async fn accept(
        &self,
        raw_token: &str,
        username: &str,
        password: &str,
    ) -> Result<UserSummary, RegistrationError> {
        self.accept_inner(raw_token, username, password, None).await
    }

    /// Accept while checking the read-only address echoed by the form.
    /// A tampered address is indistinguishable from any other invalid token.
    pub async fn accept_with_address(
        &self,
        raw_token: &str,
        username: &str,
        password: &str,
        submitted_address: &str,
    ) -> Result<UserSummary, RegistrationError> {
        let submitted = normalize_email(submitted_address)?;
        self.accept_inner(raw_token, username, password, Some(submitted))
            .await
    }

    async fn accept_inner(
        &self,
        raw_token: &str,
        username: &str,
        password: &str,
        submitted_address: Option<String>,
    ) -> Result<UserSummary, RegistrationError> {
        if !well_formed_invitation_token(raw_token) {
            return Err(RegistrationError::TokenInvalid);
        }
        let username = crate::identity::validate_username(username)?;
        let normalized_username = username.to_ascii_lowercase();
        let password_hash = crate::identity::hash_password(password).await?;
        let (selector, digest) = split_token(raw_token);
        let pending_id = random_hex(16)?;
        let user_id = random_hex(16)?;
        let outcome = registration_db::accept_invitation(
            &self.database,
            registration_db::InvitationAcceptance {
                selector,
                digest,
                username,
                normalized_username,
                password_hash,
                pending_id,
                user_id,
                submitted_address,
            },
        )
        .await?;

        match outcome {
            InvitationAcceptOutcome::Accepted(user) => Ok(user),
            InvitationAcceptOutcome::UsernameTaken => Err(RegistrationError::UsernameTaken),
            InvitationAcceptOutcome::AddressTaken | InvitationAcceptOutcome::Invalid => {
                Err(RegistrationError::TokenInvalid)
            }
        }
    }

    /// Create a registration.
    ///
    /// With verification on this writes a pending row and a token and sends the
    /// link; no user exists until the link is visited. With verification off the
    /// pending row is written and consumed in the same transaction that creates
    /// the member, because the row is the only durable link from an address to
    /// a member that password recovery can follow.
    pub async fn register(
        &self,
        username: &str,
        email: &str,
        password: &str,
    ) -> Result<RegisterOutcome, RegistrationError> {
        let username = crate::identity::validate_username(username)?;
        let normalized_username = username.to_ascii_lowercase();
        let normalized_email = normalize_email(email)?;
        let email = email.trim().to_owned();
        let verification = self.effective_verification().await;
        // Verification without a mailer is a dead end the visitor cannot see:
        // the pending row would be written and the link never sent. Refuse
        // before anything is stored.
        if verification && self.mailer.is_none() {
            return Err(RegistrationError::VerificationUnavailable);
        }
        // Reject an obvious duplicate before the hash: Argon2 is the expensive
        // step and shares a two-permit pool with sign-in. The transaction below
        // re-checks, so this is an optimization, not the authority.
        if let Some(taken) = self.taken(&normalized_username, &normalized_email).await? {
            return Err(taken);
        }
        let password_hash = crate::identity::hash_password(password).await?;
        let pending_id = random_hex(16)?;
        let token = if verification {
            Some(IssuedToken::generate()?)
        } else {
            None
        };
        let now_user_id = random_hex(16)?;
        let insert_id = pending_id.clone();
        let insert_username = username.clone();
        let insert_normalized_username = normalized_username.clone();
        let insert_email = email.clone();
        let insert_normalized_email = normalized_email.clone();
        let insert_hash = password_hash.clone();
        let token_row = token.as_ref().map(|token| {
            (
                random_hex(16).unwrap_or_default(),
                token.selector().to_owned(),
                token.digest().to_owned(),
            )
        });
        let create_now = !verification;
        let created_user_id = now_user_id.clone();
        let created_username = username.clone();
        let created_normalized = normalized_username.clone();
        let created_hash = password_hash.clone();

        let outcome = registration_db::register(
            &self.database,
            registration_db::LocalRegistration {
                insert_id,
                username: insert_username,
                normalized_username: insert_normalized_username,
                email: insert_email,
                normalized_email: insert_normalized_email,
                password_hash: insert_hash,
                token_row,
                create_now,
                created_user_id,
                created_username,
                created_normalized_username: created_normalized,
                created_password_hash: created_hash,
            },
        )
        .await?;

        match outcome {
            LocalOutcome::UsernameTaken => Err(RegistrationError::UsernameTaken),
            LocalOutcome::EmailTaken => Err(RegistrationError::EmailTaken),
            LocalOutcome::Pending => {
                if let Some(token) = token {
                    self.send_verification(&email, &token);
                }
                Ok(RegisterOutcome::Pending)
            }
            LocalOutcome::Created(user) => Ok(RegisterOutcome::Created(user)),
            LocalOutcome::TokenInvalid => Err(RegistrationError::Unavailable),
        }
    }

    /// Answer whether a name or address is already spoken for, without hashing.
    ///
    /// The registration transaction repeats the check authoritatively; this
    /// only keeps a duplicate from spending a hash-pool permit.
    async fn taken(
        &self,
        normalized_username: &str,
        normalized_email: &str,
    ) -> Result<Option<RegistrationError>, RegistrationError> {
        let value = registration_db::taken(
            &self.database,
            normalized_username.to_owned(),
            normalized_email.to_owned(),
        )
        .await?;
        Ok(match value {
            1 => Some(RegistrationError::UsernameTaken),
            2 => Some(RegistrationError::EmailTaken),
            _ => None,
        })
    }

    /// Consume a verification token and create the member.
    pub async fn verify(&self, raw_token: &str) -> Result<UserSummary, RegistrationError> {
        let (selector, digest) = split_token(raw_token);
        let user_id = random_hex(16)?;
        let pending_id = random_hex(16)?;
        let outcome = registration_db::verify(&self.database, selector, digest, user_id).await?;

        let _ = pending_id;
        match outcome {
            LocalOutcome::Created(user) => Ok(user),
            LocalOutcome::UsernameTaken => Err(RegistrationError::UsernameTaken),
            _ => Err(RegistrationError::TokenInvalid),
        }
    }

    /// Issue a fresh verification token for an address.
    ///
    /// The answer is identical for a known and an unknown address, and the
    /// per-address cooldown silently suppresses a second send inside it.
    pub async fn resend(&self, email: &str) -> Result<(), RegistrationError> {
        let normalized_email = normalize_email(email)?;
        let token = IssuedToken::generate()?;
        let token_id = random_hex(16)?;
        let token_selector = token.selector().to_owned();
        let token_digest = token.digest().to_owned();
        let deliver = registration_db::resend(
            &self.database,
            normalized_email,
            token_id,
            token_selector,
            token_digest,
        )
        .await?;

        if let Some(address) = deliver {
            self.send_verification(&address, &token);
        }
        Ok(())
    }

    /// Issue a recovery token for an address.
    ///
    /// Only a self-registered member has a stored address: the address lives on
    /// the consumed pending-registration row, because `users` carries no email
    /// column. An operator-created member therefore has no recovery path here by
    /// construction and is reset by the administrator instead.
    ///
    /// The answer is identical for a known and an unknown address, and one
    /// cooldown per address sits underneath the per-peer budget so a
    /// distributed sender cannot mail-bomb one member.
    pub async fn recover(&self, email: &str) -> Result<(), RegistrationError> {
        let normalized_email = normalize_email(email)?;
        if self.mailer.is_none() {
            // Without a mailer a recovery link can never reach anyone. The
            // caller answers identically, but nothing is written.
            return Ok(());
        }
        let token = IssuedToken::generate()?;
        let token_id = random_hex(16)?;
        let token_selector = token.selector().to_owned();
        let token_digest = token.digest().to_owned();
        let deliver = registration_db::recover(
            &self.database,
            normalized_email,
            token_id,
            token_selector,
            token_digest,
        )
        .await?;

        if let Some(address) = deliver {
            self.send_recovery(&address, &token);
        }
        Ok(())
    }

    /// Consume a recovery token and set the new password.
    ///
    /// The effects mirror an administrator reset exactly: the hash is replaced,
    /// the forced change is cleared, the authentication epoch advances, and
    /// every active credential and session is revoked in the same transaction.
    pub async fn complete_recovery(
        &self,
        raw_token: &str,
        password: &str,
    ) -> Result<(), RegistrationError> {
        let (selector, digest) = split_token(raw_token);
        // A random or replayed token must not reach the hash pool: the reset
        // path is throttled, but a well-formed request still costs Argon2. The
        // transaction below consumes the token and stays authoritative.
        {
            let lookup_selector = selector.clone();
            let lookup_digest = digest.clone();
            let known = registration_db::recovery_token_exists(
                &self.database,
                lookup_selector,
                lookup_digest,
            )
            .await?;
            if !known {
                return Err(RegistrationError::TokenInvalid);
            }
        }
        let password_hash = crate::identity::hash_password(password).await?;
        let changed =
            registration_db::complete_recovery(&self.database, selector, digest, password_hash)
                .await?;

        if changed {
            Ok(())
        } else {
            Err(RegistrationError::TokenInvalid)
        }
    }

    /// Spawn one bounded verification send.
    fn send_verification(&self, recipient: &str, token: &IssuedToken) {
        let link = format!("{}/site/verify?token={}", self.base_url, token.raw());
        let body = format!(
            "Someone asked to create an EggPool account with this address.\n\n\
             Open this link within {PENDING_TTL_HOURS} hours to finish:\n\n{link}\n\n\
             If this was not you, ignore this message; the registration expires on its own.\n"
        );
        self.spawn_send(recipient, VERIFICATION_SUBJECT, body);
    }

    /// Spawn one bounded recovery send.
    fn send_recovery(&self, recipient: &str, token: &IssuedToken) {
        let link = format!("{}/site/reset?token={}", self.base_url, token.raw());
        let body = format!(
            "Someone asked to reset the password for this EggPool account.\n\n\
             Open this link within {RECOVERY_TTL_MINUTES} minutes:\n\n{link}\n\n\
             If this was not you, ignore this message; your password is unchanged.\n"
        );
        self.spawn_send(recipient, RECOVERY_SUBJECT, body);
    }

    /// Attempt a send without holding the caller.
    ///
    /// The response has already been committed, so a slow or unreachable server
    /// cannot change it. One secret-free diagnostic is recorded on failure and
    /// the user's recovery path is the resend endpoint.
    fn spawn_send(&self, recipient: &str, subject: &str, body: String) {
        let Some(mailer) = self.mailer.clone() else {
            return;
        };
        let Ok(message) = OutboundMessage::new(recipient, subject, body) else {
            tracing::warn!("email message was refused by its own bounds");
            return;
        };
        let permits = Arc::clone(&self.mail_permits);
        let failures = Arc::clone(&self.delivery_failures);
        tokio::spawn(async move {
            let Ok(_permit) = permits.acquire_owned().await else {
                return;
            };
            if let Err(error) = mailer.send(&message).await {
                failures.fetch_add(1, Ordering::Relaxed);
                // The category is fixed and the message carries neither the
                // body nor the address.
                tracing::warn!(category = %error, "outbound email delivery failed");
            }
        });
    }
}

fn random_hex(length: usize) -> Result<String, RegistrationError> {
    let mut bytes = vec![0; length];
    fill_random(&mut bytes).map_err(|_| RegistrationError::Unavailable)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Check the fixed token shape before hashing an attacker-controlled value.
fn well_formed_invitation_token(raw: &str) -> bool {
    raw.len() == 64
        && raw
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Split a presented token into the lookup selector and the comparison digest.
fn split_token(raw: &str) -> (String, String) {
    let raw = raw.trim();
    let selector = raw.chars().take(16).collect::<String>();
    (selector, sha256_hex(raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(last: u8) -> Option<IpAddr> {
        Some(IpAddr::from([127, 0, 0, last]))
    }

    #[test]
    fn an_address_is_trimmed_lowercased_and_bounded() {
        assert_eq!(
            normalize_email("  Person@Example.Test ").expect("valid"),
            "person@example.test"
        );
        assert_eq!(
            normalize_email("no-at-sign").unwrap_err(),
            RegistrationError::InvalidEmail
        );
        assert_eq!(
            normalize_email("a@b@c.test").unwrap_err(),
            RegistrationError::InvalidEmail
        );
        assert_eq!(
            normalize_email(&format!("{}@example.test", "x".repeat(400))).unwrap_err(),
            RegistrationError::InvalidEmail
        );
    }

    #[test]
    fn a_token_is_hex_with_a_selector_prefix_covering_the_digest() {
        let token = IssuedToken::generate().expect("entropy");
        assert_eq!(token.raw().len(), 64);
        assert!(
            token
                .raw()
                .chars()
                .all(|character| character.is_ascii_hexdigit())
        );
        assert_eq!(token.selector(), &token.raw()[..16]);
        assert_eq!(token.digest(), sha256_hex(token.raw()));
        assert_ne!(token.digest(), token.raw());
        // The digest is a one-way function of the whole token, so the selector
        // alone cannot reproduce it.
        assert_ne!(sha256_hex(token.selector()), token.digest());
    }

    #[test]
    fn a_presented_token_splits_into_the_same_selector_and_digest() {
        let token = IssuedToken::generate().expect("entropy");
        let (selector, digest) = split_token(token.raw());
        assert_eq!(selector, token.selector());
        assert_eq!(digest, token.digest());
        let (_, wrong) = split_token(&"0".repeat(64));
        assert_ne!(wrong, token.digest());
    }

    #[test]
    fn the_throttle_admits_up_to_the_limit_then_refuses() {
        let throttle = RegistrationThrottle::new();
        for _ in 0..ThrottleAction::Register.limit() {
            assert_eq!(
                throttle.check(ThrottleAction::Register, peer(1)),
                ThrottleVerdict::Admitted
            );
        }
        assert_eq!(
            throttle.check(ThrottleAction::Register, peer(1)),
            ThrottleVerdict::Exceeded
        );
        // A different peer is unaffected, and a different action has its own
        // budget for the same peer.
        assert_eq!(
            throttle.check(ThrottleAction::Register, peer(2)),
            ThrottleVerdict::Admitted
        );
        assert_eq!(
            throttle.check(ThrottleAction::Resend, peer(1)),
            ThrottleVerdict::Admitted
        );
    }

    #[test]
    fn the_throttle_denies_at_capacity_instead_of_evicting() {
        let throttle = RegistrationThrottle::new();
        // One live bucket that has already spent its budget.
        for _ in 0..ThrottleAction::Register.limit() {
            assert_eq!(
                throttle.check(ThrottleAction::Register, peer(1)),
                ThrottleVerdict::Admitted
            );
        }
        for index in 0..REGISTRATION_BUCKET_LIMIT - 1 {
            let address = IpAddr::from([
                10,
                (index / 65_536) as u8,
                ((index / 256) % 256) as u8,
                (index % 256) as u8,
            ]);
            assert_eq!(
                throttle.check(ThrottleAction::Register, Some(address)),
                ThrottleVerdict::Admitted
            );
        }
        assert_eq!(throttle.retained(), REGISTRATION_BUCKET_LIMIT);
        let overflow = IpAddr::from([192, 0, 2, 1]);
        assert_eq!(
            throttle.check(ThrottleAction::Register, Some(overflow)),
            ThrottleVerdict::AtCapacity
        );
        // The live bucket was not evicted to make room, so it still reports
        // its own exhaustion rather than a capacity denial.
        assert_eq!(
            throttle.check(ThrottleAction::Register, peer(1)),
            ThrottleVerdict::Exceeded
        );
    }

    #[test]
    fn an_absent_peer_is_admitted_because_it_cannot_be_bucketed() {
        let throttle = RegistrationThrottle::new();
        assert_eq!(
            throttle.check(ThrottleAction::Register, None),
            ThrottleVerdict::Admitted
        );
        assert_eq!(throttle.retained(), 0);
    }

    #[test]
    fn the_reserved_actor_is_not_a_plausible_user_id_shape() {
        // The registration actor is a literal, not an identifier: a user id is
        // generated hex, so this can never collide with one.
        assert_eq!(REGISTRATION_ACTOR, "registration");
        assert!(
            !REGISTRATION_ACTOR
                .chars()
                .all(|character| character.is_ascii_hexdigit())
        );
    }

    #[test]
    fn every_action_reports_its_budget_and_name() {
        for action in [
            ThrottleAction::Register,
            ThrottleAction::Resend,
            ThrottleAction::Recover,
            ThrottleAction::Reset,
            ThrottleAction::Invite,
        ] {
            assert!(action.limit() > 0);
            assert!(!action.as_str().is_empty());
        }
        assert_eq!(ThrottleAction::Register.limit(), 5);
        assert_eq!(ThrottleAction::Resend.limit(), 10);
        assert_eq!(ThrottleAction::Recover.limit(), 5);
        assert_eq!(ThrottleAction::Reset.limit(), 10);
        assert_eq!(ThrottleAction::Invite.limit(), 5);
    }
}
