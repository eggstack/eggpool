# Public Deployment Milestone 011 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/011-free-model-admission.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-11--free-model-admission-and-explicit-zero-pricing`

Repository baseline reviewed: `4d7c41dc` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `e1f06dfbe73a6cd87ceba5ee5fe25889f9d62378` — the M011 free-model admission, the explicit tariff price status, the machine-readable listing, and the `eggpool tariff export` command.

## 1. Executive finding

M011 is implemented: an explicit complete free tariff remains distinct from an absent tariff through admission, settlement, the admin surface, and machine-readable export. Under allowance accounting, a complete free row permits a zero member-ledger hold while per-user and instance cost holds remain; an unpriced path returns the typed refusal rather than becoming free. Focused publication and ledger targets pass. The parent session ran the full workspace serial suite; it exited 0 with 109 test-result lines, 1661 passed, 0 failed, and 2 ignored.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Free is an explicit complete zero-price row; an absent row is not free. | `rust/src/billing/tariff.rs:132-203`; `rust/assets/db/migrations/0074_billing_settlement.sql:11-23`; `rust/src/billing/tariff.rs:307-318` | pass | Write validation and the existing database constraint require all four components to be zero when `free` is true. |
| A no-balance member can use an explicitly free model and gets a persisted zero split with a request. | `rust/src/coordinator/publication.rs:951-1005`; `rust/tests/coordinator_publication.rs:324-380` | pass | Test observes a zero-valued active split and publication rows `(1,1,1,1)`. |
| A priced model remains balance-gated; refusal writes no publication rows and releases the claim. | `rust/tests/coordinator_publication.rs:270-321` | pass | Zero-balance paid admission remains `InsufficientFunds`, with `(0,0,0,0)` rows and no active claim. |
| Free admission does not waive per-user or instance cost/usage budgets. | `rust/src/coordinator/publication.rs:923-949,990-1002`; `rust/tests/coordinator_publication.rs:384-531` | pass | Both tests retain projected-cost and token holds and refuse the next request at the hard limit. |
| An unpriced path under accounting returns a typed refusal transactionally, with no request/attempt rows and a released claim. | `rust/src/coordinator/publication.rs:951-984`; `rust/tests/coordinator_publication.rs:533-571` | pass | `ModelNotPriced`; rows `(0,0,0,0)` and active claim count zero. |
| Refusal is `409 model_not_priced`, distinct from insufficient funds, without sensitive identifiers or an amount/top-up hint. | `rust/src/coordinator/endpoints.rs:201-230,312-315,2226-2244`; `rust/src/coordinator/publication.rs:203-226` | pass | The endpoint test checks the stable code/message and absence of model, credential, and microdollar details; the error variant carries no hint. |
| The same unpriced request remains unaffected when allowance accounting is off. | `rust/src/coordinator/publication.rs:629-631,980-981`; `rust/tests/coordinator_publication.rs:574-590` | pass | Accounting-only refusal is gated separately from the tariff snapshot. |
| The operator admin surface/write path distinguishes priced, free, and unpriced per provider/model. | `rust/src/server/dashboard/billing.rs:199-204,265-302`; `rust/src/server/dashboard/render/billing.rs:50-58,472-507` | pass | Rendering test exercises all three states; the write path validates the explicit free marker and full prices. |
| Machine-readable tariff listing preserves all three states without adding an HTTP route. | `rust/src/billing/tariff.rs:25-131`; `rust/tests/billing_ledger.rs:941-1031`; `rust/src/cli.rs:60-64,157-169`; `rust/src/runtime.rs:105-106,165-178` | pass | JSONL integration test observes priced/free/unpriced and null prices for unpriced paths. CLI export is the selected surface. |
| A free completion records `free=1`, amount zero, no posting, zero shortfall, unchanged balances, and a settled split. | `rust/tests/billing_ledger.rs:616-692` | pass | Covered with settlement enabled. |
| Operator/API documentation reflects the three-state contract and unpriced refusal. | `architecture/deep-dive-billing.md:231-263`; `docs/deployment.md:382-411`; `docs/api-reference.md:66-75`; `CHANGELOG.md:17-24` | pass | Required contract text is present; no documentation-validator result is asserted here. |
| No rate tier, TPS/capacity, deployment-profile, schema, or configuration expansion. | `plans/implementation/public-deployment/011-free-model-admission.md:67-73,148-153`; existing tariff constraint at `rust/assets/db/migrations/0074_billing_settlement.sql:11-23` | pass | These remain outside M011; the existing tariff schema already stores `free`. |

## 3. Production implementation evidence

- `rust/src/coordinator/publication.rs:203-226,273-288,521-524` adds the distinct `PublicationError`/`TransactionOutcome::ModelNotPriced` path. `:629-631` widens the tariff snapshot gate when either billing or accounting is enabled, while `:980` refuses only when accounting is enabled and the snapshot has no complete revision.
- `rust/src/coordinator/publication.rs:923-949,951-1005` keeps per-user and instance budget checks ahead of the tariff split, captures the free fact with the revision, and sets only the member ledger hold to zero for a complete free row. The zero split is still written in the same publication transaction.
- `rust/src/coordinator/endpoints.rs:201-230,312-315,798-805` maps the outcome to the shared HTTP status authority and stable `409` code. The focused endpoint test at `:2226-2244` checks the static, secret-free response.
- `rust/src/server/dashboard/billing.rs:199-204,265-302` supplies the catalogued tariff rows and validates tariff edits; `rust/src/server/dashboard/render/billing.rs:50-58` renders three explicit labels. `rust/src/billing/tariff.rs:25-131` and `rust/tests/billing_ledger.rs:941-1031` provide the three-state JSONL projection and regression coverage.
- There was no pre-existing machine-readable tariff listing to preserve. M011 requires a listing but its work package C forbids a new route (`plans/implementation/public-deployment/011-free-model-admission.md:116-122`). Existing machine-readable exports use CLI commands (`eggpool audit export` and `eggpool settlements export`, `rust/src/cli.rs:54-64`); therefore `eggpool tariff export` is the faithful CLI JSONL surface, not an HTTP route. The CLI argument and runtime dispatch are at `rust/src/cli.rs:157-169` and `rust/src/runtime.rs:105-106,165-178`.
- No ledger production change was needed. The existing zero-hold funding test is `rust/src/billing/ledger.rs:1324-1328`; free settlement behavior is covered by `rust/tests/billing_ledger.rs:616-692`.

## 4. Verification executed

### Commands run

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --test coordinator_publication -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_ledger -- --test-threads=1
~~~

### Results

- Formatting: exit 0.
- Strict workspace Clippy, default and `--no-default-features`: exit 0 for both commands.
- Workspace `cargo check --no-default-features`: exit 0.
- `coordinator_publication`: 19 passed, 0 failed.
- `billing_ledger`: 11 passed, 0 failed.

### Red-to-green evidence

- After the M011 unpriced gate landed, `rust/tests/on_prem_budgets.rs` and `rust/tests/on_prem_plans.rs` each failed with the typed refusal instead of expected admission. The gate correctly refused an unpriced path; each target's shared fixture left the model unpriced, so these were fixture failures rather than a product defect.
- The correction inserted a complete priced tariff row inside each failing test only, through `eggpool::billing::tariff::set_path`, with `free: false` and prices `1_000_000 / 1_000_000 / 0 / 0`. The actor was `budget-admin` in `on_prem_budgets.rs` and `plan-admin` in `on_prem_plans.rs`. The production gate was not changed or relaxed.
- The price does not size the hold: `hold_microdollars = budget_hold.map_or(projected_cost, |(_, hold)| hold.microdollars)`, so the split remains non-zero and the existing `split.0 > 0` and `split.1 > 0` assertions still hold. The row was kept inside those tests because 41 sibling tests in `on_prem_budgets` and 14 in `on_prem_plans` depend on the model remaining unpriced.
- After correction, `on_prem_budgets` reported 42 passed and `on_prem_plans` reported 15 passed. The full serial workspace suite then exited 0 with 109 test-result lines, 1661 passed, 0 failed, and 2 ignored.

### Commands run

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
~~~

### Results

- `cargo fmt --all -- --check`: exit 0.
- Strict workspace Clippy, default features: exit 0.
- Strict workspace Clippy, `--no-default-features`: exit 0.
- Workspace `cargo check --no-default-features`: exit 0.
- Full serial workspace suite (`--no-fail-fast -- --test-threads=1`): exit 0; 109 test-result lines; 1661 passed, 0 failed, 2 ignored.
- Tooling suite (`uv run pytest tests/tooling/ -q --tb=short`): exit 0; 384 passed, 1 skipped.
- `uv run ruff format --check scripts/ tests/tooling/`: exit 0; 91 files already formatted.
- `uv run ruff check scripts/ tests/tooling/`: exit 0; All checks passed!
- `uv run pyright scripts/`: exit 0; 0 errors, 0 warnings, 0 informations.
- `uv run python scripts/validate_release_docs.py`: exit 0; `{"docs_checked": 7, "production_release": "published 0.8.3", "python_reference": "historical external artifacts", "status": "pass", "targets": ["linux-aarch64","linux-x86_64","macos-arm64"], "version": "0.8.3"}`.

## 5. Invariant review

- The free marker is attached to a complete tariff revision for a provider/model pair; it is not inferred from missing data (`rust/src/coordinator/publication.rs:951-980`; `rust/src/billing/tariff.rs:47-80`).
- A free row changes only the ledger split hold. The earlier per-user and instance holds still use projected usage/cost (`rust/src/coordinator/publication.rs:923-949,990-1002`; tests at `rust/tests/coordinator_publication.rs:384-531`).
- Refusals occur before publication rows are committed, and the tested outcomes leave no request/attempt/reservation/decision rows and no active claim (`rust/tests/coordinator_publication.rs:270-321,533-571`).
- Free settlement remains an immutable zero-value fact, without a zero posting or balance change (`rust/tests/billing_ledger.rs:657-692`).
- The three states remain separate in both admin rendering and machine-readable output (`rust/src/server/dashboard/render/billing.rs:50-58`; `rust/src/billing/tariff.rs:47-80`).

## 6. Failure and recovery review

Unpriced and unfunded outcomes use the existing publication rollback path (`rust/src/coordinator/publication.rs:457-525`); the focused tests confirm zero publication rows and released claims. Free requests retain an auditable zero split, and zero settlement completes with no posting (`rust/tests/coordinator_publication.rs:324-380`; `rust/tests/billing_ledger.rs:616-692`). The tariff snapshot and split remain inside the existing publication transaction; no second transaction, network call, retry path, or new in-memory free state is introduced. The supplied focused evidence does not independently exercise process restart or cancellation during a free request; those paths are not changed by M011. The two post-gate fixture failures were corrected by adding priced rows only inside the failing tests; the unpriced refusal path was not relaxed.

## 7. Migration and compatibility review

The plan requires no schema or migration change and no configuration leaf (`plans/implementation/public-deployment/011-free-model-admission.md:148-153`). The existing migration v74 stores the explicit marker and enforces all-zero components for free tariffs (`rust/assets/db/migrations/0074_billing_settlement.sql:11-23`). The behavior change is confined to allowance accounting: free rows no longer require member balance, and incomplete tariffs now fail closed; accounting-off publication remains unaffected (`rust/tests/coordinator_publication.rs:574-590`). No rate tiers, TPS/capacity controls, or profile changes are claimed (`plans/implementation/public-deployment/011-free-model-admission.md:67-73`).

## 8. Security review

`ModelNotPriced` is a unit error with no user, model, amount, or credential payload (`rust/src/coordinator/publication.rs:225-226`). The endpoint uses a static message and its regression test checks that model, credential, and microdollar details are absent (`rust/src/coordinator/endpoints.rs:312-315,2226-2244`). The operator listing is an explicit CLI export of tariff facts; no public HTTP route is added. No secret-bearing data is added to persistence or diagnostics by this change.

## 9. Documentation and operations

The billing deep dive documents the zero member hold, retained operator budgets, unpriced refusal, and three tariff states (`architecture/deep-dive-billing.md:231-263`). The deployment guide documents the three states and accounting behavior (`docs/deployment.md:382-411`); the API reference describes `409 model_not_priced` beside `402 insufficient_balance` (`docs/api-reference.md:66-75`); and the changelog records the correction and no-migration/no-config boundary (`CHANGELOG.md:17-24`). Operators can use `eggpool tariff export` for JSON Lines, with `--out` defaulting to stdout (`rust/src/cli.rs:157-169`). Documentation validation passed: `uv run python scripts/validate_release_docs.py` exited 0.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| None | No unresolved implementation, security, migration, or high-severity finding was identified in the reviewed M011 evidence. | None identified. | No corrective action. |

## 11. Roadmap disposition

M011 is closed; the next dependency may proceed. The production boundary, focused regression targets, default/no-default checks, full workspace suite, and tooling suite support closure. The full serial workspace suite exited 0 (109 test-result lines; 1661 passed, 0 failed, 2 ignored), and the tooling suite exited 0 (384 passed, 1 skipped). No external or operational evidence is outstanding for this milestone. This closure makes no claim of rate tiers, TPS enforcement, upstream capacity, or profile changes.

## 12. Registry updates

The implementation-plan status line is now `implemented`. In the same change set, the parent session reconciled `plans/registry.md` and the roadmap section-12 cell in `plans/subsystems/public-deployment-roadmap.md`. This worker did not edit either file.