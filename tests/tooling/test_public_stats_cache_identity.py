"""Guard the public period cache's bounded identity against stale attribution.

The operator's model-to-author map is live-reloadable and shapes the published
projection. The fixed period slots must therefore retain and compare the map
identity, so an old in-flight refresh cannot publish stale attribution after a
reload without widening the cache key or weakening the live classification.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

ROOT = Path(__file__).parents[2]
PUBLIC_STATS = ROOT / "rust/src/public_stats.rs"
RELOAD_POLICY = ROOT / "rust/src/config_reload_policy.rs"

PERIOD_COUNT = re.compile(
    r"\bconst\s+PERIOD_CACHE_SIZE\s*:\s*usize\s*=\s*PUBLIC_PERIODS\.len\(\)\s*;"
)
PERIOD_SLOT_ARRAY = re.compile(
    r"\bentries\s*:\s*\[\s*Mutex\s*<\s*Option\s*<"
    r"\s*PeriodCachedEntry\s*>\s*>\s*;\s*PERIOD_CACHE_SIZE\s*\]"
)
ENTRY_TYPE = re.compile(
    r"struct\s+PeriodCachedEntry\s*\{(?P<body>.*?)\n\s*\}", re.DOTALL
)
MAPPING_FIELD = re.compile(
    r"\bmodel_authors\s*:\s*Arc\s*<\s*BTreeMap\s*<"
    r"\s*String\s*,\s*String\s*>\s*>"
)
PERIOD_CACHE_IMPL = re.compile(
    r"impl\s+PeriodSingleFlightCache\s*\{(?P<body>.*?)"
    r"\n\s*\}\s*\n\s*fn\s+process_cache",
    re.DOTALL,
)
MAPPING_HIT_COMPARISON = re.compile(
    r"cached\s*\.\s*model_authors\s*\.\s*as_ref\(\)\s*==\s*"
    r"model_authors\s*\.\s*as_ref\(\)"
)
LIVE_AUTHOR_CLASSIFICATION = re.compile(
    r'\(\s*"public_stats\.model_authors"\s*,\s*'
    r"ReloadDisposition::Live\s*,?\s*\)"
)


def check_fixed_period_slot_array(source: str) -> None:
    """Require one fixed array slot for each code-owned period token."""
    assert PERIOD_COUNT.search(source), (
        "the period slot count must remain tied to PUBLIC_PERIODS"
    )
    assert PERIOD_SLOT_ARRAY.search(source), (
        "period cache slots must stay a fixed period-only array"
    )


def check_entry_mapping_identity(source: str) -> None:
    """Require each period projection entry to retain its exact author map."""
    entry = ENTRY_TYPE.search(source)
    assert entry, "PeriodCachedEntry must remain the period projection entry"
    assert MAPPING_FIELD.search(entry.group("body")), (
        "PeriodCachedEntry must carry its model_authors mapping identity"
    )


def check_hit_compares_mapping_identity(source: str) -> None:
    """Require the period cache's hit predicate to compare the exact map."""
    implementation = PERIOD_CACHE_IMPL.search(source)
    assert implementation, "PeriodSingleFlightCache lookup implementation is missing"
    assert MAPPING_HIT_COMPARISON.search(implementation.group("body")), (
        "period cache hits must compare the entry's model_authors identity"
    )


def check_model_authors_reload_is_live(source: str) -> None:
    """Keep the public cache's invalidation boundary aligned with live reload."""
    assert LIVE_AUTHOR_CLASSIFICATION.search(source), (
        "public_stats.model_authors must remain classified Live"
    )


def test_period_cache_identity_and_live_reload_contract() -> None:
    source = PUBLIC_STATS.read_text(encoding="utf-8")
    policy = RELOAD_POLICY.read_text(encoding="utf-8")
    check_fixed_period_slot_array(source)
    check_entry_mapping_identity(source)
    check_hit_compares_mapping_identity(source)
    check_model_authors_reload_is_live(policy)


def test_guard_rejects_key_widened_period_slots() -> None:
    key_widened = """
    const PERIOD_CACHE_SIZE: usize = PUBLIC_PERIODS.len();
    struct PeriodSingleFlightCache {
        entries: HashMap<(PublicPeriod, String), Mutex<Option<PeriodCachedEntry>>>,
    }
    """
    with pytest.raises(AssertionError, match="fixed period-only array"):
        check_fixed_period_slot_array(key_widened)


def test_guard_rejects_entry_without_mapping_identity() -> None:
    entry_without_mapping = """
    struct PeriodCachedEntry {
        fetched_at: Instant,
        database: String,
        stats: Arc<PublicPeriodStats>,
    }
    """
    with pytest.raises(AssertionError, match="carry its model_authors"):
        check_entry_mapping_identity(entry_without_mapping)


def test_guard_rejects_hit_without_mapping_comparison() -> None:
    hit_without_mapping_comparison = """
    struct PeriodCachedEntry {
        model_authors: Arc<BTreeMap<String, String>>,
    }
    impl PeriodSingleFlightCache {
        async fn get_or_refresh(&self) {
            if let Some(cached) = entry.as_ref()
                && cached.database == database
                && Instant::now().duration_since(cached.fetched_at) < self.ttl
            {
                return;
            }
        }
    }
    fn process_cache() {}
    """
    with pytest.raises(AssertionError, match="must compare the entry's model_authors"):
        check_hit_compares_mapping_identity(hit_without_mapping_comparison)


def test_guard_rejects_non_live_model_authors_classification() -> None:
    not_live = '("public_stats.model_authors", ReloadDisposition::RestartRequired),'
    with pytest.raises(AssertionError, match="must remain classified Live"):
        check_model_authors_reload_is_live(not_live)
