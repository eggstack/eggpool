//! Public model fact sheet and its provenance (public deployment M048).
//!
//! One projection answers, for a published model, the facts a reader needs in
//! order to compare it: its display name, its author, its context and output
//! limits with the source of each, the inputs it accepts, when this instance
//! first saw it, its published price per million tokens, and its benchmark
//! rows when the store holds any.
//!
//! Every published fact names its class, and a fact this instance does not
//! hold is published as unknown rather than as zero or as an omission. No
//! fact is averaged or merged across classes: a third party's benchmark score
//! is never combined with this instance's traffic figure.
//!
//! The module is pure. The caller assembles the inputs from the existing
//! snapshots and projections — the catalog identity, the operator overlay,
//! the durable row, the rate projection, the bounded benchmark read — and
//! this module decides what is published, what each fact means, and how an
//! unknown reads. It performs no I/O and owns no state.

use crate::catalog::{EffectiveModelLimits, ModelCapabilities};
use crate::db::routing_policy::MetadataOverride;
use crate::public_site_content::PublicRate;
use crate::public_stats::PublicBenchmark;

/// The input-modality key used by the operator metadata projection.
///
/// Raw provider catalog rows use `modalities`; the reader accepts both shapes.
pub const INPUT_MODALITIES_KEY: &str = "input_modalities";

/// The published text for a fact this instance does not hold.
pub const UNKNOWN: &str = "Unknown";

/// The published text for a model this instance does not price.
pub const NOT_PRICED: &str = "Not priced";

/// The class of a published fact.
///
/// The class is what tells a reader whether a figure is this instance's own
/// measurement, an operator decision, an upstream catalog fact, an operator
/// declaration, or a third party's claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactClass {
    /// A figure this instance measured from its own traffic.
    InstanceMeasurement,
    /// A fact the operator declared.
    OperatorDeclaration,
    /// A fact the upstream catalog supplies.
    UpstreamCatalog,
    /// A fact the operator's author map supplies.
    OperatorAuthorMap,
    /// A claim a third party published.
    ThirdPartyClaim,
}

impl FactClass {
    /// The published label for this class.
    pub const fn label(self) -> &'static str {
        match self {
            Self::InstanceMeasurement => "This instance's measurement",
            Self::OperatorDeclaration => "The operator's declaration",
            Self::UpstreamCatalog => "The upstream catalog",
            Self::OperatorAuthorMap => "The operator's author map",
            Self::ThirdPartyClaim => "A third party's claim",
        }
    }
}

/// One published definition: a stable key and its one-sentence meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FactDefinition {
    /// The stable fact key the definition belongs to.
    pub key: &'static str,
    /// The one-sentence definition.
    pub definition: &'static str,
}

/// Every published fact's definition.
///
/// A page and the comparison state the same contract for the same fact, so
/// the definitions live here once. Each entry is exactly one sentence.
pub const FACT_DEFINITIONS: [FactDefinition; 9] = [
    FactDefinition {
        key: "display_name",
        definition: "The name this instance shows for the model.",
    },
    FactDefinition {
        key: "author",
        definition: "The author the operator declared for this model.",
    },
    FactDefinition {
        key: "context",
        definition: "The largest context the model accepts, in tokens.",
    },
    FactDefinition {
        key: "input_limit",
        definition: "The largest input the model accepts, in tokens.",
    },
    FactDefinition {
        key: "output",
        definition: "The most tokens the model may return in one answer.",
    },
    FactDefinition {
        key: "inputs",
        definition: "The input kinds this instance knows the model accepts.",
    },
    FactDefinition {
        key: "first_seen",
        definition: "When this instance first saw the model in its catalog.",
    },
    FactDefinition {
        key: "price",
        definition: "The published price per million tokens for this model.",
    },
    FactDefinition {
        key: "benchmarks",
        definition: "Benchmark scores published by a third party, with its attribution and age.",
    },
];

/// The definition for one fact key, when there is one.
pub fn definition_for(key: &str) -> Option<&'static str> {
    FACT_DEFINITIONS
        .iter()
        .find(|definition| definition.key == key)
        .map(|definition| definition.definition)
}

/// One published fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    /// The stable fact key.
    pub key: &'static str,
    /// The published label for the fact.
    pub label: &'static str,
    /// The class the fact belongs to.
    pub class: FactClass,
    /// The published value.
    pub value: String,
    /// Whether the instance holds the fact. An unknown fact is never zero.
    pub known: bool,
    /// The source label of a figure, when the fact carries one.
    pub source: Option<String>,
}

impl Fact {
    /// The one-sentence definition of this fact.
    pub fn definition(&self) -> &'static str {
        definition_for(self.key).unwrap_or("")
    }
}

/// The display name one published model renders, and whether the operator declared it.
///
/// A selected operator name uses the existing operator-declaration class; a
/// catalog name stays an upstream catalog fact; an absent name stays absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayNameSelection<'a> {
    /// The selected trimmed name, when one is present.
    pub name: Option<&'a str>,
    /// Whether the selected name is an operator declaration.
    pub operator_declared: bool,
}

/// Resolve one model's published display name under the documented precedence.
///
/// The routing-policy metadata overlay wins over the stored
/// `model_info_overrides.display_name`, which wins over the configured
/// `[model_info.overrides].display_name`, which wins over the catalog row. A
/// blank or whitespace-only value is absent and never hides a later source.
pub fn resolve_display_name<'a>(
    overlay: Option<&'a str>,
    stored_override: Option<&'a str>,
    configured_override: Option<&'a str>,
    catalog: Option<&'a str>,
) -> DisplayNameSelection<'a> {
    fn present(value: Option<&str>) -> Option<&str> {
        value.map(str::trim).filter(|value| !value.is_empty())
    }
    if let Some(name) = present(overlay) {
        return DisplayNameSelection {
            name: Some(name),
            operator_declared: true,
        };
    }
    if let Some(name) = present(stored_override) {
        return DisplayNameSelection {
            name: Some(name),
            operator_declared: true,
        };
    }
    if let Some(name) = present(configured_override) {
        return DisplayNameSelection {
            name: Some(name),
            operator_declared: true,
        };
    }
    match present(catalog) {
        Some(name) => DisplayNameSelection {
            name: Some(name),
            operator_declared: false,
        },
        None => DisplayNameSelection {
            name: None,
            operator_declared: false,
        },
    }
}

/// The compact line the directory renders for one published model.
///
/// The line carries no benchmark row and no detail object, so the directory's
/// read count does not grow with the published set's size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFactLine {
    /// The model identifier.
    pub model_id: String,
    /// The published display name, or the unknown text.
    pub display_name: String,
    /// The published author, or the unknown text.
    pub author: String,
    /// The published context limit, or the unknown text.
    pub context: String,
    /// The published output limit, or the unknown text.
    pub output: String,
    /// The published price summary, or the not-priced text.
    pub price: String,
}

/// Everything one model's fact sheet is built from.
///
/// Every field is optional because every fact may be unknown. The caller
/// supplies what the instance holds; this module decides what is published.
#[derive(Debug, Clone, Default)]
pub struct ModelFactInput<'a> {
    /// The model identifier.
    pub model_id: &'a str,
    /// The display name the catalog row holds.
    pub display_name: Option<&'a str>,
    /// The operator's stored `model_info_overrides.display_name`, when one exists.
    pub stored_display_name: Option<&'a str>,
    /// The operator's configured `[model_info.overrides].display_name`, when one exists.
    pub configured_display_name: Option<&'a str>,
    /// The operator's metadata overlay, when one exists.
    pub overlay: Option<&'a MetadataOverride>,
    /// The catalog's effective limits, when the catalog knows the model.
    pub limits: Option<&'a EffectiveModelLimits>,
    /// The catalog's capabilities, when the catalog knows the model.
    pub capabilities: Option<&'a ModelCapabilities>,
    /// The provider's raw row, when the catalog persisted one.
    pub source_metadata: Option<&'a serde_json::Value>,
    /// The operator's author for this model.
    pub author: Option<&'a str>,
    /// The published rate for this model.
    pub rate: Option<&'a PublicRate>,
    /// The third-party benchmark rows for this model.
    pub benchmarks: &'a [PublicBenchmark],
    /// The catalog's Unix-seconds first-seen timestamp, when one exists.
    pub first_seen_at: Option<&'a str>,
    /// The site's currency label, when the operator set one.
    pub currency_label: Option<&'a str>,
}

/// The published facts for one model, in a fixed order.
///
/// The order is the reading order: identity, then the declared facts, then
/// the limits, then the inputs, then the observation, then the price, then
/// the third-party claims.
pub fn model_facts(input: &ModelFactInput<'_>) -> Vec<Fact> {
    let mut facts = Vec::with_capacity(FACT_DEFINITIONS.len());

    let display_name = resolve_display_name(
        input
            .overlay
            .and_then(|overlay| overlay.display_name.as_deref()),
        input.stored_display_name,
        input.configured_display_name,
        input.display_name,
    );
    facts.push(Fact {
        key: "display_name",
        label: "Name",
        class: if display_name.operator_declared {
            FactClass::OperatorDeclaration
        } else {
            FactClass::UpstreamCatalog
        },
        value: display_name
            .name
            .map(str::to_owned)
            .unwrap_or_else(|| UNKNOWN.to_owned()),
        known: display_name.name.is_some(),
        source: None,
    });

    let author = input
        .author
        .map(str::trim)
        .filter(|author| !author.is_empty());
    facts.push(Fact {
        key: "author",
        label: "Author",
        class: FactClass::OperatorAuthorMap,
        value: author
            .map(str::to_owned)
            .unwrap_or_else(|| UNKNOWN.to_owned()),
        known: author.is_some(),
        source: None,
    });

    let context = limit_fact(input, LimitFigure::Context);
    facts.push(context);

    let input_limit = limit_fact(input, LimitFigure::Input);
    facts.push(input_limit);

    let output = limit_fact(input, LimitFigure::Output);
    facts.push(output);

    let inputs = input_kinds(input);
    facts.push(Fact {
        key: "inputs",
        label: "Inputs",
        class: FactClass::UpstreamCatalog,
        value: inputs.0,
        known: inputs.1,
        source: None,
    });

    let first_seen = input.first_seen_at.and_then(format_first_seen);
    let first_seen_known = first_seen.is_some();
    facts.push(Fact {
        key: "first_seen",
        label: "First seen here",
        class: FactClass::UpstreamCatalog,
        value: first_seen.unwrap_or_else(|| UNKNOWN.to_owned()),
        known: first_seen_known,
        source: None,
    });

    let price = price_fact(input);
    facts.push(Fact {
        key: "price",
        label: "Price",
        class: FactClass::OperatorDeclaration,
        value: price.0,
        known: price.1,
        source: None,
    });

    facts.push(Fact {
        key: "benchmarks",
        label: "Benchmarks",
        class: FactClass::ThirdPartyClaim,
        value: benchmark_summary(input.benchmarks),
        known: !input.benchmarks.is_empty(),
        source: None,
    });

    facts
}

/// Format the durable catalog's Unix-seconds timestamp as a UTC calendar date.
fn format_first_seen(value: &str) -> Option<String> {
    let seconds = value.trim().parse::<i64>().ok()?;
    let days = seconds.div_euclid(86_400);
    let shifted_days = days + 719_468;
    let era = (if shifted_days >= 0 {
        shifted_days
    } else {
        shifted_days - 146_096
    }) / 146_097;
    let day_of_era = shifted_days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += if month <= 2 { 1 } else { 0 };
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

/// The compact line for one published model.
pub fn model_fact_line(input: &ModelFactInput<'_>) -> ModelFactLine {
    let display_name = resolve_display_name(
        input
            .overlay
            .and_then(|overlay| overlay.display_name.as_deref()),
        input.stored_display_name,
        input.configured_display_name,
        input.display_name,
    )
    .name
    .map(str::to_owned)
    .unwrap_or_else(|| UNKNOWN.to_owned());
    let author = input
        .author
        .map(str::trim)
        .filter(|author| !author.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| UNKNOWN.to_owned());
    let context = limit_value(input, LimitFigure::Context);
    let output = limit_value(input, LimitFigure::Output);
    let price = price_fact(input);
    ModelFactLine {
        model_id: input.model_id.to_owned(),
        display_name,
        author,
        context,
        output,
        price: price.0,
    }
}

/// Which limit figure a fact reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LimitFigure {
    /// The largest context the model accepts.
    Context,
    /// The largest input the model accepts.
    Input,
    /// The most tokens the model may return.
    Output,
}

impl LimitFigure {
    const fn key(self) -> &'static str {
        match self {
            Self::Context => "context",
            Self::Input => "input_limit",
            Self::Output => "output",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Context => "Context",
            Self::Input => "Input limit",
            Self::Output => "Output",
        }
    }
}

/// The effective value of one limit figure.
///
/// The operator overlay wins over the catalog's effective limit; an absent
/// figure is unknown, never zero.
fn limit_value(input: &ModelFactInput<'_>, figure: LimitFigure) -> String {
    let overlay_value = match figure {
        LimitFigure::Context => input.overlay.and_then(|overlay| overlay.context_tokens),
        LimitFigure::Input => input.overlay.and_then(|overlay| overlay.input_tokens),
        LimitFigure::Output => input.overlay.and_then(|overlay| overlay.output_tokens),
    };
    if let Some(value) = overlay_value {
        return format_tokens(value);
    }
    let limits = input.limits;
    let value = match figure {
        LimitFigure::Context => limits.and_then(|limits| limits.context_tokens),
        LimitFigure::Input => limits.and_then(|limits| limits.input_tokens),
        LimitFigure::Output => limits.and_then(|limits| limits.output_tokens),
    };
    match value {
        Some(value) => format_tokens(value),
        None => UNKNOWN.to_owned(),
    }
}

/// The source label of one limit figure.
///
/// An operator-declared source reads as the operator, a provider-derived
/// source reads as the catalog, and an unknown source reads as unknown.
fn limit_source(input: &ModelFactInput<'_>, figure: LimitFigure) -> Option<String> {
    let overlay_value = match figure {
        LimitFigure::Context => input.overlay.and_then(|overlay| overlay.context_tokens),
        LimitFigure::Input => input.overlay.and_then(|overlay| overlay.input_tokens),
        LimitFigure::Output => input.overlay.and_then(|overlay| overlay.output_tokens),
    };
    if overlay_value.is_some() {
        return Some("operator".to_owned());
    }
    let value = match figure {
        LimitFigure::Context => input.limits.and_then(|limits| limits.context_tokens),
        LimitFigure::Input => input.limits.and_then(|limits| limits.input_tokens),
        LimitFigure::Output => input.limits.and_then(|limits| limits.output_tokens),
    };
    if value.is_none() {
        return Some("unknown".to_owned());
    }
    let source = match figure {
        LimitFigure::Context => input.limits.map(|limits| limits.context_source.as_str()),
        LimitFigure::Input => input.limits.map(|limits| limits.input_source.as_str()),
        LimitFigure::Output => input.limits.map(|limits| limits.output_source.as_str()),
    };
    match source {
        Some("static_config" | "global_override" | "provider_override" | "operator") => {
            Some("operator".to_owned())
        }
        Some("upstream_metadata" | "provider_catalog" | "conservative" | "catalog") => {
            Some("catalog".to_owned())
        }
        _ => Some("unknown".to_owned()),
    }
}

/// One limit figure as a published fact.
fn limit_fact(input: &ModelFactInput<'_>, figure: LimitFigure) -> Fact {
    let value = limit_value(input, figure);
    let known = value != UNKNOWN;
    Fact {
        key: figure.key(),
        label: figure.label(),
        class: if limit_source(input, figure).as_deref() == Some("operator") {
            FactClass::OperatorDeclaration
        } else {
            FactClass::UpstreamCatalog
        },
        value,
        known,
        source: limit_source(input, figure),
    }
}

/// The input kinds the catalog holds for one model.
///
/// Only what the catalog holds is published: vision support as an image
/// input, tool support as a tool input, and a provider-supplied input
/// modality list when the raw row carries one. Nothing is inferred from a
/// model name.
fn input_kinds(input: &ModelFactInput<'_>) -> (String, bool) {
    let mut kinds: Vec<String> = Vec::new();
    if let Some(list) = provider_input_modalities(input.source_metadata) {
        for modality in list {
            let modality = modality.trim().to_owned();
            if !modality.is_empty() && !kinds.contains(&modality) {
                kinds.push(modality);
            }
        }
    }
    if let Some(capabilities) = input.capabilities {
        if capabilities.supports_vision == Some(true) && !kinds.iter().any(|kind| kind == "image") {
            kinds.push("image".to_owned());
        }
        if capabilities.supports_tools == Some(true) && !kinds.iter().any(|kind| kind == "tool") {
            kinds.push("tool".to_owned());
        }
    }
    if kinds.is_empty() {
        (UNKNOWN.to_owned(), false)
    } else {
        (kinds.join(", "), true)
    }
}

/// The provider's input modality list from the persisted raw row.
///
/// Catalog rows use `modalities`; `input_modalities` remains accepted for
/// rows written by the operator's metadata projection.
fn provider_input_modalities(source_metadata: Option<&serde_json::Value>) -> Option<Vec<String>> {
    let metadata = source_metadata?;
    let list = metadata
        .get("modalities")
        .or_else(|| metadata.get(INPUT_MODALITIES_KEY))?
        .as_array()?;
    Some(
        list.iter()
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect(),
    )
}

/// The published price summary for one model.
///
/// A model with no rate is not priced, which is distinct from a model whose
/// rate is zero: the zero case carries the free flag.
fn price_fact(input: &ModelFactInput<'_>) -> (String, bool) {
    let Some(rate) = input.rate.filter(|rate| rate.model_id == input.model_id) else {
        return (NOT_PRICED.to_owned(), false);
    };
    let currency = input
        .currency_label
        .map(str::trim)
        .filter(|label| !label.is_empty());
    let unit = match currency {
        Some(label) => format!("{label} per million tokens"),
        None => "per million tokens".to_owned(),
    };
    let mut summary = format!(
        "input {} / output {} / cache read {} / cache write {} {unit}",
        decimal_microdollars(rate.input_price),
        decimal_microdollars(rate.output_price),
        decimal_microdollars(rate.cache_read_price),
        decimal_microdollars(rate.cache_write_price)
    );
    if rate.free {
        summary.push_str(" (free)");
    }
    if rate.upper_bound {
        summary.push_str(" (upper bound)");
    }
    (summary, true)
}

/// The published benchmark summary for one model.
///
/// Every row keeps its attribution and its observation age; a third party's
/// claim stays a third party's claim.
fn benchmark_summary(benchmarks: &[PublicBenchmark]) -> String {
    if benchmarks.is_empty() {
        return UNKNOWN.to_owned();
    }
    benchmarks
        .iter()
        .map(|benchmark| {
            format!(
                "{} {} ({}, {})",
                benchmark.name, benchmark.score, benchmark.source, benchmark.observed_age
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// A token count in the compact published form.
pub fn format_tokens(value: u64) -> String {
    if value >= 1_000_000 {
        format!("{}M", value / 1_000_000)
    } else if value >= 1_000 {
        format!("{}K", value / 1_000)
    } else {
        value.to_string()
    }
}

/// A microdollar amount as a decimal, without a currency symbol.
pub fn decimal_microdollars(microdollars: i64) -> String {
    let negative = microdollars.is_negative();
    let absolute = microdollars.unsigned_abs();
    let whole = absolute / 1_000_000;
    let fraction = absolute % 1_000_000;
    let amount = if fraction == 0 {
        whole.to_string()
    } else {
        let fractional = format!("{fraction:06}");
        format!("{whole}.{}", fractional.trim_end_matches('0'))
    };
    if negative {
        format!("-{amount}")
    } else {
        amount
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public_site_content::PublicRate;

    fn limits(context: Option<u64>, output: Option<u64>, source: &str) -> EffectiveModelLimits {
        EffectiveModelLimits {
            context_tokens: context,
            input_tokens: None,
            output_tokens: output,
            enforce: true,
            context_source: source.to_owned(),
            input_source: source.to_owned(),
            output_source: source.to_owned(),
        }
    }

    #[test]
    fn every_definition_is_one_sentence() {
        for definition in FACT_DEFINITIONS {
            assert!(definition.definition.ends_with('.'), "{definition:?}");
            assert_eq!(
                definition.definition.matches('.').count(),
                1,
                "{definition:?} must be one sentence"
            );
            assert!(!definition.definition.is_empty());
        }
    }

    #[test]
    fn an_absent_fact_reads_unknown_and_not_zero() {
        let input = ModelFactInput {
            model_id: "vendor/model-a",
            ..ModelFactInput::default()
        };
        let facts = model_facts(&input);
        let context = facts
            .iter()
            .find(|fact| fact.key == "context")
            .expect("context");
        assert_eq!(context.value, UNKNOWN);
        assert!(!context.known);
        let author = facts
            .iter()
            .find(|fact| fact.key == "author")
            .expect("author");
        assert_eq!(author.value, UNKNOWN);
        let price = facts
            .iter()
            .find(|fact| fact.key == "price")
            .expect("price");
        assert_eq!(price.value, NOT_PRICED);
    }

    #[test]
    fn the_operator_overlay_wins_over_the_catalog_limit() {
        let overlay = MetadataOverride {
            display_name: Some("Operator name".to_owned()),
            context_tokens: Some(2_000_000),
            input_tokens: None,
            output_tokens: None,
        };
        let input = ModelFactInput {
            model_id: "vendor/model-a",
            display_name: Some("Catalog name"),
            overlay: Some(&overlay),
            limits: Some(&limits(Some(1_000_000), Some(4_000), "conservative")),
            ..ModelFactInput::default()
        };
        let facts = model_facts(&input);
        let context = facts
            .iter()
            .find(|fact| fact.key == "context")
            .expect("context");
        assert_eq!(context.value, "2M");
        assert_eq!(context.source.as_deref(), Some("operator"));
        assert_eq!(context.class, FactClass::OperatorDeclaration);
        let name = facts
            .iter()
            .find(|fact| fact.key == "display_name")
            .expect("name");
        assert_eq!(name.value, "Operator name");
    }

    #[test]
    fn a_catalog_limit_reads_as_the_catalog() {
        let input = ModelFactInput {
            model_id: "vendor/model-a",
            limits: Some(&limits(Some(524_288), Some(64_000), "conservative")),
            ..ModelFactInput::default()
        };
        let facts = model_facts(&input);
        let context = facts
            .iter()
            .find(|fact| fact.key == "context")
            .expect("context");
        assert_eq!(context.value, "524K");
        assert_eq!(context.source.as_deref(), Some("catalog"));
        let output = facts
            .iter()
            .find(|fact| fact.key == "output")
            .expect("output");
        assert_eq!(output.value, "64K");
    }

    #[test]
    fn limit_source_names_preserve_catalog_operator_and_unknown() {
        for (source, expected) in [
            ("static_config", "operator"),
            ("global_override", "operator"),
            ("provider_override", "operator"),
            ("conservative", "catalog"),
            ("upstream_metadata", "catalog"),
            ("unknown", "unknown"),
        ] {
            let input = ModelFactInput {
                model_id: "vendor/model-a",
                limits: Some(&limits(Some(1_000), Some(2_000), source)),
                ..ModelFactInput::default()
            };
            assert_eq!(
                limit_fact(&input, LimitFigure::Context).source.as_deref(),
                Some(expected),
                "{source} maps to {expected}"
            );
        }
    }

    #[test]
    fn first_seen_is_a_utc_date_not_a_release_timestamp() {
        let timestamp = "1700000000";
        let input = ModelFactInput {
            model_id: "vendor/model-a",
            first_seen_at: Some(timestamp),
            ..ModelFactInput::default()
        };
        let first_seen = model_facts(&input)
            .into_iter()
            .find(|fact| fact.key == "first_seen")
            .expect("first-seen fact");
        assert_eq!(first_seen.value, "2023-11-14");
        assert_eq!(first_seen.class, FactClass::UpstreamCatalog);
    }

    #[test]
    fn a_zero_price_is_distinct_from_an_absent_price() {
        let rate = PublicRate {
            model_id: "vendor/model-a".to_owned(),
            input_price: 0,
            output_price: 0,
            cache_read_price: 0,
            cache_write_price: 0,
            free: true,
            upper_bound: false,
        };
        let input = ModelFactInput {
            model_id: "vendor/model-a",
            rate: Some(&rate),
            ..ModelFactInput::default()
        };
        let facts = model_facts(&input);
        let price = facts
            .iter()
            .find(|fact| fact.key == "price")
            .expect("price");
        assert_eq!(
            price.value,
            "input 0 / output 0 / cache read 0 / cache write 0 per million tokens (free)"
        );
        assert!(price.known);
    }

    #[test]
    fn an_upper_bound_price_is_marked() {
        let rate = PublicRate {
            model_id: "vendor/model-a".to_owned(),
            input_price: 150_000,
            output_price: 600_000,
            cache_read_price: 0,
            cache_write_price: 0,
            free: false,
            upper_bound: true,
        };
        let input = ModelFactInput {
            model_id: "vendor/model-a",
            rate: Some(&rate),
            currency_label: Some("USD"),
            ..ModelFactInput::default()
        };
        let facts = model_facts(&input);
        let price = facts
            .iter()
            .find(|fact| fact.key == "price")
            .expect("price");
        assert_eq!(
            price.value,
            "input 0.15 / output 0.6 / cache read 0 / cache write 0 USD per million tokens (upper bound)"
        );
    }

    #[test]
    fn modalities_come_only_from_the_catalog() {
        let capabilities = ModelCapabilities {
            supports_tools: Some(true),
            supports_vision: Some(true),
            thinking: crate::catalog::ThinkingCapability::default(),
        };
        let input = ModelFactInput {
            model_id: "vendor/model-a",
            capabilities: Some(&capabilities),
            ..ModelFactInput::default()
        };
        let facts = model_facts(&input);
        let inputs = facts
            .iter()
            .find(|fact| fact.key == "inputs")
            .expect("inputs");
        assert_eq!(inputs.value, "image, tool");
        assert!(inputs.known);
    }

    #[test]
    fn an_unknown_modality_list_reads_unknown() {
        let input = ModelFactInput {
            model_id: "vendor/model-a",
            ..ModelFactInput::default()
        };
        let facts = model_facts(&input);
        let inputs = facts
            .iter()
            .find(|fact| fact.key == "inputs")
            .expect("inputs");
        assert_eq!(inputs.value, UNKNOWN);
    }

    #[test]
    fn the_compact_line_carries_no_benchmark_fact() {
        let input = ModelFactInput {
            model_id: "vendor/model-a",
            author: Some("Vendor"),
            ..ModelFactInput::default()
        };
        let line = model_fact_line(&input);
        assert_eq!(line.model_id, "vendor/model-a");
        assert_eq!(line.author, "Vendor");
        assert_eq!(line.context, UNKNOWN);
        assert_eq!(line.price, NOT_PRICED);
    }
}
