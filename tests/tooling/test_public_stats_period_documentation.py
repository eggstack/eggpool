"""Guard stale window and disclosure claims now that visitors can choose a period."""

import re
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
DEPLOYMENT = ROOT / "docs" / "deployment.md"
AGENTS = ROOT / "AGENTS.md"
PUBLIC_STATS = ROOT / "rust" / "src" / "public_stats.rs"

PERIOD_TOKEN = re.compile(r"(?<![A-Za-z0-9_])\d{1,3}[hd](?![A-Za-z0-9_])")
FIXED_WINDOWS = re.compile(
    r"\b(?:three|two)\s+fixed\s+windows?\b|\bfixed\s+windows?\b|"
    r"\b(?:three|two)[ -]window(?:s)?\b",
    re.IGNORECASE,
)
NO_CALLER_CHOSEN_WINDOW = re.compile(
    r"\bno\s+window\s+is\s+caller[- ]controlled\b|"
    r"\bneither\s+window\s+may\s+become\s+caller[- ]controlled\b|"
    r"\bmay\s+not\s+become\s+caller[- ]controlled\b|"
    r"\bno\s+query\s+parameter\s+(?:changes?|can\s+change)\s+(?:a|the|any)\s+window\b|"
    r"\bno\s+request\s+can\s+move\s+a\s+window(?:'s)?\s+span\b|"
    r"\b(?:visitors?|no\s+request)\s+cannot\s+(?:choose|change|move)\b.{0,40}"
    r"\b(?:fixed\s+)?(?:window|period)\b",
    re.IGNORECASE | re.DOTALL,
)


def _between(text: str, start: str, end: str) -> str:
    start_index = text.find(start)
    assert start_index >= 0, f"missing passage start: {start}"
    end_index = text.find(end, start_index + len(start))
    assert end_index >= 0, f"missing passage end after {start}: {end}"
    return text[start_index:end_index]


def _deployment_stats(text: str) -> str:
    return _between(
        text,
        "Public stats publish",
        "\nPublic HTML uses its own content security policy:",
    )


def _agents_stats_bullet(text: str) -> str:
    next_bullet = text.find("\n- The public statistics page is interactive")
    assert next_bullet >= 0, "missing bullet after the public-statistics convention"
    start = text.rfind("\n- ", 0, next_bullet)
    assert start >= 0, "missing public-statistics bullet"
    return text[start + 1 : next_bullet]


def _public_periods(source: str) -> tuple[str, ...]:
    match = re.search(
        r"pub const PUBLIC_PERIODS:\s*\[&str;\s*8\]\s*=\s*\[(?P<body>[^]]*)\];",
        source,
    )
    assert match is not None, "public_stats.rs must declare its eight closed periods"
    periods = tuple(re.findall(r'"([^"\n]+)"', match.group("body")))
    assert len(periods) == 8, (
        "PUBLIC_PERIODS must keep its eight-token closed vocabulary"
    )
    return periods


def _period_tokens(text: str) -> set[str]:
    return set(PERIOD_TOKEN.findall(text))


def _assert_same_period_vocabulary(
    deployment_text: str, agents_text: str, periods: tuple[str, ...]
) -> None:
    deployment = _period_tokens(deployment_text)
    agents = _period_tokens(agents_text)
    allowed = set(periods)
    assert deployment == agents, "deployment and AGENTS period vocabularies differ"
    assert deployment == allowed, "both documents must name the full PUBLIC_PERIODS set"


def _assert_no_fixed_window_claim(text: str) -> None:
    assert FIXED_WINDOWS.search(text) is None, (
        "describes a fixed-window statistics page"
    )


def _assert_window_is_caller_selectable(text: str) -> None:
    assert NO_CALLER_CHOSEN_WINDOW.search(text) is None, (
        "claims visitors cannot choose or change the statistics window"
    )


def _assert_closed_period_vocabulary(text: str, periods: tuple[str, ...]) -> None:
    observed = _period_tokens(text)
    allowed = set(periods)
    unexpected = observed - allowed
    missing = allowed - observed
    assert not unexpected, (
        f"names period tokens outside PUBLIC_PERIODS: {sorted(unexpected)}"
    )
    assert not missing, f"omits admitted PUBLIC_PERIODS tokens: {sorted(missing)}"


def _assert_has_provider_share(text: str) -> None:
    assert re.search(r"\bprovider\s+share\b", text, re.IGNORECASE), (
        "omits the provider share"
    )


def _assert_has_geography(text: str) -> None:
    assert re.search(r"\bgeography\b", text, re.IGNORECASE), "omits country geography"


def _assert_has_estimated_percentile(text: str) -> None:
    assert re.search(r"\bestimated\b", text, re.IGNORECASE) and re.search(
        r"\bpercentiles?\b", text, re.IGNORECASE
    ), "omits the estimated time-to-first-token percentile"


def _assert_current_document(text: str, periods: tuple[str, ...]) -> None:
    _assert_no_fixed_window_claim(text)
    _assert_window_is_caller_selectable(text)
    _assert_closed_period_vocabulary(text, periods)
    _assert_has_provider_share(text)
    _assert_has_geography(text)
    _assert_has_estimated_percentile(text)


def test_both_public_statistics_passages_match_the_shipped_page() -> None:
    periods = _public_periods(PUBLIC_STATS.read_text(encoding="utf-8"))
    passages = (
        _deployment_stats(DEPLOYMENT.read_text(encoding="utf-8")),
        _agents_stats_bullet(AGENTS.read_text(encoding="utf-8")),
    )
    for passage in passages:
        _assert_current_document(passage, periods)


def test_public_statistics_documents_name_the_same_eight_periods() -> None:
    periods = _public_periods(PUBLIC_STATS.read_text(encoding="utf-8"))
    deployment_text = DEPLOYMENT.read_text(encoding="utf-8")
    agents_text = AGENTS.read_text(encoding="utf-8")
    _assert_same_period_vocabulary(
        _deployment_stats(deployment_text),
        _agents_stats_bullet(agents_text),
        periods,
    )


def test_guard_rejects_fixed_three_or_two_window_samples() -> None:
    for sample in (
        "Public stats publish three fixed windows.",
        "Public stats publish two fixed windows.",
        "The visitor selects a fixed window.",
    ):
        with pytest.raises(AssertionError):
            _assert_no_fixed_window_claim(sample)


def test_guard_rejects_claims_that_visitors_cannot_choose_the_window() -> None:
    for sample in (
        "No window is caller-controlled.",
        "Neither window may become caller-controlled.",
        "No query parameter changes a window.",
        "No request can move a window's span.",
        "Visitors cannot change the fixed window.",
    ):
        with pytest.raises(AssertionError):
            _assert_window_is_caller_selectable(sample)


def test_guard_rejects_missing_provider_share() -> None:
    with pytest.raises(AssertionError):
        sample = "Country geography and estimated percentiles are shown."
        _assert_has_provider_share(sample)


def test_guard_rejects_missing_geography() -> None:
    with pytest.raises(AssertionError):
        _assert_has_geography("Provider share and estimated percentiles are shown.")


def test_guard_rejects_missing_estimated_percentile() -> None:
    with pytest.raises(AssertionError):
        sample = "Provider share and country geography are shown."
        _assert_has_estimated_percentile(sample)


def test_guard_rejects_period_token_outside_the_closed_vocabulary() -> None:
    periods = _public_periods(PUBLIC_STATS.read_text(encoding="utf-8"))
    sample = "Admitted periods: " + ", ".join(periods) + ", 90d."
    with pytest.raises(AssertionError):
        _assert_closed_period_vocabulary(sample, periods)


def test_guard_rejects_an_omitted_period_token() -> None:
    periods = _public_periods(PUBLIC_STATS.read_text(encoding="utf-8"))
    sample = "Admitted periods: " + ", ".join(periods[:-1])
    with pytest.raises(AssertionError):
        _assert_closed_period_vocabulary(sample, periods)


def test_guard_rejects_contradictory_period_vocabulary_sample() -> None:
    periods = _public_periods(PUBLIC_STATS.read_text(encoding="utf-8"))
    deployment_sample = "Periods: " + ", ".join(periods)
    agents_sample = "Periods: " + ", ".join(periods[:-1]) + ", 90d"
    with pytest.raises(AssertionError):
        _assert_same_period_vocabulary(deployment_sample, agents_sample, periods)
