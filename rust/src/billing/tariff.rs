//! Append-only operator tariff revisions and admission snapshot reads.

use tokio_rusqlite::rusqlite::params;

use super::BillingError;
use crate::db::Database;

pub const MAX_TARIFF_PATHS: usize = 2048;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TariffPrice {
    pub provider_id: String,
    pub model_id: String,
    pub input_price: i64,
    pub output_price: i64,
    pub cache_read_price: i64,
    pub cache_write_price: i64,
    pub free: bool,
}

fn validate_price(price: &TariffPrice) -> Result<(), BillingError> {
    if price.provider_id.trim().is_empty()
        || price.model_id.trim().is_empty()
        || price.provider_id.len() > 2048
        || price.model_id.len() > 2048
        || [
            price.input_price,
            price.output_price,
            price.cache_read_price,
            price.cache_write_price,
        ]
        .into_iter()
        .any(|value| value < 0)
        || (price.free
            && [
                price.input_price,
                price.output_price,
                price.cache_read_price,
                price.cache_write_price,
            ]
            .into_iter()
            .any(|value| value != 0))
    {
        return Err(BillingError::InvalidTariff);
    }
    Ok(())
}

pub async fn list(database: &Database) -> Result<(i64, Vec<TariffPrice>), BillingError> {
    Ok(database
        .call(|connection| {
            let revision: i64 = connection.query_row(
                "SELECT revision FROM billing_tariff_state WHERE id = 1",
                [],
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
    Ok(database.with_transaction(move |connection| {
        let current: i64 = connection.query_row(
            "SELECT revision FROM billing_tariff_state WHERE id = 1", [], |row| row.get(0),
        )?;
        let next = current.checked_add(1).ok_or(tokio_rusqlite::rusqlite::Error::InvalidQuery)?;
        let existing_count: i64 = connection.query_row(
            "SELECT COUNT(*) FROM billing_tariff_revisions WHERE revision = ?1 AND NOT (provider_id = ?2 AND model_id = ?3)",
            params![current, price.provider_id, price.model_id], |row| row.get(0),
        )?;
        if existing_count >= MAX_TARIFF_PATHS as i64 {
            return Err(tokio_rusqlite::rusqlite::Error::InvalidQuery);
        }
        let changed = connection.execute(
            "UPDATE billing_tariff_state SET revision = ?1, updated_at = CURRENT_TIMESTAMP, updated_by = ?2
             WHERE id = 1 AND revision = ?3",
            params![next, actor_id, current],
        )?;
        if changed != 1 {
            return Err(tokio_rusqlite::rusqlite::Error::InvalidQuery);
        }
        connection.execute(
            "INSERT INTO billing_tariff_revisions
             (revision, provider_id, model_id, input_price, output_price, cache_read_price,
              cache_write_price, free, created_at)
             SELECT ?1, provider_id, model_id, input_price, output_price, cache_read_price,
                    cache_write_price, free, CURRENT_TIMESTAMP
             FROM billing_tariff_revisions WHERE revision = ?2
               AND NOT (provider_id = ?3 AND model_id = ?4)",
            params![next, current, price.provider_id, price.model_id],
        )?;
        connection.execute(
            "INSERT INTO billing_tariff_revisions
             (revision, provider_id, model_id, input_price, output_price, cache_read_price,
              cache_write_price, free, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, CURRENT_TIMESTAMP)",
            params![next, price.provider_id, price.model_id, price.input_price, price.output_price,
                price.cache_read_price, price.cache_write_price, i64::from(price.free)],
        )?;
        connection.execute(
            "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
             VALUES (?1, 'billing_tariff_update', 'billing_tariff_revision', ?2, CURRENT_TIMESTAMP)",
            params![actor_id, next.to_string()],
        )?;
        Ok(next)
    }).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
