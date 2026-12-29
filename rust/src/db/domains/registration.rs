//! Registration, invitation, verification, and recovery persistence.
//!
//! Validation, credential generation, throttling, delivery, and public error
//! classification stay in crate::registration; this module owns SQL, row
//! mapping, and transaction boundaries.
use crate::db::sql;

use crate::db::sql::{OptionalExtension, params};

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::{Database, DatabaseError};
use crate::identity::{ManagedTransition, UserSummary};
use crate::registration::{
    InvitationPreview, InvitationSummary, PENDING_TTL_HOURS, RECOVERY_COOLDOWN_SECONDS,
    RECOVERY_TTL_MINUTES, REGISTRATION_ACTOR, RESEND_COOLDOWN_SECONDS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistrationOperation {
    StoredVerification,
    SetVerificationOverride,
    PendingCount,
    IssueInvitation,
    DeleteIssuedInvitation,
    ListInvitations,
    InvitationPreview,
    RevokeInvitation,
    AcceptInvitation,
    Register,
    Taken,
    Verify,
    Resend,
    Recover,
    RecoveryTokenExists,
    CompleteRecovery,
}

impl RegistrationOperation {
    pub const ALL: &'static [Self] = &[
        Self::StoredVerification,
        Self::SetVerificationOverride,
        Self::PendingCount,
        Self::IssueInvitation,
        Self::DeleteIssuedInvitation,
        Self::ListInvitations,
        Self::InvitationPreview,
        Self::RevokeInvitation,
        Self::AcceptInvitation,
        Self::Register,
        Self::Taken,
        Self::Verify,
        Self::Resend,
        Self::Recover,
        Self::RecoveryTokenExists,
        Self::CompleteRecovery,
    ];
}

/// The declared atomic contract for every registration operation.
pub const fn registration_operation_spec(operation: RegistrationOperation) -> OperationSpec {
    match operation {
        RegistrationOperation::StoredVerification => OperationSpec {
            name: "registration.stored_verification",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        RegistrationOperation::SetVerificationOverride => OperationSpec {
            name: "registration.set_verification_override",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "policy_state.singleton row update",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        RegistrationOperation::PendingCount => OperationSpec {
            name: "registration.pending_count",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        RegistrationOperation::IssueInvitation => OperationSpec {
            name: "registration.issue_invitation",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "pending_registrations.normalized_email unique",
                    "member_invitations_one_unconsumed_address unique",
                    "member_invitations.selector unique",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        RegistrationOperation::DeleteIssuedInvitation => OperationSpec {
            name: "registration.delete_issued_invitation",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "member_invitations.id conditional delete while unconsumed and unrevoked",
                ],
            },
        },
        RegistrationOperation::ListInvitations => OperationSpec {
            name: "registration.list_invitations",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        RegistrationOperation::InvitationPreview => OperationSpec {
            name: "registration.invitation_preview",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        RegistrationOperation::RevokeInvitation => OperationSpec {
            name: "registration.revoke_invitation",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "member_invitations.id conditional live-row update",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        RegistrationOperation::AcceptInvitation => OperationSpec {
            name: "registration.accept_invitation",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "member_invitations.selector unique",
                    "member_invitations consumed_at conditional update",
                    "pending_registrations.normalized_username unique",
                    "pending_registrations.normalized_email unique",
                    "users.normalized_username unique",
                    "user_access_state singleton transition",
                    "user_profile_assignments foreign key",
                    "user_admin_audit inserts same transaction",
                ],
            },
        },
        RegistrationOperation::Register => OperationSpec {
            name: "registration.register",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "pending_registrations.normalized_username unique",
                    "pending_registrations.normalized_email unique",
                    "users.normalized_username unique",
                    "pending_registrations consumed_at conditional update",
                    "email_tokens.selector unique",
                    "user_access_state singleton transition",
                    "user_profile_assignments foreign key",
                    "user_admin_audit inserts same transaction when immediately created",
                ],
            },
        },
        RegistrationOperation::Taken => OperationSpec {
            name: "registration.taken",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        RegistrationOperation::Verify => OperationSpec {
            name: "registration.verify",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "email_tokens.selector unique",
                    "email_tokens.consumed_at conditional update",
                    "pending_registrations consumed_at conditional update",
                    "users.normalized_username unique",
                    "user_access_state singleton transition",
                    "user_profile_assignments foreign key",
                    "user_admin_audit inserts same transaction",
                ],
            },
        },
        RegistrationOperation::Resend => OperationSpec {
            name: "registration.resend",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "pending_registrations row lock serializes address cooldown",
                    "email_tokens.selector unique",
                    "prior verification tokens consumed with replacement insert",
                ],
            },
        },
        RegistrationOperation::Recover => OperationSpec {
            name: "registration.recover",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "users.id row lock serializes member recovery cooldown",
                    "email_tokens.selector unique",
                    "prior recovery tokens consumed with replacement insert",
                ],
            },
        },
        RegistrationOperation::RecoveryTokenExists => OperationSpec {
            name: "registration.recovery_token_exists",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        RegistrationOperation::CompleteRecovery => OperationSpec {
            name: "registration.complete_recovery",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "email_tokens.selector unique and consumed_at conditional update",
                    "users.id active-row conditional update",
                    "user_credentials revocation same transaction",
                    "web_sessions revocation same transaction",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
    }
}

#[derive(Debug)]
pub(crate) enum LocalOutcome {
    Pending,
    Created(UserSummary),
    UsernameTaken,
    EmailTaken,
    TokenInvalid,
}

#[derive(Debug)]
pub(crate) enum InvitationIssueOutcome {
    AddressTaken,
    AlreadyActive,
    ProfileUnavailable,
    Issued,
}

#[derive(Debug)]
pub(crate) enum InvitationAcceptOutcome {
    Invalid,
    AddressTaken,
    UsernameTaken,
    Accepted(UserSummary),
}

#[derive(Debug)]
pub(crate) struct InvitationIssue {
    pub(crate) id: String,
    pub(crate) selector: String,
    pub(crate) digest: String,
    pub(crate) address: String,
    pub(crate) normalized_address: String,
    pub(crate) profile_id: Option<String>,
    pub(crate) actor: String,
    pub(crate) ttl_modifier: String,
}

#[derive(Debug)]
pub(crate) struct InvitationAcceptance {
    pub(crate) selector: String,
    pub(crate) digest: String,
    pub(crate) username: String,
    pub(crate) normalized_username: String,
    pub(crate) password_hash: String,
    pub(crate) pending_id: String,
    pub(crate) user_id: String,
    pub(crate) submitted_address: Option<String>,
}

#[derive(Debug)]
pub(crate) struct LocalRegistration {
    pub(crate) insert_id: String,
    pub(crate) username: String,
    pub(crate) normalized_username: String,
    pub(crate) email: String,
    pub(crate) normalized_email: String,
    pub(crate) password_hash: String,
    pub(crate) token_row: Option<(String, String, String)>,
    pub(crate) create_now: bool,
    pub(crate) created_user_id: String,
    pub(crate) created_username: String,
    pub(crate) created_normalized_username: String,
    pub(crate) created_password_hash: String,
}

pub(crate) async fn stored_verification(
    database: &Database,
) -> Result<Option<bool>, DatabaseError> {
    let value = database
        .sql_call(|connection| {
            connection
                .query_row(
                    "SELECT registration_verification_required FROM policy_state \
                     WHERE singleton = 1",
                    sql::params![],
                    |row| row.get::<_, Option<i64>>(0),
                )
                .optional()
        })
        .await?;
    Ok(value.flatten().map(|value| value != 0))
}

pub(crate) async fn set_verification_override(
    database: &Database,
    stored: Option<i64>,
    actor_id: String,
) -> Result<(), DatabaseError> {
    database
        .sql_transaction_by_name(
            "registration.set_verification_override",
            move |connection| {
                connection.execute(
                    "UPDATE policy_state SET registration_verification_required = ?1 \
                 WHERE singleton = 1",
                    [stored],
                )?;
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'registration_settings', 'instance', 'singleton')",
                    [&actor_id],
                )?;
                Ok(())
            },
        )
        .await
}

pub(crate) async fn pending_count(database: &Database) -> Result<i64, DatabaseError> {
    database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM pending_registrations \
                 WHERE consumed_at IS NULL AND expires_at > datetime('now')",
                sql::params![],
                |row| row.get(0),
            )
        })
        .await
}

pub(crate) async fn issue_invitation(
    database: &Database,
    command: InvitationIssue,
) -> Result<InvitationIssueOutcome, DatabaseError> {
    let InvitationIssue {
        id,
        selector,
        digest,
        address,
        normalized_address,
        profile_id,
        actor,
        ttl_modifier,
    } = command;
    database
        .sql_transaction_by_name("registration.issue_invitation", move |connection| {
            connection.execute(
                "DELETE FROM pending_registrations WHERE consumed_at IS NULL \
                 AND expires_at <= datetime('now') AND normalized_email = ?1",
                [&normalized_address],
            )?;
            let address_taken: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM pending_registrations WHERE normalized_email = ?1)",
                [&normalized_address],
                |row| row.get(0),
            )?;
            if address_taken {
                return Ok(InvitationIssueOutcome::AddressTaken);
            }
            let live_invitation: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM member_invitations \
                 WHERE normalized_address = ?1 AND consumed_at IS NULL AND revoked_at IS NULL \
                   AND expires_at > datetime('now'))",
                [&normalized_address],
                |row| row.get(0),
            )?;
            if live_invitation {
                return Ok(InvitationIssueOutcome::AlreadyActive);
            }
            if let Some(profile_id) = profile_id.as_deref() {
                let exists: bool = connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM policy_profiles WHERE id = ?1)",
                    [profile_id],
                    |row| row.get(0),
                )?;
                if !exists {
                    return Ok(InvitationIssueOutcome::ProfileUnavailable);
                }
            }
            connection.execute(
                "INSERT INTO member_invitations(\
                     id, selector, digest, address, normalized_address, profile_id, invited_by, \
                     created_at, expires_at\
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, datetime('now'), datetime('now', ?8))",
                params![
                    &id,
                    &selector,
                    &digest,
                    &address,
                    &normalized_address,
                    &profile_id,
                    &actor,
                    &ttl_modifier,
                ],
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'issue_invitation', 'invitation', ?2)",
                params![&actor, &id],
            )?;
            Ok(InvitationIssueOutcome::Issued)
        })
        .await
}

pub(crate) async fn delete_issued_invitation(
    database: &Database,
    invitation_id: String,
) -> Result<usize, DatabaseError> {
    database
        .sql_transaction_by_name("registration.delete_issued_invitation", move |connection| {
            connection.execute(
                "DELETE FROM member_invitations WHERE id = ?1 \
                 AND consumed_at IS NULL AND revoked_at IS NULL",
                [&invitation_id],
            )
        })
        .await
}

pub(crate) async fn list_invitations(
    database: &Database,
) -> Result<Vec<InvitationSummary>, DatabaseError> {
    database.sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT i.id, i.address, COALESCE(u.username, i.invited_by), i.created_at, \
                 i.expires_at, CASE \
                   WHEN i.consumed_at IS NOT NULL THEN 'accepted' \
                   WHEN i.revoked_at IS NOT NULL THEN 'revoked' \
                   WHEN i.expires_at <= datetime('now') THEN 'expired' \
                   ELSE 'outstanding' END \
                 FROM member_invitations i LEFT JOIN users u ON u.id = i.invited_by \
                 WHERE i.expires_at > datetime('now') OR i.created_at >= datetime('now', '-30 days') \
                 ORDER BY i.created_at DESC LIMIT 100",
            )?;
            let rows = statement.query_map(sql::params![], |row| {
                Ok(InvitationSummary {
                    id: row.get(0)?,
                    address: row.get(1)?,
                    invited_by: row.get(2)?,
                    created_at: row.get(3)?,
                    expires_at: row.get(4)?,
                    state: row.get(5)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()
        })
        .await
}

pub(crate) async fn invitation_preview(
    database: &Database,
    selector: String,
    digest: String,
) -> Result<Option<InvitationPreview>, DatabaseError> {
    database
        .sql_call(move |connection| {
            connection
                .query_row(
                    "SELECT i.address, COALESCE(selected.name, default_profile.name) \
                     FROM member_invitations i \
                     LEFT JOIN policy_profiles selected ON selected.id = i.profile_id \
                     LEFT JOIN policy_state ps ON ps.singleton = 1 \
                     LEFT JOIN policy_profiles default_profile \
                       ON default_profile.id = ps.default_member_profile_id \
                     WHERE i.selector = ?1 AND i.digest = ?2 \
                       AND i.consumed_at IS NULL AND i.revoked_at IS NULL \
                       AND i.expires_at > datetime('now')",
                    params![selector, digest],
                    |row| {
                        Ok(InvitationPreview {
                            address: row.get(0)?,
                            profile_name: row.get(1)?,
                        })
                    },
                )
                .optional()
        })
        .await
}

pub(crate) async fn revoke_invitation(
    database: &Database,
    actor: String,
    invitation_id: String,
) -> Result<bool, DatabaseError> {
    database
        .sql_transaction_by_name("registration.revoke_invitation", move |connection| {
            let changed = connection.execute(
                "UPDATE member_invitations SET revoked_at = datetime('now'), revoked_by = ?1 \
                 WHERE id = ?2 AND consumed_at IS NULL AND revoked_at IS NULL \
                   AND expires_at > datetime('now')",
                params![&actor, &invitation_id],
            )?;
            if changed == 1 {
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'revoke_invitation', 'invitation', ?2)",
                    params![&actor, &invitation_id],
                )?;
            }
            Ok(changed == 1)
        })
        .await
}

pub(crate) async fn accept_invitation(
    database: &Database,
    command: InvitationAcceptance,
) -> Result<InvitationAcceptOutcome, DatabaseError> {
    let InvitationAcceptance {
        selector,
        digest,
        username,
        normalized_username,
        password_hash,
        pending_id,
        user_id,
        submitted_address,
    } = command;
    database.sql_transaction_by_name("registration.accept_invitation",move |connection| {
            let lock = connection.row_lock_clause();
            let invitation_query = format!(
                "SELECT id, address, normalized_address, profile_id \
                 FROM member_invitations WHERE selector = ?1 AND digest = ?2 \
                   AND consumed_at IS NULL AND revoked_at IS NULL \
                   AND expires_at > datetime('now'){lock}"
            );
            let invitation = connection
                .query_row(
                    &invitation_query,
                    params![selector, digest],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, Option<String>>(3)?,
                        ))
                    },
                )
                .optional()?;
            let Some((stored_invitation_id, address, normalized_address, profile_id)) = invitation
            else {
                return Ok(InvitationAcceptOutcome::Invalid);
            };
            if submitted_address
                .as_deref()
                .is_some_and(|submitted| submitted != normalized_address)
            {
                return Ok(InvitationAcceptOutcome::Invalid);
            }
            connection.execute(
                "DELETE FROM pending_registrations WHERE consumed_at IS NULL \
                 AND expires_at <= datetime('now') \
                 AND (normalized_email = ?1 OR normalized_username = ?2)",
                params![&normalized_address, &normalized_username],
            )?;
            let address_taken: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM pending_registrations WHERE normalized_email = ?1)",
                [&normalized_address],
                |row| row.get(0),
            )?;
            if address_taken {
                return Ok(InvitationAcceptOutcome::AddressTaken);
            }
            let username_taken: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM users WHERE normalized_username = ?1) \
                 OR EXISTS(SELECT 1 FROM pending_registrations WHERE normalized_username = ?1)",
                [&normalized_username],
                |row| row.get(0),
            )?;
            if username_taken {
                return Ok(InvitationAcceptOutcome::UsernameTaken);
            }
            if let Some(profile_id) = profile_id.as_deref() {
                let exists: bool = connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM policy_profiles WHERE id = ?1)",
                    [profile_id],
                    |row| row.get(0),
                )?;
                if !exists {
                    return Ok(InvitationAcceptOutcome::Invalid);
                }
            }
            // Claim the credential before any writes. If a later insert fails,
            // the surrounding transaction rolls this update back.
            let consumed = connection.execute(
                "UPDATE member_invitations SET consumed_at = datetime('now'), consumed_user_id = ?1 \
                 WHERE id = ?2 AND consumed_at IS NULL AND revoked_at IS NULL \
                   AND expires_at > datetime('now')",
                params![&user_id, &stored_invitation_id],
            )?;
            if consumed != 1 {
                return Ok(InvitationAcceptOutcome::Invalid);
            }
            connection.execute(
                "INSERT INTO pending_registrations(\
                     id, username, normalized_username, email, normalized_email, password_hash, \
                     created_at, expires_at\
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, datetime('now'), datetime('now', ?7))",
                params![
                    &pending_id,
                    &username,
                    &normalized_username,
                    &address,
                    &normalized_address,
                    &password_hash,
                    format!("+{PENDING_TTL_HOURS} hours"),
                ],
            )?;
            create_member_row(
                connection,
                &user_id,
                &username,
                &normalized_username,
                &password_hash,
                profile_id.as_deref(),
            )?;
            let consumed_pending = connection.execute(
                "UPDATE pending_registrations SET consumed_at = datetime('now'), \
                 consumed_user_id = ?1 WHERE id = ?2 AND consumed_at IS NULL",
                params![&user_id, &pending_id],
            )?;
            if consumed_pending != 1 {
                return Err(sql::Error::QueryReturnedNoRows);
            }
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'accept_invitation', 'invitation', ?2)",
                params![REGISTRATION_ACTOR, &stored_invitation_id],
            )?;
            Ok(InvitationAcceptOutcome::Accepted(UserSummary {
                id: user_id.clone(),
                username: username.clone(),
                role: "member".to_owned(),
                state: "active".to_owned(),
                must_change_password: false,
            }))
        })
        .await
}

pub(crate) async fn register(
    database: &Database,
    command: LocalRegistration,
) -> Result<LocalOutcome, DatabaseError> {
    let LocalRegistration {
        insert_id,
        username,
        normalized_username,
        email,
        normalized_email,
        password_hash,
        token_row,
        create_now,
        created_user_id,
        created_username,
        created_normalized_username,
        created_password_hash,
    } = command;
    database
        .sql_transaction_by_name("registration.register", move |connection| {
            connection.execute(
                "DELETE FROM pending_registrations WHERE consumed_at IS NULL \
                 AND expires_at <= datetime('now') \
                 AND (normalized_email = ?1 OR normalized_username = ?2)",
                params![&normalized_email, &normalized_username],
            )?;
            let username_taken: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM users WHERE normalized_username = ?1) \
                 OR EXISTS(SELECT 1 FROM pending_registrations \
                           WHERE normalized_username = ?1 AND consumed_at IS NULL)",
                [&normalized_username],
                |row| row.get(0),
            )?;
            if username_taken {
                return Ok(LocalOutcome::UsernameTaken);
            }
            let email_taken: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM pending_registrations \
                           WHERE normalized_email = ?1 AND consumed_at IS NULL) \
                 OR EXISTS(SELECT 1 FROM pending_registrations \
                           WHERE normalized_email = ?1 AND consumed_at IS NOT NULL)",
                [&normalized_email],
                |row| row.get(0),
            )?;
            if email_taken {
                return Ok(LocalOutcome::EmailTaken);
            }
            connection.execute(
                "INSERT INTO pending_registrations(id, username, normalized_username, email, \
                 normalized_email, password_hash, created_at, expires_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, datetime('now'), \
                         datetime('now', ?7))",
                (
                    &insert_id,
                    &username,
                    &normalized_username,
                    &email,
                    &normalized_email,
                    &password_hash,
                    format!("+{PENDING_TTL_HOURS} hours"),
                ),
            )?;
            if let Some((token_id, selector, digest)) = token_row.as_ref() {
                connection.execute(
                    "INSERT INTO email_tokens(id, selector, digest, purpose, \
                     pending_registration_id, created_at, expires_at) \
                     VALUES (?1, ?2, ?3, 'verify', ?4, datetime('now'), \
                             datetime('now', ?5))",
                    (
                        token_id,
                        selector,
                        digest,
                        &insert_id,
                        format!("+{PENDING_TTL_HOURS} hours"),
                    ),
                )?;
            }
            if !create_now {
                return Ok(LocalOutcome::Pending);
            }
            let user_id = create_member_row(
                connection,
                &created_user_id,
                &created_username,
                &created_normalized_username,
                &created_password_hash,
                None,
            )?;
            connection.execute(
                "UPDATE pending_registrations \
                 SET consumed_at = datetime('now'), consumed_user_id = ?1 \
                 WHERE id = ?2 AND consumed_at IS NULL",
                (&user_id, &insert_id),
            )?;
            Ok(LocalOutcome::Created(UserSummary {
                id: user_id,
                username: created_username.clone(),
                role: "member".to_owned(),
                state: "active".to_owned(),
                must_change_password: false,
            }))
        })
        .await
}

pub(crate) async fn taken(
    database: &Database,
    normalized_username: String,
    normalized_email: String,
) -> Result<i64, DatabaseError> {
    database
        .sql_call(move |connection| {
            connection.query_row(
                "SELECT CASE
                    WHEN EXISTS(SELECT 1 FROM users WHERE normalized_username = ?1)
                      OR EXISTS(SELECT 1 FROM pending_registrations
                                WHERE normalized_username = ?1 AND consumed_at IS NULL
                                  AND expires_at > datetime('now'))
                    THEN 1
                    WHEN EXISTS(SELECT 1 FROM pending_registrations
                                WHERE normalized_email = ?2
                                  AND (consumed_at IS NOT NULL OR expires_at > datetime('now')))
                    THEN 2
                    ELSE 0 END",
                (&normalized_username, &normalized_email),
                |row| row.get::<_, i64>(0),
            )
        })
        .await
}

pub(crate) async fn verify(
    database: &Database,
    selector: String,
    digest: String,
    user_id: String,
) -> Result<LocalOutcome, DatabaseError> {
    database
        .sql_transaction_by_name("registration.verify", move |connection| {
            // Resolve and validate before spending anything: a conflict found
            // after token consumption must not burn the visitor's only link.
            let lock = connection.row_lock_clause();
            let pending_query = format!(
                "SELECT p.id, p.username, p.normalized_username, p.password_hash, t.id \
                 FROM email_tokens t JOIN pending_registrations p \
                   ON p.id = t.pending_registration_id \
                 WHERE t.selector = ?1 AND t.digest = ?2 AND t.purpose = 'verify' \
                   AND t.consumed_at IS NULL AND t.expires_at > datetime('now') \
                   AND p.consumed_at IS NULL AND p.expires_at > datetime('now'){lock}"
            );
            let pending = connection
                .query_row(&pending_query, (&selector, &digest), |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                    ))
                })
                .optional()?;
            let Some((pending_id_stored, username, normalized_username, password_hash, token_id)) =
                pending
            else {
                return Ok(LocalOutcome::TokenInvalid);
            };
            let taken: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM users WHERE normalized_username = ?1)",
                [&normalized_username],
                |row| row.get(0),
            )?;
            if taken {
                return Ok(LocalOutcome::UsernameTaken);
            }
            let consumed = connection.execute(
                "UPDATE email_tokens SET consumed_at = datetime('now') \
                 WHERE id = ?1 AND consumed_at IS NULL AND expires_at > datetime('now')",
                [&token_id],
            )?;
            if consumed != 1 {
                return Ok(LocalOutcome::TokenInvalid);
            }
            let user_id = create_member_row(
                connection,
                &user_id,
                &username,
                &normalized_username,
                &password_hash,
                None,
            )?;
            connection.execute(
                "UPDATE pending_registrations SET consumed_at = datetime('now'), \
                 consumed_user_id = ?1 WHERE id = ?2 AND consumed_at IS NULL",
                (&user_id, &pending_id_stored),
            )?;
            Ok(LocalOutcome::Created(UserSummary {
                id: user_id,
                username,
                role: "member".to_owned(),
                state: "active".to_owned(),
                must_change_password: false,
            }))
        })
        .await
}

pub(crate) async fn resend(
    database: &Database,
    normalized_email: String,
    token_id: String,
    token_selector: String,
    token_digest: String,
) -> Result<Option<String>, DatabaseError> {
    database
        .sql_transaction_by_name("registration.resend", move |connection| {
            let lock = connection.row_lock_clause();
            let pending_query = format!(
                "SELECT id, email FROM pending_registrations \
                 WHERE normalized_email = ?1 AND consumed_at IS NULL \
                   AND expires_at > datetime('now'){lock}"
            );
            let pending = connection
                .query_row(&pending_query, [&normalized_email], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .optional()?;
            let Some((pending_id, stored_email)) = pending else {
                return Ok(None);
            };
            let recent: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM email_tokens \
                 WHERE pending_registration_id = ?1 AND purpose = 'verify' \
                   AND created_at > datetime('now', ?2))",
                (&pending_id, format!("-{RESEND_COOLDOWN_SECONDS} seconds")),
                |row| row.get(0),
            )?;
            if recent {
                return Ok(None);
            }
            let expiry = format!("+{PENDING_TTL_HOURS} hours");
            connection.execute(
                "UPDATE pending_registrations SET expires_at = datetime('now', ?1) \
                 WHERE id = ?2 AND consumed_at IS NULL",
                (&expiry, &pending_id),
            )?;
            connection.execute(
                "UPDATE email_tokens SET consumed_at = datetime('now') \
                 WHERE pending_registration_id = ?1 AND purpose = 'verify' \
                   AND consumed_at IS NULL",
                [&pending_id],
            )?;
            connection.execute(
                "INSERT INTO email_tokens(id, selector, digest, purpose, \
                 pending_registration_id, created_at, expires_at) \
                 VALUES (?1, ?2, ?3, 'verify', ?4, datetime('now'), datetime('now', ?5))",
                (
                    &token_id,
                    &token_selector,
                    &token_digest,
                    &pending_id,
                    &expiry,
                ),
            )?;
            Ok(Some(stored_email))
        })
        .await
}

pub(crate) async fn recover(
    database: &Database,
    normalized_email: String,
    token_id: String,
    token_selector: String,
    token_digest: String,
) -> Result<Option<String>, DatabaseError> {
    database
        .sql_transaction_by_name("registration.recover", move |connection| {
            let lock = connection.row_lock_clause();
            let member_query = format!(
                "SELECT u.id, p.email FROM pending_registrations p \
                 JOIN users u ON u.id = p.consumed_user_id \
                 WHERE p.normalized_email = ?1 AND u.state = 'active' \
                 ORDER BY p.created_at DESC LIMIT 1{lock}"
            );
            let member = connection
                .query_row(&member_query, [&normalized_email], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .optional()?;
            let Some((user_id, stored_email)) = member else {
                return Ok(None);
            };
            let recent: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM email_tokens \
                 WHERE user_id = ?1 AND purpose = 'recover' \
                   AND created_at > datetime('now', ?2))",
                (&user_id, format!("-{RECOVERY_COOLDOWN_SECONDS} seconds")),
                |row| row.get(0),
            )?;
            if recent {
                return Ok(None);
            }
            connection.execute(
                "UPDATE email_tokens SET consumed_at = datetime('now') \
                 WHERE user_id = ?1 AND purpose = 'recover' AND consumed_at IS NULL",
                [&user_id],
            )?;
            connection.execute(
                "INSERT INTO email_tokens(id, selector, digest, purpose, user_id, \
                 created_at, expires_at) \
                 VALUES (?1, ?2, ?3, 'recover', ?4, datetime('now'), datetime('now', ?5))",
                (
                    &token_id,
                    &token_selector,
                    &token_digest,
                    &user_id,
                    format!("+{RECOVERY_TTL_MINUTES} minutes"),
                ),
            )?;
            Ok(Some(stored_email))
        })
        .await
}

pub(crate) async fn recovery_token_exists(
    database: &Database,
    selector: String,
    digest: String,
) -> Result<bool, DatabaseError> {
    database
        .sql_call(move |connection| {
            connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM email_tokens
                   WHERE selector = ?1 AND digest = ?2 AND purpose = 'recover'
                     AND consumed_at IS NULL AND expires_at > datetime('now'))",
                (&selector, &digest),
                |row| row.get::<_, bool>(0),
            )
        })
        .await
}

pub(crate) async fn complete_recovery(
    database: &Database,
    selector: String,
    digest: String,
    password_hash: String,
) -> Result<bool, DatabaseError> {
    database
        .sql_transaction_by_name("registration.complete_recovery", move |connection| {
            // Resolve the live token and its account before spending anything:
            // an account that cannot accept the reset must not burn the link.
            let lock = connection.row_lock_clause();
            let token_query = format!(
                "SELECT user_id FROM email_tokens \
                 WHERE selector = ?1 AND digest = ?2 AND purpose = 'recover' \
                   AND consumed_at IS NULL AND expires_at > datetime('now'){lock}"
            );
            let user_id: Option<String> = connection
                .query_row(&token_query, (&selector, &digest), |row| {
                    row.get::<_, Option<String>>(0)
                })
                .optional()?
                .flatten();
            let Some(user_id) = user_id else {
                return Ok(false);
            };
            let updated = connection.execute(
                "UPDATE users SET password_hash = ?1, must_change_password = FALSE, \
                 auth_epoch = auth_epoch + 1, updated_at = datetime('now') \
                 WHERE id = ?2 AND state = 'active'",
                (&password_hash, &user_id),
            )?;
            if updated != 1 {
                return Ok(false);
            }
            let consumed = connection.execute(
                "UPDATE email_tokens SET consumed_at = datetime('now') \
                 WHERE selector = ?1 AND digest = ?2 AND purpose = 'recover' \
                   AND consumed_at IS NULL AND expires_at > datetime('now')",
                (&selector, &digest),
            )?;
            if consumed != 1 {
                // Roll back the user update rather than commit a spent account
                // change whose token stayed live.
                return Err(sql::Error::QueryReturnedNoRows);
            }
            connection.execute(
                "UPDATE user_credentials SET revoked_at = datetime('now') \
                 WHERE user_id = ?1 AND revoked_at IS NULL",
                [&user_id],
            )?;
            connection.execute(
                "UPDATE web_sessions SET revoked_at = datetime('now') \
                 WHERE user_id = ?1 AND revoked_at IS NULL",
                [&user_id],
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'reset_password', 'user', ?2)",
                (REGISTRATION_ACTOR, &user_id),
            )?;
            Ok(true)
        })
        .await
}

/// Create one active member with the default profile.
///
/// This is the non-administrator creation path. It cannot choose a role, a
/// state, or a default profile; any selected profile is supplied by an
/// invitation transaction. The audit actor is the reserved literal.
pub(crate) fn create_member_row(
    connection: &mut sql::Connection<'_>,
    user_id: &str,
    username: &str,
    normalized_username: &str,
    password_hash: &str,
    selected_profile_id: Option<&str>,
) -> Result<String, sql::Error> {
    let transition = crate::db::domains::identity::transition_to_managed(connection)?;
    if transition == ManagedTransition::Changed {
        connection.execute(
            "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
             VALUES (?1, 'enable_managed', 'instance', 'singleton')",
            [REGISTRATION_ACTOR],
        )?;
    }
    connection.execute(
        "INSERT INTO users(id, username, normalized_username, role, password_hash, \
         must_change_password) VALUES (?1, ?2, ?3, 'member', ?4, FALSE)",
        (user_id, username, normalized_username, password_hash),
    )?;
    connection.execute(
        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
         VALUES (?1, 'create_user', 'user', ?2)",
        (REGISTRATION_ACTOR, user_id),
    )?;
    let profile_id: Option<String> = match selected_profile_id {
        Some(profile_id) => Some(profile_id.to_owned()),
        None => connection.query_row(
            "SELECT default_member_profile_id FROM policy_state WHERE singleton = 1",
            sql::params![],
            |row| row.get(0),
        )?,
    };
    if let Some(profile_id) = profile_id {
        connection.execute(
            "INSERT INTO user_profile_assignments(user_id, profile_id, assigned_by) \
             VALUES (?1, ?2, ?3)",
            (user_id, &profile_id, REGISTRATION_ACTOR),
        )?;
        connection.execute(
            "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
             VALUES (?1, 'assign_profile', 'user', ?2)",
            (REGISTRATION_ACTOR, user_id),
        )?;
    }
    Ok(user_id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{DatabaseConfig, MigrationRunner};

    async fn migrated_database() -> (tempfile::TempDir, Database) {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("registration-persistence.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("schema migrates");
        (directory, database)
    }

    async fn drop_table(database: &Database, table: &'static str) {
        database
            .call(move |connection| {
                connection.execute(&format!("DROP TABLE {table}"), [])?;
                Ok(())
            })
            .await
            .expect("the fixture table drops");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn verify_propagates_a_store_failure_instead_of_reporting_an_invalid_token() {
        let (_directory, database) = migrated_database().await;
        drop_table(&database, "email_tokens").await;
        let error = verify(
            &database,
            "selector".to_owned(),
            "digest".to_owned(),
            "user-id".to_owned(),
        )
        .await
        .expect_err("a store failure is not an invalid token");
        assert!(!error.to_string().is_empty());
        let _ = database.close().await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn resend_propagates_a_store_failure_instead_of_reporting_no_pending() {
        let (_directory, database) = migrated_database().await;
        drop_table(&database, "pending_registrations").await;
        let error = resend(
            &database,
            "person@example.test".to_owned(),
            "token-id".to_owned(),
            "selector".to_owned(),
            "digest".to_owned(),
        )
        .await
        .expect_err("a store failure is not an absent pending registration");
        assert!(!error.to_string().is_empty());
        let _ = database.close().await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn recover_propagates_a_store_failure_instead_of_reporting_an_unknown_address() {
        let (_directory, database) = migrated_database().await;
        drop_table(&database, "pending_registrations").await;
        let error = recover(
            &database,
            "person@example.test".to_owned(),
            "token-id".to_owned(),
            "selector".to_owned(),
            "digest".to_owned(),
        )
        .await
        .expect_err("a store failure is not an unknown address");
        assert!(!error.to_string().is_empty());
        let _ = database.close().await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn member_creation_propagates_a_store_failure_and_rolls_back() {
        let (_directory, database) = migrated_database().await;
        drop_table(&database, "policy_state").await;
        let outcome = database
            .sql_transaction_by_name("test.create_member_row", move |connection| {
                create_member_row(
                    connection,
                    "member-x",
                    "memberx",
                    "memberx",
                    "test-hash",
                    None,
                )
                .map(|_| ())
            })
            .await;
        assert!(
            outcome.is_err(),
            "a failed default-profile read refuses member creation"
        );
        let members: i64 = database
            .call(|connection| {
                connection.query_row(
                    "SELECT COUNT(*) FROM users WHERE id = 'member-x'",
                    [],
                    |row| row.get(0),
                )
            })
            .await
            .expect("the member count reads");
        assert_eq!(members, 0, "the failed transaction rolls the member back");
        let _ = database.close().await;
    }
}
