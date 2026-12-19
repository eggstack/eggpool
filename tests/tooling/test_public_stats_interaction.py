"""Guard the script-free period and metric interactions on the stats page.

ADR-0031 replaces the fixed-window radio selector with a native GET period
form; ADR-0028's four-metric radio group, chart/table interaction, palette,
and no-program boundary remain in force.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BRANDING = ROOT / "rust" / "src" / "public_site.rs"
SURFACE = ROOT / "rust" / "src" / "server" / "public_site.rs"
WEEK_WINDOW = ROOT / "rust" / "src" / "public_stats.rs"
USAGE_REPOSITORY = ROOT / "rust" / "src" / "db" / "domains" / "usage.rs"

# The metrics the control offers, in the order it offers them.
METRICS = ("requests", "errors", "input", "output")

# The section the control and its panels live in.
TRAFFIC_CLASS = "site-traffic"

# The selectors that must exist for the interaction to work at all.
REQUIRED_SELECTORS = (
    ".site-metric-control",
    ".site-metric-control-title",
    ".site-metric-control-options",
    ".site-metric-choice",
    ".site-metric-label",
    ".site-panels",
    ".site-panel",
    ".site-aligned",
    ".site-caption",
    ".site-aligned-total",
    ".site-share",
    ".site-share-fill",
    ".site-share-value",
    ".site-share-cell",
    ".site-chart-hit",
    ".site-chart-col",
    ".site-chart-tip",
    ".site-chart-tip-bg",
    ".site-chart-tip-title",
    ".site-chart-tip-total",
    ".site-chart-tip-line",
    ".site-legend-item-0",
    ".site-legend-name",
    ".site-legend-value",
)


def _stylesheet() -> str:
    """The embedded public stylesheet."""
    return BRANDING.read_text(encoding="utf-8")


def _statistics_markup() -> str:
    """The Rust that renders the statistics page.

    The page's body is rendered in pieces: the lead carries the freshness
    stamp, the period control, and the summary, and the published sections
    follow as peers. The window therefore starts at the lead and runs to
    the shared rounding helper, which is where the statistics renderers
    end.
    """
    source = SURFACE.read_text(encoding="utf-8")
    start = source.index("fn render_stats_lead(")
    end = source.index("fn rounded_milliseconds(")
    return source[start:end]


def _model_table_markup() -> str:
    """The Rust that renders the selected period's model table."""
    source = SURFACE.read_text(encoding="utf-8")
    start = source.index("fn render_period_models(")
    end = source.index("fn render_period_benchmarks(")
    return source[start:end]


def _media_block(css: str, marker: str) -> str:
    """The balanced body of one media rule."""
    start = css.index(marker) + len(marker)
    depth = 1
    for index in range(start, len(css)):
        if css[index] == "{":
            depth += 1
        elif css[index] == "}":
            depth -= 1
            if depth == 0:
                return css[start:index]
    raise AssertionError(f"the media rule {marker} is not closed")


def _names_a_class(css: str, token: str) -> bool:
    """Whether the stylesheet names this class in a selector."""
    return re.search(r"\." + re.escape(token) + r"(?![-\w])", css) is not None


def test_the_period_control_is_a_native_get_form_over_the_closed_vocabulary() -> None:
    """ADR-0031 replaces the three fixed-window radios with a period select."""
    source = SURFACE.read_text(encoding="utf-8")
    start = source.index("fn render_period_control(")
    end = source.index("fn period_name(", start)
    control = source[start:end]
    assert 'method="get" action="/site/stats"' in control
    assert '<select id="site-stats-period" name="period">' in control
    assert "for token in crate::public_stats::PUBLIC_PERIODS" in control, (
        "the options must come from the code-owned vocabulary"
    )
    assert 'type="submit"' in control
    assert 'name="site-stats-window"' not in control


def test_the_selected_period_is_server_state_not_a_css_panel_toggle() -> None:
    """ADR-0031 replaces three CSS window panels with a selected GET token."""
    source = SURFACE.read_text(encoding="utf-8")
    start = source.index("fn render_period_control(")
    end = source.index("fn period_name(", start)
    control = source[start:end]
    assert "if token == period.token()" in control
    assert '" selected"' in control, (
        "the server must mark the requested token as the native select value"
    )
    css = _stylesheet()
    assert not re.search(r":has\([^)]*site-stats-period", css), (
        "period selection must not become CSS-only view state"
    )


def test_the_metric_control_is_a_native_radio_group_with_a_bound_label() -> None:
    """The control is markup the browser already understands."""
    surface = SURFACE.read_text(encoding="utf-8")
    assert 'type="radio" name="site-stats-metric"' in surface, (
        "the control must be one radio group with a real name"
    )
    assert 'class="site-metric-choice"' in surface, (
        "the control's options must carry the class the stylesheet binds"
    )
    assert 'class="site-metric-label" for="site-stats-metric-{}"' in surface, (
        "every option must carry a label bound to it"
    )
    assert 'id="site-stats-metric-{}"' in surface, (
        "every option must carry an id the stylesheet can bind to"
    )
    for metric in METRICS:
        assert f'"{metric}"' in surface, f"the control must offer the {metric} metric"


def test_every_class_the_statistics_markup_uses_is_styled() -> None:
    """A class with no rule would leave the figure unstyled."""
    css = _stylesheet()
    markup = _statistics_markup()
    tokens: set[str] = set()
    for value in re.findall(r'class=\\?"([^"\\]*)\\?"', markup):
        tokens.update(value.split())
    assert tokens, "the statistics markup must carry classes"
    for token in sorted(tokens):
        if "{" in token:
            # A composed class: the stylesheet names a class that starts
            # with this prefix, one per instance of the template.
            prefix = token.split("{", 1)[0]
            assert f".{prefix}" in css, f"the composed class {token} must be styled"
        else:
            assert _names_a_class(css, token), f"the class {token} must be styled"


def test_the_stylesheet_shows_exactly_the_checked_panel() -> None:
    """One metric is on screen at a time, and it is the checked one."""
    css = _stylesheet()
    assert ".site-panel{display:none" in css, "an unselected panel must be hidden"
    for metric in METRICS:
        rule = (
            f".{TRAFFIC_CLASS}:has(#site-stats-metric-{metric}:checked) "
            f".site-panel-{metric}{{display:block}}"
        )
        assert rule in css, f"the {metric} panel must follow its own option"


def test_the_control_meets_the_target_floor_and_shows_its_focus() -> None:
    """The select, submit button, and metric controls remain accessible targets."""
    css = _stylesheet()
    metric_label = css.split(".site-metric-label{", 1)[-1].split("}", 1)[0]
    assert "min-height:44px" in metric_label, (
        "the metric labels must meet the forty-four pixel target floor"
    )
    period_control = css.split(".site-period-control select,.site-period-submit{", 1)[
        -1
    ].split("}", 1)[0]
    assert "min-height:44px" in period_control, (
        "the period select and submit button must meet the forty-four pixel floor"
    )
    assert (
        ".site-period-control :focus-visible{outline:2px solid var(--site-accent)"
        in css
    ), "the period control must have a visible palette-bound focus style"
    assert ".site-metric-choice:checked+.site-metric-label" in css, (
        "the selected metric must look selected"
    )
    assert ".site-metric-choice:focus-visible+.site-metric-label" in css, (
        "the focused metric must carry the focus ring"
    )


def test_the_tooltip_and_the_cross_highlight_are_styled() -> None:
    """The pointer convenience and the link between chart and table."""
    css = _stylesheet()
    for selector in REQUIRED_SELECTORS:
        assert _names_a_class(css, selector.lstrip(".")), (
            f"the stylesheet must carry a rule for {selector}"
        )
    assert ".site-chart-col:hover .site-chart-tip" in css, (
        "a pointer must reveal the tooltip"
    )
    assert ".site-chart-col:focus .site-chart-tip" in css, (
        "a keyboard focus must reveal the tooltip"
    )
    assert ".site-panel:has(.site-aligned-col-0:hover)" in css, (
        "the table's column must emphasise the chart's series"
    )
    assert ".site-panel:has(.site-chart-col-0:hover)" in css, (
        "the chart's bucket must emphasise the table's row"
    )


def test_the_cross_highlight_names_only_classes_the_markup_carries() -> None:
    """A selector that names a class no element carries never fires."""
    css = _stylesheet()
    markup = _statistics_markup()
    tokens: set[str] = set()
    for value in re.findall(r'class=\\?"([^"\\]*)\\?"', markup):
        tokens.update(value.split())
    negated = set(re.findall(r"\.site-chart-seg:not\(\.([\w-]+)\)", css))
    assert negated, "the cross-highlight must negate against the series it keeps"
    for name in sorted(negated):
        template = re.sub(r"\d+$", "{}", name)
        assert template in tokens, (
            f"the cross-highlight negates against {name}, "
            "which no element of the statistics markup carries"
        )
    assert "site-chart-seg" in tokens, (
        "the segments must carry the shared class the cross-highlight selects"
    )


def test_the_narrow_block_keeps_the_control_on_one_scrolling_row() -> None:
    """Four options do not fit a phone, so the row scrolls."""
    css = _stylesheet()
    narrow = _media_block(css, "@media(max-width:40rem){")
    assert ".site-metric-control-options" in narrow, (
        "the control's options need a narrow-width rule"
    )
    assert "flex-wrap:nowrap" in narrow, "the options must stay on one row"
    assert "overflow-x:auto" in narrow, "the row must scroll rather than wrap"


def _week_window_hours() -> int:
    """The week window's length in hours, read from the constant that owns it."""
    source = WEEK_WINDOW.read_text(encoding="utf-8")
    match = re.search(r"pub const PUBLIC_WEEK_WINDOW_SECONDS: u64 = ([^;]+);", source)
    assert match, "the week window constant must stay readable"
    hours = 1
    for factor in match.group(1).split("*"):
        factor = factor.strip()
        assert factor.isdigit(), f"the week window must stay an integer: {factor}"
        hours *= int(factor)
    return hours // 3600


def _month_window_hours() -> int:
    """The month window's length in hours, read from the constant that owns it."""
    source = WEEK_WINDOW.read_text(encoding="utf-8")
    match = re.search(r"pub const PUBLIC_MONTH_WINDOW_SECONDS: u64 = ([^;]+);", source)
    assert match, "the month window constant must stay readable"
    seconds = 1
    for factor in match.group(1).split("*"):
        factor = factor.strip()
        assert factor.isdigit(), f"the month window must stay an integer: {factor}"
        seconds *= int(factor)
    return seconds // 3600


def _max_month_buckets() -> int:
    """The most daily buckets the month projection can produce.

    The bound is derived from the month window constant rather than written
    down, so a change to the window moves the bound with it.
    """
    hours = _month_window_hours()
    return -(-hours // 24) + 1


def _max_week_buckets() -> int:
    """The most daily buckets the week projection can produce.

    The projection groups by UTC date over a window that begins a fixed
    distance from now, so a window that starts late in a date and ends early
    in another touches one more date than its own length in days. The bound
    is derived from the window constant rather than written down, so a
    change to the window moves the bound with it.
    """
    hours = _week_window_hours()
    return -(-hours // 24) + 1


def test_the_cross_highlight_covers_the_default_week_buckets() -> None:
    """ADR-0031 keeps the 7d default while rendering one selected period panel."""
    css = _stylesheet()
    rules = re.findall(
        r"\.site-period-panel:has\(\.site-chart-col-(\d+):is\(:hover,:focus\)\)\s*"
        r"\.site-aligned-row-(\d+)",
        css,
    )
    assert rules, "the selected-period chart-to-table cross-highlight must carry rules"
    mapping = {int(column): int(row) for column, row in rules}
    for column, row in sorted(mapping.items()):
        assert column == row, (
            f"chart bucket {column} must map to the row at the same index, not {row}"
        )
    expected = set(range(_max_week_buckets()))
    assert expected <= set(mapping), (
        f"the period-wide selector must cover default 7d buckets {sorted(expected)}"
    )


def test_the_cross_highlight_covers_every_bucket_the_longest_period_can_produce() -> (
    None
):
    """ADR-0031's 30d maximum must fit the shared period-panel selector rules."""
    css = _stylesheet()
    rules = re.findall(
        r"\.site-period-panel:has\(\.site-chart-col-(\d+):is\(:hover,:focus\)\)\s*"
        r"\.site-aligned-row-(\d+)",
        css,
    )
    assert rules, "the longest period's cross-highlight must carry rules"
    mapping = {int(column): int(row) for column, row in rules}
    for column, row in sorted(mapping.items()):
        assert column == row, (
            f"chart bucket {column} must map to the row at the same index, not {row}"
        )
    expected = set(range(_max_month_buckets()))
    assert set(mapping) == expected, (
        "the shared selector must cover all longest-period bucket indices "
        f"{sorted(expected)}, not {sorted(mapping)}"
    )


def test_the_caption_states_the_model_bound_the_series_query_carries() -> None:
    """A total that cannot reconcile with the window must say so."""
    window = WEEK_WINDOW.read_text(encoding="utf-8")
    match = re.search(
        r"pub\(crate\) const PUBLIC_WEEK_SERIES_MODEL_LIMIT: usize = (\d+);", window
    )
    assert match, "the published series bound must be named once"
    stated = int(match.group(1))

    surface = SURFACE.read_text(encoding="utf-8")

    repositories = USAGE_REPOSITORY.read_text(encoding="utf-8")
    declaration = repositories.index("pub(crate) const PUBLIC_WEEK_SERIES_SQL")
    series = repositories[declaration:].split('r#"', 1)[1].split('"#', 1)[0]
    limits = {int(limit) for limit in re.findall(r"LIMIT (\d+)", series)}
    assert limits == {stated}, (
        f"the caption states {stated} models and the series query carries "
        f"{sorted(limits)}"
    )

    # The surface carries more than one caption now: the model page's own
    # daily table is captioned too. The caption this guard is about is the
    # one that states the model coverage, so it is found by its words rather
    # than by its position in the file.
    caption = re.search(
        r'<caption class="site-caption">(.*?busiest models.*?)</caption>', surface
    )
    assert caption, "the aligned table must carry a caption"
    assert "{} busiest models" in caption.group(1), (
        "the caption must state the model coverage its figures carry"
    )
    start = caption.start()
    block = surface[start : surface.index(");", start)]
    assert "PUBLIC_WEEK_SERIES_MODEL_LIMIT" in block, (
        "the caption must be built from the named constant, not from a literal"
    )


def test_the_selected_period_table_publishes_each_models_own_figures() -> None:
    """ADR-0031 replaces three simultaneous leaderboards with one period table."""
    markup = _statistics_markup()
    assert "site-model-table" in markup, "the selected period must have a model table"
    assert "for (index, model) in stats.models.iter().enumerate()" in markup, (
        "the table must publish each model from the selected-period projection"
    )
    for heading in (
        'scope="col">Rank</th>',
        'scope="col">Model</th>',
        'scope="col">Requests</th>',
        'scope="col">Request share</th>',
        'scope="col">Errors</th>',
        'scope="col">Input tokens</th>',
        'scope="col">Output tokens</th>',
        'scope="col">Token share</th>',
        'scope="col">Cache reads</th>',
        'scope="col">Cache writes</th>',
        'scope="col">Average latency (ms)</th>',
    ):
        assert heading in markup, f"the model rows must carry {heading}"
    # The leaderboard repeats the share above the rows on purpose, so the
    # count is scoped to the table: one share bar per model row.
    assert (
        _model_table_markup().count("render_share_bar(model.token_share_pct)") == 1
    ), "the selected period table must render each model's own token share once"
    assert "stats.period == crate::public_stats::PublicPeriod::Day" in markup, (
        "only the exact 24-hour period may add the request-backed p50/p99 columns"
    )


def test_the_week_projection_carries_the_figures_the_models_publish() -> None:
    """A published figure needs a source in the projection."""
    repositories = USAGE_REPOSITORY.read_text(encoding="utf-8")
    declaration = repositories.index("pub(crate) const PUBLIC_WEEK_MODELS_SQL")
    models = repositories[declaration:].split('r#"', 1)[1].split('"#', 1)[0]
    for column in (
        "SUM(cache_read_tokens)",
        "SUM(cache_write_tokens)",
        "SUM(latency_ms_sum)",
    ):
        assert column in models, f"the per-model week query must carry {column}"
    # The projection still sums away every operator-identifying dimension.
    for column in ("provider_id", "account_id", "cost_microdollars"):
        assert column not in models, (
            f"the per-model week query must not select {column}"
        )


def test_the_methodology_defines_every_published_figure_group() -> None:
    """ADR-0031 and ADR-0034 require every published figure to be defined."""
    markup = _statistics_markup()
    assert "site-methodology" in markup, "the page must carry the methodology"
    definitions = _methodology_definitions()
    figures = {figure for figure, _ in definitions}
    for figure in PUBLISHED_FIGURE_GROUPS:
        assert figure in figures, f"the methodology must include its {figure} group"


# The figure groups the public statistics page publishes. Each one is a
# published figure, and each one is defined in the methodology block.
PUBLISHED_FIGURE_GROUPS = (
    "Selected traffic",
    "Request totals",
    "Token totals",
    "Cache read share",
    "Average latency",
    "Tokens per second",
    "Exact time to first token",
    "Estimated time to first token",
    "Token change",
    "Distinct members",
    "Weekly retention",
    "Provider share",
    "Author share",
    "Geography",
    "Benchmarks",
    "Coverage",
)


def _methodology_definitions() -> list[tuple[str, str]]:
    """The (figure, definition) pairs the methodology block renders."""
    source = SURFACE.read_text(encoding="utf-8")
    start = source.index("fn render_stats_methodology(")
    rows_start = source.index("let rows = [", start)
    rows_end = source.index("];", rows_start)
    pairs = re.findall(r'"([^"]+)",\s*"([^"]+)"', source[rows_start:rows_end])
    return pairs


def test_landed_methodology_group_definitions_are_one_sentence() -> None:
    """Each published figure group is defined in one sentence at most."""
    definitions = _methodology_definitions()
    figures = [figure for figure, _ in definitions]
    assert len(definitions) == len(PUBLISHED_FIGURE_GROUPS), (
        f"the methodology renderer must emit one definition per published figure "
        f"group: expected {len(PUBLISHED_FIGURE_GROUPS)}, found {len(definitions)}"
    )
    assert len(set(figures)) == len(definitions), (
        "each methodology figure group must be defined exactly once"
    )
    for figure, definition in definitions:
        sentences = [
            part for part in re.split(r"[.!?](?:\s|$)", definition) if part.strip()
        ]
        assert len(sentences) <= 1, (
            f"the {figure} definition must be one sentence: {definition}"
        )
        assert len(definition) <= 260, (
            f"the {figure} definition must stay short: {definition}"
        )


def test_the_public_surface_never_calls_a_cache_share_a_hit_rate() -> None:
    """The published ratio has one name, and it is not a hit rate."""
    surface = SURFACE.read_text(encoding="utf-8").lower()
    assert "hit rate" not in surface, "the cache read share is never called a hit rate"


def test_the_stylesheet_carries_no_program_and_no_remote_asset() -> None:
    """The public surface loads nothing and runs nothing."""
    css = _stylesheet().lower()
    for vector in ("expression(", "javascript:", "@import", "url(", "behavior:"):
        assert vector not in css, f"the public stylesheet must not carry {vector}"


def test_the_interaction_binds_to_the_palette_and_to_no_new_colour() -> None:
    """The new rules borrow the theme's roles rather than inventing one."""
    css = _stylesheet()
    block = css.split(".site-metric-control{", 1)[-1].split(".site-page-body{", 1)[0]
    assert not re.search(r"#[0-9a-fA-F]{3,8}\b", block), (
        "the interaction must not carry a literal colour"
    )
    assert "rgb(" not in block and "hsl(" not in block, (
        "the interaction must not carry a literal colour"
    )
    assert "--site-accent" in block, (
        "the interaction must bind to the palette the theme projects"
    )
