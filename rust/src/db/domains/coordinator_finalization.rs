//! Atomic finalization, settlement, reservation convergence, and compensation persistence.
use crate::db::sql;

use crate::db::sql::OptionalExtension;

use crate::{
    coordinator::{FinalizationData, FinalizationIdentity, FinalizationOutcome},
    db::contract::{ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec},
    db::{Database, DatabaseError},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinatorFinalizationOperation {
    Finalize,
}
impl CoordinatorFinalizationOperation {
    pub const ALL: &'static [Self] = &[Self::Finalize];
}
pub const fn coordinator_finalization_operation_spec(
    operation: CoordinatorFinalizationOperation,
) -> OperationSpec {
    match operation {
        CoordinatorFinalizationOperation::Finalize => OperationSpec {
            name: "coordinator_finalization.finalize",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "request, attempt, reservation, and affected ledger/budget rows are locked in one transaction",
                    "request terminal transition is guarded by the current nonterminal status; attempt and reservation transitions are conditional",
                    "settlement and ledger posting idempotency keys are unique; balance debit and evidence commit with terminal state",
                    "replayed finalization/compensation observes terminal rows and cannot double-settle or double-release",
                    "no transaction is held across provider I/O or streaming",
                ],
            },
        },
    }
}

#[derive(Debug)]
pub(crate) enum FinalizationTxnResult {
    Success {
        request_terminal: bool,
        request_transitioned: bool,
        attempt_transitioned: bool,
        reservation_transitioned: bool,
    },
    Conflict(String),
    Invariant {
        entity: &'static str,
        id: i64,
        reason: String,
    },
}

fn is_terminal_status(status: &str) -> bool {
    matches!(
        status,
        "completed"
            | "client_error"
            | "cancelled"
            | "error"
            | "interrupted"
            | "failed"
            | "client_disconnected"
    )
}

pub(crate) struct FinalizationPersistenceInput<'a> {
    pub(crate) identity: &'a FinalizationIdentity,
    pub(crate) data: &'a FinalizationData,
    pub(crate) terminalize_request: bool,
    pub(crate) settlement_enabled: bool,
    pub(crate) accounting_enabled: bool,
    pub(crate) topup_defaults: Option<(i64, i64)>,
    pub(crate) detail: Option<String>,
}

pub(crate) async fn finalize_durable(
    database: &Database,
    command: FinalizationPersistenceInput<'_>,
) -> Result<FinalizationTxnResult, DatabaseError> {
    let FinalizationPersistenceInput {
        identity,
        data,
        terminalize_request,
        settlement_enabled,
        accounting_enabled,
        topup_defaults,
        detail,
    } = command;
    let identity = identity.clone();
    let data = data.clone();
    let target_status = data.outcome.request_status().to_owned();
    let result = database.sql_with_named_transaction(
            crate::db::TransactionKind::Finalization,
            crate::db::domains::coordinator_finalization::coordinator_finalization_operation_spec(
                crate::db::domains::coordinator_finalization::CoordinatorFinalizationOperation::Finalize,
            ),
            move |connection| {
            let lock = connection.row_lock_clause();
            let request_query = format!(
                "{}{lock}",
                crate::db::hot_statements::BILLING_FINALIZATION_REQUEST_SQL
            );
            let request = crate::db::hot_statements::query_row(
                connection,
                    &request_query,
                    [identity.db_request_id],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                            row.get::<_, i64>(4)?,
                            row.get::<_, String>(5)?,
                            row.get::<_, Option<String>>(6)?,
                            row.get::<_, Option<String>>(7)?,
                            row.get::<_, Option<i64>>(8)?,
                            row.get::<_, String>(9)?,
                            row.get::<_, String>(10)?,
                            row.get::<_, Option<String>>(11)?,
                            row.get::<_, Option<i64>>(12)?,
                            row.get::<_, Option<String>>(13)?,
                            row.get::<_, Option<i64>>(14)?,
                        ))
                    },
                )
                .optional()?;
            let Some((
                account_id,
                model_id,
                provider_id,
                protocol,
                _streamed,
                current,
                user_id,
                credential_id,
                auth_epoch,
                principal_kind,
                request_kind,
                parent_proxy_request_id,
                tariff_revision,
                plan_id,
                plan_assignment_version,
            )) = request
            else {
                return Ok(FinalizationTxnResult::Invariant {
                    entity: "request",
                    id: identity.db_request_id,
                    reason: "row is missing".into(),
                });
            };
            let request_identity_matches = model_id == identity.model_id
                && protocol == identity.client_protocol
                && user_id == identity.user_id
                && credential_id == identity.credential_id
                && auth_epoch == identity.auth_epoch
                && principal_kind == identity.principal_kind.as_str()
                && request_kind == identity.request_kind.as_str()
                && parent_proxy_request_id == identity.parent_proxy_request_id
                && (!terminalize_request
                    || (account_id == identity.account_id
                        && provider_id == identity.provider_id));
            if !request_identity_matches {
                return Ok(FinalizationTxnResult::Invariant {
                    entity: "request",
                    id: identity.db_request_id,
                    reason: if terminalize_request {
                        "identity relationship does not match"
                    } else {
                        "request model/protocol relationship does not match"
                    }
                    .into(),
                });
            }
            let request_terminal = is_terminal_status(&current);
            let mut request_transitioned = false;
            if terminalize_request {
                if request_terminal && current != target_status {
                    return Ok(FinalizationTxnResult::Conflict(current));
                }
                if !request_terminal {
                    let changed = crate::db::hot_statements::execute(connection,
                    "UPDATE requests SET status = ?1, completed_at = datetime('now'),
                         input_tokens = ?2, output_tokens = ?3, cost_microdollars = ?4,
                         status_code = ?5, error_class = ?6, error_detail = ?7,
                         upstream_request_id = ?8, last_attempt_id = ?9,
                         cache_read_tokens = ?11, cache_write_tokens = ?12,
                         reasoning_tokens = ?13, thinking_characters = ?14,
                         upstream_latency_ms = ?15, first_byte_ms = ?16,
                         bytes_received = ?17, bytes_emitted = ?18,
                         upstream_connect_ms = ?19, upstream_read_ms = ?20,
                         coordinator_overhead_ms = ?21,
                         cache_counter_status = ?22, cached_input_tokens = ?23,
                         cache_read_input_tokens = ?24,
                         cache_creation_input_tokens = ?25,
                         cache_write_input_tokens = ?26,
                         cache_write_input_reported = ?27,
                         input_tokens_reported = ?28, output_tokens_reported = ?29,
                         total_tokens_reported = ?30, transcoded = ?31,
                         provider_cost_microdollars = ?32,
                         provider_cost_source = ?33,
                         local_cost_microdollars = ?34,
                         local_cost_exactness = ?35,
                         upstream_protocol = ?36 WHERE id = ?10
                         AND status NOT IN ('completed','client_error','cancelled','error',
                         'interrupted','failed','client_disconnected')",
                        sql::params![
                            target_status,
                            data.input_tokens,
                            data.output_tokens,
                            data.cost_microdollars,
                            data.status_code.map(i64::from),
                            data.error_class.as_deref(),
                            detail,
                            data.upstream_request_id.as_deref(),
                            identity.attempt_id,
                            identity.db_request_id,
                            data.cache_read_tokens,
                            data.cache_write_tokens,
                            data.reasoning_tokens,
                            data.thinking_characters,
                            data.latency_ms,
                            data.first_byte_ms,
                            data.bytes_received,
                            data.bytes_emitted,
                            data.upstream_connect_ms,
                            data.upstream_read_ms,
                            data.coordinator_overhead_ms,
                            // The column is NOT NULL: render the Python safe
                            // default when no normalized usage exists.
                            data.cache_counter_status.as_deref().unwrap_or("not_reported"),
                            data.cached_input_tokens,
                            data.cache_read_input_tokens,
                            data.cache_creation_input_tokens,
                            data.cache_write_input_tokens,
                            data.cache_write_input_reported,
                            data.input_tokens_reported,
                            data.output_tokens_reported,
                            data.total_tokens_reported,
                            i64::from(data.transcoded),
                            data.provider_cost_microdollars,
                            data.provider_cost_source.as_deref(),
                            data.local_cost_microdollars,
                            data.local_cost_exactness.as_deref(),
                            data.upstream_protocol.as_deref(),
                        ],
                    )?;
                    request_transitioned = changed == 1;
                    if !request_transitioned {
                        let observed: Option<String> = crate::db::hot_statements::query_row(
                            connection,
                                "SELECT status FROM requests WHERE id = ?1",
                                [identity.db_request_id],
                                |row| row.get(0),
                            )
                            .optional()?;
                        if observed.as_deref() != Some(target_status.as_str()) {
                            return Ok(FinalizationTxnResult::Invariant {
                                entity: "request",
                                id: identity.db_request_id,
                                reason: "zero-row terminal transition did not converge".into(),
                            });
                        }
                    }
                }
            } else if current != "pending" {
                return Ok(FinalizationTxnResult::Invariant {
                    entity: "request",
                    id: identity.db_request_id,
                    reason: "failed attempt parent is not pending".into(),
                });
            }

            let attempt = crate::db::hot_statements::query_row(
                connection,
                    &format!(
                        "SELECT request_id, account_id, provider_id, model_id, protocol,
                                completed_at, status_code, error_class
                         FROM request_attempts WHERE id = ?1{lock}"
                    ),
                    [identity.attempt_id],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, i64>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                            row.get::<_, String>(4)?,
                            row.get::<_, Option<String>>(5)?,
                            row.get::<_, Option<i64>>(6)?,
                            row.get::<_, Option<String>>(7)?,
                        ))
                    },
                )
                .optional()?;
            let Some((attempt_request, attempt_account, attempt_provider, attempt_model, attempt_protocol, completed_at, existing_status, existing_error)) = attempt else {
                return Ok(FinalizationTxnResult::Invariant { entity: "attempt", id: identity.attempt_id, reason: "row is missing".into() });
            };
            if attempt_request != identity.db_request_id
                || attempt_account != identity.account_id
                || attempt_provider != identity.provider_id
                || attempt_model != identity.model_id
                || attempt_protocol != identity.upstream_protocol
            {
                return Ok(FinalizationTxnResult::Invariant { entity: "attempt", id: identity.attempt_id, reason: "identity relationship does not match".into() });
            }
            if completed_at.is_some()
                && (data
                    .status_code
                    .map(i64::from)
                    .is_some_and(|value| Some(value) != existing_status)
                    || data
                        .error_class
                        .as_deref()
                        .is_some_and(|value| Some(value) != existing_error.as_deref()))
            {
                return Ok(FinalizationTxnResult::Invariant {
                    entity: "attempt",
                    id: identity.attempt_id,
                    reason: "terminal facts conflict".into(),
                });
            }
            let attempt_changed = crate::db::hot_statements::execute(connection,
                "UPDATE request_attempts SET completed_at = datetime('now'),
                 status_code = ?1, error_class = ?2, error_detail = ?3,
                 release_reason = ?4, bytes_received = ?5, bytes_emitted = ?6,
                 latency_ms = ?7, upstream_request_id = ?8,
                 retry_category = ?10, is_retry_outcome = ?11
                 WHERE id = ?9 AND completed_at IS NULL",
                sql::params![
                    data.status_code.map(i64::from), data.error_class.as_deref(), detail,
                    data.release_reason.as_deref(), data.bytes_received, data.bytes_emitted,
                    data.latency_ms, data.upstream_request_id.as_deref(), identity.attempt_id,
                    data.retry_category.as_deref(), i64::from(data.is_retry_outcome),
                ],
            )?;
            if attempt_changed == 0 {
                let still_terminal: Option<String> = crate::db::hot_statements::query_row(
                    connection, "SELECT completed_at FROM request_attempts WHERE id = ?1", [identity.attempt_id], |row| row.get(0))
                    .optional()?;
                if still_terminal.is_none() {
                    return Ok(FinalizationTxnResult::Invariant { entity: "attempt", id: identity.attempt_id, reason: "zero-row attempt transition did not converge".into() });
                }
            }

            let reservation = crate::db::hot_statements::query_row(
                connection,
                    &format!(
                        "SELECT request_id, account_id, model_id, status FROM reservations WHERE id = ?1{lock}"
                    ),
                    [identity.reservation_id],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?)),
                )
                .optional()?;
            let Some((reservation_request, reservation_account, reservation_model, reservation_status)) = reservation else {
                return Ok(FinalizationTxnResult::Invariant { entity: "reservation", id: identity.reservation_id, reason: "row is missing".into() });
            };
            if reservation_request != identity.db_request_id
                || reservation_account != identity.account_id
                || reservation_model != identity.model_id
            {
                return Ok(FinalizationTxnResult::Invariant { entity: "reservation", id: identity.reservation_id, reason: "identity relationship does not match".into() });
            }
            let reservation_changed = if reservation_status == "active" {
                crate::db::hot_statements::execute(connection,
                    "UPDATE reservations SET status = 'released', released_at = datetime('now'),
                     release_reason = ?1 WHERE id = ?2 AND status = 'active'",
                    sql::params![data.release_reason.as_deref().unwrap_or("finalized"), identity.reservation_id],
                )?
            } else if reservation_status == "released" || reservation_status == "expired" {
                0
            } else {
                return Ok(FinalizationTxnResult::Invariant { entity: "reservation", id: identity.reservation_id, reason: "unknown terminal status".into() });
            };
            if reservation_changed == 0 && reservation_status == "active" {
                let observed: Option<String> = crate::db::hot_statements::query_row(connection, "SELECT status FROM reservations WHERE id = ?1", [identity.reservation_id], |row| row.get(0)).optional()?;
                if !matches!(observed.as_deref(), Some("released" | "expired")) {
                    return Ok(FinalizationTxnResult::Invariant { entity: "reservation", id: identity.reservation_id, reason: "zero-row reservation transition did not converge".into() });
                }
            }
            // A billable settlement is a local fact committed with this first
            // logical completion. Estimates and defaulted missing token counts
            // never enter this path.
            let mut billable: Option<(crate::billing::settlement::SettlementTokens, i64)> = None;
            let mut settlement_source: Option<String> = None;
            if request_transitioned
                && attempt_changed == 1
                && terminalize_request
                && data.outcome == FinalizationOutcome::Completed
                && request_kind == "logical"
                && tariff_revision.is_some()
                && user_id.is_some()
            {
                let applied: Option<(i64, i64, i64, i64, i64)> =
                    crate::db::hot_statements::query_row(
                        connection,
                        crate::db::hot_statements::BILLING_SETTLEMENT_PRICE_SQL,
                        sql::params![tariff_revision, provider_id, model_id],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
                    ).optional()?;
                if let Some((input_price, output_price, cache_read_price, cache_write_price, free)) = applied {
                    let price = crate::billing::tariff::TariffPrice {
                        provider_id: provider_id.clone(), model_id: model_id.clone(), input_price,
                        output_price, cache_read_price, cache_write_price, free: free != 0,
                    };
                    let reported = crate::billing::settlement::ReportedCounts {
                        input: data.input_tokens_reported.is_some(),
                        output: data.output_tokens_reported.is_some(),
                        cache_read: data.cache_read_input_tokens.is_some(),
                        cache_write: data.cache_write_input_tokens.is_some(),
                    };
                    if crate::billing::settlement::has_required_counts(&price, reported) {
                        let tokens = crate::billing::settlement::SettlementTokens {
                            input: data.input_tokens, output: data.output_tokens,
                            cache_read: data.cache_read_tokens, cache_write: data.cache_write_tokens,
                            reasoning: data.reasoning_tokens,
                        };
                        let amount = match crate::billing::settlement::amount_microdollars(&price, tokens) {
                            Ok(amount) => amount,
                            Err(_) => return Ok(FinalizationTxnResult::Invariant {
                                entity: "settlement", id: identity.db_request_id,
                                reason: "billable amount is outside the supported integer range".into(),
                            }),
                        };
                        billable = Some((tokens, amount));
                        // Settlement recording stays owned by the paid profile:
                        // accounting widens the admission snapshot only, so a
                        // profile that writes no settlement still writes none.
                        if settlement_enabled {
                            let mut id_bytes = [0_u8; 16];
                            if getrandom::fill(&mut id_bytes).is_err() {
                                return Err(sql::Error::InvalidQuery);
                            }
                            let settlement_id = id_bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
                            let inserted = crate::db::hot_statements::execute(
                                connection,
                                crate::db::hot_statements::BILLING_SETTLEMENT_INSERT_SQL,
                                sql::params![
                                    settlement_id, identity.proxy_request_id, user_id, plan_id,
                                    plan_assignment_version, tariff_revision, tokens.input, tokens.output,
                                    tokens.cache_read, tokens.cache_write, tokens.reasoning,
                                    price.input_price, price.output_price, price.cache_read_price,
                                    price.cache_write_price, amount, i64::from(price.free),
                                ],
                            )?;
                            if inserted == 1 {
                                crate::db::hot_statements::execute(
                                    connection,
                                    crate::db::hot_statements::BILLING_DELIVERY_INSERT_SQL,
                                    [settlement_id.as_str()],
                                )?;
                                settlement_source = Some(settlement_id);
                            }
                        }
                    }
                }
            }

            // Accounting debits the settled amount against the split fixed at
            // admission. A terminal request that settled nothing releases its
            // hold, so a cancelled request never leaves money committed. The
            // posting shares this transaction, so the ledger and the request
            // either both move or neither does.
            if accounting_enabled && terminalize_request {
                match billable {
                    Some((_tokens, amount)) => {
                        let (source_kind, source_id) = match settlement_source {
                            Some(settlement_id) => ("settlement", settlement_id),
                            None => ("request", identity.db_request_id.to_string()),
                        };
                        let account_id = user_id.clone().unwrap_or_default();
                        let account_guard =
                            crate::db::domains::billing_ledger::lock_account_guard(
                                connection,
                                &account_id,
                            )?;
                        if let Some(outcome) =
                            crate::db::domains::billing_ledger::settle_usage_guarded(
                                connection,
                                &account_guard,
                                identity.db_request_id,
                                &account_id,
                                amount,
                                source_kind,
                                &source_id,
                            )?
                        {
                            if outcome.shortfall_microdollars > 0 {
                                tracing::error!(
                                    request_id = identity.db_request_id,
                                    shortfall_microdollars = outcome.shortfall_microdollars,
                                    "billing ledger shortfall: settled cost exceeded both buckets"
                                );
                            }
                            if let Some((default_amount, default_threshold)) = topup_defaults {
                                crate::db::domains::billing_payments::maybe_enqueue_topup_guarded(
                                    connection,
                                    &account_guard,
                                    &account_id,
                                    outcome.prepaid_posting_id,
                                    default_amount,
                                    default_threshold,
                                )?;
                            }
                        }
                    }
                    None => {
                        crate::db::domains::billing_ledger::release_split(connection, identity.db_request_id)?;
                    }
                }
            }

            let budget_usage = crate::wire::ir::CanonicalUsage {
                input_tokens: data.input_tokens_reported.map(|_| {
                    u64::try_from(data.input_tokens.max(0)).unwrap_or_default()
                }),
                cache_read_input_tokens: data
                    .cache_read_input_tokens
                    .and_then(|value| u64::try_from(value.max(0)).ok()),
                ..crate::wire::ir::CanonicalUsage::default()
            };
            let budget_input_tokens = budget_usage
                .accounting()
                .prompt_tokens
                .or(budget_usage.input_tokens)
                .and_then(|value| i64::try_from(value).ok())
                .unwrap_or_default();
            crate::db::domains::user_budget::record_attempt_and_maybe_settle(
                connection,
                crate::user_budget::BudgetAttemptSettlement {
                    request_id: identity.db_request_id,
                    attempt_id: identity.attempt_id,
                    attempt_transitioned: attempt_changed == 1,
                    terminalize_request,
                    input_tokens: budget_input_tokens,
                    output_tokens: data.output_tokens,
                    cost_microdollars: data.cost_microdollars,
                    provider_reported_microdollars: data.provider_cost_microdollars,
                    local_estimated_microdollars: data.local_cost_microdollars,
                    tokens_known: data.input_tokens_reported.is_some()
                        || data.output_tokens_reported.is_some()
                        || data.total_tokens_reported.is_some()
                        || data.input_tokens > 0
                        || data.output_tokens > 0,
                    cost_known: data.provider_cost_microdollars.is_some()
                        || data.local_cost_microdollars.is_some()
                        || data.cost_microdollars > 0,
                },
            )?;
            // Instance-global settlement folds the same attempt facts and is
            // a no-op when the request never took an instance hold, so
            // rule-free and unattributed requests keep their existing shape.
            crate::db::domains::instance_budget::record_attempt_and_maybe_settle(
                connection,
                crate::user_budget::BudgetAttemptSettlement {
                    request_id: identity.db_request_id,
                    attempt_id: identity.attempt_id,
                    attempt_transitioned: attempt_changed == 1,
                    terminalize_request,
                    input_tokens: budget_input_tokens,
                    output_tokens: data.output_tokens,
                    cost_microdollars: data.cost_microdollars,
                    provider_reported_microdollars: data.provider_cost_microdollars,
                    local_estimated_microdollars: data.local_cost_microdollars,
                    tokens_known: data.input_tokens_reported.is_some()
                        || data.output_tokens_reported.is_some()
                        || data.total_tokens_reported.is_some()
                        || data.input_tokens > 0
                        || data.output_tokens > 0,
                    cost_known: data.provider_cost_microdollars.is_some()
                        || data.local_cost_microdollars.is_some()
                        || data.cost_microdollars > 0,
                },
            )?;
            Ok(FinalizationTxnResult::Success {
                request_terminal: terminalize_request,
                request_transitioned,
                attempt_transitioned: attempt_changed == 1,
                reservation_transitioned: reservation_changed == 1,
            })
            },
        ).await?;
    Ok(result)
}
