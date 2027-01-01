"""Guard that operator documentation tells the truth about /v1/models.

The standard discovery endpoint emits exactly four fields per model object:
id, object, owned_by, and name. Rich capability, limit, or routing metadata
stays on the authenticated integration profile and the console/public model
pages. This guard rejects the old extension-field claims and requires the
documents to state the standard contract.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "docs"

DISCOVERY_DOCS = (
    DOCS / "api-reference.md",
    DOCS / "thinking.md",
    DOCS / "model-limits.md",
    DOCS / "configuration.md",
    DOCS / "providers.md",
    DOCS / "agent-configuration.md",
)

STANDARD_KEYS = "`id`, `object`, `owned_by`, and `name`"

FALSE_EXTENSION_TOKENS = (
    "eggpool.virtual",
    "eggpool.capabilities",
    "eggpool.limits",
    "eggpool.routing_priority",
)

FALSE_CLAIMS = (
    "aliases are appended to `/v1/models` as compact objects",
    "Capabilities are exposed under",
    "namespaced",
    "extension field for observability",
)

NEGATED_PREFIX = re.compile(r"(?i)\b(?:no|not|never|without)\b[^\n]{0,48}$")


def _unnegated_lines(path: Path, token: str) -> list[tuple[int, str]]:
    """Lines where a forbidden token appears as a claim, not a negation."""
    found: list[tuple[int, str]] = []
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        start = 0
        while True:
            index = line.find(token, start)
            if index == -1:
                break
            if not NEGATED_PREFIX.search(line[:index]):
                found.append((number, line))
            start = index + len(token)
    return found


def test_no_doc_claims_extension_fields_on_v1_models() -> None:
    failures: list[str] = []
    for path in DISCOVERY_DOCS:
        for token in FALSE_EXTENSION_TOKENS:
            for number, line in _unnegated_lines(path, token):
                failures.append(f"{path.relative_to(ROOT)}:{number}: {line}")
    assert not failures, (
        "operator docs must not claim non-standard /v1/models extension "
        "fields: " + "; ".join(failures)
    )


def test_no_doc_keeps_the_old_non_standard_discovery_wording() -> None:
    failures: list[str] = []
    for path in DISCOVERY_DOCS:
        source = path.read_text(encoding="utf-8")
        for claim in FALSE_CLAIMS:
            if claim in source:
                failures.append(f"{path.relative_to(ROOT)}: {claim}")
    assert not failures, "stale /v1/models wording remains: " + "; ".join(failures)


def test_api_reference_pins_the_standard_discovery_contract() -> None:
    api = (DOCS / "api-reference.md").read_text(encoding="utf-8")
    assert "`/v1/models`" in api
    assert STANDARD_KEYS in api, (
        "api-reference must name the exact four standard /v1/models fields"
    )
    assert "`/api/integrations/v1/profile`" in api, (
        "api-reference must point rich metadata at the authenticated profile"
    )


def test_thinking_and_limit_docs_point_metadata_to_the_real_surfaces() -> None:
    thinking = (DOCS / "thinking.md").read_text(encoding="utf-8")
    assert "`/api/integrations/v1/profile`" in thinking
    assert "public model page" in thinking, (
        "thinking.md must name a surface that actually renders thinking metadata"
    )
    limits = (DOCS / "model-limits.md").read_text(encoding="utf-8")
    assert "`/api/integrations/v1/profile`" in limits
    assert "public model page" in limits
    assert "console model-info detail" in limits


def test_configuration_and_provider_docs_keep_standard_objects() -> None:
    configuration = (DOCS / "configuration.md").read_text(encoding="utf-8")
    assert STANDARD_KEYS in configuration, (
        "configuration.md must describe the standard /v1/models object"
    )
    providers = (DOCS / "providers.md").read_text(encoding="utf-8")
    assert STANDARD_KEYS in providers, (
        "providers.md must describe the standard /v1/models object"
    )


def test_agent_configuration_stays_truthful() -> None:
    agent = (DOCS / "agent-configuration.md").read_text(encoding="utf-8")
    assert "standard `/v1/models`" in agent
    assert "OpenAI-compatible schema" in agent
    assert "model_catalog_json" in agent
