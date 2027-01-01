"""Guard the public model fact publication and provenance corrective (M067).

The nine published fact keys, five fact classes, and one-sentence meanings
stay unchanged. An operator display name reaches every public label under one
shared precedence (routing-policy overlay > stored override > configured
override > catalog) with the existing operator-declaration class. Every fact
that carries a source renders it escaped. Effective limit provenance names
the supplier after parsing, minimum merge, and operator overrides. The console
facts form is reachable and prefilled for an existing catalog model without a
canonical row, and its copy states truthfully what is public and what blank,
hiding, and publication mean.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
FACTS = RUST_SRC / "public_model_facts.rs"
CATALOG_CACHE = RUST_SRC / "catalog" / "cache.rs"
PUBLIC_SITE = RUST_SRC / "server" / "public_site.rs"
PUBLIC_READ_MODELS = RUST_SRC / "db" / "domains" / "public_read_models.rs"
OPERATOR_DB = RUST_SRC / "db" / "domains" / "operator.rs"
DASHBOARD_ROUTES = RUST_SRC / "server" / "dashboard" / "routes.rs"
DASHBOARD_MODELS = RUST_SRC / "server" / "dashboard" / "render" / "models.rs"

EXPECTED_DEFINITIONS = [
    ("display_name", "The name this instance shows for the model."),
    ("author", "The author the operator declared for this model."),
    ("context", "The largest context the model accepts, in tokens."),
    ("input_limit", "The largest input the model accepts, in tokens."),
    ("output", "The most tokens the model may return in one answer."),
    ("inputs", "The input kinds this instance knows the model accepts."),
    ("first_seen", "When this instance first saw the model in its catalog."),
    ("price", "The published price per million tokens for this model."),
    (
        "benchmarks",
        "Benchmark scores published by a third party, with its attribution and age.",
    ),
]

EXPECTED_CLASSES = [
    "InstanceMeasurement",
    "OperatorDeclaration",
    "UpstreamCatalog",
    "OperatorAuthorMap",
    "ThirdPartyClaim",
]

FORM_COPY = [
    (
        "The display name is published on the model's public page only while "
        "the model is in the published offering; a routing-policy metadata "
        "overlay takes precedence over a stored or configured name."
    ),
    (
        "Family, license, and operator note are console and CLI metadata, "
        "not public fact-sheet keys."
    ),
    "A blank field leaves its existing value unchanged.",
    (
        "Benchmark visibility hides every benchmark source for this model "
        "while its rows stay stored; choose Published or pass --hidden false "
        "on the command line to publish them again."
    ),
    (
        "A fact this instance does not hold reads as unknown, which is not "
        "the same as a zero."
    ),
    "Publication grants no access.",
]


def _region(source: str, start: str, end: str) -> str:
    start_index = source.find(start)
    assert start_index >= 0, f"missing Rust source anchor: {start}"
    end_index = source.find(end, start_index + len(start))
    assert end_index >= 0, f"missing Rust source anchor after {start}: {end}"
    return source[start_index:end_index]


def test_the_nine_fact_keys_and_five_classes_stay_unchanged() -> None:
    """The corrective adds no fact key, no class, and no definition change."""
    facts = FACTS.read_text(encoding="utf-8")
    assert "pub const FACT_DEFINITIONS: [FactDefinition; 9]" in facts
    definitions = _region(
        facts,
        "pub const FACT_DEFINITIONS:",
        "/// The definition for one fact key",
    )
    entries = re.findall(
        r'key:\s*"([^"]+)",\s*\n\s*definition:\s*"([^"]+)",', definitions
    )
    assert entries == EXPECTED_DEFINITIONS, "the nine fact keys and meanings are pinned"
    classes = _region(facts, "pub enum FactClass {", "impl FactClass {")
    variants = re.findall(r"^\s{4}([A-Z][A-Za-z]+),$", classes, re.MULTILINE)
    assert variants == EXPECTED_CLASSES, "the five fact classes are pinned"


def test_display_name_precedence_is_shared_and_uses_the_existing_class() -> None:
    """Both projections share one precedence and one operator class."""
    facts = FACTS.read_text(encoding="utf-8")
    input_struct = _region(
        facts,
        "pub struct ModelFactInput<'a> {",
        "/// The published facts for one model, in a fixed order.",
    )
    for field in ("display_name", "stored_display_name", "configured_display_name"):
        assert f"pub {field}: Option<&'a str>" in input_struct, (
            f"ModelFactInput must carry {field}"
        )

    resolver = _region(
        facts,
        "pub fn resolve_display_name<'a>(",
        "/// The compact line the directory renders",
    )
    order = [
        resolver.index("present(overlay)"),
        resolver.index("present(stored_override)"),
        resolver.index("present(configured_override)"),
        resolver.index("present(catalog)"),
    ]
    assert order == sorted(order), (
        "precedence is overlay > stored override > configured override > catalog"
    )
    assert resolver.count("operator_declared: true") == 3, (
        "every operator tier uses the existing operator-declaration class"
    )
    assert resolver.count("operator_declared: false") == 2, (
        "the catalog tier and an absent name are not operator declarations"
    )

    model_facts_body = _region(
        facts,
        "pub fn model_facts(",
        "/// Format the durable catalog's Unix-seconds timestamp",
    )
    line_body = _region(
        facts,
        "pub fn model_fact_line(",
        "/// Which limit figure a fact reads.",
    )
    for name, body in (
        ("model_facts", model_facts_body),
        ("model_fact_line", line_body),
    ):
        assert "resolve_display_name(" in body, f"{name} must use the shared resolver"
        for argument in (
            "stored_display_name",
            "configured_display_name",
            "input.display_name",
        ):
            assert argument in body, f"{name} must pass {argument}"
    assert "if display_name.operator_declared {" in model_facts_body
    assert "FactClass::OperatorDeclaration" in model_facts_body
    assert "FactClass::UpstreamCatalog" in model_facts_body


def test_public_projection_wires_both_operator_display_name_sources() -> None:
    """Published names come from both operator stores, bounded by the offering."""
    site = PUBLIC_SITE.read_text(encoding="utf-8")
    published_struct = _region(
        site, "struct PublishedModels {", "impl PublishedModels {"
    )
    for field in ("stored_display_names", "configured_display_names"):
        assert f"{field}: BTreeMap<String, String>" in published_struct, (
            f"PublishedModels must carry {field}"
        )

    fact_input = _region(
        site, "fn fact_input<", "/// The published facts for one model."
    )
    assert "stored_display_name: self.stored_display_names.get(model_id)" in fact_input
    assert (
        "self\n"
        "                .configured_display_names\n"
        "                .get(model_id)"
    ) in fact_input

    display_name = _region(
        site,
        "fn display_name(&self, model_id: &str) -> String {",
        "/// Fold the offering",
    )
    assert "!self.is_published(model_id)" in display_name, (
        "an unpublished identifier is never reflected through an operator name"
    )
    assert "self.fact_line(model_id).display_name" in display_name
    assert "name.trim().is_empty()" in display_name

    configured = _region(
        site,
        "fn configured_display_names(",
        "/// The benchmark group of one model",
    )
    assert "for model_id in published_model_ids" in configured, (
        "configured display names are bounded by the published offering"
    )
    assert re.search(r"model_info\s*\.overrides\s*\.get\(model_id\)", configured)
    assert ".display_name.as_deref()" in configured
    assert "str::trim" in configured and "!name.is_empty()" in configured
    assert "models" not in configured, (
        "the configured map never synthesizes a name from the catalog"
    )

    published_models = _region(
        site,
        "async fn published_models(",
        "/// One authorized model's public label and link path.",
    )
    assert (
        "let stored_display_names = inputs.stored_display_names.unwrap_or_default();"
        in published_models
    )
    assert (
        "configured_display_names(&config.model_info, &offering.published_model_ids)"
        in published_models
    )
    assert "stored_display_names," in published_models
    assert "configured_display_names," in published_models

    member = _region(
        site,
        "pub(in crate::server) async fn published_member_models(",
        "/// Parse the catalog's JSON only for the rows a rendered page reads.",
    )
    assert "inputs.stored_display_names.unwrap_or_default()" in member, (
        "the member surface reuses the stored operator display-name read"
    )
    assert (
        "configured_display_names(&config.model_info, &offering.published_model_ids)"
        in member
    )
    assert "published.display_name(model_id)" in member, (
        "the member surface reuses the shared published label"
    )


def test_stored_display_name_read_stays_bounded_inside_the_single_acquisition() -> None:
    """The stored-name read joins the existing acquisition with no fan-out."""
    read_models = PUBLIC_READ_MODELS.read_text(encoding="utf-8")
    inputs = _region(
        read_models,
        "pub(crate) async fn published_page_inputs(",
        "\nfn read_benchmarks(",
    )
    assert inputs.count(".sql_call(") == 1, (
        "the published set still takes one gate acquisition"
    )
    order = [
        inputs.index("read_declared_on_connection(connection)"),
        inputs.index("read_models_on_connection(connection)"),
        inputs.index("read_public_rates_on_connection(connection)"),
        inputs.index("read_stored_display_names_on_connection("),
        inputs.index("read_benchmarks(connection"),
    ]
    assert order == sorted(order), (
        "the stored display-name read sits inside the acquisition before benchmarks"
    )
    assert "&offering.published_model_ids" in inputs, (
        "the stored-name query is bounded by the published offering"
    )
    assert "stored_display_names," in inputs
    assert "pub stored_display_names: Option<BTreeMap<String, String>>" in read_models

    stored = _region(
        read_models,
        "fn read_stored_display_names_on_connection(",
        "fn read_benchmarks(",
    )
    assert "if model_ids.is_empty()" in stored
    assert "Some(BTreeMap::new())" in stored
    assert "PUBLIC_MODEL_DISPLAY_NAMES_SQL" in stored
    assert "model_id_query(" in stored
    assert "query_map(params_from_iter(model_ids.iter())" in stored
    assert ".query_row(" not in stored and ".execute(" not in stored, (
        "the stored-name read is one bounded query, not per-model queries"
    )
    assert (
        '"SELECT model_id, display_name FROM model_info_overrides '
        'WHERE display_name IS NOT NULL AND model_id IN"' in read_models
    )

    benchmarks = _region(read_models, "fn read_benchmarks(", "\n}\n")
    assert (
        "PublishedRead::Directory | PublishedRead::Sitemap => return None" in benchmarks
    ), "directory and sitemap reads still skip benchmark rows"


def test_public_surface_renders_escaped_fact_source_and_resolved_labels() -> None:
    """A source is visible and escaped, and every label uses the shared name."""
    site = PUBLIC_SITE.read_text(encoding="utf-8")
    facts = _region(
        site,
        "fn render_model_facts(",
        "/// The third-party benchmark rows of one model.",
    )
    assert re.search(r"fact\s*\.source", facts)
    assert "str::trim" in facts and "filter(|source| !source.is_empty())" in facts
    assert 'class="site-note"' in facts and "Source: {}" in facts
    assert "html_escape(source)" in facts, "a source string is escaped before markup"
    assert "html_escape(fact.definition())," in facts
    assert "source," in facts

    model_stamp = _region(
        site,
        "fn stamp_model(",
        "/// Fold the pair a comparison renders",
    )
    assert '"fact.source"' in model_stamp and "fact.source" in model_stamp

    comparison_stamp = _region(
        site,
        "fn stamp_comparison(",
        "/// The configured operator display names for the published offering.",
    )
    for key in (
        "comparison.option_label",
        "comparison.model_label",
        "comparison.benchmark_model",
    ):
        assert f'"{key}"' in comparison_stamp, (
            f"the comparison validator must fold {key}"
        )
    assert "self.display_name(model_id)" in comparison_stamp

    options = _region(
        site,
        "fn comparison_options(",
        "/// The facts of two compared models, side by side.",
    )
    assert "html_escape(percent_encode(model_id))" in options, (
        "the selector value stays the raw encoded identifier"
    )
    assert "html_escape(published.display_name(model_id))" in options, (
        "the selector text uses the resolved display name"
    )

    facts_table = _region(
        site,
        "fn render_comparison_facts(",
        "/// The fact rows of two models, side by side.",
    )
    assert "first_label: &str" in facts_table and "second_label: &str" in facts_table
    assert "html_escape(first_label)" in facts_table
    assert "html_escape(second_label)" in facts_table
    assert '<th scope="col">{}</th><th scope="col">{}</th>' in facts_table

    comparison_benchmarks = _region(
        site,
        "fn render_comparison_benchmarks(",
        "fn render_model_daily_traffic(",
    )
    assert (
        "hidden.push(published.display_name(&group.model_id))" in comparison_benchmarks
    )
    assert (
        "html_escape(published.display_name(&group.model_id))" in comparison_benchmarks
    )

    comparison = _region(
        site,
        "fn render_model_comparison(",
        "/// The comparison control: two bounded selects",
    )
    assert "let first_label = published.display_name(first);" in comparison
    assert "let second_label = published.display_name(second);" in comparison
    assert "render_comparison_facts(&first_label, &second_label" in comparison

    model_page = _region(
        site, "fn render_model_page(", "/// The head of one model's page."
    )
    assert 'let display_name = published_fact(&facts, "display_name");' in model_page
    assert (
        "let title_name = if display_name == crate::public_model_facts::UNKNOWN"
        in model_page
    )
    assert 'let title = format!("{title_name} — model statistics");' in model_page


def test_limit_provenance_is_truthful_through_parse_merge_and_override() -> None:
    """Parsed, merged, and overridden limits name the supplier they chose."""
    cache = CATALOG_CACHE.read_text(encoding="utf-8")
    parse_limits = _region(cache, "fn parse_limits(", "fn parse_positive_u64(")
    assert (
        'Some(value) => (Some(value), "upstream_metadata".to_owned())' in parse_limits
    )
    assert 'None => (None, "unknown".to_owned())' in parse_limits
    assert '"conservative"' not in parse_limits, (
        "a parsed catalog value is never labelled conservative"
    )

    effective = _region(
        cache, "pub fn get_effective_limits(", "pub fn get_provider_capabilities("
    )
    assert (
        "rows.sort_by(|left, right| left.provider_id.cmp(&right.provider_id));"
        in effective
    ), "provider rows are sorted so equal minimum ties are deterministic"
    assert effective.count("merged_limit_minimum(&rows,") == 3
    assert '"conservative"' not in effective, (
        "the merged minimum carries the chosen row's source, not a blanket conservative"
    )
    assert "self.apply_overrides(&merged, model_id, None)" in effective

    merge = _region(cache, "fn merged_limit_minimum<", "fn parse_limits(")
    assert "value < best" in merge, "ties keep the first sorted provider"
    assert 'None => (None, "unknown".to_owned())' in merge
    assert '"conservative"' not in merge

    overrides = _region(cache, "fn apply_overrides(", "fn required_id(")
    for field in ("context_source", "input_source", "output_source"):
        assert f"result.{field} =" in overrides, f"apply_overrides must set {field}"
    assert overrides.count('"provider_override"') >= 3
    assert overrides.count('"global_override"') >= 3

    facts = FACTS.read_text(encoding="utf-8")
    limit_source = _region(
        facts, "fn limit_source(", "/// One limit figure as a published fact."
    )
    assert 'return Some("operator".to_owned());' in limit_source
    assert 'return Some("unknown".to_owned());' in limit_source
    assert (
        'Some("static_config" | "global_override" | "provider_override" | "operator")'
        in limit_source
    )
    assert (
        'Some("upstream_metadata" | "provider_catalog" | "conservative" | "catalog")'
        in limit_source
    )
    assert '_ => Some("unknown".to_owned()),' in limit_source

    limit_fact = _region(
        facts, "fn limit_fact(", "/// The input kinds the catalog holds for one model."
    )
    assert 'limit_source(input, figure).as_deref() == Some("operator")' in limit_fact
    assert "FactClass::OperatorDeclaration" in limit_fact
    assert "FactClass::UpstreamCatalog" in limit_fact


def test_console_facts_form_is_reachable_prefilled_and_truthful() -> None:
    """A known catalog model without a canonical row reaches the admin form."""
    models = DASHBOARD_MODELS.read_text(encoding="utf-8")
    for sentence in FORM_COPY:
        assert sentence in models, f"the form copy must state: {sentence}"
    assert "These facts are published on the model's public page" not in models, (
        "the old blanket publication claim must not remain"
    )
    assert 'action="/admin/models/facts"' in models
    for field in ("family", "license", "display_name", "operator_note"):
        assert f'name="{field}"' in models
    assert '<option value="">Unchanged</option>' in models
    assert '<option value="1">Hidden</option>' in models
    assert '<option value="0">Published</option>' in models
    for escaped in (
        "html_escape(csrf)",
        "html_escape(model_id)",
        "html_escape(&family)",
        "html_escape(&license)",
        "html_escape(&display_name)",
        "html_escape(&operator_note)",
    ):
        assert escaped in models, f"the form must escape {escaped}"

    detail = _region(
        models,
        "pub(in crate::server::dashboard) fn render_model_detail(",
        "/// The console's form for the facts an operator supplies",
    )
    assert "model_info_missing_detail_message(catalog_model_known, lifecycle)" in detail
    assert "render_model_observations(observations)" in detail
    assert "if catalog_model_known && let Some((csrf, draft)) = facts_form" in detail, (
        "the form is offered only for a known catalog model and an admin draft"
    )
    assert "render_model_facts_form(model_id, draft, csrf)" in detail

    routes = DASHBOARD_ROUTES.read_text(encoding="utf-8")
    model_detail = _region(
        routes,
        "pub(in crate::server) async fn model_detail_page(",
        "pub(in crate::server) async fn latency_page(",
    )
    assert "if model_info.is_none()" in model_detail
    assert (
        "crate::operations::operator::catalog_model_exists(&state.database, model_id)"
        in model_detail
    )
    assert "super::admin::admin_only(session).then(" in model_detail, (
        "only an administrator receives the facts form"
    )
    assert "ModelFactsDraft::from_canonical(info)" in model_detail
    assert (
        "crate::operations::operator::show_model_info_override_facts(" in model_detail
    )
    assert "license: String::new()," in model_detail, (
        "a catalog model without a canonical row prefills no license value"
    )
    assert "(Some(_), None) if catalog_model_known" in model_detail
    assert "_ => None," in model_detail

    operator_db = OPERATOR_DB.read_text(encoding="utf-8")
    override_read = _region(
        operator_db,
        "pub(crate) async fn show_model_info_override_facts(",
        "/// Return newest bounded, metadata-only observations",
    )
    assert (
        '"SELECT family, display_name, notes FROM model_info_overrides '
        'WHERE lower(model_id)=lower(?1) LIMIT 1"' in override_read
    ), "the draft reads only the stored override row"
    assert "FROM models" not in override_read and "JOIN models" not in override_read, (
        "the draft never synthesizes a value from the catalog"
    )
