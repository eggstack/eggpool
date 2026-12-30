//! Bounded, cancellation-safe concurrent drain for billing duties.
//!
//! The runner spawns only up to a code-owned number of network sends, never
//! holds a database transaction across a send, and records each completed row
//! through its existing compare-and-set repository operation. Dropping the
//! returned future aborts every task it owns, so a cancelled callback cannot
//! leave detached work behind.

use std::{future::Future, time::Duration};

use tokio::{task::JoinSet, time::Instant};

use crate::billing::BillingError;

/// Extra time a duty may spend persisting results whose network send already
/// completed before the duty deadline. An unrecorded row stays pending and is
/// retried idempotently; no new send starts in this window.
pub(crate) const RECORD_DRAIN_GRACE: Duration = Duration::from_secs(5);

async fn record_with_deadline<R, T, Record, RecordFut>(
    record: &mut Record,
    row: R,
    result: T,
    record_deadline: Instant,
) -> Result<(), BillingError>
where
    Record: FnMut(R, T) -> RecordFut,
    RecordFut: Future<Output = Result<(), BillingError>>,
{
    match tokio::time::timeout_at(record_deadline, record(row, result)).await {
        Ok(outcome) => outcome,
        Err(_) => Err(BillingError::DeliveryRecordDeadline),
    }
}

/// Send one bounded page concurrently and record every completed result.
///
/// At most `max_in_flight` sends run at once. `send` must return the row with
/// its classification so the caller can record the result in the owning duty.
/// Once `deadline` passes, no new send starts, running sends are aborted, and
/// completed results already present are still recorded within
/// [`RECORD_DRAIN_GRACE`]. An aborted or failed send is not recorded: its row
/// remains pending and is retried under the unchanged idempotency contract.
pub(crate) async fn drain_page<R, T, F, Fut, Record, RecordFut>(
    rows: Vec<R>,
    max_in_flight: usize,
    deadline: Instant,
    mut send: F,
    mut record: Record,
) -> Result<(), BillingError>
where
    R: Send + 'static,
    T: Send + 'static,
    F: FnMut(R) -> Fut,
    Fut: Future<Output = (R, T)> + Send + 'static,
    Record: FnMut(R, T) -> RecordFut,
    RecordFut: Future<Output = Result<(), BillingError>>,
{
    let max_in_flight = max_in_flight.max(1);
    let record_deadline = deadline + RECORD_DRAIN_GRACE;
    let mut in_flight = JoinSet::new();
    let mut rows = rows.into_iter();
    let mut rows_exhausted = false;
    let mut stopping = false;
    let mut first_error: Option<BillingError> = None;
    loop {
        while !stopping
            && !rows_exhausted
            && first_error.is_none()
            && in_flight.len() < max_in_flight
        {
            let Some(row) = rows.next() else {
                rows_exhausted = true;
                break;
            };
            if Instant::now() >= deadline {
                stopping = true;
                break;
            }
            in_flight.spawn(send(row));
        }
        if in_flight.is_empty() {
            break;
        }
        if stopping || first_error.is_some() {
            in_flight.abort_all();
            while let Some(joined) = in_flight.join_next().await {
                match joined {
                    Ok((row, result)) => {
                        if let Err(error) =
                            record_with_deadline(&mut record, row, result, record_deadline).await
                        {
                            let _ = first_error.get_or_insert(error);
                        }
                    }
                    Err(error) if error.is_cancelled() => {
                        // The send was aborted before its outcome was known;
                        // the row stays pending and the idempotency key retries.
                    }
                    Err(_) => {
                        let _ = first_error.get_or_insert(BillingError::DeliveryDrainWorkerFailed);
                    }
                }
            }
            break;
        }
        tokio::select! {
            joined = in_flight.join_next() => {
                let Some(joined) = joined else {
                    break;
                };
                match joined {
                    Ok((row, result)) => {
                        if let Err(error) =
                            record_with_deadline(&mut record, row, result, record_deadline).await
                        {
                            let _ = first_error.get_or_insert(error);
                        }
                    }
                    Err(error) if error.is_cancelled() => {
                        // A cancelled send is ambiguous; leave the row pending.
                    }
                    Err(_) => {
                        let _ = first_error
                            .get_or_insert(BillingError::DeliveryDrainWorkerFailed);
                    }
                }
            }
            _ = tokio::time::sleep_until(deadline) => {
                stopping = true;
            }
        }
    }
    if let Some(error) = first_error {
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::billing::delivery::{
        DELIVERY_MAX_BATCHES_PER_PASS, DELIVERY_MAX_IN_FLIGHT, DELIVERY_PASS_DEADLINE,
    };
    use crate::billing::payments::{
        TOPUP_MAX_BATCHES_PER_PASS, TOPUP_MAX_IN_FLIGHT, TOPUP_PASS_DEADLINE,
    };

    #[test]
    fn delivery_bounds_are_code_owned_and_bounded() {
        assert!((2..=16).contains(&DELIVERY_MAX_IN_FLIGHT));
        assert!((1..=16).contains(&DELIVERY_MAX_BATCHES_PER_PASS));
        assert!((2..=16).contains(&TOPUP_MAX_IN_FLIGHT));
        assert!((1..=16).contains(&TOPUP_MAX_BATCHES_PER_PASS));
        assert!(DELIVERY_PASS_DEADLINE > Duration::ZERO);
        assert!(TOPUP_PASS_DEADLINE > Duration::ZERO);
        assert!(RECORD_DRAIN_GRACE > Duration::ZERO);
        assert!(RECORD_DRAIN_GRACE <= Duration::from_secs(10));
    }

    #[test]
    fn drain_runner_is_structured_and_keeps_network_off_sql_transactions() {
        let drain = include_str!("drain.rs");
        let drain_production = drain
            .split("#[cfg(test)]")
            .next()
            .expect("production section precedes tests");
        assert!(drain_production.contains("JoinSet::new()"));
        assert!(drain_production.contains("max_in_flight"));
        assert!(drain_production.contains("abort_all()"));
        assert!(!drain_production.contains("tokio::spawn"));
        assert!(!drain_production.contains("sql_transaction"));
        assert!(!drain_production.contains("with_transaction"));
        let delivery = include_str!("delivery.rs");
        assert!(delivery.contains("drain::drain_page("));
        assert!(delivery.contains("DELIVERY_MAX_IN_FLIGHT"));
        assert!(delivery.contains("DELIVERY_MAX_BATCHES_PER_PASS"));
        assert!(delivery.contains("let result = send_one("));
        assert!(delivery.contains("record_result(database, &row, result)"));
        assert!(!delivery.contains("sql_transaction"));
        assert!(!delivery.contains("tokio::spawn"));
        let payments = include_str!("payments.rs");
        assert!(payments.contains("drain::drain_page("));
        assert!(payments.contains("TOPUP_MAX_IN_FLIGHT"));
        assert!(payments.contains("TOPUP_MAX_BATCHES_PER_PASS"));
        assert!(payments.contains("let result = send_topup("));
        assert!(payments.contains("record_topup_result(database, &row, result)"));
        assert!(!payments.contains("sql_transaction"));
        assert!(!payments.contains("tokio::spawn"));
    }
}
