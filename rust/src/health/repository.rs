//! Typed persistence for the existing schema-54 health tables.

use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use thiserror::Error;

use crate::coordination::SharedCoordination;
use crate::db::domains::health::{self as health_db, QuarantineWrite, RawBackoff, RawQuarantine};
use crate::db::{Database, DatabaseError};

use super::{
    BackoffReason, EvidenceProvenance, HealthManager, MAX_NONTERMINAL_BACKOFF_SECONDS,
    ModelQuarantine, QuarantineEntry, QuarantineState, entry_from_row, get_backoff_policy,
};

#[derive(Debug, Error)]
pub enum AccountBackoffRepositoryError {
    #[error("database error: {0}")]
    Database(#[from] DatabaseError),
    #[error("invalid account backoff row: {0}")]
    Invalid(String),
}

#[derive(Debug, Error)]
pub enum ModelQuarantineRepositoryError {
    #[error("database error: {0}")]
    Database(#[from] DatabaseError),
    #[error("invalid model quarantine row: {0}")]
    Invalid(String),
}

/// The durable health state one generation starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HealthHydrationReport {
    /// Backoff rows that became an in-memory cooldown or model disable.
    pub backoffs: usize,
    /// Quarantine rows that became an in-memory quarantine entry.
    pub quarantines: usize,
    /// Legacy backoff rows that carried no recoverable scope and were
    /// skipped. A skipped row grants no suppression at all.
    pub skipped_legacy_backoffs: usize,
}

/// The durable health hydration failed as a whole.
#[derive(Debug, Error)]
pub enum HealthHydrationError {
    #[error("account backoff hydration failed: {0}")]
    Backoff(#[from] AccountBackoffRepositoryError),
    #[error("model quarantine hydration failed: {0}")]
    Quarantine(#[from] ModelQuarantineRepositoryError),
}

/// Hydrate one generation's health state from the durable tables.
///
/// The backoff rows become the generation's in-memory cooldowns and model
/// disables; the quarantine rows become the generation's model quarantine
/// gate. A row that names an account the generation does not know is skipped
/// with a warning, so one stale row never fails a generation, and a legacy
/// row that carries no recoverable scope is skipped and counted, so one
/// uninterpretable row never fails a generation either. A repository failure
/// that cannot be bounded does: a generation must not become reachable with
/// partially hydrated health.
pub async fn hydrate_generation_health(
    backoffs: &AccountBackoffRepository,
    quarantine_repository: &ModelQuarantineRepository,
    health: &HealthManager,
    quarantine: &ModelQuarantine,
    account_names: &BTreeMap<i64, String>,
    wall_now: f64,
) -> Result<HealthHydrationReport, HealthHydrationError> {
    let (hydrated_backoffs, skipped_legacy) = backoffs
        .hydrate_into(health, account_names, wall_now)
        .await?;
    let hydrated_quarantines = quarantine_repository
        .hydrate_into(quarantine, wall_now)
        .await?;
    if skipped_legacy > 0 {
        // The report names a count and the reason vocabulary only: no
        // credential, prompt, raw body, or cache key is involved.
        tracing::warn!(
            skipped_legacy,
            reason = BackoffReason::ModelUnavailable.as_str(),
            "health hydrate: skipped legacy backoff rows that carry no model scope"
        );
    }
    Ok(HealthHydrationReport {
        backoffs: hydrated_backoffs,
        quarantines: hydrated_quarantines,
        skipped_legacy_backoffs: skipped_legacy,
    })
}

/// Validated account backoff state. Timestamps remain POSIX wall-clock
/// epochs; health hydration converts them to monotonic remaining durations.
#[derive(Debug, Clone, PartialEq)]
pub struct AccountBackoffRecord {
    pub id: i64,
    pub account_id: i64,
    pub model_id: Option<String>,
    pub reason: BackoffReason,
    pub status_code: Option<u16>,
    pub error_class: Option<String>,
    pub consecutive_failures: u32,
    pub backoff_until_epoch: Option<f64>,
    pub last_failure_epoch: f64,
    pub updated_epoch: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelQuarantineRecord {
    pub id: i64,
    pub provider_id: String,
    pub account_id: String,
    pub canonical_model_id: String,
    pub upstream_model_id: Option<String>,
    pub upstream_protocol: String,
    pub state: String,
    pub evidence_provenance: String,
    pub reason: String,
    pub first_observed_epoch: f64,
    pub last_observed_epoch: f64,
    pub observation_count: u32,
    pub expiry_epoch: Option<f64>,
    pub cleared_at_epoch: Option<f64>,
    pub clear_reason: Option<String>,
    pub last_status_code: Option<u16>,
    pub last_error_class: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AccountBackoffRepository {
    database: Database,
    coordination: Option<Arc<SharedCoordination>>,
}

impl AccountBackoffRepository {
    pub fn new(database: &Database) -> Self {
        Self {
            database: database.clone(),
            coordination: None,
        }
    }

    /// Notify other nodes after this repository commits a health change.
    ///
    /// The bump happens after the mutation commits; a notification failure
    /// is reported and never rolls the committed mutation back.
    pub(crate) fn with_coordination(mut self, coordination: Arc<SharedCoordination>) -> Self {
        self.coordination = Some(coordination);
        self
    }

    /// Bounded inspection listing, capped at 5,000 rows. Hydration and
    /// visibility sync use the complete read instead so active durable
    /// effects can never be dropped by the inspection limit.
    pub async fn list_all(
        &self,
        limit: u32,
    ) -> Result<Vec<AccountBackoffRecord>, AccountBackoffRepositoryError> {
        let limit = i64::from(limit.min(5_000));
        let mut rows = health_db::read_backoffs(&self.database, limit + 1).await?;
        // Truncate instead of failing closed: one noisy account must not
        // black out a bounded inspection. Overflow is bounded and observable
        // via truncation.
        let limit_usize = usize::try_from(limit).unwrap_or(5_000);
        if rows.len() > limit_usize {
            tracing::warn!(
                limit,
                rows = rows.len(),
                "account backoff listing truncated: limit exceeded"
            );
            rows.truncate(limit_usize);
        }
        rows.into_iter().map(parse_backoff).collect()
    }

    /// Read the complete durable backoff table for hydration or sync.
    async fn list_complete(
        &self,
    ) -> Result<Vec<AccountBackoffRecord>, AccountBackoffRepositoryError> {
        health_db::read_all_backoffs(&self.database)
            .await?
            .into_iter()
            .map(parse_backoff)
            .collect()
    }

    /// Restore the durable backoff rows into one generation's health state.
    ///
    /// Returns the number of rows that became an in-memory effect and the
    /// number of legacy rows that carried no recoverable scope and were
    /// skipped.
    pub async fn hydrate_into(
        &self,
        manager: &super::HealthManager,
        account_names: &BTreeMap<i64, String>,
        wall_now: f64,
    ) -> Result<(usize, usize), AccountBackoffRepositoryError> {
        let records = self.list_complete().await?;
        manager
            .hydrate_backoffs(&records, account_names, wall_now)
            .map_err(|error| AccountBackoffRepositoryError::Invalid(error.to_string()))
    }

    /// Replace durable-backed health effects with the shared durable truth.
    ///
    /// Unlike startup hydration, this clears an effect another node
    /// cleared, so a recovery committed elsewhere is observed within the
    /// visibility refresh bound.
    pub async fn sync_into(
        &self,
        manager: &super::HealthManager,
        account_names: &BTreeMap<i64, String>,
        wall_now: f64,
    ) -> Result<usize, AccountBackoffRepositoryError> {
        let records = self.list_complete().await?;
        manager
            .sync_backoffs(&records, account_names, wall_now)
            .map_err(|error| AccountBackoffRepositoryError::Invalid(error.to_string()))
    }

    pub async fn list_active(
        &self,
        now: f64,
        limit: u32,
    ) -> Result<Vec<AccountBackoffRecord>, AccountBackoffRepositoryError> {
        Ok(self
            .list_all(limit)
            .await?
            .into_iter()
            .filter(|record| {
                record
                    .backoff_until_epoch
                    .is_none_or(|deadline| deadline > now)
            })
            .collect())
    }

    pub async fn upsert(
        &self,
        record: &AccountBackoffRecord,
    ) -> Result<(), AccountBackoffRepositoryError> {
        validate_backoff_record(record)?;
        let record = record.clone();
        let now = wall_now();
        let deadline = record.backoff_until_epoch.map(|value| {
            // The durable ceiling is the cap the reason's own policy
            // declares, so a policy-derived deadline is never silently
            // shortened by the write and the two caps cannot drift apart.
            let ceiling = get_backoff_policy(record.reason)
                .map(|policy| policy.cap)
                .unwrap_or(MAX_NONTERMINAL_BACKOFF_SECONDS)
                .max(0.0);
            value.min(now + ceiling)
        });
        let last_failure_at = epoch_to_timestamp(now);
        let backoff_until = deadline.map(epoch_to_timestamp);
        health_db::upsert_backoff(&self.database, record, last_failure_at, backoff_until).await?;
        notify_health_visibility(self.coordination.as_ref()).await;
        Ok(())
    }

    pub async fn clear_success(
        &self,
        account_id: i64,
        model_id: Option<&str>,
        reasons: &[BackoffReason],
    ) -> Result<usize, AccountBackoffRepositoryError> {
        let model_id = model_id.map(str::to_owned);
        let reason_names = reasons
            .iter()
            .map(|reason| reason.as_str().to_owned())
            .collect();
        let cleared =
            health_db::clear_backoffs(&self.database, account_id, model_id, reason_names).await?;
        notify_health_visibility(self.coordination.as_ref()).await;
        Ok(cleared)
    }

    pub async fn clear_authentication(
        &self,
        account_id: i64,
    ) -> Result<usize, AccountBackoffRepositoryError> {
        self.clear_success(account_id, None, &[BackoffReason::AuthenticationFailed])
            .await
    }

    /// Clear the model-scoped backoff rows a model success resets.
    pub async fn clear_model_scope(
        &self,
        account_id: i64,
        model_id: &str,
    ) -> Result<usize, AccountBackoffRepositoryError> {
        let cleared =
            health_db::clear_model_backoffs(&self.database, account_id, model_id.to_owned())
                .await?;
        notify_health_visibility(self.coordination.as_ref()).await;
        Ok(cleared)
    }

    pub async fn expire_old(&self, now: f64) -> Result<usize, AccountBackoffRepositoryError> {
        let expired = health_db::expire_backoffs(&self.database, epoch_to_timestamp(now)).await?;
        notify_health_visibility(self.coordination.as_ref()).await;
        Ok(expired)
    }
}

#[derive(Debug, Clone)]
pub struct ModelQuarantineRepository {
    database: Database,
    coordination: Option<Arc<SharedCoordination>>,
}

impl ModelQuarantineRepository {
    pub fn new(database: &Database) -> Self {
        Self {
            database: database.clone(),
            coordination: None,
        }
    }

    /// Notify other nodes after this repository commits a quarantine change.
    pub(crate) fn with_coordination(mut self, coordination: Arc<SharedCoordination>) -> Self {
        self.coordination = Some(coordination);
        self
    }

    /// Bounded inspection listing, capped at 5,000 rows. Hydration and
    /// visibility sync use the complete read instead so active durable
    /// quarantine entries can never be dropped by the inspection limit.
    pub async fn list_all(
        &self,
        limit: u32,
    ) -> Result<Vec<ModelQuarantineRecord>, ModelQuarantineRepositoryError> {
        let limit = i64::from(limit.min(5_000));
        let mut rows = health_db::read_quarantines(&self.database, limit + 1).await?;
        // Truncate like backoffs instead of failing closed: oversized
        // quarantine must not restore zero entries (fail-open routing).
        if rows.len() > usize::try_from(limit).unwrap_or(5_000) {
            tracing::warn!(
                limit,
                rows = rows.len(),
                "model quarantine listing truncated: limit exceeded"
            );
            rows.truncate(usize::try_from(limit).unwrap_or(5_000));
        }
        rows.into_iter().map(parse_quarantine).collect()
    }

    /// Read the complete durable quarantine table for hydration or sync.
    async fn list_complete(
        &self,
    ) -> Result<Vec<ModelQuarantineRecord>, ModelQuarantineRepositoryError> {
        health_db::read_all_quarantines(&self.database)
            .await?
            .into_iter()
            .map(parse_quarantine)
            .collect()
    }

    pub async fn hydrate_into(
        &self,
        quarantine: &ModelQuarantine,
        wall_now: f64,
    ) -> Result<usize, ModelQuarantineRepositoryError> {
        let records = self.list_complete().await?;
        let mut count = 0;
        for record in records {
            let entry = entry_from_row(&record).map_err(ModelQuarantineRepositoryError::Invalid)?;
            quarantine.hydrate_entry(entry, wall_now);
            count += 1;
        }
        Ok(count)
    }

    /// Replace the in-memory quarantine map with the shared durable truth.
    pub async fn sync_into(
        &self,
        quarantine: &ModelQuarantine,
        wall_now: f64,
    ) -> Result<usize, ModelQuarantineRepositoryError> {
        let records = self.list_complete().await?;
        let mut entries = BTreeMap::new();
        for record in records {
            let entry = entry_from_row(&record).map_err(ModelQuarantineRepositoryError::Invalid)?;
            entries.insert(entry.key.clone(), entry);
        }
        Ok(quarantine.replace_entries(entries, wall_now))
    }

    pub async fn list_active(
        &self,
        now: f64,
        limit: u32,
    ) -> Result<Vec<ModelQuarantineRecord>, ModelQuarantineRepositoryError> {
        Ok(self
            .list_all(limit)
            .await?
            .into_iter()
            .filter(|record| {
                record.state != "healthy"
                    && (record.state == "terminal_withdrawn"
                        || record.expiry_epoch.is_none_or(|expiry| expiry > now))
            })
            .collect())
    }

    pub async fn upsert_entry(
        &self,
        entry: &QuarantineEntry,
    ) -> Result<(), ModelQuarantineRepositoryError> {
        validate_entry(entry)?;
        let entry = entry.clone();
        let write = QuarantineWrite {
            key: entry.key,
            state: entry.state,
            evidence_provenance: entry.evidence_provenance,
            reason: entry.reason,
            first_observed: epoch_to_timestamp(entry.first_observed),
            last_observed: epoch_to_timestamp(entry.last_observed),
            observation_count: entry.observation_count,
            expiry: entry.expiry.map(epoch_to_timestamp),
            cleared_at: entry.cleared_at.map(epoch_to_timestamp),
            clear_reason: entry.clear_reason,
            last_status_code: entry.last_status_code,
            last_error_class: entry.last_error_class,
        };
        health_db::upsert_quarantine(&self.database, write).await?;
        notify_health_visibility(self.coordination.as_ref()).await;
        Ok(())
    }

    pub async fn mark_cleared(
        &self,
        key: &super::QuarantineKey,
        reason: &str,
        now: f64,
    ) -> Result<usize, ModelQuarantineRepositoryError> {
        let cleared = health_db::clear_quarantine(
            &self.database,
            key.clone(),
            reason.to_owned(),
            epoch_to_timestamp(now),
        )
        .await?;
        notify_health_visibility(self.coordination.as_ref()).await;
        Ok(cleared)
    }

    /// Lift the terminal withdrawals a model success authorizes.
    pub async fn clear_authoritative_reappearance(
        &self,
        account_id: &str,
        canonical_model_id: &str,
        now: f64,
    ) -> Result<usize, ModelQuarantineRepositoryError> {
        let cleared = health_db::clear_terminal_quarantine_for(
            &self.database,
            account_id.to_owned(),
            canonical_model_id.to_owned(),
            epoch_to_timestamp(now),
        )
        .await?;
        notify_health_visibility(self.coordination.as_ref()).await;
        Ok(cleared)
    }

    pub async fn expire_old(&self, now: f64) -> Result<usize, ModelQuarantineRepositoryError> {
        let expired =
            health_db::expire_quarantines(&self.database, epoch_to_timestamp(now)).await?;
        notify_health_visibility(self.coordination.as_ref()).await;
        Ok(expired)
    }
}

/// Bump the shared health namespace after a durable health write commits.
async fn notify_health_visibility(coordination: Option<&Arc<SharedCoordination>>) {
    if let Some(coordination) = coordination
        && let Err(error) = coordination.mark_visibility_changed("health").await
    {
        tracing::warn!(%error, "health visibility notification failed");
    }
}

fn parse_backoff(raw: RawBackoff) -> Result<AccountBackoffRecord, AccountBackoffRepositoryError> {
    if raw.id <= 0 || raw.account_id <= 0 || raw.model_id.as_ref().is_some_and(String::is_empty) {
        return Err(AccountBackoffRepositoryError::Invalid(
            "identity".to_owned(),
        ));
    }
    let reason = BackoffReason::try_from(raw.reason.as_str())
        .map_err(|_| AccountBackoffRepositoryError::Invalid(format!("reason {:?}", raw.reason)))?;
    // A model-scoped reason with no model identity is the legacy shape: the
    // row carries no scope this runtime can restore. It is parsed so the
    // hydration can skip and report it, rather than failing the whole batch
    // over a row that only a restored backup or a foreign writer can produce.
    let legacy_unscoped = reason == BackoffReason::ModelUnavailable && raw.model_id.is_none();
    let status_code = match raw.status_code {
        Some(value) if (100..=599).contains(&value) => Some(value as u16),
        Some(_) => {
            return Err(AccountBackoffRepositoryError::Invalid(
                "status_code".to_owned(),
            ));
        }
        None => None,
    };
    let consecutive_failures = u32::try_from(raw.consecutive_failures).map_err(|error| {
        AccountBackoffRepositoryError::Invalid(format!("consecutive_failures: {error}"))
    })?;
    let last_failure_epoch = required_timestamp(&raw.last_failure_at, "last_failure_at")
        .map_err(AccountBackoffRepositoryError::Invalid)?;
    let updated_epoch = required_timestamp(&raw.updated_at, "updated_at")
        .map_err(AccountBackoffRepositoryError::Invalid)?;
    let backoff_until_epoch = optional_timestamp(raw.backoff_until.as_deref())
        .map_err(AccountBackoffRepositoryError::Invalid)?;
    if reason != BackoffReason::AuthenticationFailed
        && !legacy_unscoped
        && backoff_until_epoch.is_none()
    {
        return Err(AccountBackoffRepositoryError::Invalid(
            "nonterminal expiry".to_owned(),
        ));
    }
    Ok(AccountBackoffRecord {
        id: raw.id,
        account_id: raw.account_id,
        model_id: raw.model_id,
        reason,
        status_code,
        error_class: raw.error_class,
        consecutive_failures,
        backoff_until_epoch,
        last_failure_epoch,
        updated_epoch,
    })
}

fn parse_quarantine(
    raw: RawQuarantine,
) -> Result<super::repository::ModelQuarantineRecord, ModelQuarantineRepositoryError> {
    if raw.id <= 0
        || raw.provider_id.is_empty()
        || raw.account_id.is_empty()
        || raw.canonical_model_id.is_empty()
        || raw.upstream_protocol.is_empty()
        || raw.observation_count <= 0
        || raw.upstream_model_id.as_ref().is_some_and(String::is_empty)
    {
        return Err(ModelQuarantineRepositoryError::Invalid(
            "identity/count".to_owned(),
        ));
    }
    if QuarantineState::try_from(raw.state.as_str()).is_err()
        || EvidenceProvenance::try_from(raw.evidence_provenance.as_str()).is_err()
    {
        return Err(ModelQuarantineRepositoryError::Invalid(
            "state/provenance".to_owned(),
        ));
    }
    let first_observed_epoch = required_timestamp(&raw.first_observed, "first_observed")
        .map_err(ModelQuarantineRepositoryError::Invalid)?;
    let last_observed_epoch = required_timestamp(&raw.last_observed, "last_observed")
        .map_err(ModelQuarantineRepositoryError::Invalid)?;
    let expiry_epoch = optional_timestamp(raw.expiry.as_deref())
        .map_err(ModelQuarantineRepositoryError::Invalid)?;
    let cleared_at_epoch = optional_timestamp(raw.cleared_at.as_deref())
        .map_err(ModelQuarantineRepositoryError::Invalid)?;
    let last_status_code = match raw.last_status_code {
        Some(value) if (100..=599).contains(&value) => Some(value as u16),
        Some(_) => {
            return Err(ModelQuarantineRepositoryError::Invalid(
                "last_status_code".to_owned(),
            ));
        }
        None => None,
    };
    Ok(ModelQuarantineRecord {
        id: raw.id,
        provider_id: raw.provider_id,
        account_id: raw.account_id,
        canonical_model_id: raw.canonical_model_id,
        upstream_model_id: raw.upstream_model_id,
        upstream_protocol: raw.upstream_protocol,
        state: raw.state,
        evidence_provenance: raw.evidence_provenance,
        reason: raw.reason,
        first_observed_epoch,
        last_observed_epoch,
        observation_count: raw
            .observation_count
            .try_into()
            .map_err(|_| ModelQuarantineRepositoryError::Invalid("observation_count".to_owned()))?,
        expiry_epoch,
        cleared_at_epoch,
        clear_reason: raw.clear_reason,
        last_status_code,
        last_error_class: raw.last_error_class,
    })
}

fn validate_backoff_record(
    record: &AccountBackoffRecord,
) -> Result<(), AccountBackoffRepositoryError> {
    if record.account_id <= 0
        || record.model_id.as_ref().is_some_and(String::is_empty)
        || record.consecutive_failures > 1_000_000
        || super::get_backoff_policy(record.reason).is_none()
        || (record.reason == BackoffReason::ModelUnavailable && record.model_id.is_none())
        || (record.reason == BackoffReason::AuthenticationFailed
            && record.backoff_until_epoch.is_some())
        || record
            .backoff_until_epoch
            .is_some_and(|value| !value.is_finite())
    {
        return Err(AccountBackoffRepositoryError::Invalid(
            "identity/reason/expiry".to_owned(),
        ));
    }
    Ok(())
}

fn validate_entry(entry: &QuarantineEntry) -> Result<(), ModelQuarantineRepositoryError> {
    if entry.key.provider_id.is_empty()
        || entry.key.account_id.is_empty()
        || entry.key.canonical_model_id.is_empty()
        || entry.key.upstream_protocol.is_empty()
        || entry.observation_count == 0
        || !entry.first_observed.is_finite()
        || !entry.last_observed.is_finite()
        || entry.expiry.is_some_and(|value| !value.is_finite())
        || entry.cleared_at.is_some_and(|value| !value.is_finite())
    {
        return Err(ModelQuarantineRepositoryError::Invalid(
            "identity/count/timestamp".to_owned(),
        ));
    }
    Ok(())
}

fn wall_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |duration| duration.as_secs_f64())
}
fn required_timestamp(value: &str, name: &str) -> Result<f64, String> {
    parse_timestamp(value)?.ok_or_else(|| format!("invalid {name}"))
}
fn optional_timestamp(value: Option<&str>) -> Result<Option<f64>, String> {
    value.map(parse_timestamp).transpose().and_then(|value| {
        value.flatten().map_or(Ok(None), |number| {
            if number.is_finite() {
                Ok(Some(number))
            } else {
                Err("non-finite timestamp".to_owned())
            }
        })
    })
}
fn parse_timestamp(value: &str) -> Result<Option<f64>, String> {
    if let Ok(number) = value.parse::<f64>() {
        return Ok(Some(number));
    }
    let (date, time) = value
        .split_once(' ')
        .ok_or_else(|| "timestamp format".to_owned())?;
    let mut date_parts = date.split('-');
    let year: i64 = date_parts
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| "timestamp year".to_owned())?;
    let month: i64 = date_parts
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| "timestamp month".to_owned())?;
    let day: i64 = date_parts
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| "timestamp day".to_owned())?;
    let (clock, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let mut parts = clock.split(':');
    let hour: i64 = parts
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| "timestamp hour".to_owned())?;
    let minute: i64 = parts
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| "timestamp minute".to_owned())?;
    let second: i64 = parts
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| "timestamp second".to_owned())?;
    let micros: f64 = format!("0.{fraction}")
        .parse()
        .map_err(|_| "timestamp fraction".to_owned())?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return Err("timestamp range".to_owned());
    }
    let days = days_from_civil(year, month, day).ok_or_else(|| "timestamp range".to_owned())?;
    let clock = hour
        .checked_mul(3_600)
        .and_then(|value| value.checked_add(minute.checked_mul(60)?))
        .and_then(|value| value.checked_add(second))
        .ok_or_else(|| "timestamp range".to_owned())?;
    Ok(Some(days as f64 * 86_400.0 + clock as f64 + micros))
}
fn epoch_to_timestamp(epoch: f64) -> String {
    // `as` casts saturate on NaN/±inf/huge values, silently producing a wrong
    // timestamp. Clamp invalid inputs to the epoch and cap absurdly large
    // ones at 9999-12-31 so corrupt observations stay bounded instead of
    // drifting rows into the far future (where a string-compared expiry
    // would never elapse). Corrupt epochs are expected data here, not a
    // caller bug, so this clamps silently by design.
    let epoch = if epoch.is_finite() && epoch >= 0.0 {
        epoch.min(253402300799.0)
    } else {
        0.0
    };
    let seconds = epoch.floor() as i64;
    // Clamped rather than rounded up: a fraction of `999_999.5` would round to
    // `1_000_000` and format as `.1000000`, which `parse_timestamp` reads back
    // as `0.1` — a backward drift on the round trip.
    let micros = (((epoch - seconds as f64) * 1_000_000.0).round() as i64).clamp(0, 999_999);
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    let day_seconds = seconds.rem_euclid(86_400);
    let hour = day_seconds / 3_600;
    let minute = day_seconds % 3_600 / 60;
    let second = day_seconds % 60;
    if micros == 0 {
        format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
    } else {
        format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}.{micros:06}")
    }
}
fn days_from_civil(year: i64, month: i64, day: i64) -> Option<i64> {
    let year = year.checked_sub(i64::from(month <= 2))?;
    let era = (if year >= 0 {
        year
    } else {
        year.checked_sub(399)?
    })
    .div_euclid(400);
    let year_of_era = year.checked_sub(era.checked_mul(400)?)?;
    let month_prime = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153_i64.checked_mul(month_prime)?.checked_add(2)?) / 5 + day - 1;
    let day_of_era = year_of_era
        .checked_mul(365)?
        .checked_add(year_of_era / 4)?
        .checked_sub(year_of_era / 100)?
        .checked_add(day_of_year)?;
    era.checked_mul(146_097)?
        .checked_add(day_of_era)?
        .checked_sub(719_468)
}
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = (if days >= 0 { days } else { days - 146_096 }).div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    (year + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::{epoch_to_timestamp, parse_timestamp};

    #[test]
    fn timestamp_round_trip_never_emits_a_seven_digit_fraction() {
        for epoch in [
            1_700_000_000.0,
            1_700_000_000.5,
            // Rounds to 1_000_000 micros without the clamp.
            1_700_000_000.999_999_5,
            1_700_000_000.999_999_9,
            0.0,
        ] {
            let text = epoch_to_timestamp(epoch);
            assert!(!text.contains(".1000000"), "{epoch} formatted as {text}");
            let parsed = parse_timestamp(&text).expect("parseable").expect("value");
            assert!(
                (parsed - epoch).abs() < 1e-3,
                "{epoch} -> {text} -> {parsed}"
            );
        }
    }

    #[test]
    fn invalid_epochs_stay_bounded() {
        // Non-finite or negative inputs previously saturated through `as`
        // casts into wrong timestamps; they now clamp to the epoch, and absurd
        // futures cap at 9999-12-31 so string-compared expiries still elapse.
        assert_eq!(epoch_to_timestamp(f64::NAN), "1970-01-01 00:00:00");
        assert_eq!(epoch_to_timestamp(f64::INFINITY), "1970-01-01 00:00:00");
        assert_eq!(epoch_to_timestamp(-1.0), "1970-01-01 00:00:00");
        assert_eq!(epoch_to_timestamp(1e300), "9999-12-31 23:59:59");
    }
}
