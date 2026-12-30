//! Pure tariff projection and validation with a persistence operation facade.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::billing::BillingError;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TariffPriceStatus {
    Priced,
    Free,
    Unpriced,
}

/// Machine-readable current tariff projection for stored and catalogued paths.
/// Missing price components identify an unpriced catalog path; they never mean free.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TariffListingEntry {
    pub provider_id: String,
    pub model_id: String,
    pub input_price: Option<i64>,
    pub output_price: Option<i64>,
    pub cache_read_price: Option<i64>,
    pub cache_write_price: Option<i64>,
    pub status: TariffPriceStatus,
}

/// Join the complete stored tariff revision to currently catalogued paths.
/// Stored rows remain visible even when their model is not currently served.
pub fn listing_rows(
    tariffs: &[TariffPrice],
    catalog_pairs: &[(String, String)],
) -> Vec<TariffListingEntry> {
    let mut rows = BTreeMap::new();
    for tariff in tariffs {
        rows.insert(
            (tariff.provider_id.clone(), tariff.model_id.clone()),
            TariffListingEntry {
                provider_id: tariff.provider_id.clone(),
                model_id: tariff.model_id.clone(),
                input_price: Some(tariff.input_price),
                output_price: Some(tariff.output_price),
                cache_read_price: Some(tariff.cache_read_price),
                cache_write_price: Some(tariff.cache_write_price),
                status: if tariff.free {
                    TariffPriceStatus::Free
                } else {
                    TariffPriceStatus::Priced
                },
            },
        );
    }
    for (model_id, provider_id) in catalog_pairs {
        rows.entry((provider_id.clone(), model_id.clone()))
            .or_insert_with(|| TariffListingEntry {
                provider_id: provider_id.clone(),
                model_id: model_id.clone(),
                input_price: None,
                output_price: None,
                cache_read_price: None,
                cache_write_price: None,
                status: TariffPriceStatus::Unpriced,
            });
    }
    rows.into_values().collect()
}

/// One machine-readable listing row: the three-state entry together with the
/// tariff revision it was read at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TariffListingRecord {
    /// The tariff revision the row was read at.
    pub revision: i64,
    #[serde(flatten)]
    pub entry: TariffListingEntry,
}

pub(crate) fn validate_price(price: &TariffPrice) -> Result<(), BillingError> {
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

pub use crate::db::domains::billing_tariff::{
    BillingTariffOperation, billing_tariff_operation_spec, catalog_pairs, export_listing_jsonl,
    list, set_path,
};
