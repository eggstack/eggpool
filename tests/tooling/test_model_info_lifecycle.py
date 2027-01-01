"""Guard M066's local model-info lifecycle and truthful templates/docs.

The local provider catalog is the only model-info producer in this build. No
external fetcher exists, automatic work is bounded and rides startup plus the
generation-leased catalog refresh callback, status/TTL values are computed, and
the console, templates, and operator/architecture documents state only what
the instance actually does. A dead key presented as active, an external pass
claim, a wrong default, or a false console lifecycle statement fails here.
"""

import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

EXAMPLE = ROOT / "rust" / "config.example.toml"
SBC_EXAMPLE = ROOT / "rust" / "config.sbc.example.toml"
LOCAL_EXAMPLE = ROOT / "rust" / "config.local.example.toml"
DEEP_DIVE = ROOT / "architecture" / "deep-dive-model-info.md"
BACKGROUND = ROOT / "architecture" / "deep-dive-background.md"
DEPLOYMENT_ARCH = ROOT / "architecture" / "deep-dive-deployment.md"
REHASH_DOC = ROOT / "docs" / "live-config-rehash.md"
DEPLOYMENT_DOC = ROOT / "docs" / "deployment.md"
CONFIG_DOC = ROOT / "docs" / "configuration.md"
DEBUG_DOC = ROOT / "docs" / "model-info-openrouter-debug.md"
AGENTS = ROOT / "AGENTS.md"
OPERATOR = ROOT / "rust" / "src" / "operations" / "operator.rs"
OPERATOR_PERSISTENCE = ROOT / "rust" / "src" / "db" / "domains" / "operator.rs"
RUNTIME = ROOT / "rust" / "src" / "runtime.rs"
SERVER = ROOT / "rust" / "src" / "server" / "mod.rs"
TASK_SUPERVISOR = ROOT / "rust" / "src" / "task_supervisor.rs"
CONSOLE_RENDER = ROOT / "rust" / "src" / "server" / "dashboard" / "render" / "models.rs"

RETIRED_KEYS = (
    "model_info.refresh_interval_s",
    "model_info.include_in_models_endpoint",
    "model_info.store_raw_observations",
)


def _normalized(text: str) -> str:
    return " ".join(text.split())


def test_the_templates_carry_no_dead_key_or_wrong_default() -> None:
    """Templates state the active fields, the local lifecycle, and inert sources."""
    example = EXAMPLE.read_text(encoding="utf-8")
    assert "partial_ttl_s = 43200" in example, (
        "config.example.toml must document partial_ttl_s at the code default 43200"
    )
    assert "259200" not in example, "the stale 3-day partial TTL default returned"
    assert "metadata sidecar" not in example, (
        "config.example.toml still calls model_info a metadata sidecar"
    )
    normalized = _normalized(example)
    for phrase in (
        "no fetcher",
        "publishes nothing",
        "provider catalog",
        "max_models_per_cycle",
        "provider_catalog.ttl_seconds",
        "refresh_interval_s",
        "0.9.1",
    ):
        assert phrase in normalized, f"config.example.toml must state {phrase!r}"

    for path in (EXAMPLE, SBC_EXAMPLE, LOCAL_EXAMPLE):
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        model_info = data.get("model_info", {})
        for key in (
            "refresh_interval_s",
            "include_in_models_endpoint",
            "store_raw_observations",
        ):
            assert key not in model_info, (
                f"{path.relative_to(ROOT).as_posix()} presents retired "
                f"model_info.{key} as an active setting"
            )

    sbc = _normalized(SBC_EXAMPLE.read_text(encoding="utf-8"))
    assert "provider catalog" in sbc
    assert "No external model-info fetch runs" in sbc
    assert "external work is due" not in sbc
    assert "source cooldowns" not in sbc

    local = _normalized(LOCAL_EXAMPLE.read_text(encoding="utf-8"))
    assert "provider catalog is the local model-info producer" in local
    assert "disables automatic local materialization and alias seeding" in local
    assert "inert in this build" in local


def test_the_model_info_deep_dive_states_only_local_materialization() -> None:
    """The architecture note names the real producer, lifecycle, and retired keys."""
    text = _normalized(DEEP_DIVE.read_text(encoding="utf-8"))
    for phrase in (
        "persisted provider catalog",
        "no external fetcher",
        "run_automatic_model_info_lifecycle",
        "max_models_per_cycle",
        "provider_catalog.ttl_seconds",
        "sparse_new",
        "manual_override",
        "conflicting",
        "stale",
        "0.9.1",
        "fact set",
        "benchmark set",
        "hide-benchmarks",
        "console facts form",
        "no separate model-info scheduler",
    ):
        assert phrase in text, f"deep-dive-model-info.md must state {phrase!r}"
    for key in RETIRED_KEYS:
        assert key in text, f"deep-dive-model-info.md must name retired {key}"
    for stale in (
        "bounded external pass",
        "external pass",
        "may fill capability",
        "External failures are isolated",
        "per-source TTL, cooldown",
        "is the only mutation path",
        "external enrichment",
    ):
        assert stale not in text, (
            f"deep-dive-model-info.md still carries the stale claim {stale!r}"
        )


def test_the_operator_and_architecture_documents_agree_with_the_lifecycle() -> None:
    """No external-pass, dead-key-active, or sidecar claim remains in the docs."""
    background = _normalized(BACKGROUND.read_text(encoding="utf-8"))
    assert "bounded local model-info follow-up" in background
    assert "enrichment opportunity" not in background

    deployment_arch = _normalized(DEPLOYMENT_ARCH.read_text(encoding="utf-8"))
    assert "bounded local provider-catalog materialization" in deployment_arch
    assert "source enablement" not in deployment_arch

    rehash = _normalized(REHASH_DOC.read_text(encoding="utf-8"))
    for key in RETIRED_KEYS:
        assert key in rehash, f"live-config-rehash.md must name retired {key}"
    assert "models.refresh_interval_s" in rehash
    assert "remains accepted for compatibility but is" not in rehash
    assert "model-info enrichment deliberately has no standalone" not in rehash

    deployment = _normalized(DEPLOYMENT_DOC.read_text(encoding="utf-8"))
    for phrase in (
        "bounded local materialization",
        "never blocks startup, catalog refresh, or requests",
        "max_models_per_cycle",
        "0.9.1",
    ):
        assert phrase in deployment, f"docs/deployment.md must state {phrase!r}"
    assert "metadata-enrichment sidecar" not in deployment
    assert "external model-info engine" not in deployment

    config_doc = _normalized(CONFIG_DOC.read_text(encoding="utf-8"))
    for phrase in (
        "## Model information",
        "43200",
        "max_models_per_cycle",
        "provider_catalog.ttl_seconds",
        "0.9.1",
    ):
        assert phrase in config_doc, f"docs/configuration.md must state {phrase!r}"

    debug = _normalized(DEBUG_DOC.read_text(encoding="utf-8"))
    assert "no external fetcher" in debug
    assert "inert-source notice" in debug
    assert "one bounded enrichment pass" not in debug
    assert "External failures are isolated" not in debug

    agents = _normalized(AGENTS.read_text(encoding="utf-8"))
    assert "bounded local" in agents
    assert "no external fetcher" in agents
    for key in RETIRED_KEYS:
        assert key in agents, f"AGENTS.md must name retired {key}"
    assert "0.9.1" in agents


def test_the_lifecycle_wiring_and_console_states_are_present() -> None:
    """The shared local pass, flag, bounded persistence, and console states exist."""
    operator = OPERATOR.read_text(encoding="utf-8")
    assert "pub async fn run_automatic_model_info_lifecycle(" in operator
    assert "pub async fn refresh_model_info_from_catalog(" in operator

    runtime = RUNTIME.read_text(encoding="utf-8")
    assert "provider_catalog_only" in runtime
    assert "(0, 0, 0)" in runtime

    server = SERVER.read_text(encoding="utf-8")
    assert "run_automatic_model_info_lifecycle(" in server
    callback = TASK_SUPERVISOR.read_text(encoding="utf-8")
    assert "run_automatic_model_info_lifecycle(" in callback

    persistence = OPERATOR_PERSISTENCE.read_text(encoding="utf-8")
    assert "list_due_catalog_models_for_info(" in persistence
    assert "datetime('now', '+1 day')" not in persistence

    console = CONSOLE_RENDER.read_text(encoding="utf-8")
    for phrase in (
        "Model info is disabled in configuration",
        "Model info has no enabled local source",
        "Model info has not been materialized yet",
        "Model info could not be read. Check the server logs for errors.",
        "Model info not available.",
        "Not scheduled",
        "Model info disabled",
        "Provider source disabled",
        "Materialization disabled",
        "No automatic refresh",
        "No due time",
        "Due {} (TTL policy)",
        '"manual_override" => "manual"',
    ):
        assert phrase in console, f"console renderer must state {phrase!r}"
