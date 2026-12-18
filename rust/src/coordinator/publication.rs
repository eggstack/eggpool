//! Durable request/attempt/reservation publication after a local claim.

use std::sync::{
    Arc, Barrier, Mutex,
    atomic::{AtomicBool, Ordering},
};

use serde::Serialize;
use thiserror::Error;
use tokio::sync::oneshot;

tokio::task_local! {
    static REQUEST_COUNTRY: Option<&'static str>;
}
use tokio_rusqlite::rusqlite::{OptionalExtension, params};

use crate::{
    db::{Database, DatabaseError},
    routing::{ClaimError, ClaimTransition, SelectionClaim, SelectionSnapshot},
};

const DEFAULT_RESERVATION_TTL_SECONDS: i64 = 900;

/// Immutable identity retained by every later terminal or compensation path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FinalizationIdentity {
    pub proxy_request_id: String,
    pub db_request_id: i64,
    pub attempt_id: i64,
    pub reservation_id: i64,
    pub account_id: i64,
    pub account_name: String,
    pub provider_id: String,
    pub model_id: String,
    /// Provider-native model identity selected by M5.  The durable
    /// `model_id` remains the canonical/client identity; this value is only
    /// for provider-bound request construction and policy evidence.
    pub upstream_model_id: String,
    pub client_protocol: String,
    pub upstream_protocol: String,
    pub attempt_number: i64,
    pub user_id: Option<String>,
    pub credential_id: Option<String>,
    pub auth_epoch: Option<i64>,
    pub principal_kind: crate::identity::PrincipalKind,
    pub request_kind: crate::identity::AttributedRequestKind,
    pub parent_proxy_request_id: Option<String>,
}

/// The local ownership conversion record for one durable publication.
///
/// A successful publication always has `pending_load_converted = true` and
/// `pending_load_released = false`. The fields remain explicit so a later
/// retained compensation command can safely resume from a partially completed
/// post-commit transition without inferring ownership from mutable context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuntimePublicationReceipt {
    pub pending_request_added: bool,
    pub pending_tokens_added: bool,
    pub pending_load_converted: bool,
    pub pending_load_released: bool,
    pub active_count_added: bool,
    pub quota_reservation_added: bool,
    pub health_probe_acquired: bool,
    pub health_probe_released: bool,
    pub durable_request_id: i64,
    pub attempt_id: i64,
    pub reservation_id: i64,
    pub routing_decision_persisted: bool,
}

/// The facts supplied by the future canonical request layer to C002.
#[derive(Clone, PartialEq, Eq)]
pub struct PublicationInput {
    pub proxy_request_id: String,
    pub client_protocol: String,
    pub upstream_protocol: String,
    pub streamed: bool,
    pub attempt_number: i64,
    pub reservation_ttl_seconds: i64,
    /// Worst-case budget proof assembled by the coordinator from admission
    /// facts and the operator tariff snapshot. `None` preserves the
    /// estimated-mode path; hard rules fail closed on `None`.
    pub budget_proof: Option<crate::user_budget::BudgetProof>,
    /// The member's plan-funded ceiling set, resolved once at admission.
    pub plan_rate_tier: crate::model_policy::ProfileRateTier,
    /// The prepaid-funded ceiling set, resolved from the same snapshot.
    pub prepaid_rate_tier: crate::model_policy::ProfileRateTier,
    /// The source the process-local rate buckets predicted before the body was
    /// read. It enables the secret-free disagreement diagnostic and never
    /// decides money or concurrency.
    pub(crate) predicted_source: Option<crate::model_policy::RateFundingSource>,
    /// Country derived at ingress from the trusted client address. No raw
    /// address is retained in the publication input or request row.
    pub client_country: Option<&'static str>,
    /// Process-local requested-tokens-per-second bucket. Absent in tests and
    /// unattributed paths, where no profile ceiling applies.
    pub(crate) token_rate: Option<crate::request::TokenRateLimiter>,
}

impl std::fmt::Debug for PublicationInput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PublicationInput")
            .field("proxy_request_id", &self.proxy_request_id)
            .field("client_protocol", &self.client_protocol)
            .field("upstream_protocol", &self.upstream_protocol)
            .field("streamed", &self.streamed)
            .field("attempt_number", &self.attempt_number)
            .finish_non_exhaustive()
    }
}

impl PublicationInput {
    /// Run one endpoint request with its ingress-derived country in task-local
    /// scope so both finite and streaming publication constructors capture the
    /// same value without widening their public request shapes.
    pub(crate) async fn with_client_country<F>(
        country: Option<&'static str>,
        future: F,
    ) -> F::Output
    where
        F: std::future::Future,
    {
        REQUEST_COUNTRY.scope(country, future).await
    }

    pub fn new(
        proxy_request_id: impl Into<String>,
        client_protocol: impl Into<String>,
        upstream_protocol: impl Into<String>,
        streamed: bool,
        attempt_number: i64,
    ) -> Self {
        Self {
            proxy_request_id: proxy_request_id.into(),
            client_protocol: client_protocol.into(),
            upstream_protocol: upstream_protocol.into(),
            streamed,
            attempt_number,
            reservation_ttl_seconds: DEFAULT_RESERVATION_TTL_SECONDS,
            budget_proof: None,
            plan_rate_tier: crate::model_policy::ProfileRateTier::default(),
            prepaid_rate_tier: crate::model_policy::ProfileRateTier::default(),
            predicted_source: None,
            client_country: REQUEST_COUNTRY.try_with(|country| *country).ok().flatten(),
            token_rate: None,
        }
    }
}

/// Named deterministic boundaries used by the C002 fault matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PublicationStage {
    Validation,
    RequestInsert,
    ReservationInsert,
    AttemptInsert,
    RoutingDecisionInsert,
    BeforeCommit,
    AfterCommit,
    ClaimConversion,
}

/// One-shot fault injection for deterministic transaction and handoff tests.
///
/// The injector is inert unless explicitly supplied to
/// [`PublicationService::with_fault_injector`]. It never changes the normal
/// publication path and carries no request data, credentials, or bodies.
#[derive(Debug, Clone)]
pub struct PublicationFaultInjector {
    requested: Arc<Mutex<Option<PublicationStage>>>,
    fired: Arc<Mutex<Option<PublicationStage>>>,
    pause: Arc<Mutex<Option<PublicationPause>>>,
}

#[derive(Debug, Clone)]
struct PublicationPause {
    stage: PublicationStage,
    barrier: Arc<Barrier>,
    entered: Arc<AtomicBool>,
}

impl PublicationFaultInjector {
    pub fn fail_once_at(stage: PublicationStage) -> Self {
        Self {
            requested: Arc::new(Mutex::new(Some(stage))),
            fired: Arc::new(Mutex::new(None)),
            pause: Arc::new(Mutex::new(None)),
        }
    }

    /// Pause a synchronous transaction boundary until the test releases the
    /// barrier. `entered` makes the handoff deterministic without a sleep.
    pub fn block_once_at(
        stage: PublicationStage,
        barrier: Arc<Barrier>,
        entered: Arc<AtomicBool>,
    ) -> Self {
        Self {
            requested: Arc::new(Mutex::new(None)),
            fired: Arc::new(Mutex::new(None)),
            pause: Arc::new(Mutex::new(Some(PublicationPause {
                stage,
                barrier,
                entered,
            }))),
        }
    }

    pub fn fired_stage(&self) -> Option<PublicationStage> {
        *self.fired.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn take(&self, stage: PublicationStage) -> bool {
        let mut requested = self.requested.lock().unwrap_or_else(|e| e.into_inner());
        if requested.as_ref() != Some(&stage) {
            return false;
        }
        *requested = None;
        *self.fired.lock().unwrap_or_else(|e| e.into_inner()) = Some(stage);
        true
    }

    fn pause(&self, stage: PublicationStage) {
        let pause = self.pause.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(pause) = pause.as_ref().filter(|pause| pause.stage == stage) {
            pause.entered.store(true, Ordering::Release);
            pause.barrier.wait();
        } else if let Some(pause) = pause {
            *self.pause.lock().unwrap_or_else(|e| e.into_inner()) = Some(pause);
        }
    }
}

#[derive(Debug, Error)]
pub enum PublicationError {
    #[error("invalid durable publication input: {0}")]
    InvalidInput(String),
    #[error("selected claim is inconsistent with durable publication: {0}")]
    ClaimIdentity(String),
    #[error("durable publication database transaction failed: {0}")]
    Database(#[from] DatabaseError),
    #[error("durable publication failed at {stage:?}")]
    Injected { stage: PublicationStage },
    #[error("duplicate publication conflicts with existing request identity {proxy_request_id:?}")]
    DuplicateConflict { proxy_request_id: String },
    #[error("authenticated request principal changed before durable publication")]
    PrincipalChanged,
    #[error("user budget limit reached")]
    BudgetExceeded,
    #[error("user budget hard limit is not enforceable for this request")]
    BudgetNotEnforceable,
    #[error("insufficient prepaid balance or plan allowance")]
    InsufficientFunds {
        /// The account's default top-up amount, when one is configured.
        topup_hint_microdollars: Option<i64>,
    },
    #[error("model has no complete tariff")]
    ModelNotPriced,
    #[error("replacement attempt cannot publish before the prior attempt converges")]
    PriorAttemptNotFinalized,
    #[error("claim transition failed: {0}")]
    Claim(#[from] ClaimError),
    #[error(
        "claim compensation failed after publication failure: {compensation}; primary error: {primary}"
    )]
    Compensation {
        primary: Box<Self>,
        compensation: ClaimError,
    },
    #[error("post-commit publication interruption")]
    PostCommit {
        interruption: Box<PostCommitInterruption>,
    },
}

/// Durable identity and local claim retained when commit succeeded but
/// publication handoff was interrupted. The caller may pass it to
/// [`PublicationService::compensate_post_commit`].
#[derive(Debug)]
pub struct PostCommitInterruption {
    pub identity: FinalizationIdentity,
    pub receipt: RuntimePublicationReceipt,
    pub claim: SelectionClaim,
    pub reason: String,
}

#[derive(Debug)]
pub struct PublishedAttempt {
    pub identity: FinalizationIdentity,
    pub receipt: RuntimePublicationReceipt,
    /// The converted M5 claim remains owned by the caller for C003+ dispatch
    /// and terminal-release work. It has no Drop side effects.
    pub claim: SelectionClaim,
}

#[derive(Debug)]
pub enum PublicationOutcome {
    Published(Box<PublishedAttempt>),
    /// A duplicate invocation observed the already-published attempt. The
    /// incoming claim has been rolled back and must not be released again.
    AlreadyPublished(Box<FinalizationIdentity>),
}

#[derive(Debug)]
enum TransactionOutcome {
    Created {
        request_id: i64,
        attempt_id: i64,
        reservation_id: i64,
        routing_decision_id: i64,
    },
    Observed(Box<FinalizationIdentity>),
    Conflict,
    PrincipalChanged,
    BudgetExceeded,
    BudgetNotEnforceable,
    InsufficientFunds {
        topup_hint_microdollars: Option<i64>,
    },
    ModelNotPriced,
    PriorAttemptNotFinalized,
}

/// Secret-free, process-local count of admissions where the rate buckets'
/// predicted funding source disagreed with the split's recorded order. It
/// carries no amount, identity, model, or provider.
static SPEND_SOURCE_DISAGREEMENTS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

pub fn spend_source_disagreements() -> u64 {
    SPEND_SOURCE_DISAGREEMENTS.load(std::sync::atomic::Ordering::Relaxed)
}

fn note_spend_source_disagreement() {
    SPEND_SOURCE_DISAGREEMENTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Whether the pre-body prediction disagrees with the source the split
/// actually funded. Only the rate buckets follow the prediction, so a
/// disagreement is bounded to one request's rate budget and never moves the
/// money, the authorization decision, or the concurrency ceiling.
fn spend_source_disagrees(
    predicted: Option<crate::model_policy::RateFundingSource>,
    actual: crate::model_policy::RateFundingSource,
) -> bool {
    predicted.is_some_and(|predicted| predicted != actual)
}

/// Count one disagreement when a prediction exists and differs from the source
/// the split recorded. This is the whole admission-side consequence of a
/// prediction, so a test of it covers the call site rather than the two halves.
fn note_spend_source_disagreement_if(
    predicted: Option<crate::model_policy::RateFundingSource>,
    actual: crate::model_policy::RateFundingSource,
) {
    if spend_source_disagrees(predicted, actual) {
        note_spend_source_disagreement();
    }
}

/// The rate source a request runs at, and whether it has a funding source at
/// all.
///
/// The source follows the money the split actually moved. A zero hold - an
/// explicitly free model - moves no money, so it has no funding source: it
/// runs at the prepaid set, and a pre-body prediction cannot disagree with a
/// source that was never chosen.
fn rate_source_for_split(
    split: Option<&crate::billing::ledger::AdmissionSplit>,
    hold_microdollars: i64,
) -> (crate::model_policy::RateFundingSource, bool) {
    match split {
        Some(split) if hold_microdollars > 0 && split.plan_microdollars > 0 => {
            (crate::model_policy::RateFundingSource::Plan, true)
        }
        Some(split) if hold_microdollars > 0 && split.prepaid_microdollars > 0 => {
            (crate::model_policy::RateFundingSource::Prepaid, true)
        }
        Some(_) => (crate::model_policy::RateFundingSource::Prepaid, false),
        None => (crate::model_policy::RateFundingSource::Plan, false),
    }
}

/// C002 durable publication service.
#[derive(Debug, Clone)]
pub struct PublicationService {
    database: Database,
    fault_injector: Option<PublicationFaultInjector>,
    billing_enabled: bool,
    accounting_enabled: bool,
    default_topup_microdollars: Option<i64>,
}

impl PublicationService {
    pub fn new(database: Database) -> Self {
        Self {
            database,
            fault_injector: None,
            billing_enabled: false,
            accounting_enabled: false,
            default_topup_microdollars: None,
        }
    }

    pub fn with_billing_enabled(mut self, enabled: bool) -> Self {
        self.billing_enabled = enabled;
        self
    }

    /// Enable ledger accounting for admission. Widens the tariff snapshot gate
    /// only: settlement recording stays owned by the paid profile.
    pub fn with_accounting(
        mut self,
        enabled: bool,
        default_topup_microdollars: Option<i64>,
    ) -> Self {
        self.accounting_enabled = enabled;
        self.default_topup_microdollars = default_topup_microdollars;
        self
    }

    pub fn with_fault_injector(mut self, injector: PublicationFaultInjector) -> Self {
        self.fault_injector = Some(injector);
        self
    }

    /// Publish one M5 claim. The transaction is retained in a spawned task so
    /// cancellation of the caller cannot strand a claim while SQLite finishes
    /// its atomic closure. If the receiver is dropped, the worker compensates
    /// the durable rows and local ownership before exiting.
    pub async fn publish(
        &self,
        claim: SelectionClaim,
        input: PublicationInput,
    ) -> Result<PublicationOutcome, PublicationError> {
        self.publish_attributed(claim, input, None).await
    }

    pub async fn publish_attributed(
        &self,
        claim: SelectionClaim,
        input: PublicationInput,
        attribution: Option<crate::identity::RequestAttribution>,
    ) -> Result<PublicationOutcome, PublicationError> {
        let service = self.clone();
        let (sender, receiver) = oneshot::channel();
        tokio::spawn(async move {
            let outcome = service.publish_owned(claim, input, attribution).await;
            if let Err(outcome) = sender.send(outcome) {
                service.compensate_lost_delivery(outcome).await;
            }
        });
        receiver.await.map_err(|_| {
            PublicationError::InvalidInput(
                "publication worker stopped before returning an outcome".to_owned(),
            )
        })?
    }

    async fn publish_owned(
        &self,
        claim: SelectionClaim,
        input: PublicationInput,
        attribution: Option<crate::identity::RequestAttribution>,
    ) -> Result<PublicationOutcome, PublicationError> {
        let attribution = attribution.unwrap_or_else(|| {
            crate::identity::AuthenticatedPrincipal::legacy_shared_key().request_attribution()
        });
        if let Err(error) = self.validate(&claim, &input) {
            return self.rollback_after_error(claim, error);
        }
        // Prepare the deterministic routing decision before acquiring the
        // database gate. Serialization failures use the existing transaction
        // error category without starting a transaction or converting the claim.
        let prepared = match PreparedRoutingDecisionRow::prepare(
            claim.selection_snapshot(),
            input.reservation_ttl_seconds,
        ) {
            Ok(prepared) => prepared,
            Err(error) => return self.rollback_after_error(claim, error),
        };
        let transaction = self
            .publish_transaction(&claim, &input, &attribution, prepared)
            .await;
        let transaction = match transaction {
            Ok(value) => value,
            Err(error) => return self.rollback_after_error(claim, error),
        };
        if matches!(transaction, TransactionOutcome::PriorAttemptNotFinalized) {
            return self.rollback_after_error(claim, PublicationError::PriorAttemptNotFinalized);
        }
        if matches!(transaction, TransactionOutcome::PrincipalChanged) {
            return self.rollback_after_error(claim, PublicationError::PrincipalChanged);
        }
        if matches!(transaction, TransactionOutcome::BudgetExceeded) {
            return self.rollback_after_error(claim, PublicationError::BudgetExceeded);
        }
        if matches!(transaction, TransactionOutcome::BudgetNotEnforceable) {
            return self.rollback_after_error(claim, PublicationError::BudgetNotEnforceable);
        }
        if let TransactionOutcome::InsufficientFunds {
            topup_hint_microdollars,
        } = &transaction
        {
            return self.rollback_after_error(
                claim,
                PublicationError::InsufficientFunds {
                    topup_hint_microdollars: *topup_hint_microdollars,
                },
            );
        }

        let TransactionOutcome::Created {
            request_id,
            attempt_id,
            reservation_id,
            routing_decision_id,
        } = transaction
        else {
            return match transaction {
                TransactionOutcome::Observed(identity) => match claim.rollback_claim() {
                    Ok(ClaimTransition::RolledBack | ClaimTransition::AlreadyTransitioned) => {
                        Ok(PublicationOutcome::AlreadyPublished(identity))
                    }
                    Ok(transition) => Err(PublicationError::InvalidInput(format!(
                        "unexpected claim transition after duplicate publication: {transition:?}"
                    ))),
                    Err(compensation) => Err(PublicationError::Claim(compensation)),
                },
                TransactionOutcome::Conflict => self.rollback_after_error(
                    claim,
                    PublicationError::DuplicateConflict {
                        proxy_request_id: input.proxy_request_id,
                    },
                ),
                TransactionOutcome::PrincipalChanged => {
                    self.rollback_after_error(claim, PublicationError::PrincipalChanged)
                }
                TransactionOutcome::BudgetExceeded => {
                    self.rollback_after_error(claim, PublicationError::BudgetExceeded)
                }
                TransactionOutcome::BudgetNotEnforceable => {
                    self.rollback_after_error(claim, PublicationError::BudgetNotEnforceable)
                }
                TransactionOutcome::InsufficientFunds {
                    topup_hint_microdollars,
                } => self.rollback_after_error(
                    claim,
                    PublicationError::InsufficientFunds {
                        topup_hint_microdollars,
                    },
                ),
                TransactionOutcome::ModelNotPriced => {
                    self.rollback_after_error(claim, PublicationError::ModelNotPriced)
                }
                TransactionOutcome::Created { .. } => Err(PublicationError::InvalidInput(
                    "unexpected created outcome after duplicate-publication branch".to_owned(),
                )),
                TransactionOutcome::PriorAttemptNotFinalized => {
                    self.rollback_after_error(claim, PublicationError::PriorAttemptNotFinalized)
                }
            };
        };

        let identity = self.identity(
            &claim,
            &input,
            &attribution,
            request_id,
            attempt_id,
            reservation_id,
        );
        let receipt = RuntimePublicationReceipt {
            pending_request_added: true,
            pending_tokens_added: true,
            pending_load_converted: false,
            pending_load_released: false,
            active_count_added: true,
            quota_reservation_added: false,
            health_probe_acquired: claim.owns_probe(),
            health_probe_released: false,
            durable_request_id: request_id,
            attempt_id,
            reservation_id,
            routing_decision_persisted: routing_decision_id > 0,
        };
        if self.should_fail(PublicationStage::AfterCommit) {
            return Err(PublicationError::PostCommit {
                interruption: Box::new(PostCommitInterruption {
                    identity,
                    receipt,
                    claim,
                    reason: "injected after durable commit".to_owned(),
                }),
            });
        }
        if self.should_fail(PublicationStage::ClaimConversion) {
            return Err(PublicationError::PostCommit {
                interruption: Box::new(PostCommitInterruption {
                    identity,
                    receipt,
                    claim,
                    reason: "injected before local claim conversion".to_owned(),
                }),
            });
        }
        match claim.convert_claim_after_durable_publication() {
            Ok(ClaimTransition::Converted | ClaimTransition::AlreadyTransitioned) => {
                Ok(PublicationOutcome::Published(Box::new(PublishedAttempt {
                    identity,
                    receipt: RuntimePublicationReceipt {
                        pending_load_converted: true,
                        quota_reservation_added: true,
                        ..receipt
                    },
                    claim,
                })))
            }
            Ok(ClaimTransition::Released | ClaimTransition::RolledBack) => {
                Err(PublicationError::PostCommit {
                    interruption: Box::new(PostCommitInterruption {
                        identity,
                        receipt,
                        claim,
                        reason: "claim was not pending at conversion".to_owned(),
                    }),
                })
            }
            Err(error) => Err(PublicationError::PostCommit {
                interruption: Box::new(PostCommitInterruption {
                    identity,
                    receipt,
                    claim,
                    reason: error.to_string(),
                }),
            }),
        }
    }

    async fn publish_transaction(
        &self,
        claim: &SelectionClaim,
        input: &PublicationInput,
        attribution: &crate::identity::RequestAttribution,
        prepared: PreparedRoutingDecisionRow,
    ) -> Result<TransactionOutcome, PublicationError> {
        let database = self.database.clone();
        let input = input.clone();
        let attribution = attribution.clone();
        let account_name = claim.account_name().to_owned();
        let account_id = claim.account_id();
        let provider_id = claim.provider_id().to_owned();
        let model_id = claim.canonical_model_id().to_owned();
        let upstream_protocol = input.upstream_protocol.clone();
        let projected_tokens = claim.projected_tokens();
        let projected_cost = claim.projected_cost_microdollars();
        let injector = self.fault_injector.clone();
        let transaction_injector = injector.clone();
        // Accounting widens the tariff snapshot gate, and nothing else: a
        // profile that writes no settlement still records no settlement.
        let billing_enabled = self.billing_enabled || self.accounting_enabled;
        let accounting_enabled = self.accounting_enabled;
        let default_topup_microdollars = self.default_topup_microdollars;
        let result = database
            .with_named_transaction(crate::db::TransactionKind::Publication, move |connection| {
                if let Some(user_id) = attribution.user_id.as_deref() {
                    let current: Option<(String, i64)> = crate::db::hot_statements::query_row(
                        connection,
                            "SELECT state, auth_epoch FROM users WHERE id = ?1",
                            [user_id],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )
                        .optional()?;
                    if !current.is_some_and(|(state, epoch)| {
                        state == "active" && Some(epoch) == attribution.auth_epoch
                    }) {
                        return Ok(TransactionOutcome::PrincipalChanged);
                    }
                    if let Some(credential_id) = attribution.credential_id.as_deref() {
                        let credential_active: bool = match attribution.principal_kind {
                            crate::identity::PrincipalKind::AgentToken => crate::db::hot_statements::query_row(connection,
                                "SELECT EXISTS(SELECT 1 FROM user_credentials \
                                 WHERE id = ?1 AND user_id = ?2 AND revoked_at IS NULL \
                                 AND (expires_at IS NULL OR expires_at > CURRENT_TIMESTAMP))",
                                (credential_id, user_id),
                                |row| row.get(0),
                            )?,
                            crate::identity::PrincipalKind::BrowserSession => crate::db::hot_statements::query_row(connection,
                                "SELECT EXISTS(SELECT 1 FROM web_sessions \
                                 WHERE id = ?1 AND user_id = ?2 AND revoked_at IS NULL \
                                 AND expires_at > CURRENT_TIMESTAMP \
                                 AND last_used_at > datetime('now', '-12 hours'))",
                                (credential_id, user_id),
                                |row| row.get(0),
                            )?,
                            crate::identity::PrincipalKind::LegacySharedKey => true,
                        };
                        if !credential_active {
                            return Ok(TransactionOutcome::PrincipalChanged);
                        }
                    }
                }
                let existing = crate::db::hot_statements::query_row(
                    connection,
                        "SELECT id, account_id, model_id, provider_id, protocol, streamed, status,\n\
                                user_id, credential_id, auth_epoch, principal_kind, request_kind, parent_proxy_request_id\n\
                         FROM requests WHERE proxy_request_id = ?1",
                        [&input.proxy_request_id],
                        |row| {
                            Ok((
                                row.get::<_, i64>(0)?,
                                row.get::<_, i64>(1)?,
                                row.get::<_, String>(2)?,
                                row.get::<_, String>(3)?,
                                row.get::<_, String>(4)?,
                                row.get::<_, i64>(5)?,
                                row.get::<_, String>(6)?,
                                row.get::<_, Option<String>>(7)?,
                                row.get::<_, Option<String>>(8)?,
                                row.get::<_, Option<i64>>(9)?,
                                row.get::<_, String>(10)?,
                                row.get::<_, String>(11)?,
                                row.get::<_, Option<String>>(12)?,
                            ))
                        },
                    )
                    .optional()?;

                if let Some((
                    request_id,
                    _existing_account_id,
                    existing_model_id,
                    _existing_provider_id,
                    existing_protocol,
                    existing_streamed,
                    existing_status,
                    existing_user_id,
                    existing_credential_id,
                    existing_auth_epoch,
                    existing_principal_kind,
                    existing_request_kind,
                    existing_parent_proxy_request_id,
                )) = existing
                {
                    if existing_model_id != model_id
                        || existing_protocol != input.client_protocol
                        || existing_streamed != i64::from(input.streamed)
                        || existing_user_id != attribution.user_id
                        || existing_credential_id != attribution.credential_id
                        || existing_auth_epoch != attribution.auth_epoch
                        || existing_principal_kind != attribution.principal_kind.as_str()
                        || existing_request_kind != attribution.request_kind.as_str()
                        || existing_parent_proxy_request_id != attribution.parent_proxy_request_id
                    {
                        return Ok(TransactionOutcome::Conflict);
                    }
                    if existing_status != "pending" {
                        return Ok(TransactionOutcome::Conflict);
                    }
                    let existing_attempt = crate::db::hot_statements::query_row(
                        connection,
                            "SELECT a.id, a.account_id, a.provider_id, a.model_id,\n\
                                    a.protocol, r.id\n\
                             FROM request_attempts a\n\
                             LEFT JOIN reservations r ON r.request_id = a.request_id\n\
                                 AND r.account_id = a.account_id\n\
                                 AND r.model_id = a.model_id\n\
                             WHERE a.request_id = ?1 AND a.attempt_number = ?2\n\
                             ORDER BY r.id DESC LIMIT 1",
                            params![request_id, input.attempt_number],
                            |row| {
                                Ok((
                                    row.get::<_, i64>(0)?,
                                    row.get::<_, i64>(1)?,
                                    row.get::<_, String>(2)?,
                                    row.get::<_, String>(3)?,
                                    row.get::<_, String>(4)?,
                                    row.get::<_, Option<i64>>(5)?,
                                ))
                            },
                        )
                        .optional()?;
                    if let Some((
                        attempt_id,
                        existing_account_id,
                        existing_provider_id,
                        existing_model_id,
                        existing_protocol,
                        reservation_id,
                    )) = existing_attempt
                    {
                        if existing_account_id != account_id
                            || existing_provider_id != provider_id
                            || existing_model_id != model_id
                            || existing_protocol != upstream_protocol
                        {
                            return Ok(TransactionOutcome::Conflict);
                        }
                        let Some(reservation_id) = reservation_id else {
                            return Ok(TransactionOutcome::Conflict);
                        };
                        let existing_account_name = crate::db::hot_statements::query_row(connection,
                            "SELECT name FROM accounts WHERE id = ?1",
                            [existing_account_id],
                            |row| row.get::<_, String>(0),
                        )?;
                        return Ok(TransactionOutcome::Observed(Box::new(FinalizationIdentity {
                            proxy_request_id: input.proxy_request_id,
                            db_request_id: request_id,
                            attempt_id,
                            reservation_id,
                            account_id: existing_account_id,
                            account_name: existing_account_name,
                            provider_id: existing_provider_id,
                            model_id: existing_model_id.clone(),
                            upstream_model_id: existing_model_id,
                            client_protocol: input.client_protocol,
                            upstream_protocol,
                            attempt_number: input.attempt_number,
                            user_id: attribution.user_id,
                            credential_id: attribution.credential_id,
                            auth_epoch: attribution.auth_epoch,
                            principal_kind: attribution.principal_kind,
                            request_kind: attribution.request_kind,
                            parent_proxy_request_id: attribution.parent_proxy_request_id,
                        })));
                    }
                    if input.attempt_number > 1 {
                        let prior_attempt = crate::db::hot_statements::query_row(
                            connection,
                                "SELECT a.completed_at, r.status
                                 FROM request_attempts a
                                 LEFT JOIN reservations r ON r.request_id = a.request_id
                                     AND r.account_id = a.account_id
                                     AND r.model_id = a.model_id
                                 WHERE a.request_id = ?1 AND a.attempt_number = ?2
                                 ORDER BY r.id DESC LIMIT 1",
                                params![request_id, input.attempt_number - 1],
                                |row| {
                                    Ok((
                                        row.get::<_, Option<String>>(0)?,
                                        row.get::<_, Option<String>>(1)?,
                                    ))
                                },
                            )
                            .optional()?;
                        if prior_attempt.is_none()
                            || prior_attempt
                                .as_ref()
                                .is_some_and(|(completed, reservation)| {
                                    completed.is_none() || reservation.as_deref() == Some("active")
                                })
                        {
                            return Ok(TransactionOutcome::PriorAttemptNotFinalized);
                        }
                    }
                    if attribution.user_id.is_some() {
                        let (retry_check, retry_hold) = crate::db::domains::user_budget::check_retry(
                            connection,
                            request_id,
                            projected_tokens,
                            projected_cost,
                            input.budget_proof.as_ref(),
                        )?;
                        match retry_check {
                            crate::user_budget::BudgetCheck::Exceeded => {
                                return Ok(TransactionOutcome::BudgetExceeded);
                            }
                            crate::user_budget::BudgetCheck::NotEnforceable => {
                                return Ok(TransactionOutcome::BudgetNotEnforceable);
                            }
                            crate::user_budget::BudgetCheck::Allowed => {}
                        }
                        crate::db::domains::user_budget::extend_reservation(
                            connection,
                            request_id,
                            retry_hold.tokens,
                            retry_hold.microdollars,
                        )?;
                    }
                    // Instance-global intersection applies to every retry,
                    // attributed or not. Requests that never took an
                    // instance hold skip this path entirely.
                    {
                        let (instance_check, instance_hold) =
                            crate::db::domains::instance_budget::check_retry(
                                connection,
                                request_id,
                                projected_tokens,
                                projected_cost,
                                input.budget_proof.as_ref(),
                            )?;
                        match instance_check {
                            crate::user_budget::BudgetCheck::Exceeded => {
                                return Ok(TransactionOutcome::BudgetExceeded);
                            }
                            crate::user_budget::BudgetCheck::NotEnforceable => {
                                return Ok(TransactionOutcome::BudgetNotEnforceable);
                            }
                            crate::user_budget::BudgetCheck::Allowed => {}
                        }
                        if let Some(hold) = instance_hold {
                            crate::db::domains::instance_budget::extend_reservation(
                                connection,
                                request_id,
                                hold.tokens,
                                hold.microdollars,
                            )?;
                        }
                    }
                    // A retry attempt on an existing pending request is valid
                    // only after the previous attempt's durable and local
                    // release boundary has converged.
                    crate::db::hot_statements::execute(connection,
                        "UPDATE requests SET account_id = ?, reserved_microdollars = ?,\n\
                         provider_id = ? WHERE id = ? AND status = 'pending'",
                        params![account_id, projected_cost, provider_id, request_id],
                    )?;
                    return insert_attempt_rows(
                        connection,
                        transaction_injector.as_ref(),
                        AttemptRows {
                            input: &input,
                            prepared: &prepared,
                            request_id,
                            account_id,
                            account_name: &account_name,
                            provider_id: &provider_id,
                            model_id: &model_id,
                            upstream_protocol: &upstream_protocol,
                            projected_tokens,
                            projected_cost,
                        },
                    );
                }

                let budget_hold = if let Some(user_id) = attribution.user_id.as_deref() {
                    let (check, permit, hold) = crate::db::domains::user_budget::check_initial(
                        connection,
                        user_id,
                        &model_id,
                        projected_tokens,
                        projected_cost,
                        input.budget_proof.as_ref(),
                    )?;
                    match check {
                        crate::user_budget::BudgetCheck::Exceeded => {
                            return Ok(TransactionOutcome::BudgetExceeded);
                        }
                        crate::user_budget::BudgetCheck::NotEnforceable => {
                            return Ok(TransactionOutcome::BudgetNotEnforceable);
                        }
                        crate::user_budget::BudgetCheck::Allowed => {}
                    }
                    Some((permit, hold))
                } else {
                    None
                };
                // Instance-global intersection covers every admitted call,
                // including unattributed legacy-key requests, so no identity
                // switch can bypass a shared ceiling. With no matching
                // instance rule this takes no hold and writes no rows.
                let instance_hold = {
                    let (check, permit, hold) = crate::db::domains::instance_budget::check_initial(
                        connection,
                        &model_id,
                        projected_tokens,
                        projected_cost,
                        input.budget_proof.as_ref(),
                    )?;
                    match check {
                        crate::user_budget::BudgetCheck::Exceeded => {
                            return Ok(TransactionOutcome::BudgetExceeded);
                        }
                        crate::user_budget::BudgetCheck::NotEnforceable => {
                            return Ok(TransactionOutcome::BudgetNotEnforceable);
                        }
                        crate::user_budget::BudgetCheck::Allowed => {}
                    }
                    permit.map(|permit| (permit, hold))
                };

                let (tariff_revision, tariff_free, plan_id, plan_assignment_version) = if billing_enabled {
                    let (revision, input_price, output_price, cache_read_price, cache_write_price, free) =
                        crate::db::hot_statements::query_row(
                            connection,
                            crate::db::hot_statements::BILLING_TARIFF_SNAPSHOT_SQL,
                            params![provider_id, model_id],
                            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?,
                                row.get::<_, Option<i64>>(2)?, row.get::<_, Option<i64>>(3)?,
                                row.get::<_, Option<i64>>(4)?, row.get::<_, Option<i64>>(5)?)),
                        )?;
                    let prices = [input_price, output_price, cache_read_price, cache_write_price, free];
                    let priced = prices.iter().filter(|value| value.is_some()).count();
                    if priced != 0 && priced != prices.len() {
                        return Err(tokio_rusqlite::rusqlite::Error::InvalidQuery);
                    }
                    let complete = priced == prices.len();
                    let tariff_free = complete && free.is_some_and(|value| value != 0);
                    let assignment = if let Some(user_id) = attribution.user_id.as_deref() {
                        crate::db::hot_statements::query_row(
                            connection,
                            crate::db::hot_statements::BILLING_PLAN_ASSIGNMENT_SQL,
                            [user_id],
                            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
                        ).optional()?
                    } else { None };
                    (complete.then_some(revision), tariff_free, assignment.as_ref().map(|value| value.0.clone()),
                        assignment.map(|value| value.1))
                } else { (None, false, None, None) };
                if accounting_enabled && tariff_revision.is_none() {
                    return Ok(TransactionOutcome::ModelNotPriced);
                }

                // The split is fixed against money that exists, inside this
                // same transaction, before the request row is written. An
                // unfunded request returns here, so the rollback leaves no
                // request row and consumes no provider attempt.
                let ledger_split = if accounting_enabled {
                    match attribution.user_id.as_deref() {
                        Some(user_id) => {
                            // A complete explicit free tariff bypasses only the
                            // member ledger gate; operator budget holds above remain
                            // based on projected upstream cost.
                            let hold_microdollars = if tariff_free {
                                0
                            } else {
                                budget_hold
                                    .as_ref()
                                    .map_or(projected_cost, |(_, hold)| hold.microdollars)
                            };
                            let split = crate::db::domains::billing_ledger::admission_split(
                                connection,
                                user_id,
                                hold_microdollars,
                                default_topup_microdollars,
                            )?;
                            if !split.funded {
                                return Ok(TransactionOutcome::InsufficientFunds {
                                    topup_hint_microdollars: split.topup_hint_microdollars,
                                });
                            }
                            Some(split)
                        }
                        None => None,
                    }
                } else {
                    None
                };
                let ledger_account = attribution.user_id.clone();
                // The ceiling follows the source that funded the request. A
                // zero hold draws on neither bucket, so it runs at the prepaid
                // set; with accounting disabled the assignment set applies and
                // no prediction exists.
                let hold_microdollars = budget_hold
                    .as_ref()
                    .map_or(projected_cost, |(_, hold)| hold.microdollars);
                // The source follows the money the split actually moved: any
                // plan allowance in the hold selects the plan set, a wholly
                // prepaid hold or a zero hold selects the prepaid set, and an
                // unpriced or accounting-disabled admission keeps the
                // assignment set.
                let (rate_source, has_funding_source) =
                    rate_source_for_split(ledger_split.as_ref(), hold_microdollars);
                // A request with no funding source performed no funding
                // prediction, so there is nothing a prediction could disagree
                // with and the counter stays silent.
                if has_funding_source {
                    note_spend_source_disagreement_if(input.predicted_source, rate_source);
                }
                let resolved_rate_tier = crate::model_policy::resolve_rate_tier(
                    input.plan_rate_tier,
                    input.prepaid_rate_tier,
                    rate_source,
                );
                // One pool per member: the ceiling counts every active
                // reservation, whatever source funded it, and still inside the
                // admission transaction, so a refusal leaves no row.
                if let Some(user_id) = attribution.user_id.as_deref()
                    && crate::db::domains::user_budget::profile_concurrency_exceeded(
                        connection,
                        user_id,
                        resolved_rate_tier.max_concurrent.map(i64::from),
                    )?
                {
                    return Ok(TransactionOutcome::BudgetExceeded);
                }

                // The second bucket is charged once per logical request,
                // after every deterministic admission check and before any
                // row is written. It is process-local and has no
                // transactional rollback; a later insert failure therefore
                // consumes this request's quantum, which only narrows the
                // member's burst by one request.
                match crate::user_budget::admit_token_rate(
                    resolved_rate_tier.max_tokens_per_second,
                    input.token_rate.as_ref(),
                    attribution.user_id.as_deref(),
                    input.budget_proof.as_ref(),
                ) {
                    crate::user_budget::TokenRateOutcome::Allowed
                    | crate::user_budget::TokenRateOutcome::Disabled => {}
                    crate::user_budget::TokenRateOutcome::Exceeded => {
                        return Ok(TransactionOutcome::BudgetExceeded);
                    }
                    crate::user_budget::TokenRateOutcome::NotEnforceable => {
                        return Ok(TransactionOutcome::BudgetNotEnforceable);
                    }
                }
                fail_sql(
                    transaction_injector.as_ref(),
                    PublicationStage::RequestInsert,
                )?;
                crate::db::hot_statements::execute(
                    connection,
                    crate::db::hot_statements::BILLING_REQUEST_INSERT_SQL,
                    params![
                        account_id, model_id, input.client_protocol, i64::from(input.streamed),
                        projected_cost, input.proxy_request_id, provider_id,
                        i64::from(input.attempt_number == 1), attribution.user_id,
                        attribution.credential_id, attribution.auth_epoch,
                        attribution.principal_kind.as_str(), attribution.request_kind.as_str(),
                        attribution.parent_proxy_request_id, tariff_revision, plan_id,
                        plan_assignment_version, input.client_country,
                    ],
                )?;
                let request_id = connection.last_insert_rowid();
                if let (Some(user_id), Some(split)) =
                    (ledger_account.as_deref(), ledger_split.as_ref())
                {
                    crate::db::domains::billing_ledger::write_split(
                        connection,
                        request_id,
                        user_id,
                        split,
                        input.reservation_ttl_seconds,
                    )?;
                }
                if let (Some(user_id), Some((permit, hold))) =
                    (attribution.user_id.as_deref(), budget_hold.as_ref())
                {
                    crate::db::domains::user_budget::insert_reservation(
                        connection,
                        crate::user_budget::BudgetReservationSpec {
                            request_id,
                            user_id,
                            model_id: &model_id,
                            tokens: hold.tokens,
                            microdollars: hold.microdollars,
                            ttl_seconds: input.reservation_ttl_seconds,
                            hold: *hold,
                        },
                        permit,
                    )?;
                }
                if let Some((permit, hold)) = instance_hold.as_ref() {
                    crate::db::domains::instance_budget::insert_reservation(
                        connection,
                        crate::instance_budget::InstanceReservationSpec {
                            request_id,
                            model_id: &model_id,
                            tokens: hold.tokens,
                            microdollars: hold.microdollars,
                            ttl_seconds: input.reservation_ttl_seconds,
                            hold: *hold,
                        },
                        permit,
                    )?;
                }
                insert_attempt_rows(
                    connection,
                    transaction_injector.as_ref(),
                    AttemptRows {
                        input: &input,
                        prepared: &prepared,
                        request_id,
                        account_id,
                        account_name: &account_name,
                        provider_id: &provider_id,
                        model_id: &model_id,
                        upstream_protocol: &upstream_protocol,
                        projected_tokens,
                        projected_cost,
                    },
                )
            })
            .await;
        match result {
            Ok(outcome) => Ok(outcome),
            Err(error) => {
                if let Some(stage) = injector
                    .as_ref()
                    .and_then(PublicationFaultInjector::fired_stage)
                {
                    Err(PublicationError::Injected { stage })
                } else {
                    Err(PublicationError::Database(error))
                }
            }
        }
    }

    /// Compensate an interruption after the durable transaction committed.
    /// Both the durable attempt/reservation transition and local ownership
    /// release are idempotent.
    pub async fn compensate_post_commit(
        &self,
        interruption: &mut PostCommitInterruption,
    ) -> Result<(), PublicationError> {
        self.compensate_durable(&interruption.identity).await?;
        let transition = if interruption.receipt.pending_load_converted {
            let transition = interruption.claim.release_active_claim()?;
            interruption.claim.release_quota_reservation()?;
            transition
        } else {
            interruption.claim.rollback_claim()?
        };
        if matches!(transition, ClaimTransition::Converted) {
            return Err(PublicationError::InvalidInput(
                "post-commit compensation unexpectedly converted a claim".to_owned(),
            ));
        }
        if !interruption.receipt.pending_load_converted {
            interruption.receipt.pending_load_released = true;
        }
        interruption.receipt.health_probe_released = interruption.receipt.health_probe_acquired;
        Ok(())
    }

    async fn compensate_durable(
        &self,
        identity: &FinalizationIdentity,
    ) -> Result<(), PublicationError> {
        let identity = identity.clone();
        self.database
            .with_named_transaction(crate::db::TransactionKind::Other, move |connection| {
                crate::db::hot_statements::execute(
                    connection,
                    "UPDATE request_attempts SET error_class = 'PublicationInterrupted',\n\
                     release_reason = 'publication_interrupted',\n\
                     completed_at = CURRENT_TIMESTAMP\n\
                     WHERE id = ?1 AND completed_at IS NULL",
                    [identity.attempt_id],
                )?;
                crate::db::hot_statements::execute(
                    connection,
                    "UPDATE reservations SET status = 'released',\n\
                     released_at = CURRENT_TIMESTAMP,\n\
                     release_reason = 'publication_interrupted'\n\
                     WHERE id = ?1 AND status = 'active'",
                    [identity.reservation_id],
                )?;
                Ok(())
            })
            .await
            .map_err(PublicationError::Database)
    }

    fn validate(
        &self,
        claim: &SelectionClaim,
        input: &PublicationInput,
    ) -> Result<(), PublicationError> {
        if self.should_fail(PublicationStage::Validation) {
            return Err(PublicationError::Injected {
                stage: PublicationStage::Validation,
            });
        }
        for (name, value) in [
            ("proxy request ID", input.proxy_request_id.as_str()),
            ("client protocol", input.client_protocol.as_str()),
            ("upstream protocol", input.upstream_protocol.as_str()),
            ("account name", claim.account_name()),
            ("provider ID", claim.provider_id()),
            ("model ID", claim.canonical_model_id()),
        ] {
            if value.trim().is_empty() {
                return Err(PublicationError::InvalidInput(format!("{name} is empty")));
            }
        }
        if claim.account_id() <= 0 {
            return Err(PublicationError::ClaimIdentity(
                "selected account has no durable ID".to_owned(),
            ));
        }
        if input.attempt_number <= 0 {
            return Err(PublicationError::InvalidInput(
                "attempt number must be positive".to_owned(),
            ));
        }
        if claim.projected_tokens() < 0 || claim.projected_cost_microdollars() < 0 {
            return Err(PublicationError::ClaimIdentity(
                "claim estimates must be non-negative".to_owned(),
            ));
        }
        if input.reservation_ttl_seconds <= 0 {
            return Err(PublicationError::InvalidInput(
                "reservation TTL must be positive".to_owned(),
            ));
        }
        Ok(())
    }

    fn identity(
        &self,
        claim: &SelectionClaim,
        input: &PublicationInput,
        attribution: &crate::identity::RequestAttribution,
        request_id: i64,
        attempt_id: i64,
        reservation_id: i64,
    ) -> FinalizationIdentity {
        FinalizationIdentity {
            proxy_request_id: input.proxy_request_id.clone(),
            db_request_id: request_id,
            attempt_id,
            reservation_id,
            account_id: claim.account_id(),
            account_name: claim.account_name().to_owned(),
            provider_id: claim.provider_id().to_owned(),
            model_id: claim.canonical_model_id().to_owned(),
            upstream_model_id: claim.upstream_model_id().to_owned(),
            client_protocol: input.client_protocol.clone(),
            upstream_protocol: input.upstream_protocol.clone(),
            attempt_number: input.attempt_number,
            user_id: attribution.user_id.clone(),
            credential_id: attribution.credential_id.clone(),
            auth_epoch: attribution.auth_epoch,
            principal_kind: attribution.principal_kind,
            request_kind: attribution.request_kind,
            parent_proxy_request_id: attribution.parent_proxy_request_id.clone(),
        }
    }

    fn should_fail(&self, stage: PublicationStage) -> bool {
        self.fault_injector
            .as_ref()
            .is_some_and(|injector| injector.take(stage))
    }

    fn rollback_after_error(
        &self,
        claim: SelectionClaim,
        primary: PublicationError,
    ) -> Result<PublicationOutcome, PublicationError> {
        match claim.rollback_claim() {
            Ok(ClaimTransition::RolledBack | ClaimTransition::AlreadyTransitioned) => Err(primary),
            Ok(transition) => Err(PublicationError::InvalidInput(format!(
                "unexpected claim transition during rollback: {transition:?}"
            ))),
            Err(compensation) => Err(PublicationError::Compensation {
                primary: Box::new(primary),
                compensation,
            }),
        }
    }

    async fn compensate_lost_delivery(
        &self,
        outcome: Result<PublicationOutcome, PublicationError>,
    ) {
        match outcome {
            Ok(PublicationOutcome::Published(published)) => {
                let mut interruption = PostCommitInterruption {
                    identity: published.identity,
                    receipt: published.receipt,
                    claim: published.claim,
                    reason: "publication result receiver was cancelled".to_owned(),
                };
                if let Err(error) = self.compensate_post_commit(&mut interruption).await {
                    tracing::error!(error = %error, "lost C002 publication result compensation failed");
                }
            }
            Err(PublicationError::PostCommit { mut interruption }) => {
                if let Err(error) = self.compensate_post_commit(&mut interruption).await {
                    tracing::error!(error = %error, "lost C002 post-commit compensation failed");
                }
            }
            Ok(PublicationOutcome::AlreadyPublished(_)) | Err(_) => {}
        }
    }
}

fn fail_sql(
    injector: Option<&PublicationFaultInjector>,
    stage: PublicationStage,
) -> Result<(), tokio_rusqlite::rusqlite::Error> {
    if let Some(injector) = injector {
        injector.pause(stage);
    }
    if injector.is_some_and(|value| value.take(stage)) {
        return Err(tokio_rusqlite::rusqlite::Error::InvalidQuery);
    }
    Ok(())
}

/// Assemble the worst-case budget proof for one selected claim from the
/// admission-carried facts on its snapshot and the operator tariff snapshot
/// for the selected provider. `None` tariff means unknown price: hard USD
/// rules fail closed downstream, estimated rules are unaffected.
pub fn budget_proof_for_claim(
    claim: &SelectionClaim,
    tariff_microdollars_per_million_tokens: Option<i64>,
) -> crate::user_budget::BudgetProof {
    crate::user_budget::BudgetProof {
        input_worst_case_tokens: claim.budget_input_worst_case_tokens(),
        requested_output_tokens: claim.budget_requested_output_tokens(),
        tariff_microdollars_per_million_tokens,
    }
}

/// Bounded routing-decision facts prepared from a borrowed selection snapshot
/// before acquiring the database gate. Only fields persisted by
/// `insert_attempt_rows` enter the worker transaction; the runtime snapshot
/// stays outside that boundary.
#[derive(Debug, Clone)]
struct PreparedRoutingDecisionRow {
    exclusions_json: String,
    score_components_json: String,
    selected_score: Option<f64>,
    top_score: Option<f64>,
    eligible_count: i64,
    scored_count: i64,
    excluded_count: i64,
    selected_account_id: Option<i64>,
    selected_priority: Option<u32>,
    top_account_name: Option<String>,
    reservation_expiry_modifier: String,
}

impl PreparedRoutingDecisionRow {
    fn prepare(
        snapshot: &SelectionSnapshot,
        reservation_ttl_seconds: i64,
    ) -> Result<Self, PublicationError> {
        let exclusion_rows = snapshot
            .exclusions
            .iter()
            .map(|exclusion| {
                serde_json::json!({
                    "account": exclusion.account_name,
                    "reason": exclusion.reason_code,
                })
            })
            .collect::<Vec<_>>();
        let exclusions_json =
            serde_json::to_string(&exclusion_rows).map_err(|_| map_precompute_failure())?;
        let score_components_json = snapshot
            .selected_score
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| map_precompute_failure())?
            .unwrap_or_else(|| "{}".to_owned());
        Ok(Self {
            exclusions_json,
            score_components_json,
            selected_score: snapshot
                .selected_score
                .as_ref()
                .map(|score| score.final_score()),
            top_score: snapshot
                .candidates
                .first()
                .map(|candidate| candidate.score.final_score()),
            eligible_count: snapshot.eligible_candidate_count as i64,
            scored_count: snapshot.candidates.len() as i64,
            excluded_count: snapshot.exclusions.len() as i64,
            selected_account_id: snapshot.selected_account_id,
            selected_priority: snapshot.selected_priority,
            top_account_name: snapshot.top_account_name.clone(),
            reservation_expiry_modifier: format!("+{reservation_ttl_seconds} seconds"),
        })
    }
}

/// Serialization for the prepared routing row cannot fail against SQLite, so
/// it maps to the existing database-transaction error category without
/// starting a transaction or widening the public error enum.
fn map_precompute_failure() -> PublicationError {
    PublicationError::Database(DatabaseError::Transaction {
        source: Box::new(tokio_rusqlite::rusqlite::Error::InvalidQuery),
    })
}

struct AttemptRows<'a> {
    input: &'a PublicationInput,
    prepared: &'a PreparedRoutingDecisionRow,
    request_id: i64,
    account_id: i64,
    account_name: &'a str,
    provider_id: &'a str,
    model_id: &'a str,
    upstream_protocol: &'a str,
    projected_tokens: i64,
    projected_cost: i64,
}

fn insert_attempt_rows(
    connection: &mut tokio_rusqlite::rusqlite::Connection,
    injector: Option<&PublicationFaultInjector>,
    rows: AttemptRows<'_>,
) -> Result<TransactionOutcome, tokio_rusqlite::rusqlite::Error> {
    fail_sql(injector, PublicationStage::ReservationInsert)?;
    crate::db::hot_statements::execute(
        connection,
        "INSERT INTO reservations\n\
         (request_id, account_id, model_id, reserved_microdollars,\n\
          estimated_tokens, expires_at)\n\
         VALUES (?1, ?2, ?3, ?4, ?5, datetime('now', ?6))",
        params![
            rows.request_id,
            rows.account_id,
            rows.model_id,
            rows.projected_cost,
            rows.projected_tokens,
            rows.prepared.reservation_expiry_modifier,
        ],
    )?;
    let reservation_id = connection.last_insert_rowid();

    fail_sql(injector, PublicationStage::AttemptInsert)?;
    crate::db::hot_statements::execute(
        connection,
        "INSERT INTO request_attempts\n\
         (request_id, attempt_number, account_id, provider_id, model_id, protocol, streamed)\n\
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            rows.request_id,
            rows.input.attempt_number,
            rows.account_id,
            rows.provider_id,
            rows.model_id,
            rows.upstream_protocol,
            i64::from(rows.input.streamed),
        ],
    )?;
    let attempt_id = connection.last_insert_rowid();

    fail_sql(injector, PublicationStage::RoutingDecisionInsert)?;
    crate::db::hot_statements::execute(
        connection,
        "INSERT INTO routing_decisions\n\
         (request_id, attempt_number, model_id, provider_id, protocol,\n\
          selected_account_id, selected_account_name, selected_tier, selected_score,\n\
          eligible_count, scored_count, attempted_excluded_count, top_score,\n\
          top_score_account_name, exclude_reasons_json, score_components_json)\n\
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        params![
            rows.request_id,
            rows.input.attempt_number,
            rows.model_id,
            rows.provider_id,
            rows.upstream_protocol,
            rows.prepared.selected_account_id,
            rows.account_name,
            rows.prepared.selected_priority,
            rows.prepared.selected_score,
            rows.prepared.eligible_count,
            rows.prepared.scored_count,
            rows.prepared.excluded_count,
            rows.prepared.top_score,
            rows.prepared.top_account_name,
            rows.prepared.exclusions_json,
            rows.prepared.score_components_json,
        ],
    )?;
    let routing_decision_id = connection.last_insert_rowid();

    fail_sql(injector, PublicationStage::BeforeCommit)?;
    Ok(TransactionOutcome::Created {
        request_id: rows.request_id,
        attempt_id,
        reservation_id,
        routing_decision_id,
    })
}

#[cfg(test)]
mod spend_source_tests {
    use super::{
        note_spend_source_disagreement_if, rate_source_for_split, spend_source_disagreements,
        spend_source_disagrees,
    };
    use crate::billing::ledger::{AdmissionSplit, SpendOrder};
    use crate::model_policy::RateFundingSource;

    fn split(plan_microdollars: i64, prepaid_microdollars: i64) -> AdmissionSplit {
        AdmissionSplit {
            plan_microdollars,
            prepaid_microdollars,
            period_id: None,
            overflow_enabled: false,
            spend_order: SpendOrder::PlanFirst,
            topup_hint_microdollars: None,
            funded: true,
        }
    }

    #[test]
    fn a_zero_hold_has_no_funding_source_and_runs_at_the_prepaid_set() {
        let (source, has_funding_source) = rate_source_for_split(Some(&split(0, 0)), 0);
        assert_eq!(source, RateFundingSource::Prepaid);
        assert!(
            !has_funding_source,
            "an explicitly free request moves no money, so no prediction can disagree with it"
        );
    }

    #[test]
    fn a_funded_split_selects_the_set_its_money_came_from() {
        assert_eq!(
            rate_source_for_split(Some(&split(10, 0)), 10),
            (RateFundingSource::Plan, true)
        );
        assert_eq!(
            rate_source_for_split(Some(&split(0, 10)), 10),
            (RateFundingSource::Prepaid, true)
        );
        assert_eq!(
            rate_source_for_split(None, 0),
            (RateFundingSource::Plan, false),
            "without a split there is no funding source"
        );
    }

    #[test]
    fn only_a_present_and_different_prediction_counts_as_a_disagreement() {
        // No prediction exists when accounting is disabled or the request is
        // unpriced, so there is nothing that could disagree.
        assert!(!spend_source_disagrees(None, RateFundingSource::Plan));
        assert!(!spend_source_disagrees(None, RateFundingSource::Prepaid));
        for source in [RateFundingSource::Plan, RateFundingSource::Prepaid] {
            let other = match source {
                RateFundingSource::Plan => RateFundingSource::Prepaid,
                RateFundingSource::Prepaid => RateFundingSource::Plan,
            };
            assert!(!spend_source_disagrees(Some(source), source));
            assert!(spend_source_disagrees(Some(source), other));
        }
    }

    #[test]
    fn the_admission_side_counting_step_moves_only_on_a_disagreement() {
        let before = spend_source_disagreements();
        note_spend_source_disagreement_if(
            Some(RateFundingSource::Prepaid),
            RateFundingSource::Plan,
        );
        assert_eq!(
            spend_source_disagreements(),
            before + 1,
            "a disagreement increments the process-local counter"
        );
        note_spend_source_disagreement_if(Some(RateFundingSource::Plan), RateFundingSource::Plan);
        note_spend_source_disagreement_if(None, RateFundingSource::Prepaid);
        assert_eq!(
            spend_source_disagreements(),
            before + 1,
            "an agreeing or absent prediction leaves the counter untouched"
        );
    }
}

#[cfg(test)]
mod client_country_tests {
    use super::PublicationInput;

    #[tokio::test]
    async fn country_is_request_scoped_and_omitted_from_debug_output() {
        let input = PublicationInput::with_client_country(Some("US"), async {
            PublicationInput::new("country-test", "openai", "openai", false, 1)
        })
        .await;
        assert_eq!(input.client_country, Some("US"));
        assert!(!format!("{input:?}").contains("US"));

        let outside_scope = PublicationInput::new("outside-scope", "openai", "openai", false, 1);
        assert_eq!(outside_scope.client_country, None);
    }
}
