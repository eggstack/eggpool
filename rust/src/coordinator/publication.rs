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

use super::finalization::{
    FinalizationCommand, FinalizationData, FinalizationOutcome, FinalizationSupervisor,
};
use crate::{
    db::domains::coordinator_publication::{PreparedRoutingDecisionRow, TransactionOutcome},
    db::{Database, DatabaseError},
    routing::{ClaimError, ClaimTransition, SelectionClaim},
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
    /// Requested-tokens-per-second bucket for the selected cluster mode.
    /// Absent in tests and unattributed paths, where no profile ceiling applies.
    pub(crate) token_rate: Option<crate::request::TokenRateAdmission>,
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

    pub(crate) fn take(&self, stage: PublicationStage) -> bool {
        let mut requested = self.requested.lock().unwrap_or_else(|e| e.into_inner());
        if requested.as_ref() != Some(&stage) {
            return false;
        }
        *requested = None;
        *self.fired.lock().unwrap_or_else(|e| e.into_inner()) = Some(stage);
        true
    }

    pub(crate) fn pause(&self, stage: PublicationStage) {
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

impl PostCommitInterruption {
    /// Resume an interrupted local handoff after the durable transaction
    /// committed. The claim remains owned by the returned attempt; a
    /// conversion failure returns the same interruption with its diagnostic
    /// extended so the caller can surface it or compensate explicitly.
    pub(crate) fn resume(self) -> Result<PublishedAttempt, Box<Self>> {
        let Self {
            identity,
            receipt,
            claim,
            reason,
        } = self;
        match claim.convert_claim_after_durable_publication() {
            Ok(ClaimTransition::Converted | ClaimTransition::AlreadyTransitioned) => {
                Ok(PublishedAttempt {
                    identity,
                    receipt: RuntimePublicationReceipt {
                        pending_load_converted: true,
                        quota_reservation_added: true,
                        ..receipt
                    },
                    claim,
                })
            }
            Err(convert_error) => Err(Box::new(Self {
                identity,
                receipt,
                claim,
                reason: format!("{reason}; {convert_error}"),
            })),
            Ok(ClaimTransition::Released | ClaimTransition::RolledBack) => Err(Box::new(Self {
                identity,
                receipt,
                claim,
                reason: format!("{reason}; claim was not pending at conversion"),
            })),
        }
    }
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

/// An owning guard over a published attempt between durable publication and
/// terminal handoff.
///
/// `PublishedAttempt` deliberately has no `Drop` side effects. Between
/// publication and the terminal finalization handoff, though, the attempt
/// owns the account's active request slot, the converted reservation, and the
/// sole claim handle. Dropping the coordinator future in that window used to
/// drop all three on the floor: the active count stayed consumed and the
/// durable rows stayed non-terminal until reconciliation. This guard retains
/// an interrupted terminal command from `Drop` unless an explicit terminal
/// handoff or cleanup disarmed it.
#[derive(Debug)]
pub(crate) struct PublishedAttemptGuard {
    attempt: Option<PublishedAttempt>,
    supervisor: FinalizationSupervisor,
    armed: bool,
}

impl PublishedAttemptGuard {
    pub(crate) fn new(supervisor: FinalizationSupervisor, attempt: PublishedAttempt) -> Self {
        Self {
            attempt: Some(attempt),
            supervisor,
            armed: true,
        }
    }

    /// Stop retaining an interrupted command because another owner already
    /// holds a terminal command carrying the claim.
    pub(crate) fn disarm(&mut self) {
        self.armed = false;
    }

    /// Consume the guard for a terminal handoff that only needs the claim.
    pub(crate) fn into_claim(mut self) -> SelectionClaim {
        self.armed = false;
        self.attempt
            .take()
            .expect("published attempt guard owns its attempt")
            .claim
    }

    /// Consume the guard for a terminal handoff that needs the durable
    /// identity and the claim.
    pub(crate) fn into_parts(mut self) -> (FinalizationIdentity, SelectionClaim) {
        self.armed = false;
        let attempt = self
            .attempt
            .take()
            .expect("published attempt guard owns its attempt");
        (attempt.identity, attempt.claim)
    }

    /// Disarm the guard and return a claim clone for a terminal command built
    /// by a helper that only borrows the guard.
    pub(crate) fn hand_off(&mut self) -> SelectionClaim {
        self.armed = false;
        self.attempt
            .as_ref()
            .expect("published attempt guard owns its attempt")
            .claim
            .clone()
    }
}

impl std::ops::Deref for PublishedAttemptGuard {
    type Target = PublishedAttempt;

    fn deref(&self) -> &Self::Target {
        self.attempt
            .as_ref()
            .expect("published attempt guard owns its attempt")
    }
}

impl Drop for PublishedAttemptGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let Some(attempt) = self.attempt.take() else {
            return;
        };
        let data = FinalizationData {
            outcome: FinalizationOutcome::Interrupted,
            error_class: Some("CoordinatorInterrupted".into()),
            release_reason: Some("pending_response_dropped".into()),
            ..FinalizationData::default()
        };
        let command = FinalizationCommand::Request {
            identity: attempt.identity,
            data,
            claim: Some(attempt.claim),
        };
        if let Err(error) = self.supervisor.retain(command) {
            tracing::error!(
                class = error.class(),
                "dropped published attempt was refused; its durable attempt remains for reconciliation"
            );
        }
    }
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
            Err(error) => {
                return self.rollback_after_error(claim, PublicationError::Database(error));
            }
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
        crate::db::domains::coordinator_publication::publish(
            &self.database,
            crate::db::domains::coordinator_publication::PublicationPersistenceInput {
                claim,
                input,
                attribution,
                prepared,
                billing_is_enabled: self.billing_enabled,
                accounting_enabled_flag: self.accounting_enabled,
                default_topup: self.default_topup_microdollars,
                fault_injector: self.fault_injector.clone(),
                rate_source_for_split_fn: rate_source_for_split,
                note_spend_source_disagreement_if_fn: note_spend_source_disagreement_if,
            },
        )
        .await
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
        crate::db::domains::coordinator_publication::compensate_post_commit(
            &self.database,
            identity,
        )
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
