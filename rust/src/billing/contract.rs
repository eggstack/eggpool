//! Stable contract-1 JSON representation shared by delivery and export.

use serde::Serialize;

use super::settlement::SettlementTokens;
use super::tariff::TariffPrice;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContractTokens {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub reasoning: i64,
}

impl From<SettlementTokens> for ContractTokens {
    fn from(tokens: SettlementTokens) -> Self {
        Self {
            input: tokens.input,
            output: tokens.output,
            cache_read: tokens.cache_read,
            cache_write: tokens.cache_write,
            reasoning: tokens.reasoning,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContractPrices {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
}

impl From<&TariffPrice> for ContractPrices {
    fn from(price: &TariffPrice) -> Self {
        Self {
            input: price.input_price,
            output: price.output_price,
            cache_read: price.cache_read_price,
            cache_write: price.cache_write_price,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SettlementContract {
    pub contract: u8,
    pub settlement_id: String,
    pub request_id: String,
    pub user_id: String,
    pub plan_id: Option<String>,
    pub plan_assignment_version: Option<i64>,
    pub tariff_revision: i64,
    pub tokens: ContractTokens,
    pub prices_microdollars_per_million: ContractPrices,
    pub amount_microdollars: i64,
    pub currency: &'static str,
    pub free: bool,
    pub created_at: String,
}

impl SettlementContract {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        settlement_id: String,
        request_id: String,
        user_id: String,
        plan_id: Option<String>,
        plan_assignment_version: Option<i64>,
        tariff_revision: i64,
        tokens: SettlementTokens,
        price: &TariffPrice,
        amount_microdollars: i64,
        created_at: String,
    ) -> Self {
        Self {
            contract: 1,
            settlement_id,
            request_id,
            user_id,
            plan_id,
            plan_assignment_version,
            tariff_revision,
            tokens: tokens.into(),
            prices_microdollars_per_million: price.into(),
            amount_microdollars,
            currency: "USD",
            free: price.free,
            created_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn price() -> TariffPrice {
        TariffPrice {
            provider_id: "openai".into(),
            model_id: "gpt-5".into(),
            input_price: 3_000_000,
            output_price: 12_000_000,
            cache_read_price: 300_000,
            cache_write_price: 3_750_000,
            free: false,
        }
    }

    fn tokens() -> SettlementTokens {
        SettlementTokens {
            input: 1520,
            output: 480,
            cache_read: 900,
            cache_write: 0,
            reasoning: 120,
        }
    }

    #[test]
    fn contract_one_serializes_exactly_the_documented_fields() {
        let contract = SettlementContract::new(
            "s".repeat(32),
            "request-1".into(),
            "user-1".into(),
            Some("plan-1".into()),
            Some(4),
            7,
            tokens(),
            &price(),
            10_590,
            "2026-01-02T03:04:05.678Z".into(),
        );
        let value = serde_json::to_value(&contract).expect("contract serializes");
        assert_eq!(
            value,
            serde_json::json!({
                "contract": 1,
                "settlement_id": "s".repeat(32),
                "request_id": "request-1",
                "user_id": "user-1",
                "plan_id": "plan-1",
                "plan_assignment_version": 4,
                "tariff_revision": 7,
                "tokens": {"input": 1520, "output": 480, "cache_read": 900,
                    "cache_write": 0, "reasoning": 120},
                "prices_microdollars_per_million": {"input": 3_000_000,
                    "output": 12_000_000, "cache_read": 300_000, "cache_write": 3_750_000},
                "amount_microdollars": 10_590,
                "currency": "USD",
                "free": false,
                "created_at": "2026-01-02T03:04:05.678Z",
            })
        );
    }

    #[test]
    fn the_contract_carries_no_credential_or_provider_path() {
        let contract = SettlementContract::new(
            "s".repeat(32),
            "request-1".into(),
            "user-1".into(),
            None,
            None,
            1,
            tokens(),
            &price(),
            10_590,
            "2026-01-02T03:04:05.678Z".into(),
        );
        let encoded = serde_json::to_string(&contract).expect("contract serializes");
        for forbidden in [
            "openai",
            "gpt-5",
            "provider",
            "credential",
            "api_key",
            "authorization",
            "password",
        ] {
            assert!(
                !encoded.contains(forbidden),
                "contract must not carry {forbidden}: {encoded}"
            );
        }
    }
}
