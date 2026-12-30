//! Atomic request publication and idempotent post-commit compensation.
use crate::db::sql;

use crate::db::sql::{OptionalExtension, params};

use crate::{
    billing::ledger::AdmissionSplit,
    coordinator::{
        FinalizationIdentity, PublicationError, PublicationFaultInjector, PublicationInput,
        PublicationStage,
    },
    db::contract::{ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec},
    db::{Database, DatabaseError},
    identity::RequestAttribution,
    model_policy::RateFundingSource,
    routing::{SelectionClaim, SelectionSnapshot},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinatorPublicationOperation {
    Publish,
    CompensatePostCommit,
}
impl CoordinatorPublicationOperation {
    pub const ALL: &'static [Self] = &[Self::Publish, Self::CompensatePostCommit];
}
pub const fn coordinator_publication_operation_spec(
    operation: CoordinatorPublicationOperation,
) -> OperationSpec {
    match operation {
        CoordinatorPublicationOperation::Publish => OperationSpec {
            name: "coordinator_publication.publish",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "one transaction locks the request and relevant user/instance budget and balance rows",
                    "requests.proxy_request_id and (request_id, attempt_number) unique keys make replay idempotent",
                    "reservation and routing-decision unique keys prevent duplicate durable attempts",
                    "retry request update is conditioned on status='pending'; admission writes and ledger split commit together",
                    "token-rate admission commits in its existing pre-insert position; single mode uses the process-local bucket and shared multi-node mode charges the shared token-rate bucket inside this transaction through shared coordination",
                    "no transaction is held across provider submission or streaming",
                ],
            },
        },
        CoordinatorPublicationOperation::CompensatePostCommit => OperationSpec {
            name: "coordinator_publication.compensate_post_commit",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "attempt completion and reservation release are conditionally guarded by completed_at IS NULL/status='active'",
                    "replay cannot release or terminalize the same durable attempt twice",
                ],
            },
        },
    }
}

#[derive(Debug)]
pub(crate) enum TransactionOutcome {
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

fn fail_sql(
    injector: Option<&PublicationFaultInjector>,
    stage: PublicationStage,
) -> Result<(), sql::Error> {
    if let Some(injector) = injector {
        injector.pause(stage);
    }
    if injector.is_some_and(|value| value.take(stage)) {
        return Err(sql::Error::InvalidQuery);
    }
    Ok(())
}

/// Bounded routing-decision facts prepared from a borrowed selection snapshot
/// before acquiring the database gate. Only fields persisted by
/// `insert_attempt_rows` enter the worker transaction; the runtime snapshot
/// stays outside that boundary.
#[derive(Debug, Clone)]
pub(crate) struct PreparedRoutingDecisionRow {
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
    pub(crate) fn prepare(
        snapshot: &SelectionSnapshot,
        reservation_ttl_seconds: i64,
    ) -> Result<Self, DatabaseError> {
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
fn map_precompute_failure() -> DatabaseError {
    DatabaseError::Query {
        operation: "transaction".to_owned(),
        source: Box::new(sql::Error::InvalidQuery),
    }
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
    connection: &mut sql::Connection<'_>,
    injector: Option<&PublicationFaultInjector>,
    rows: AttemptRows<'_>,
) -> Result<TransactionOutcome, sql::Error> {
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
    let reservation_id = connection.last_insert_rowid()?;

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
    let attempt_id = connection.last_insert_rowid()?;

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
    let routing_decision_id = connection.last_insert_rowid()?;

    fail_sql(injector, PublicationStage::BeforeCommit)?;
    Ok(TransactionOutcome::Created {
        request_id: rows.request_id,
        attempt_id,
        reservation_id,
        routing_decision_id,
    })
}

pub(crate) struct PublicationPersistenceInput<'a> {
    pub(crate) claim: &'a SelectionClaim,
    pub(crate) input: &'a PublicationInput,
    pub(crate) attribution: &'a RequestAttribution,
    pub(crate) prepared: PreparedRoutingDecisionRow,
    pub(crate) billing_is_enabled: bool,
    pub(crate) accounting_enabled_flag: bool,
    pub(crate) default_topup: Option<i64>,
    pub(crate) fault_injector: Option<PublicationFaultInjector>,
    pub(crate) rate_source_for_split_fn:
        fn(Option<&AdmissionSplit>, i64) -> (RateFundingSource, bool),
    pub(crate) note_spend_source_disagreement_if_fn:
        fn(Option<RateFundingSource>, RateFundingSource),
}

pub(crate) async fn publish(
    database: &Database,
    command: PublicationPersistenceInput<'_>,
) -> Result<TransactionOutcome, PublicationError> {
    let PublicationPersistenceInput {
        claim,
        input,
        attribution,
        prepared,
        billing_is_enabled,
        accounting_enabled_flag,
        default_topup,
        fault_injector,
        rate_source_for_split_fn,
        note_spend_source_disagreement_if_fn,
    } = command;
    let database = database.clone();
    let input = input.clone();
    let attribution = attribution.clone();
    let account_name = claim.account_name().to_owned();
    let account_id = claim.account_id();
    let provider_id = claim.provider_id().to_owned();
    let model_id = claim.canonical_model_id().to_owned();
    let upstream_protocol = input.upstream_protocol.clone();
    let projected_tokens = claim.projected_tokens();
    let projected_cost = claim.projected_cost_microdollars();
    let injector = fault_injector;
    let transaction_injector = injector.clone();
    // Accounting widens the tariff snapshot gate, and nothing else: a
    // profile that writes no settlement still records no settlement.
    let billing_enabled = billing_is_enabled || accounting_enabled_flag;
    let accounting_enabled = accounting_enabled_flag;
    let default_topup_microdollars = default_topup;
    let publication_spec =
        crate::db::domains::coordinator_publication::coordinator_publication_operation_spec(
            crate::db::domains::coordinator_publication::CoordinatorPublicationOperation::Publish,
        );
    // A concurrent duplicate publication can pass the absent-row probe on both
    // sides and collide on the request unique key; one bounded replay re-reads
    // the winning row and returns the idempotent outcome instead of a 500.
    const MAX_PUBLICATION_ATTEMPTS: u8 = 2;
    let mut publication_attempt = 0_u8;
    let result = loop {
        publication_attempt += 1;
        let input = input.clone();
        let attribution = attribution.clone();
        let account_name = account_name.clone();
        let provider_id = provider_id.clone();
        let model_id = model_id.clone();
        let upstream_protocol = upstream_protocol.clone();
        let prepared = prepared.clone();
        let transaction_injector = transaction_injector.clone();
        let outcome = database
            .sql_with_named_transaction(
                crate::db::TransactionKind::Publication,
                publication_spec,
                move |connection| {
                let lock = connection.row_lock_clause();
                if let Some(user_id) = attribution.user_id.as_deref() {
                    let current_query = format!(
                        "SELECT state, auth_epoch FROM users WHERE id = ?1{lock}"
                    );
                    let current: Option<(String, i64)> = crate::db::hot_statements::query_row(
                        connection,
                            &current_query,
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
                            crate::identity::PrincipalKind::AgentToken => {
                                let query = format!(
                                    "SELECT 1 FROM user_credentials WHERE id = ?1 AND user_id = ?2 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > datetime('now')){lock}"
                                );
                                crate::db::hot_statements::query_row(
                                    connection,
                                    &query,
                                    (credential_id, user_id),
                                    |row| row.get::<_, i64>(0),
                                )
                                .optional()?
                                .is_some()
                            }
                            crate::identity::PrincipalKind::BrowserSession => {
                                let query = format!(
                                    "SELECT 1 FROM web_sessions WHERE id = ?1 AND user_id = ?2 AND revoked_at IS NULL AND expires_at > datetime('now') AND last_used_at > datetime('now', '-12 hours'){lock}"
                                );
                                crate::db::hot_statements::query_row(
                                    connection,
                                    &query,
                                    (credential_id, user_id),
                                    |row| row.get::<_, i64>(0),
                                )
                                .optional()?
                                .is_some()
                            }
                            crate::identity::PrincipalKind::LegacySharedKey => true,
                        };
                        if !credential_active {
                            return Ok(TransactionOutcome::PrincipalChanged);
                        }
                    }
                }
                let existing = crate::db::hot_statements::query_row(
                    connection,
                        &format!("SELECT id, account_id, model_id, provider_id, protocol, streamed, status, user_id, credential_id, auth_epoch, principal_kind, request_kind, parent_proxy_request_id FROM requests WHERE proxy_request_id = ?1{lock}"),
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
                    let attempt_query = format!(
                        "SELECT id, account_id, provider_id, model_id, protocol
                         FROM request_attempts WHERE request_id = ?1 AND attempt_number = ?2
                         ORDER BY id DESC LIMIT 1{lock}"
                    );
                    let existing_attempt: Option<(i64, i64, String, String, String)> =
                        crate::db::hot_statements::query_row(
                            connection,
                            &attempt_query,
                            params![request_id, input.attempt_number],
                            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
                        )
                        .optional()?;
                    if let Some((
                        attempt_id,
                        existing_account_id,
                        existing_provider_id,
                        existing_model_id,
                        existing_protocol,
                    )) = existing_attempt {
                        let reservation_query = format!(
                            "SELECT id FROM reservations WHERE request_id = ?1 AND account_id = ?2 AND model_id = ?3 ORDER BY id DESC LIMIT 1{lock}"
                        );
                        let reservation_id: Option<i64> = crate::db::hot_statements::query_row(
                            connection,
                            &reservation_query,
                            params![request_id, existing_account_id, existing_model_id],
                            |row| row.get(0),
                        )
                        .optional()?;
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
                        let prior_attempt_query = format!(
                            "SELECT completed_at, account_id, model_id
                             FROM request_attempts WHERE request_id = ?1 AND attempt_number = ?2
                             ORDER BY id DESC LIMIT 1{lock}"
                        );
                        let prior_attempt: Option<(Option<String>, i64, String)> =
                            crate::db::hot_statements::query_row(
                                connection,
                                &prior_attempt_query,
                                params![request_id, input.attempt_number - 1],
                                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                            )
                            .optional()?;
                        let prior_not_finalized = match prior_attempt {
                            None => true,
                            Some((completed_at, prior_account_id, prior_model_id)) => {
                                let reservation_query = format!(
                                    "SELECT status FROM reservations WHERE request_id = ?1 AND account_id = ?2 AND model_id = ?3 ORDER BY id DESC LIMIT 1{lock}"
                                );
                                let prior_reservation: Option<String> =
                                    crate::db::hot_statements::query_row(
                                        connection,
                                        &reservation_query,
                                        params![request_id, prior_account_id, prior_model_id],
                                        |row| row.get(0),
                                    )
                                    .optional()?;
                                completed_at.is_none()
                                    || prior_reservation.as_deref() == Some("active")
                            }
                        };
                        if prior_not_finalized {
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
                    let request_changed = crate::db::hot_statements::execute(connection,
                        "UPDATE requests SET account_id = ?, reserved_microdollars = ?,\n\
                         provider_id = ? WHERE id = ? AND status = 'pending'",
                        params![account_id, projected_cost, provider_id, request_id],
                    )?;
                    if request_changed != 1 {
                        return Ok(TransactionOutcome::Conflict);
                    }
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
                        return Err(sql::Error::InvalidQuery);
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
                            let reservation =
                                crate::db::domains::billing_ledger::begin_admission_split(
                                    connection,
                                    user_id,
                                    hold_microdollars,
                                    default_topup_microdollars,
                                )?;
                            if !reservation.split().funded {
                                return Ok(TransactionOutcome::InsufficientFunds {
                                    topup_hint_microdollars: reservation
                                        .split()
                                        .topup_hint_microdollars,
                                });
                            }
                            Some(reservation)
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
                let (rate_source, has_funding_source) = rate_source_for_split_fn(
                    ledger_split.as_ref().map(|reservation| reservation.split()),
                    hold_microdollars,
                );
                // A request with no funding source performed no funding
                // prediction, so there is nothing a prediction could disagree
                // with and the counter stays silent.
                if has_funding_source {
                    note_spend_source_disagreement_if_fn(input.predicted_source, rate_source);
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
                // row is written. Single mode keeps the process-local bucket;
                // shared mode charges the fleet bucket inside this same
                // transaction, so a refusal or later failure rolls the charge
                // back with the money and reservation rows.
                match crate::user_budget::admit_token_rate(
                    Some(connection),
                    resolved_rate_tier.max_tokens_per_second,
                    input.token_rate.as_ref(),
                    attribution.user_id.as_deref(),
                    input.budget_proof.as_ref(),
                )? {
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
                let request_id = connection.last_insert_rowid()?;
                if let (Some(user_id), Some(split)) =
                    (ledger_account.as_deref(), ledger_split.as_ref())
                {
                    split.write_split(
                        connection,
                        request_id,
                        user_id,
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
                },
            )
            .await;
        match outcome {
            Ok(outcome) => break Ok(outcome),
            Err(error)
                if publication_attempt < MAX_PUBLICATION_ATTEMPTS && error.is_unique_conflict() =>
            {
                continue;
            }
            Err(error) => break Err(error),
        }
    };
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

pub(crate) async fn compensate_post_commit(
    database: &Database,
    identity: &FinalizationIdentity,
) -> Result<(), DatabaseError> {
    let identity = identity.clone();
    database
        .sql_with_named_transaction(
            crate::db::TransactionKind::Other,
            crate::db::domains::coordinator_publication::coordinator_publication_operation_spec(
                crate::db::domains::coordinator_publication::CoordinatorPublicationOperation::CompensatePostCommit,
            ),
            move |connection| {
            crate::db::hot_statements::execute(
                connection,
                "UPDATE request_attempts SET error_class = 'PublicationInterrupted',\n\
                     release_reason = 'publication_interrupted',\n\
                     completed_at = datetime('now')\n\
                     WHERE id = ?1 AND completed_at IS NULL",
                [identity.attempt_id],
            )?;
            crate::db::hot_statements::execute(
                connection,
                "UPDATE reservations SET status = 'released',\n\
                     released_at = datetime('now'),\n\
                     release_reason = 'publication_interrupted'\n\
                     WHERE id = ?1 AND status = 'active'",
                [identity.reservation_id],
            )?;
            Ok(())
        })
        .await
}
