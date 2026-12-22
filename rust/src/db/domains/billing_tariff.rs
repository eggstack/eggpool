//! Append-only operator tariff revisions and admission snapshot reads.
use crate::db::sql;

use crate::db::sql::params;

use crate::billing::BillingError;
use crate::billing::tariff::validate_price;
pub use crate::billing::tariff::{
    MAX_TARIFF_PATHS, TariffListingEntry, TariffListingRecord, TariffPrice, TariffPriceStatus,
    listing_rows,
};
use crate::db::Database;

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillingTariffOperation {
    CatalogPairs,
    ExportListingJsonl,
    List,
    SetPath,
}
impl BillingTariffOperation {
    pub const ALL: &'static [Self] = &[
        Self::CatalogPairs,
        Self::ExportListingJsonl,
        Self::List,
        Self::SetPath,
    ];
}
pub const fn billing_tariff_operation_spec(operation: BillingTariffOperation) -> OperationSpec {
    match operation {
        BillingTariffOperation::CatalogPairs => OperationSpec {
            name: "billing_tariff.catalog_pairs",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        BillingTariffOperation::ExportListingJsonl => OperationSpec {
            name: "billing_tariff.export_listing_jsonl",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        BillingTariffOperation::List => OperationSpec {
            name: "billing_tariff.list",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        BillingTariffOperation::SetPath => OperationSpec {
            name: "billing_tariff.set_path",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::OptimisticVersion,
                constraints: &[
                    "compare-and-swap billing_tariff_state.revision inside one transaction",
                    "append immutable current-revision copy and new tariff row; preserve path cap",
                    "revision update and audit row commit atomically",
                ],
            },
        },
    }
}

/// Read the catalogued provider/model pairs the durable catalog knows.
///
/// The live catalog snapshot is hydrated from the same table, so the
/// machine-readable listing names the same paths the operator's catalog does.
pub async fn catalog_pairs(database: &Database) -> Result<Vec<(String, String)>, BillingError> {
    Ok(database
        .sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT model_id, provider_id FROM provider_model_metadata
             ORDER BY model_id, provider_id",
            )?;
            let rows = statement
                .query_map(sql::params![], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await?)
}

/// Render the current tariff listing as JSON lines, one row per provider and
/// model, with the priced, free, and unpriced states kept distinct.
pub async fn export_listing_jsonl(database: &Database) -> Result<String, BillingError> {
    let (revision, tariffs) = list(database).await?;
    let catalog = catalog_pairs(database).await?;
    let mut output = String::new();
    for row in listing_rows(&tariffs, &catalog) {
        let record = TariffListingRecord {
            revision,
            entry: row,
        };
        let line = serde_json::to_string(&record).map_err(|_| BillingError::InvalidTariff)?;
        output.push_str(&line);
        output.push('\n');
    }
    Ok(output)
}

pub async fn list(database: &Database) -> Result<(i64, Vec<TariffPrice>), BillingError> {
    Ok(database
        .sql_call(|connection| {
            let revision: i64 = connection.query_row(
                "SELECT revision FROM billing_tariff_state WHERE id = 1",
                sql::params![],
                |row| row.get(0),
            )?;
            let mut statement = connection.prepare(
                "SELECT provider_id, model_id, input_price, output_price, cache_read_price,
                    cache_write_price, free FROM billing_tariff_revisions
             WHERE revision = ?1 ORDER BY provider_id, model_id",
            )?;
            let rows = statement
                .query_map([revision], |row| {
                    Ok(TariffPrice {
                        provider_id: row.get(0)?,
                        model_id: row.get(1)?,
                        input_price: row.get(2)?,
                        output_price: row.get(3)?,
                        cache_read_price: row.get(4)?,
                        cache_write_price: row.get(5)?,
                        free: row.get::<_, i64>(6)? != 0,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok((revision, rows))
        })
        .await?)
}

/// Apply one path edit by writing a complete copy-forward revision and its audit
/// row in the same transaction. Neither old tariff rows nor settlements change.
pub async fn set_path(
    database: &Database,
    mut price: TariffPrice,
    actor_id: &str,
) -> Result<i64, BillingError> {
    // The admission snapshot looks a path up by exact id, so a stray space
    // typed into the form would price a row no request can ever match.
    price.provider_id = price.provider_id.trim().to_owned();
    price.model_id = price.model_id.trim().to_owned();
    validate_price(&price)?;
    if actor_id.trim().is_empty() || actor_id.len() > 256 {
        return Err(BillingError::InvalidTariff);
    }
    let actor_id = actor_id.to_owned();
    Ok(database.sql_transaction_by_name("billing_tariff.set_path",move |connection| {
        let lock = connection.row_lock_clause();
        let revision_query = format!(
            "SELECT revision FROM billing_tariff_state WHERE id = 1{lock}"
        );
        let current: i64 = connection.query_row(
            &revision_query, sql::params![], |row| row.get(0),
        )?;
        let next = current.checked_add(1).ok_or(sql::Error::InvalidQuery)?;
        let existing_count: i64 = connection.query_row(
            "SELECT COUNT(*) FROM billing_tariff_revisions WHERE revision = ?1 AND NOT (provider_id = ?2 AND model_id = ?3)",
            params![current, price.provider_id, price.model_id], |row| row.get(0),
        )?;
        if existing_count >= MAX_TARIFF_PATHS as i64 {
            return Err(sql::Error::InvalidQuery);
        }
        let changed = connection.execute(
            "UPDATE billing_tariff_state SET revision = ?1, updated_at = datetime('now'), updated_by = ?2
             WHERE id = 1 AND revision = ?3",
            params![next, actor_id, current],
        )?;
        if changed != 1 {
            return Err(sql::Error::InvalidQuery);
        }
        connection.execute(
            "INSERT INTO billing_tariff_revisions
             (revision, provider_id, model_id, input_price, output_price, cache_read_price,
              cache_write_price, free, created_at)
             SELECT ?1, provider_id, model_id, input_price, output_price, cache_read_price,
                    cache_write_price, free, datetime('now')
             FROM billing_tariff_revisions WHERE revision = ?2
               AND NOT (provider_id = ?3 AND model_id = ?4)",
            params![next, current, price.provider_id, price.model_id],
        )?;
        connection.execute(
            "INSERT INTO billing_tariff_revisions
             (revision, provider_id, model_id, input_price, output_price, cache_read_price,
              cache_write_price, free, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, datetime('now'))",
            params![next, price.provider_id, price.model_id, price.input_price, price.output_price,
                price.cache_read_price, price.cache_write_price, i64::from(price.free)],
        )?;
        connection.execute(
            "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
             VALUES (?1, 'billing_tariff_update', 'billing_tariff_revision', ?2, datetime('now'))",
            params![actor_id, next.to_string()],
        )?;
        Ok(next)
    }).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::billing::tariff::*;

    fn priced(provider: &str, model: &str) -> TariffPrice {
        TariffPrice {
            provider_id: provider.into(),
            model_id: model.into(),
            input_price: 3_000_000,
            output_price: 12_000_000,
            cache_read_price: 300_000,
            cache_write_price: 3_750_000,
            free: false,
        }
    }

    #[test]
    fn blank_or_overlong_paths_are_rejected() {
        assert!(matches!(
            validate_price(&priced("  ", "m")),
            Err(BillingError::InvalidTariff)
        ));
        assert!(
            matches!(
                validate_price(&priced("p", "\u{a0}")),
                Err(BillingError::InvalidTariff)
            ),
            "a non-ASCII space trims to nothing",
        );
        assert!(matches!(
            validate_price(&priced(&"p".repeat(2049), "m")),
            Err(BillingError::InvalidTariff)
        ));
    }

    #[test]
    fn negative_component_prices_are_rejected() {
        for mutate in [
            (|price: &mut TariffPrice| price.input_price = -1) as fn(&mut TariffPrice),
            |price: &mut TariffPrice| price.output_price = -1,
            |price: &mut TariffPrice| price.cache_read_price = -1,
            |price: &mut TariffPrice| price.cache_write_price = -1,
        ] {
            let mut price = priced("p", "m");
            mutate(&mut price);
            assert!(matches!(
                validate_price(&price),
                Err(BillingError::InvalidTariff)
            ));
        }
    }

    #[test]
    fn free_paths_must_be_priced_at_zero() {
        let mut price = priced("p", "m");
        price.free = true;
        assert!(matches!(
            validate_price(&price),
            Err(BillingError::InvalidTariff)
        ));
        price.input_price = 0;
        price.output_price = 0;
        price.cache_read_price = 0;
        price.cache_write_price = 0;
        assert!(validate_price(&price).is_ok());
    }

    #[test]
    fn listing_projection_serializes_priced_free_and_unpriced_separately() {
        let mut free = priced("provider-a", "model-free");
        free.input_price = 0;
        free.output_price = 0;
        free.cache_read_price = 0;
        free.cache_write_price = 0;
        free.free = true;
        let tariffs = vec![priced("provider-a", "model-paid"), free];
        let catalog = vec![
            ("model-paid".to_owned(), "provider-a".to_owned()),
            ("model-free".to_owned(), "provider-a".to_owned()),
            ("model-unpriced".to_owned(), "provider-b".to_owned()),
        ];
        let rows = listing_rows(&tariffs, &catalog);
        let find = |model_id: &str| rows.iter().find(|row| row.model_id == model_id).unwrap();
        assert_eq!(find("model-paid").status, TariffPriceStatus::Priced);
        assert_eq!(find("model-free").status, TariffPriceStatus::Free);
        let unpriced = find("model-unpriced");
        assert_eq!(unpriced.status, TariffPriceStatus::Unpriced);
        assert_eq!(unpriced.input_price, None);
        let encoded = serde_json::to_value(&rows).expect("listing serializes");
        assert!(
            encoded
                .as_array()
                .unwrap()
                .iter()
                .any(|row| { row["model_id"] == "model-unpriced" && row["status"] == "unpriced" })
        );
    }
}
