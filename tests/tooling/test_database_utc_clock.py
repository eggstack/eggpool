"""Guard shared database-clock sampling and explicit dashboard windows."""

from __future__ import annotations

from pathlib import Path

ROOT = Path(__file__).parents[2]
DB = ROOT / "rust/src/db"


def test_database_utc_clock_has_one_shared_sqlite_read() -> None:
    clock = (DB / "contract/clock.rs").read_text(encoding="utf-8")
    sqlite = (DB / "contract/sqlite.rs").read_text(encoding="utf-8")
    usage = (DB / "domains/usage.rs").read_text(encoding="utf-8")
    retention = (DB / "domains/retention.rs").read_text(encoding="utf-8")

    assert clock.count("SELECT unixepoch('now')") == 1
    assert "pub fn database_utc_now(" in clock
    assert ".sql_call(database_utc_now)" in sqlite
    assert "use crate::db::contract::{" in usage and "database_utc_now" in usage
    assert "use crate::db::contract::{" in retention and "database_utc_now" in retention
    assert "fn database_utc_now(" not in usage
    assert "fn database_utc_now(" not in retention


def test_dashboard_periods_sample_once_and_bind_half_open_windows() -> None:
    dashboard = (DB / "domains/dashboard.rs").read_text(encoding="utf-8")
    production = dashboard.split("#[cfg(test)]", maxsplit=1)[0]

    assert "CASE ?1 WHEN '1h'" not in production
    assert "datetime('now'" not in production
    assert "started_at >= datetime(?1, 'unixepoch')" in production
    assert "started_at < datetime(?2, 'unixepoch')" in production
    assert "occurred_at < datetime(?2, 'unixepoch')" in production
    assert "probed_at < datetime(?2, 'unixepoch')" in production
    assert "decision_made_at < datetime(?2, 'unixepoch')" in production

    for method in (
        "transcoding_summary",
        "timeseries_json",
        "grouped_timeseries_json",
        "observability_stats",
        "load",
    ):
        start = production.index(f"pub async fn {method}(")
        next_method = production.find("pub async fn ", start + 1)
        body = production[start:] if next_method < 0 else production[start:next_method]
        assert body.count("database_period_bounds(connection, &period)?") == 1, method


def test_operator_explain_shares_one_sample_across_six_queries() -> None:
    operator = (DB / "domains/operator.rs").read_text(encoding="utf-8")
    start = operator.index("pub(crate) async fn explain_dashboard(")
    end = operator.index("\nfn model_info_value", start)
    body = operator[start:end]

    assert "datetime('now'" not in body
    assert body.count("database.sql_call(database_utc_now)") == 1
    assert body.count("r.started_at >= datetime(?1, 'unixepoch')") == 6
    assert body.count("r.started_at < datetime(?2, 'unixepoch')") == 6
    assert body.count("sql::params![start_seconds, end_seconds]") == 1
