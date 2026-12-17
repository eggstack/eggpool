#!/usr/bin/env python3
"""Prove the four M058 and M059 tooling guards are not vacuous.

Each perturbation changes one thing the guard is supposed to hold, runs the
guard, records the failure, and restores the file. The restoration is
asserted, so the tree is clean afterwards.
"""
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

MEMBER_CONTEXT = "pub fn member_snippet_context("
ALIAS_PHRASE = "the compatibility alias the gateway has always"
DENIAL_PHRASE = "response-side request identifier header did exist in the server layer"


def perturb_member_root(text):
    """Replace the member context's own derivation, not the first in the file."""
    start = text.index(MEMBER_CONTEXT)
    anchor = "derive_base_url_root(&base_url)"
    at = text.index(anchor, start)
    return text[:at] + "origin.trim_end_matches('/').to_owned()" + text[at + len(anchor):]


def perturb_chooser(text):
    """Write the chooser's query value without encoding it."""
    return text.replace("encoded = urlencode(model),", "encoded = model.to_owned(),", 1)


def perturb_api_reference(text):
    """Drop the alias name from the published response-header note."""
    clause = (
        "`X-Proxy-Request-Id`, the compatibility alias the gateway has always"
        + chr(10)
        + "written;"
    )
    return text.replace(clause, "no second name;", 1)


def perturb_m057_plan(text):
    """Restore the M057 plan's denial of the response-side header."""
    return text.replace(DENIAL_PHRASE, "no response-side request identifier header exists anywhere in the server layer", 1)


PERTURBATIONS = [
    (
        "the member path derives its root by trimming slashes",
        ROOT / "rust/src/operations/integrations.rs",
        perturb_member_root,
        "tests/tooling/test_member_client_configuration.py::test_member_snippet_context_uses_shared_base_url_root_derivation",
    ),
    (
        "the chooser writes an unencoded query value",
        ROOT / "rust/src/server/member_surface.rs",
        perturb_chooser,
        "tests/tooling/test_member_client_configuration.py::test_member_model_chooser_urlencodes_its_query_value",
    ),
    (
        "the published note drops the alias name",
        ROOT / "docs/api-reference.md",
        perturb_api_reference,
        "tests/tooling/test_response_request_identifier.py::test_api_reference_documents_both_response_identifier_names",
    ),
    (
        "the M057 plan denies the response-side header again",
        ROOT / "plans/implementation/public-deployment/057-the-members-own-request-log.md",
        perturb_m057_plan,
        "tests/tooling/test_response_request_identifier.py::test_m057_plan_acknowledges_the_existing_response_identifier",
    ),
]

failures = 0
for name, target, perturb, test in PERTURBATIONS:
    original = target.read_text(encoding="utf-8")
    changed = perturb(original)
    if changed == original:
        print(f"SKIP  {name}: the perturbation changed nothing")
        failures += 1
        continue
    with tempfile.NamedTemporaryFile() as handle:
        backup = Path(handle.name)
        shutil.copy2(target, backup)
        try:
            target.write_text(changed, encoding="utf-8")
            run = subprocess.run(
                ["uv", "run", "pytest", test, "-q", "--tb=line", "--no-header", "-p", "no:cacheprovider"],
                cwd=ROOT, capture_output=True, text=True,
            )
            caught = run.returncode != 0
            print(f"{'CAUGHT' if caught else 'NOT CAUGHT':>12}  {name}")
            for line in (run.stdout or "").strip().splitlines()[-3:]:
                print("    " + line)
            if not caught:
                failures += 1
        finally:
            shutil.copy2(backup, target)
            backup.unlink(missing_ok=True)
            assert target.read_text(encoding="utf-8") == original, "the file was not restored"

print()
print(f"{len(PERTURBATIONS) - failures} of {len(PERTURBATIONS)} perturbations were caught")
sys.exit(1 if failures else 0)
