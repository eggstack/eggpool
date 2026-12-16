"""Guard the public surface's alignment with the reference guide.

The reference guide at `/Users/davidbowman/projects/references/eggpool` shows
a model page and a model-data page whose parts are the parts this surface
publishes: a way back to the index, a display title, a fact strip whose
values lead, a metric strip, and a freshness stamp. These checks keep the
alignment honest, so a later change cannot quietly drop a part of it or
scatter the surface back into isolated cards.

The checks are about the contract between the markup and the stylesheet, not
about a particular figure: the facts themselves are governed by ADR-0036.
"""

from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BRANDING = ROOT / "rust" / "src" / "public_site.rs"
SURFACE = ROOT / "rust" / "src" / "server" / "public_site.rs"


def _rules(css: str) -> list[tuple[list[str], str]]:
    """Every rule in the stylesheet as its selector list and its declarations.

    A rule may group several selectors, and a rule may sit inside a media
    block, so the stylesheet is walked rather than matched line by line.
    """
    rules: list[tuple[list[str], str]] = []
    index = 0
    length = len(css)
    while index < length:
        opening = css.find("{", index)
        if opening == -1:
            break
        selector_text = css[index:opening]
        depth = 1
        cursor = opening + 1
        while cursor < length and depth:
            if css[cursor] == "{":
                depth += 1
            elif css[cursor] == "}":
                depth -= 1
            cursor += 1
        body = css[opening + 1 : cursor - 1]
        if depth == 0:
            if "{" in body:
                rules.extend(_rules(body))
            else:
                parts = [
                    part.strip()
                    for part in selector_text.split(",")
                    if part.strip() and not part.strip().startswith("@")
                ]
                rules.append((parts, body))
        index = cursor
    return rules


def _rule_body(css: str, selector: str) -> str:
    """The declaration block of the rule that names one selector."""
    for parts, body in _rules(css):
        if selector in parts:
            return body
    raise AssertionError(f"the stylesheet must carry a {selector} rule")


def test_the_metric_tiles_read_as_one_connected_strip() -> None:
    """Isolated tiles were four boxes; the reference reads one strip."""
    css = BRANDING.read_text(encoding="utf-8")
    strip = _rule_body(css, ".site-metrics")
    assert "gap:1px" in strip, (
        "the metric strip separates its cells with a hairline, not a gap"
    )
    assert "background:var(--site-border)" in strip, (
        "the hairline between two cells is the rule colour"
    )
    tile = _rule_body(css, ".site-metric")
    # The tile resets its own border rather than omitting the property: the
    # strip's ground draws the hairline between two cells, so a tile that
    # carried a border of its own would double the rule.
    assert "border:0" in tile or "border:none" in tile, (
        "a tile carries no border of its own; the strip draws the rules"
    )


def test_shared_member_and_public_layout_keeps_fields_metrics_links_and_tables() -> (
    None
):
    """M061's shared rules support both surfaces without a second stylesheet."""
    css = BRANDING.read_text(encoding="utf-8")
    metric = _rule_body(css, ".site-metric dd")
    assert "margin:auto 0 0" in metric, "metric values share a bottom baseline"
    mobile = css.split("@media(max-width:40rem){", 1)[1].split(
        "@media(max-width:26rem){", 1
    )[0]
    assert (
        ".site-metrics{display:grid;grid-template-columns:repeat(2,minmax(0,1fr))}"
        in mobile
    )
    assert (
        ".site-metrics:has(>.site-metric:nth-child(11):last-child){display:grid;"
        "grid-template-columns:repeat(4,minmax(0,1fr))}" in css
    ), "an eleven-metric strip wraps without a single-metric row on a desktop width"
    assert ".site-metric:last-child:nth-child(odd){grid-column:1/-1}" in mobile
    for selector in (
        ".site-table-wrap thead tr>:first-child",
        ".site-table-wrap tbody tr>:first-child",
    ):
        sticky = _rule_body(css, selector)
        assert "position:sticky" in sticky and "left:0" in sticky
    assert ".form-field{display:grid" in css
    assert ".form-field input,.form-field select,.form-field textarea{width:100%" in css
    assert ".site-period-field label{white-space:nowrap}" in css
    assert ".site-period-control{grid-template-columns:minmax(0,1fr)}" in mobile
    assert ".site-block-link" in css and "min-height:44px" in _rule_body(
        css, ".site-block-link"
    )
    renderer = SURFACE.read_text(encoding="utf-8")
    comparison = renderer.split("fn render_comparison_control(", 1)[1].split(
        "\n}\n", 1
    )[0]
    assert comparison.count('class="form-field site-period-field"') == 2
    assert (
        "Troubleshooting"
        in renderer.split("let mut product", 1)[1].split("let mut service", 1)[0]
    )
    assert (
        "Troubleshooting"
        not in renderer.split("let legal", 1)[1].split("format!(", 1)[0]
    )


def test_the_pages_lead_with_a_display_title_and_a_way_back() -> None:
    """The reference leads with the title; the model pages also say where
    the reader came from."""
    css = BRANDING.read_text(encoding="utf-8")
    for selector in (".site-page-head", ".site-page-lead", ".site-crumbs"):
        assert _rule_body(css, selector), f"the design system must carry {selector}"
    surface = SURFACE.read_text(encoding="utf-8")
    assert surface.count('class="site-page-head"') >= 5, (
        "the model page, the directory, the comparison, and the statistics "
        "page each lead with a page head"
    )
    assert 'class="site-crumbs"' in surface, (
        "a model page states the way back to the directory"
    )
    assert 'class="site-display"' in surface, (
        "a public page's title is the display size, not a card heading"
    )


def test_the_fact_sheet_leads_with_its_values() -> None:
    """A fact's label is a label and its value is a metric."""
    css = BRANDING.read_text(encoding="utf-8")
    label = _rule_body(css, ".site-fact-table th[scope=row]")
    assert "var(--site-mono)" in label, "a fact label is a label"
    value = _rule_body(css, ".site-fact-table td:nth-child(2)")
    assert "font-weight:700" in value, "a fact value leads its row"
    surface = SURFACE.read_text(encoding="utf-8")
    for class_name in (
        "site-fact-table",
        "site-compare-facts",
        "site-benchmark-table",
        "site-compare-benchmarks",
    ):
        assert class_name in surface, f"the surface must name {class_name}"
        assert class_name in css, f"the stylesheet must carry {class_name}"


def test_an_unknown_fact_reads_as_an_unknown_and_not_as_a_zero() -> None:
    """The reference sets the unknown value apart; the type says so too."""
    css = BRANDING.read_text(encoding="utf-8")
    unknown = _rule_body(css, ".site-unknown")
    assert "font-style:italic" in unknown, (
        "an unknown fact is set apart from a published value"
    )
    surface = SURFACE.read_text(encoding="utf-8")
    assert 'class="site-unknown"' in surface, "the surface must mark an unknown fact"


def test_the_statistics_page_carries_a_freshness_stamp() -> None:
    """The reference dates its figures; this surface dates them too."""
    surface = SURFACE.read_text(encoding="utf-8")
    assert 'class="site-eyebrow"' in surface, (
        "the freshness stamp is the surface's own eyebrow"
    )
    assert "<time datetime=" in surface, (
        "the freshness stamp names the moment in machine-readable form"
    )
    assert "site-freshness" in surface, "the freshness sentence stays beside the stamp"


def test_a_note_reads_at_the_measure_and_not_at_the_card_width() -> None:
    """A card's note is prose, so it keeps the reading measure."""
    css = BRANDING.read_text(encoding="utf-8")
    note = _rule_body(css, ".site-note")
    assert "max-width:var(--site-measure)" in note, (
        "a note is prose and reads at the measure rather than the card width"
    )


def test_the_statistics_and_model_pages_are_flat_sections() -> None:
    """The reference separates its sections with a hairline, not with cards."""
    css = BRANDING.read_text(encoding="utf-8")
    container = _rule_body(css, ".site-sections")
    assert "display:block" in container, "the flat stack is a block of sections"
    section = _rule_body(css, ".site-sections>.site-card")
    assert "background:transparent" in section, (
        "a flat section carries no card surface of its own"
    )
    assert "border:0" in section, "a flat section draws no card border"
    assert "border-top:1px solid var(--site-border)" in section, (
        "the hairline between two sections is the rule colour"
    )
    surface = SURFACE.read_text(encoding="utf-8")
    assert "fn flat_sections(" in surface, (
        "the flat stack is one helper, so every page wraps the same way"
    )
    assert surface.count("flat_sections(") >= 5, (
        "the statistics page, the model page, the directory, and the "
        "comparison carry the flat stack"
    )
    assert 'class="site-sections"' in surface, (
        "the helper emits the container the stylesheet reads"
    )


def test_a_section_head_is_a_title_and_a_sentence_over_a_dotted_rule() -> None:
    """The reference heads a section with its topic and one sentence."""
    css = BRANDING.read_text(encoding="utf-8")
    head = _rule_body(css, ".site-section-head")
    assert "display:flex" in head, "the title and the sentence share one row"
    assert "align-items:baseline" in head, "the sentence sits on the title's line"
    assert "border-bottom:1px dotted" in head, (
        "the rule under the head is dotted, as the reference's is"
    )
    title = _rule_body(css, ".site-section-head h2")
    assert "margin:0" in title, "the head's title carries no own margin"
    assert "var(--site-mono)" not in title, (
        "a headline is not a label, so the head's title keeps the sans stack"
    )
    surface = SURFACE.read_text(encoding="utf-8")
    assert 'class="site-section-head"' in surface, "a section carries a head row"
    assert "fn section_head(" in surface, (
        "the head row is one helper, so every section heads the same way"
    )


def test_a_single_series_is_an_area_over_a_raw_strip() -> None:
    """The reference draws a single series as a gradient area over a strip."""
    css = BRANDING.read_text(encoding="utf-8")
    series = _rule_body(css, ".site-chart-series")
    assert "stroke:var(--chart-1)" in series, (
        "the area's line is a projected palette role, not a new colour"
    )
    dot = _rule_body(css, ".site-chart-series-dot")
    assert "fill:var(--chart-1)" in dot, "the line's last point is the same role"
    for stop in (".site-chart-area-stop-0", ".site-chart-area-stop-1"):
        body = _rule_body(css, stop)
        assert "stop-color:var(--chart-1)" in body, (
            "the area's gradient is a projected palette role"
        )
        assert "stop-opacity:" in body, "the area fades rather than filling flat"
    bar = _rule_body(css, ".site-chart-bar")
    assert "fill:var(--site-muted)" in bar, (
        "the raw strip beneath the area is the neutral role"
    )
    surface = SURFACE.read_text(encoding="utf-8")
    assert "<linearGradient" in surface, "the area's gradient is server-rendered"
    assert "url(#" in surface, "the area's fill names its own gradient"
    assert "site-area-" in surface, "the gradient's id carries the model it draws"
    assert "fn smooth_line(" in surface, (
        "the area's curve is one helper, so every chart draws the same line"
    )


def test_the_chart_legend_reads_as_a_row_of_chips() -> None:
    """The reference keys a stacked chart with a row of bordered chips."""
    css = BRANDING.read_text(encoding="utf-8")
    legend = _rule_body(css, ".site-legend")
    assert "display:flex" in legend, "the legend is a row that wraps"
    chip = _rule_body(css, ".site-legend li")
    assert "border:1px solid var(--site-border)" in chip, (
        "a legend entry is a chip with a hairline of its own"
    )
    assert "background:var(--site-surface-2)" in chip, (
        "a legend entry sits on the surface, not on the page"
    )


def test_a_narrow_viewport_scrolls_a_table_and_never_splits_a_label() -> None:
    """The reference keeps a label whole; the table moves instead."""
    css = BRANDING.read_text(encoding="utf-8")
    header = _rule_body(css, ".site-table-wrap thead th")
    assert "white-space:nowrap" in header, (
        "a column label reads as one word; the table scrolls rather than "
        "breaking a word in two"
    )
    for selector in (
        ".site-fact-table table",
        ".site-benchmark-table table",
        ".site-compare-facts table",
        ".site-compare-benchmarks table",
        ".site-directory-table table",
    ):
        body = _rule_body(css, selector)
        assert "min-width:" in body, f"{selector} keeps a width floor"
        assert "rem" in body, f"{selector} keeps a width floor in a fixed unit"
