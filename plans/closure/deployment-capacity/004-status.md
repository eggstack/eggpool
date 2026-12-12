# Deployment Capacity Milestone 004 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-capacity/004-public-code-owned-admission-defaults.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-4--public-code-owned-admission-defaults`

Repository baseline reviewed: `75f7f787` on branch
`feat/routing-exposure-provider-family-correction`. The plan's stated baseline
is the deployment-capacity M001 closure commit `d2095303`, which is its
ancestor. M001, M002, and M003 were closed before this milestone was
implemented, so its evidence is produced on a tree that carries all three
closures.

Implementation commits or pull requests:

- `9a1e3c11` — the implementation commit for M004: the two
  code-owned constants and the declared-public predicate in
  `rust/src/deployment.rs`, the rate resolver in
  `rust/src/request/admission_fairness.rs`, the posture projection in
  `rust/src/runtime_lifecycle/generation.rs`, the request-path wiring in
  `rust/src/server/middleware.rs`, the startup notice in
  `rust/src/server/mod.rs`, the console statement in
  `rust/src/server/dashboard/render/admin.rs`, the raised instance-wide rate
  ceiling in `rust/src/config.rs`, the focused router-level target in
  `rust/tests/public_admission_defaults.rs`, the tooling guards in
  `tests/tooling/test_deployment_profile_vocabulary.py`, the operator
  template, the runtime asset manifest, and the documentation files.
- `ae8e0d0a` — the end-to-end console evidence for M004: the profiles page of
  a running instance under a declared public posture is asserted to state the
  effective ceiling, and the startup notice is asserted to read the posture
  the generation carries.
- The commit that carries this record also carries the implementation plan's
  status change, the roadmap row, and the registry rows.

## 1. Executive finding

Milestone 004 is closed. A declared public capacity posture now supplies the
short-window admission rate the operator left unset, an explicit operator
value is never replaced, and the effective ceiling is stated on the console
and in a startup notice.

The instance had two operator-facing admission-rate leaves and no default.
An instance that declared the public capacity posture and configured one of
them ran with the other rule disabled, so one caller could take the whole
instance and the operator had to discover both keys to stop it. The posture
now fills the unset half: 120 requests per minute for one principal, and
180,000 requests per minute across the instance.

Nothing else moved. The refusal is the instance's existing short-window
admission refusal — the same `429`, the same `x-eggpool-admission-scope`
header, and the same `Retry-After` — because the default chooses which rate
applies and never creates a second limiter or a second refusal vocabulary.
`local` and inherited postures resolve exactly the rates they resolved
before, and the four concurrency authorities ADR-0013 decision 7 protects are
untouched.

The console statement is proved twice: as rendered output, and on the page a
running instance serves under a declared public posture.

Four deviations and one interpretation are recorded here.

First, the precedence lives in `rust/src/request/admission_fairness.rs`
rather than in `server/middleware.rs`. The plan said the existing
`effective_principal_rate` helper gains the third fallback as a parameter
rather than a second helper. Three surfaces read the effective rates — the
request path, the startup notice, and the console — and stating the
precedence in the middleware would have left two owners of the same rule.
The helper kept its name, its two-way intersection, and its behaviour; the
third fallback became a parameter of the resolver at
`rust/src/request/admission_fairness.rs:48`.

Second, the instance-wide rate leaf's configurable ceiling moved from 60,000
to 600,000 requests per minute. The plan's global default of 180,000 was
above the operator's own maximum of 60,000, so as written the code-owned
default would have been more permissive than any value an operator could
configure, and an operator could not have expressed the envelope the default
implies. The per-principal ceiling stays at 60,000, because one caller's
share of the instance and the instance's own envelope are different things.
The code-owned default is now expressible by an operator and excludable by
one.

Third, the plan's router-level acceptance criterion — a declared public
posture refusing with the global scope once the code-owned global capacity
is exhausted — is not satisfiable as written, and the record says so rather
than claiming it. The code-owned global capacity is 180,000 requests a
minute, so exhausting it through the router is not a test; and it is not
observable at the router at all, because the per-principal rule is always the
tighter bucket, so the remaining-allowance header never reports the global
figure. The global default is therefore proved at the limiter, where the
bucket is driven to exhaustion with distinct principals so the per-principal
rule never binds, and the refusal names the global scope at exactly the
code-owned capacity (`rust/src/request/admission_fairness.rs:500`). The
router-level target proves the half that is observable there: the
per-principal code-owned default is the rate in force, and the same
configuration without a declared posture refuses nothing.

Fourth, the plan's acceptance evidence asks for a test asserting that the
startup notice names both effective values and names no account, credential,
or upstream URL. The notice was produced inline inside the server's startup
function, where no test could reach it. The notice is now produced by one
function that returns the two effective integers
(`rust/src/server/mod.rs:1351`), and the test asserts that function's
result. The notice text is a static string with no interpolated value beyond
the two integers, so it names no account, credential, or upstream URL by
construction.

The plan's section 6 reads the precedence as a fallback chain — the
operator's rate, otherwise the member's rate tier, otherwise the code-owned
default — while its section 4 says the member's own entitlement still wins
over the code-owned default. Both readings are implemented as one chain: the
operator's value is first, the member's tier narrows the per-principal rate
and is never raised by the default, and the default is last. A member tier
below the default is not raised by it, and a member tier above it is not
lowered by it. This is the interpretation the implementation carries.

One consequence of M001's prerequisite set is worth stating: a declared
public posture requires at least one declared admission rate, so in a
running instance the posture fills exactly one half. The state in which both
defaults are in force is reachable only in a unit test of the resolver,
which is where it is exercised.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| A declared public posture supplies a per-principal default and a global default where the operator configured none | rust/src/request/admission_fairness.rs:48 | pass | The resolver fills exactly the half the operator left unset; the test at rust/src/request/admission_fairness.rs:477 shows the unset half filled and the declared half untouched. |
| An explicit operator value is never overridden | rust/src/request/admission_fairness.rs:541 | pass | Configured rates of seven and nine survive a declared public posture unchanged, and the router-level target at rust/tests/public_admission_defaults.rs:315 shows a configured per-principal rate of three still refusing at the fourth request. |
| `local` and `inherit` are unchanged | rust/src/request/admission_fairness.rs:456 | pass | Without a declared public posture the resolver returns exactly what it returned before: the member tier alone, the operator value alone, and no rate at all. The router-level target at rust/tests/public_admission_defaults.rs:368 shows the same configuration refusing nothing across one hundred and fifty requests. |
| The code-owned per-principal default is the rate in force on the request path | rust/tests/public_admission_defaults.rs:348 | pass | An instance that declares the posture and configures only the instance-wide rate is refused at the hundred and twenty-first request with the principal scope, which is the code-owned default of one hundred and twenty and not the operator's value. |
| The refusal is the existing refusal: the same status, the same scope header, the same `Retry-After` | rust/tests/public_admission_defaults.rs:288 | pass | The router-level driver reads the scope header from the response and asserts the retry delay is present. No second refusal vocabulary and no second limiter were added. |
| The console states both effective values and their source, and names no account, credential, or upstream URL | rust/src/server/dashboard/render/admin.rs:1047 | pass | The render unit test states both values with their source and asserts the page names no `api_key`, URL, address, or token. The end-to-end test at rust/tests/on_prem_admin_ui.rs:3123 renders the same page in a running instance under a declared public posture and reads the same two values off the page. |
| The startup notice states both effective values | rust/src/server/mod.rs:1351 | pass | One function produces the notice's two integers; the test at rust/src/server/mod.rs:1898 shows 120 and 600000 for a declared posture, the configured value where one exists, and nothing for an instance that did not declare one. The test at rust/src/server/mod.rs:1923 shows the notice resolves the posture through the same accessor the generation factory uses and names the ceilings the request path enforces. |
| The member's own entitlement wins over the code-owned default | rust/src/request/admission_fairness.rs:549 | pass | A member tier of thirty is not raised to the default of one hundred and twenty, a member tier of one thousand is not lowered to it, and the configured baseline and the member tier still intersect. |
| Only a declared public posture qualifies | rust/src/deployment.rs:952 | pass | The predicate is true for a declared public posture and false for an inherited public posture, a declared local posture, and an inherited local posture. |
| The code-owned global capacity is the capacity in force | rust/src/request/admission_fairness.rs:500 | pass | The global bucket is driven to exhaustion with distinct principals so the per-principal rule never binds, and the refusal names the global scope at exactly one hundred and eighty thousand admissions. |
| The posture is projected onto the generation and read, never re-resolved per request | rust/src/runtime_lifecycle/generation.rs:185 | pass | The generation carries the resolved posture beside the resolved profile, and the request path reads that projection at rust/src/server/middleware.rs:783. |
| The instance-wide rate ceiling admits the code-owned default | rust/src/config.rs:2741 | pass | The global leaf's ceiling is 600000 a minute, the per-principal leaf's stays 60000, and the test at rust/src/config.rs:4004 shows the code-owned default is expressible by an operator. |
| The operator template documents the defaults | rust/config.example.toml:447 | pass | The block names both defaults, the precedence, and the two bounds; the guard at tests/tooling/test_deployment_profile_vocabulary.py:216 fails if the template stops stating the constants. |
| The capacity vocabulary keeps one owner per concept | tests/tooling/test_deployment_profile_vocabulary.py:151 | pass | The guard's owner list now names the generation projection and the console statement, and fails if either appears or disappears without a deliberate change. |
| The posture and the defaults are proved together | rust/tests/capacity_posture.rs:137 | pass | A configuration that declares the public posture and names only the per-principal rate is accepted, because the posture asks for one declared rate and the code-owned default supplies the other half. |
| The concurrency authorities are untouched | rust/src/server/middleware.rs:783 | pass | The request path reads one projected posture and hands the existing limiter a policy. No gate, bridge, runtime, or selection lock changed, and ADR-0013 decision 7 is preserved. |

## 3. Production implementation evidence

- The constants: `rust/src/deployment.rs:283` is
  `PUBLIC_REQUESTS_PER_MINUTE_PER_PRINCIPAL: u32 = 120` and
  `rust/src/deployment.rs:292` is
  `PUBLIC_GLOBAL_REQUESTS_PER_MINUTE: u32 = 180_000`. They sit beside the
  posture vocabulary they belong to, and no second copy of either value
  exists in another module.
- The condition: `rust/src/deployment.rs:84` is
  `ResolvedCapacity::is_declared_public`, true only when the posture is
  `Public` and the declaration is `Declared`. An inherited posture never
  qualifies, however public the deployment profile is.
- The resolver: `rust/src/request/admission_fairness.rs:48` is
  `resolve_effective_policy`, with `effective_principal_rate` at line 75 and
  `effective_global_rate` at line 90. The precedence is stated once, here,
  because three surfaces read it.
- The projection: `rust/src/runtime_lifecycle/generation.rs:185` is
  `RuntimeGeneration::capacity`, beside the resolved deployment profile. The
  factory resolves the posture once at line 698, through the same authority
  that validates it, so a direct Rust caller cannot publish a generation
  whose posture was never checked.
- The request path: `rust/src/server/middleware.rs:783` builds the fairness
  policy through the shared resolver, using the projected posture and the
  member's own rate tier.
- The startup notice: `rust/src/server/mod.rs:1351` is
  `declared_public_admission_ceilings`, and `rust/src/server/mod.rs:1331`
  is the notice it feeds. The notice reads
  `declared public capacity posture admission ceiling applies` with
  `requests_per_minute_per_principal=120` and
  `global_requests_per_minute=180000`. It carries no account, credential,
  or upstream URL.
- The notice and the request path read one posture: the notice resolves it
  through `Config::capacity`, the accessor the generation factory uses, and
  the test at `rust/src/server/mod.rs:1923` shows the notice names the
  ceilings the request path enforces.
- The console statement: `rust/src/server/dashboard/render/admin.rs:696`
  renders the section, and `rust/src/server/dashboard/render/admin.rs:601`
  is the `AdmissionCeiling` bundle the page reads. The rendered statement
  is:
  "Declared public admission ceiling — This instance declares the public
  capacity posture, so the code-owned defaults fill any admission rate the
  operator left unset: 120 requests per minute per principal (code-owned
  default) and 180000 requests per minute across the instance (code-owned
  default). A configured rate always wins and is never replaced, rounded, or
  lowered; a member's own rate tier narrows the per-principal rate and is
  never raised by the default."
- The console evidence is end-to-end as well as a render: the test at
  `rust/tests/on_prem_admin_ui.rs:3123` starts an instance whose
  configuration declares the public capacity posture, signs an
  administrator in, reads `/profiles`, and asserts the page states the
  code-owned per-principal default and the operator's own instance-wide
  rate with their two sources.
- The configuration bound: `rust/src/config.rs:2741` validates the two rate
  leaves against their own ceilings — 60,000 a minute for one principal and
  600,000 a minute across the instance — and the message names the leaf and
  its own bound.
- The focused target: `rust/tests/public_admission_defaults.rs` drives the
  real router against a real instance.
- The guards: `tests/tooling/test_deployment_profile_vocabulary.py:151`
  keeps the capacity vocabulary's owner list, and line 216 fails if the
  operator template stops stating the two constants.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_admission_defaults -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test capacity_posture -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib server::tests -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_runtime_package_boundary.py
git diff --check
```

### Results

The workspace run exited 0 over the committed tree. Its 127 test binaries
reported `test result: ok`; the whole workspace reported 1,979 passed with 0
failed and 2 ignored. The two ignored tests are pre-existing,
environment-gated qualifications - a manual file-backed dashboard
time-to-first-token query-plan run and a live Ollama embedding run - and
neither is in this milestone's scope. No target reported a failure, a panic,
or an error, and the run used `--no-fail-fast` so one target's failure could
not hide another's.

The focused targets were run separately as well. `public_admission_defaults`
passed 4 tests with 0 failed, and `capacity_posture` passed 9 tests with 0
failed, the latter including the posture-and-defaults interaction test. The
console evidence's own target, `on_prem_admin_ui`, passed 25 tests with 0
failed, including the end-to-end ceiling test, and the library's
`server::tests` group passed 8 tests with 0 failed, including the
notice-agreement test.

Strict Clippy reported no finding on the default feature set and on the
`--no-default-features` set, the `--no-default-features` check compiled clean,
and `cargo fmt --check` was clean.

The tooling suite passed 538 tests with 1 skipped. Ruff reported 0 errors and
112 files already formatted, Pyright reported 0 errors over `scripts/`, the
release-document validator reported `status: pass` over seven documents, the
runtime-package-boundary validator reported `status: pass`, and the
whitespace check was clean.

### What was not verified

No throughput figure is claimed and none was measured. The milestone sets an
admission ceiling; it does not measure how fast an instance serves, so the
rate an operator should configure is an arithmetic they perform against
their own traffic, not a figure this record asserts. The posture-labelled
qualification is `deployment-capacity` M006, blocked on `public-deployment`
M008.

The plan's router-level criterion for the code-owned global capacity was not
verified as written, and the record does not claim it was. The capacity is
180,000 requests a minute, the per-principal rule is always the tighter
bucket, and the router cannot observe the global figure. The global default
is verified at the limiter instead, and the router-level target verifies the
per-principal default.

## 5. Invariant review

- An explicit operator value always wins. The resolver's first arm is the
  operator's value, and the router-level target proves a configured
  per-principal rate of three still refusing at the fourth request.
- `local` and `inherit` are byte-identical to the baseline. The resolver
  returns `None` for the unset half when the posture does not qualify, and
  the router-level target shows the same configuration refusing nothing.
- One refusal vocabulary. The default chooses the rate; the limiter, the
  status, the scope header, and the retry delay are unchanged.
- No second limiter. The existing token bucket is the only short-window
  admission control, and the default only chooses its capacity.
- The member's own entitlement wins over the code-owned default. A member
  tier below the default is not raised by it, and a tier above it is not
  lowered by it.
- No posture is a permission. The default bounds admission; it never widens
  authentication, authorization, model policy, budget enforcement, or
  exposure.
- The concurrency authorities are untouched. The request path reads one
  projected posture and hands the existing limiter a policy; the single
  SQLite gate, the streaming bridge, the `current_thread` runtime, and the
  routing selection lock are unchanged, and ADR-0013 decision 7 is
  preserved.
- Diagnostics are secret-free and bounded: two integers and a scope name.
- The notice and the request path read one posture. The startup notice
  resolves the posture through the same accessor the generation factory
  uses, so a running instance cannot observe a posture the notice did not
  name, and the console reads the published generation's posture.
- The posture stays restart-required. No reload row was added and no
  configuration leaf was added, so the reload policy's table and the
  compatibility oracle fixture are unchanged.

## 6. Failure and recovery review

- The defaults are constants read per request. There is no new state and no
  new failure mode, and a refusal is the limiter's existing refusal.
- The token bucket stays process-local and ephemeral across restarts, exactly
  as it is today.
- A reload that changes an operator-configured rate stays live, exactly as
  it is today. The posture itself is restart-required, so a running instance
  never observes two postures and therefore never observes two sets of
  defaults.
- A generation swap carries the posture with it, so a request never observes
  a posture the published generation does not carry.
- A compatibility construction that does not run the factory's fail-closed
  gate resolves to no declared posture, so the defaults never apply to a
  generation whose posture was never checked.
- The console reads the live posture through the runtime lease, so a
  degraded runtime shows no ceiling rather than a stale one.

## 7. Migration and compatibility review

No migration, no schema change, no stored state, and no configuration leaf.
An instance that did not declare a public posture keeps its current rates,
including no rate at all where the operator configured none.

The one observable change is on an instance that declares a public posture
and leaves one of the two admission rates unset: that rate now has a value
it did not have. That is the milestone's purpose, and the operator is told
the value on the console and at startup.

One configuration bound moved. The instance-wide admission rate's
configurable ceiling moves from 60,000 to 600,000 requests per minute, so
the code-owned default of 180,000 is expressible by an operator and the
operator's own maximum is never stricter than the default. A file that set
a value above 60,000 was refused at load before this change and is accepted
now; a file that set a value at or below 60,000 is unaffected.

The operator template changed, so the runtime asset manifest's digest for
`rust/config.example.toml` was refreshed and the pinned
`rust_owned_runtime_assets_are_complete_and_hash_locked` test passes
against the new digest.

`[database].worker_threads` is not touched here; that is M005's question,
and its draft record is
`plans/adrs/ADR-0038-the-storage-read-isolation-promise.md`.

## 8. Security review

- Authentication and authorization are untouched. The milestone adds no
  route, no principal, and no credential.
- Secret handling is unchanged. The notice carries two integers and the
  console statement carries two integers and a scope name. Neither names an
  account, a credential, or an upstream URL, and the console test asserts
  that.
- Denial of service: the milestone adds work to an admission path that
  already existed, and bounds it by the posture's own defaults. It creates
  no queue and no new state.
- Privilege bounds: a posture bounds admission only. It never widens
  authentication, authorization, model policy, budget enforcement, or
  exposure.
- Audit behavior is unchanged. No audit event was added or removed, and no
  new public route was mounted.
- The console statement sits behind the existing authenticated console.

## 9. Documentation and operations

- `docs/deployment.md:165` publishes the two defaults, the precedence, and
  the arithmetic that sizes a bucket for a target request rate, and states
  that the effective ceiling is shown on the console and at startup.
- `docs/model-limits.md:157` states the two rate bounds, the code-owned
  public defaults, and the precedence, and points at the capacity-posture
  section for the arithmetic.
- `rust/config.example.toml:447` names the defaults, the precedence, and the
  two bounds in the admission-fairness block.
- `architecture/deep-dive-request-lifecycle.md:36` names the resolver and
  the precedence, and states that the posture is projected onto the
  generation.
- `CHANGELOG.md` carries the change under Unreleased.
- Guards: `tests/tooling/test_deployment_profile_vocabulary.py` fails if the
  capacity vocabulary's owner list drifts or if the operator template stops
  stating the two constants.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The plan's router-level criterion for the code-owned global capacity cannot be met as written | The code-owned global capacity is 180,000 requests a minute and is never the binding bucket against the per-principal rule, so the router cannot observe or exhaust it | None required for this milestone; the capacity is verified at the limiter and the deviation is recorded in section 1 |
| low | The instance-wide rate leaf's configurable ceiling moved from 60,000 to 600,000 requests per minute | A configuration that set a value above 60,000 was refused at load before and is accepted now | None required; the move is what makes the code-owned default expressible, and it is recorded in section 7 |
| low | The plan's section 6 and section 4 read the precedence differently | A fallback chain and a winning entitlement describe the same rule once the chain is stated once | None required; the interpretation is recorded in section 1 and the resolver states one order |
| low | No admission throughput was measured against a representative public deployment | The operator's sizing remains an arithmetic they perform | None required; the posture-labelled qualification is `deployment-capacity` M006, blocked on `public-deployment` M008 |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 004 is closed, and the next dependency may proceed. The milestone's
exit conditions are met: a declared public posture supplies the rate the
operator left unset, an explicit operator value is never replaced, `local`
and inherited postures are unchanged, the refusal is the instance's
existing refusal, and the console and the startup notice state both
effective values.

Milestone 005 stays blocked on its own accepted decision, and its draft
record is proposed, not accepted. Milestone 006 stays blocked on
`public-deployment` M008.

## 12. Registry updates

The registry and the source roadmap are updated in the same commit as this
record: `plans/registry.md` moves the M004 plan row from `ready` to
`implemented`, adds a closed-milestone row pointing at
`plans/closure/deployment-capacity/004-status.md`, and names the milestone
in the deployment-capacity subsystem row;
`plans/subsystems/deployment-capacity-roadmap.md` moves row 4 from `ready`
to `closed` with the closure-record path; and
`plans/implementation/deployment-capacity/004-public-code-owned-admission-defaults.md`
moves its status from `ready` to `implemented`.
