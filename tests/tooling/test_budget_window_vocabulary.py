"""Guard the four budget windows against a partial vocabulary somewhere.

A window has to be accepted in one place and rejected in another for the labels
to drift, so every surface that names the window set is checked against the
single owner in `rust/src/user_budget.rs`.
"""

import re
from pathlib import Path

ROOT = Path(__file__).parents[2]
RUST = ROOT / "rust"
RUST_SRC = RUST / "src"
OWNER = RUST_SRC / "user_budget.rs"
CLI = RUST_SRC / "cli.rs"
ADMIN_RENDER = RUST_SRC / "server/dashboard/render/admin.rs"
MIGRATION = RUST / "assets/db/migrations/0070_anchored_budget_windows.sql"

WINDOWS = ("day", "five_hour", "week", "month")
ANCHORED = ("five_hour", "week")

AS_STR_ARM = re.compile(r'Self::(?P<variant>\w+) => "(?P<value>[^"]+)"')


def _source(path: Path) -> str:
    assert path.exists(), f"{path.relative_to(ROOT).as_posix()} must exist"
    return path.read_text(encoding="utf-8")


def test_the_enum_owns_the_window_set() -> None:
    source = _source(OWNER)
    declared = (
        "pub const ALL: [Self; 4] = "
        "[Self::Day, Self::FiveHour, Self::Week, Self::Month];"
    )
    assert declared in source, "BudgetWindow::ALL must list every window in one place"
    mapping = re.search(
        r"pub const fn as_str\(self\) -> &'static str \{(?P<arms>.*?)\n    \}",
        source,
        re.DOTALL,
    )
    assert mapping, "BudgetWindow::as_str must remain the vocabulary owner"
    arms = [
        (match.group("variant"), match.group("value"))
        for match in AS_STR_ARM.finditer(mapping.group("arms"))
    ]
    assert arms == [
        ("Day", "day"),
        ("FiveHour", "five_hour"),
        ("Week", "week"),
        ("Month", "month"),
    ], f"unexpected budget window arms: {arms!r}"


def test_only_the_anchored_windows_carry_a_length() -> None:
    source = _source(OWNER)
    assert "const FIVE_HOUR_SECONDS: i64 = 18_000;" in source
    assert "const WEEK_SECONDS: i64 = 604_800;" in source
    anchored = re.search(
        r"pub const fn anchor_seconds\(self\) -> Option<i64> \{(?P<body>.*?)\n    \}",
        source,
        re.DOTALL,
    )
    assert anchored, "anchor_seconds must remain the single period-length authority"
    body = anchored.group("body")
    assert "Self::Day | Self::Month => None" in body, (
        "the calendar windows must have no anchored length"
    )
    for window in ANCHORED:
        assert window not in body, "anchor_seconds is decided by variant"


def test_every_cli_window_list_offers_all_four() -> None:
    source = _source(CLI)
    lists = re.findall(r"value_parser = \[([^\]]*)\]", source)
    window_lists = [
        [token for token in re.findall(r'"([^"]+)"', entry)]
        for entry in lists
        if set(re.findall(r'"([^"]+)"', entry)) & set(WINDOWS)
    ]
    assert window_lists, "cli.rs must expose the budget window values"
    for values in window_lists:
        assert values == list(WINDOWS), (
            f"a cli window list must offer {list(WINDOWS)}, got {values}"
        )


def test_the_migration_constrains_every_windowed_table() -> None:
    source = _source(MIGRATION)
    full = source.count("CHECK (window IN ('day', 'five_hour', 'week', 'month'))")
    assert full == 6, (
        "every recreated rules/usage/audit table must accept all four windows, "
        f"found {full}"
    )
    anchored = source.count("CHECK (window IN ('five_hour', 'week'))")
    assert anchored == 2, (
        f"the period tables must only hold anchored windows, found {anchored}"
    )


def test_the_anchored_labels_do_not_promise_a_rolling_window() -> None:
    source = _source(ADMIN_RENDER)
    assert "Rolling" not in source, (
        "the five-hour and weekly windows are anchored, not rolling; "
        "an operator label must not describe them as rolling"
    )
    for label in ("5-hour session", "Weekly session"):
        assert source.count(label) == 2, (
            f"both admin forms must label the anchored window {label!r}"
        )


def test_both_admin_forms_offer_all_four() -> None:
    source = _source(ADMIN_RENDER)
    for window in WINDOWS:
        options = source.count(f'<option value=\\"{window}\\">')
        assert options == 2, (
            f"the user and instance budget forms must both offer {window!r}, "
            f"found {options}"
        )
