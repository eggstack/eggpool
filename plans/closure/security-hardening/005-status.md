# Security Hardening Milestone 005 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/security-hardening/005-ci-workflow-pinning-and-least-privilege.md

Source subsystem roadmap:

- plans/subsystems/security-hardening-roadmap.md#milestone-5--ci-workflow-pinning-and-least-privilege

Repository baseline reviewed: 52dbd62be5a4440633d528bce5deed08ab476094 (reviewed on macOS arm64; Darwin 25.6.0).

Implementation commits or pull requests:

- dc79492f — workflow-hygiene guard, tests, and workflow policy coverage

## 1. Executive finding

M005 is closed. Workflow actions are pinned to immutable revisions and the text-based guard enforces top-level least privilege without changing release jobs or adding a runtime dependency.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The repository workflow hygiene validator passes on the current workflow set. | scripts/validate_workflow_hygiene.py; tests/tooling/test_workflow_hygiene.py:28-46 | pass | The validator is executed directly and included in the full tooling suite. |
| Tag references, missing permissions, and excess write permissions are rejected by tests. | tests/tooling/test_workflow_hygiene.py:28-147; full tooling suite | pass | Full tooling suite passed: 605 passed, 1 skipped. |
| Release workflow validation remains green and release graph/permissions are unchanged. | scripts/validate_release_workflow.py; focused release_supply_chain run | pass | No release workflow changes are part of this closure. |

## 3. Production implementation evidence

The CI guard checks immutable action references and top-level permissions. It remains tooling-only and fails on reintroduction; no YAML parsing dependency or runtime fallback was added.

## 4. Verification executed

### Commands run

```bash
uv run python scripts/validate_workflow_hygiene.py
uv run pytest tests/tooling/test_workflow_hygiene.py tests/tooling/test_release_supply_chain.py -q --tb=short
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_workflow.py .github/workflows/release.yml
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
```

### Results

Workflow-hygiene script and release workflow validator exited 0. The full tooling suite passed: 605 passed, 1 skipped. The focused pytest command exited 0; its summary count was not preserved in the earlier output. Rust formatting check exited 0.

## 5. Invariant review

All workflow action references remain immutable or local; ordinary workflows retain least privilege. Release publication authority, graph, artifact names, and permissions are unchanged.

## 6. Failure and recovery review

Malformed/tagged references and missing or over-broad permissions fail closed in the guard tests. No runtime or release artifact recovery behavior is applicable.

## 7. Migration and compatibility review

No workflow job graph, release permission, artifact, Rust dependency, runtime, schema, or configuration contract changed in this closure.

## 8. Security review

The workflow guard adds no credentials and records no secrets. Existing workflow permission boundaries are preserved.

## 9. Documentation and operations

The validator remains executable through the repository tooling path and CI. No architecture/runtime docs were changed as part of this closure.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
No unresolved findings.

## 11. Roadmap disposition

M005 is closed. The security-hardening roadmap remains active for its independent blocked and conditional milestones.

## 12. Registry updates

M005 is marked implemented/closed in the plan, roadmap, and registry, committed with this closure record.
