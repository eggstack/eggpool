"""Guard the retention configuration against a declared-but-inert leaf.

`[metrics].cleanup_max_rows_per_pass` was parsed, validated, and classified
by the reload policy, and no runtime code read it: the operator-facing knob
for the size of a retention pass did nothing, and the effective size came
from the maintenance budget instead. The deployment-capacity milestone made
it the live row target, so a tick retires eligible history up to that many
rows.

A leaf that is declared in the operator template but unread again is the same
defect under a new name, so this guard fails when the runtime stops reading
it.
"""

from pathlib import Path

ROOT = Path(__file__).parents[2]
RUST_SRC = ROOT / "rust" / "src"
RETENTION = RUST_SRC / "db" / "domains" / "retention.rs"

RETENTION_LEAF = "cleanup_max_rows_per_pass"


def _runtime_sources() -> str:
    """Every runtime source file, as one searchable body."""
    return "\n".join(
        path.read_text(encoding="utf-8") for path in sorted(RUST_SRC.rglob("*.rs"))
    )


def test_the_declared_retention_row_target_is_read_by_the_runtime() -> None:
    """The declared row target must reach the retention tick."""
    assert "config.metrics.cleanup_max_rows_per_pass" in _runtime_sources(), (
        "the declared retention row target must be read by the runtime"
    )


def test_the_retention_row_target_is_still_classified() -> None:
    """The leaf keeps a reload classification, so it cannot be dropped."""
    policy = (RUST_SRC / "config_reload_policy.rs").read_text(encoding="utf-8")
    assert f'"metrics.{RETENTION_LEAF}"' in policy, (
        "the retention row target must keep its reload classification"
    )


def test_the_retention_row_target_is_documented_in_the_template() -> None:
    """The operator template states the leaf and its meaning."""
    template = (ROOT / "rust" / "config.example.toml").read_text(encoding="utf-8")
    assert RETENTION_LEAF in template, (
        "the retention row target must stay documented in the template"
    )


CONNECTION = RUST_SRC / "db" / "connection.rs"
WEB_SESSION = RUST_SRC / "db" / "domains" / "session.rs"
TASK_SUPERVISOR = RUST_SRC / "task_supervisor.rs"


def test_the_observation_window_is_wired_from_the_seconds_ttl() -> None:
    """The observation retention window comes from the seconds TTL leaf."""
    supervisor = TASK_SUPERVISOR.read_text(encoding="utf-8")
    assert (
        "model_info_observation_seconds: config.model_info.known_ttl_s" in supervisor
    ), "the observation retention window must be the configured seconds TTL"


def test_the_retention_tick_retires_unusable_browser_sessions() -> None:
    """Browser-session retirement is part of the retention tick."""
    retention = RETENTION.read_text(encoding="utf-8")
    tick = retention.split("pub async fn cleanup_retention", 1)[1]
    tick = tick.split("fn retention_batch_limit", 1)[0]
    assert "delete_unusable_web_sessions(" in tick, (
        "the retention tick must retire browser sessions that cannot authenticate"
    )


def test_the_session_idle_window_has_one_owner() -> None:
    """Authentication and retention compare last use against one constant."""
    web_session = WEB_SESSION.read_text(encoding="utf-8")
    connection = CONNECTION.read_text(encoding="utf-8")
    assert web_session.count("-12 hours") == 1, (
        "the session idle window must be declared once in web_session.rs"
    )
    assert "-12 hours" not in connection, (
        "retention must use the shared idle constant, not a second literal"
    )
