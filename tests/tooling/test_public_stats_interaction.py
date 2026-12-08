"""Guard the script-free interaction on the public statistics page.

ADR-0028 makes the public statistics page explorable without a program: a
native radio group chooses the metric, the stylesheet switches the panels,
a per-bucket group carries a spoken description, and every published figure
is also readable as text in a table aligned with the chart. These checks
keep the interaction script-free, keep every class the statistics markup
uses styled, keep the control on its own rules rather than on a program,
and keep the new rules bound to the palette the theme already projects.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BRANDING = ROOT / "rust" / "src" / "public_site.rs"
SURFACE = ROOT / "rust" / "src" / "server" / "public_site.rs"
WEEK_WINDOW = ROOT / "rust" / "src" / "public_stats.rs"
REPOSITORIES = ROOT / "rust" / "src" / "db" / "repositories.rs"

# The metrics the control offers, in the order it offers them.
METRICS = ("requests", "errors", "input", "output")

# The windows the window control offers, in the order it offers them.
WINDOWS = ("day", "week", "month")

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
    """The Rust that renders the statistics page."""
    source = SURFACE.read_text(encoding="utf-8")
    start = source.index("fn render_stats(")
    end = source.index("fn rounded_milliseconds(")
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


def test_the_window_control_is_a_native_radio_group_over_three_windows() -> None:
    """The control is markup the browser already understands."""
    surface = SURFACE.read_text(encoding="utf-8")
    assert 'type="radio" name="site-stats-window"' in surface, (
        "the window control must be one radio group with a real name"
    )
    assert 'class="site-window-choice"' in surface, (
        "the window control's options must carry the class the stylesheet binds"
    )
    assert '<label class="site-window-label" for="site-stats-window-' in surface, (
        "every window option must carry a label bound to it"
    )
    # The options are listed as (id, label, checked) triples, so each
    # window id is a literal the renderer binds into the radio's id and its
    # label.
    for window in WINDOWS:
        assert re.search(rf'\("{window}",\s*"Last ', surface), (
            f"the control must offer the {window} window"
        )
    assert 'id="site-stats-window-{id}"' in surface, (
        "every window option must carry an id the stylesheet can bind to"
    )
    # The control carries no parameter, so no request can move a window.
    assert "site-stats-window=" not in surface, (
        "the window control must not carry a query parameter"
    )


def test_the_stylesheet_shows_exactly_the_checked_window() -> None:
    """One window is on screen at a time, and it is the checked one."""
    css = _stylesheet()
    assert ".site-window-panel{display:none" in css, (
        "an unselected window must be hidden"
    )
    for window in WINDOWS:
        rule = (
            f".site-window:has(#site-stats-window-{window}:checked) "
            f".site-window-panel-{window}{{display:block}}"
        )
        assert rule in css, f"the {window} window must follow its own option"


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
    """A control nobody can hit or see focused is not a control."""
    css = _stylesheet()
    assert (
        "min-height:44px" in css.split(".site-metric-label{", 1)[-1].split("}", 1)[0]
    ), "the control's labels must meet the forty-four pixel target floor"
    assert ".site-metric-choice:checked+.site-metric-label" in css, (
        "the selected option must look selected"
    )
    assert ".site-metric-choice:focus-visible+.site-metric-label" in css, (
        "the focused option must carry the focus ring"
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


def test_the_cross_highlight_covers_every_bucket_the_week_can_produce() -> None:
    """A bucket with no rule emphasises no row."""
    css = _stylesheet()
    rules = re.findall(
        r"\.site-panel:has\(\.site-chart-col-(\d+):hover\)\s*\.site-aligned-row-(\d+)",
        css,
    )
    assert rules, "the chart-to-table cross-highlight must carry rules"
    mapping = {int(column): int(row) for column, row in rules}
    for column, row in sorted(mapping.items()):
        assert column == row, (
            f"chart column {column} must map to the row at the same index, not {row}"
        )
    expected = set(range(_max_week_buckets()))
    assert set(mapping) == expected, (
        f"the cross-highlight must cover the bucket indices {sorted(expected)}, "
        f"not {sorted(mapping)}"
    )


def test_the_cross_highlight_covers_every_bucket_the_month_can_produce() -> None:
    """A bucket with no rule emphasises no row."""
    css = _stylesheet()
    rules = re.findall(
        r"\.site-window-panel-month:has\(\.site-chart-col-(\d+):hover\)\s*"
        r"\.site-aligned-row-(\d+)",
        css,
    )
    assert rules, "the month's cross-highlight must carry rules"
    mapping = {int(column): int(row) for column, row in rules}
    for column, row in sorted(mapping.items()):
        assert column == row, (
            f"month chart column {column} must map to the row at the same "
            f"index, not {row}"
        )
    expected = set(range(_max_month_buckets()))
    assert set(mapping) == expected, (
        f"the month's cross-highlight must cover the bucket indices "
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

    repositories = REPOSITORIES.read_text(encoding="utf-8")
    declaration = repositories.index("pub(crate) const PUBLIC_WEEK_SERIES_SQL")
    series = repositories[declaration:].split('r#"', 1)[1].split('"#', 1)[0]
    limits = {int(limit) for limit in re.findall(r"LIMIT (\d+)", series)}
    assert limits == {stated}, (
        f"the caption states {stated} models and the series query carries "
        f"{sorted(limits)}"
    )

    caption = re.search(r'<caption class="site-caption">(.*?)</caption>', surface)
    assert caption, "the aligned table must carry a caption"
    assert "{} busiest models" in caption.group(1), (
        "the caption must state the model coverage its figures carry"
    )
    start = surface.index('<caption class="')
    block = surface[start : surface.index(");", start)]
    assert "PUBLIC_WEEK_SERIES_MODEL_LIMIT" in block, (
        "the caption must be built from the named constant, not from a literal"
    )


def test_the_leaderboard_publishes_each_models_own_figures() -> None:
    """A model publishes its own volume, its own cache share, its own latency."""
    markup = _statistics_markup()
    assert "site-leaderboard-section" in markup, "the page must carry the leaderboard"
    assert "site-leaderboard-rank" in markup, "a card must carry its rank"
    assert "site-leaderboard-tokens" in markup, "a card must carry its tokens"
    assert "site-leaderboard-facts" in markup, (
        "a card must carry its cache share and its mean latency"
    )
    for heading in (
        "<th>Rank</th>",
        "<th>Tokens</th>",
        "<th>Token share</th>",
        "<th>Cache reads</th>",
        "<th>Cache writes</th>",
        "<th>Cache read share</th>",
        "<th>Average latency (ms)</th>",
    ):
        assert heading in markup, f"the model rows must carry {heading}"
    # The card repeats the row's figures, so the two cannot drift apart. The
    # card and the rows of both rollup-backed windows publish the same
    # share, so those three cannot drift apart either.
    assert markup.count("render_share_bar(model.token_share_pct)") == 3, (
        "the card and both windows' rows must publish the same token share"
    )


def test_the_week_projection_carries_the_figures_the_models_publish() -> None:
    """A published figure needs a source in the projection."""
    repositories = REPOSITORIES.read_text(encoding="utf-8")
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


def test_the_methodology_states_every_published_figure() -> None:
    """A reader must be able to find what a figure means on the page."""
    markup = _statistics_markup()
    assert "site-methodology" in markup, "the page must carry the methodology"
    for figure in (
        "Windows",
        "Updates",
        "Requests",
        "Errors",
        "Tokens",
        "Cache read share",
        "Token share",
        "Average latency",
        "Change against the preceding week",
        "Model coverage",
    ):
        assert f'"{figure}"' in markup, f"the methodology must define {figure}"


def _methodology_definitions() -> list[tuple[str, str]]:
    """The (figure, definition) pairs the methodology block renders."""
    source = SURFACE.read_text(encoding="utf-8")
    start = source.index("fn render_stats_methodology(")
    rows_start = source.index("let rows = [", start)
    rows_end = source.index("];", rows_start)
    pairs = re.findall(r'"([^"]+)",\s*"([^"]+)"', source[rows_start:rows_end])
    return pairs


def test_every_methodology_definition_is_one_sentence() -> None:
    """A definition says what the figure is, and stops there."""
    definitions = _methodology_definitions()
    assert len(definitions) == 10, (
        "the methodology must define every published figure exactly once"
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
