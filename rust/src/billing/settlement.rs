//! Pure billable-predicate and integer microdollar amount arithmetic.

use super::{BillingError, tariff::TariffPrice};

pub const MICRODOLLARS_PER_MILLION: i128 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettlementTokens {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub reasoning: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportedCounts {
    pub input: bool,
    pub output: bool,
    pub cache_read: bool,
    pub cache_write: bool,
}

pub fn has_required_counts(price: &TariffPrice, reported: ReportedCounts) -> bool {
    reported.input
        && reported.output
        && (price.cache_read_price == 0 || reported.cache_read)
        && (price.cache_write_price == 0 || reported.cache_write)
}

/// Sum each priced component with its own integer floor. Returns an error for
/// negative input or any i128/i64 overflow; no floating-point operation exists.
pub fn amount_microdollars(
    price: &TariffPrice,
    tokens: SettlementTokens,
) -> Result<i64, BillingError> {
    if [
        tokens.input,
        tokens.output,
        tokens.cache_read,
        tokens.cache_write,
        tokens.reasoning,
    ]
    .into_iter()
    .any(|value| value < 0)
    {
        return Err(BillingError::AmountOverflow);
    }
    if price.free {
        return Ok(0);
    }
    let terms = [
        (tokens.input, price.input_price),
        (tokens.output, price.output_price),
        (tokens.cache_read, price.cache_read_price),
        (tokens.cache_write, price.cache_write_price),
    ];
    let mut total = 0_i128;
    for (count, unit_price) in terms {
        let component = i128::from(count)
            .checked_mul(i128::from(unit_price))
            .ok_or(BillingError::AmountOverflow)?
            / MICRODOLLARS_PER_MILLION;
        total = total
            .checked_add(component)
            .ok_or(BillingError::AmountOverflow)?;
    }
    i64::try_from(total).map_err(|_| BillingError::AmountOverflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn price() -> TariffPrice {
        TariffPrice {
            provider_id: "p".into(),
            model_id: "m".into(),
            input_price: 3_000_000,
            output_price: 12_000_000,
            cache_read_price: 300_000,
            cache_write_price: 3_750_000,
            free: false,
        }
    }

    #[test]
    fn each_component_is_floored_before_the_sum() {
        assert_eq!(
            amount_microdollars(
                &price(),
                SettlementTokens {
                    input: 1520,
                    output: 480,
                    cache_read: 900,
                    cache_write: 0,
                    reasoning: 0
                }
            )
            .unwrap(),
            10_590
        );
    }

    #[test]
    fn nonzero_cache_prices_require_reported_cache_counts() {
        assert!(!has_required_counts(
            &price(),
            ReportedCounts {
                input: true,
                output: true,
                cache_read: false,
                cache_write: true
            }
        ));
    }

    #[test]
    fn zero_cache_prices_do_not_require_cache_counts() {
        let mut free_of_cache = price();
        free_of_cache.cache_read_price = 0;
        free_of_cache.cache_write_price = 0;
        assert!(has_required_counts(
            &free_of_cache,
            ReportedCounts {
                input: true,
                output: true,
                cache_read: false,
                cache_write: false
            }
        ));
        assert!(!has_required_counts(
            &free_of_cache,
            ReportedCounts {
                input: false,
                output: true,
                cache_read: true,
                cache_write: true
            }
        ));
    }

    #[test]
    fn reasoning_tokens_are_never_priced_separately() {
        let billed = SettlementTokens {
            input: 1000,
            output: 1000,
            cache_read: 0,
            cache_write: 0,
            reasoning: 0,
        };
        let mut with_reasoning = billed;
        with_reasoning.reasoning = 900_000;
        assert_eq!(
            amount_microdollars(&price(), billed).unwrap(),
            amount_microdollars(&price(), with_reasoning).unwrap()
        );
    }

    #[test]
    fn a_free_path_always_amounts_to_zero() {
        let mut price = price();
        price.free = true;
        price.input_price = 0;
        price.output_price = 0;
        price.cache_read_price = 0;
        price.cache_write_price = 0;
        assert_eq!(
            amount_microdollars(
                &price,
                SettlementTokens {
                    input: i64::MAX,
                    output: i64::MAX,
                    cache_read: i64::MAX,
                    cache_write: i64::MAX,
                    reasoning: i64::MAX,
                }
            )
            .unwrap(),
            0
        );
    }

    #[test]
    fn negative_counts_are_rejected() {
        let mut tokens = SettlementTokens {
            input: 1,
            output: 1,
            cache_read: 0,
            cache_write: 0,
            reasoning: 0,
        };
        for mutate in [
            (|tokens: &mut SettlementTokens| tokens.input = -1) as fn(&mut SettlementTokens),
            |tokens: &mut SettlementTokens| tokens.output = -1,
            |tokens: &mut SettlementTokens| tokens.cache_read = -1,
            |tokens: &mut SettlementTokens| tokens.cache_write = -1,
            |tokens: &mut SettlementTokens| tokens.reasoning = -1,
        ] {
            let mut candidate = tokens;
            mutate(&mut candidate);
            assert!(matches!(
                amount_microdollars(&price(), candidate),
                Err(BillingError::AmountOverflow)
            ));
        }
        tokens.input = 0;
        assert!(amount_microdollars(&price(), tokens).is_ok());
    }

    #[test]
    fn an_amount_outside_i64_is_an_error_not_a_wrapped_value() {
        assert!(matches!(
            amount_microdollars(
                &price(),
                SettlementTokens {
                    input: i64::MAX,
                    output: i64::MAX,
                    cache_read: i64::MAX,
                    cache_write: i64::MAX,
                    reasoning: 0,
                }
            ),
            Err(BillingError::AmountOverflow)
        ));
    }
}
