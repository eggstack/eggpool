# Request Admission and Wire Milestone 011 — Closure Status

Status: corrective pass required

Corrective pass: `plans/implementation/request-admission-wire/012-canonical-usage-boundary-cases.md`, `plans/implementation/dashboard/015-console-cache-read-share-unification.md`, `plans/implementation/operations-cli/004-operator-cost-repricing-convention-boundary.md`, and `plans/implementation/planning-governance/003-milestone-identifier-and-closure-claim-discipline.md` — an independent audit at baseline `b407ea6c` found that a valid cached Anthropic streaming response fails its usage frame as a malformed provider event, that a provider that reports no cache counter yields no client-facing total, that the console publishes a second cache-read share under a hit-rate label, and that the operator re-pricing path prices a row written under the earlier convention as though it carried the current one. These milestones correct those findings. The implementation commit named below is unchanged, and the production correction it carries is not withdrawn.

Source implementation plan:

- plans/implementation/request-admission-wire/011-canonical-usage-cache-accounting.md

Source subsystem roadmap:

- plans/subsystems/request-admission-wire-roadmap.md#7-milestones

Repository baseline reviewed: 5628614ad3530d7fb60e964ab8220c523a1da8a8 on branch feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- `ef9e897594d303bdd96c66a1d952f41351b02ac5` — the implementation commit that carries the routing-selection M010, the request-admission-wire M011, and the coordinator-lifecycle M001 change sets. The baseline reviewed for this milestone is `5628614ad3530d7fb60e964ab8220c523a1da8a8`.

## 1. Executive finding

The production correction is present: canonical input_tokens is uncached input, the provider-reported prompt count is retained separately, and the wire kernel derives prompt, total, quota, and cache-read-share quantities once. The codecs and downstream consumers use that convention, and focused default/no-default checks passed in the restored working tree (rust/crates/eggpool-wire/src/ir.rs:813-935; plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md:128-190).

The three acceptance tests the implementation plan names in its work package C now exist, and each one fails on a deliberate revert of the single derivation point (plans/implementation/request-admission-wire/011-canonical-usage-cache-accounting.md:218-222; :321-328). One usage record per protocol passes through that one derivation, and the quota charge, the billed amount, and the published share agree across OpenAI, Anthropic, and Gemini; a cache read is priced once, at its own price, for each protocol; and a fully cached OpenAI prompt and a fully cached Anthropic prompt of equal size publish the same share. Reverting the derivation restores the pre-correction disagreement: the OpenAI record's uncached input becomes 10 instead of 7, the fully cached OpenAI record's becomes 100 instead of 0, and the OpenAI settlement becomes 57 instead of 48 because the cached tokens are billed a second time as regular input.

A real cached run would change the reported input component and can change both the billed amount and published share for post-change cached traffic, as ADR-0037 specifies. No live external-provider request or production billing run was performed; the local settlement test uses a loopback provider fixture and an intentionally unreachable delivery endpoint (rust/tests/billing_settlement.rs:1023-1050; :1179-1188).

The parent's complete serial workspace suite is green at the reviewed tree: 123 test targets reported, 1,910 tests passed, 0 failed, and 2 ignored. The tooling suite is green at 517 passed and 1 skipped. Two tooling guards follow this correction instead of contradicting it, and the published cache-read-share definition was rewritten to keep the one-sentence rule; every adjustment is recorded in section 4.

An audit at baseline `b407ea6c` contradicts three statements above and is recorded in section 4 and in the section 10 findings. The console figure does not agree with the published share: the cache page reads the shared projection, but the per-account and per-model tables compute their own ratio in SQL and the overview page computes a third one in Rust. The Anthropic streaming path does not reach the shared derivation: a valid cached Anthropic response fails its usage frame as a malformed provider event, so the streaming and finite paths disagree. A provider that reports no cache counter yields no client-facing total. The production correction itself is present and is not withdrawn — the canonical convention, the single derivation, the reported-count persistence, and the settlement and quota consumers are as this record describes — and the four findings are boundary cases of it. The disposition is therefore a corrective pass required rather than a closed one.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The accepted convention defines input as uncached input, preserves the provider's reported count, and derives prompt/total/quota/share from one pure owner. | plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md:128-190; rust/crates/eggpool-wire/src/ir.rs:813-935 | pass | ADR-0037 is accepted; absent source counters remain absent, while the quota fold retains its documented missing-value and saturation behavior. |
| OpenAI-family, Anthropic, and Gemini usage decode to the same canonical input/cache meaning; Gemini cache status follows reported data and malformed cache counts fail closed. | rust/crates/eggpool-wire/src/codecs.rs:1456-1522; rust/crates/eggpool-wire/src/additional_codecs.rs:1470-1546; rust/tests/wire_codecs.rs:626-778; rust/tests/usage_accounting_consumers.rs:262-272 | partial | The fixture covers OpenAI, Anthropic, Gemini, target-protocol projection, unreported cache detail, and a cache subset larger than the prompt. A Gemini usage object without `cachedContentTokenCount` reports `NotReported` with an absent cache counter, never zero. The finite decoders behave as this row describes. The streaming Anthropic path does not: the streaming usage validation requires the reported prompt count to contain the cache read (rust/crates/eggpool-wire/src/stream.rs:1246-1249, calling rust/crates/eggpool-wire/src/ir.rs:853) while the Anthropic arm supplies an input count that excludes the cache read by construction (rust/crates/eggpool-wire/src/stream.rs:1235-1244), so a valid cached Anthropic frame fails as a malformed provider event (rust/crates/eggpool-wire/src/stream.rs:1313). |
| Target-protocol usage is projected correctly and native passthrough remains byte-identical. | rust/tests/wire_codecs.rs:714-744; rust/tests/wire_qualification.rs:325-378 | pass | The finite qualification compares canonical/client projections across all fifteen transformations and checks native bodies against their original bytes. |
| The quota reader uses the shared derivation and preserves saturating over-count behavior. | rust/src/routing/router.rs:612-624; rust/tests/routing_claims.rs:160-178 | pass | Restored routing_claims target passed; its cached case expects 7 uncached + 3 cache-read + 2 output tokens, not the 15-token raw sum. |
| Settlement prices uncached input and cache-read tokens separately and keeps the reported-counter gate. | rust/src/coordinator/finalization.rs:668-679; rust/src/billing/settlement.rs:16-57; rust/tests/billing_settlement.rs:1179-1188; rust/tests/usage_accounting_consumers.rs:246-273 | pass | The loopback end-to-end test demonstrates the OpenAI-shaped fixture amount of 48 and separate 7/3/2 counters, and the per-protocol settlement regression prices the cache read once at its own price for each of the three protocols. |
| Public cache-read share uses canonical prompt tokens, and the dashboard uses the shared projection. | rust/src/public_stats.rs:787-798; rust/src/db/repositories.rs:1015-1036; rust/tests/public_site_stats_period.rs:501-532; rust/tests/dashboard_filters.rs:98-128; rust/tests/usage_accounting_consumers.rs:275-334 | partial | The restored stored-row tests produce 30.0% from 7 uncached + 3 cached, and the cross-protocol regression publishes the same 100.0% share for a fully cached OpenAI prompt and a fully cached Anthropic prompt of equal size. That regression fails on the deliberate revert, so the published share is shown to depend on the derivation. The published share is correct. The dashboard is not one projection: the cache page reads the shared projection (rust/src/db/repositories.rs:1019-1022), the per-account and per-model ratios are computed in SQL with the cache write inside the denominator (rust/src/db/repositories.rs:1085, rust/src/db/repositories.rs:1154), and the overview card derives a third ratio in Rust (rust/src/server/dashboard/render/overview.rs:647-656). |
| User and instance budget token usage counts the canonical prompt once; retry/settlement retains one logical request. | rust/src/coordinator/finalization.rs:766-820; rust/tests/on_prem_budgets.rs:150-230; rust/tests/on_prem_global_budgets.rs:533-623 | pass | Both restored targets passed; the global fixture expects 57 tokens and 25 microdollars across the failed attempt and the final cached retry. |
| Legacy operator repricing uses uncached input and separate cache-read pricing. | rust/src/operations/operator.rs:1008-1030; rust/tests/operations_o007.rs:526-580 | partial | Restored target expects 48 for 7 uncached + 3 cache-read + 2 output tokens, and that fixture is a row written under the current convention. The path applies the current convention to every row (rust/src/operations/operator.rs:1009) and writes the result to the stored request (rust/src/operations/operator.rs:774), so a row written under the earlier convention, whose stored input count still contains the cache read, is priced with those tokens counted twice. No operator surface states that boundary. |
| Streaming success persists both normalized input and provider-reported prompt count. | rust/src/coordinator/streaming/terminal.rs:717-752; rust/tests/coordinator_c009.rs:778-823 | pass | The native SSE fixture persists input 7, reported prompt 10, and cache read 3. |
| Historical rows are not rewritten; public and operator documentation states the mixed-window boundary. | plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md:202-230; docs/api-reference.md:270-276; docs/deployment.md:314-324 | partial | Pre-change rows retain their original convention; a mixed window can understate cache-read share. No backfill is claimed. The public documentation states the boundary; the operator's cost-recomputation documentation does not state it for the figure the operator re-prices and writes back. |
| One usage record per protocol produces one quota charge, one billed amount, one published share, and one console figure. | rust/tests/usage_accounting_consumers.rs:161-244; rust/src/routing/router.rs:612-624 | partial | The cross-protocol regression derives each protocol's canonical counters once and reads all four consumers from them; the four figures are identical across the three protocols and equal the expected absolute values. The console figure in that regression is read from the shared projection, while the console pages publish the derived ratios named in the dashboard row above. Separately, a provider that reports no cache counter yields no canonical prompt size (rust/crates/eggpool-wire/src/ir.rs:888-897) and therefore no client-facing total (rust/crates/eggpool-wire/src/codecs.rs:1541). |
| The required complete serial workspace suite is green. | cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1 | pass | The parent's serial run completed with exit 0: 123 test targets reported, 1,910 tests passed, 0 failed, and 2 ignored. |
| No live provider/billed run was performed. | Worker verification record; the plan permits an explicit no-live-run statement. | not run | The loopback settlement fixture is not a live upstream or a measured production charge. |

## 3. Production implementation evidence

- rust/crates/eggpool-wire/src/ir.rs:813-935 documents the uncached-input convention, adds input_tokens_reported, checks prompt-minus-cache subtraction, and owns CanonicalUsage::accounting() for prompt tokens, canonical total, quota tokens, and cache-read share. The separate aggregate-count helper keeps the stored-row convention explicit.
- rust/crates/eggpool-wire/src/codecs.rs:1456-1522 normalizes OpenAI prompt counters and Anthropic native uncached counters. rust/crates/eggpool-wire/src/additional_codecs.rs:1470-1546 applies the same convention to Gemini, including cachedContentTokenCount; a counter larger than the prompt is rejected rather than clamped.
- Outbound encoders project the canonical count onto the target protocol. The wire_codecs regression asserts OpenAI/Responses prompt totals, Anthropic uncached input, and Gemini's reported prompt/cache fields (rust/tests/wire_codecs.rs:714-744). Native passthrough behavior is guarded by the finite qualification (rust/tests/wire_qualification.rs:325-378).
- Quota reads usage.accounting().quota_tokens (rust/src/routing/router.rs:612-624). Settlement retains its required-counter predicate and assembles each priced component from the normalized finalization data (rust/src/coordinator/finalization.rs:668-679; rust/src/billing/settlement.rs:16-57). The budget path reconstructs prompt size through the same accounting type (rust/src/coordinator/finalization.rs:766-820).
- Public statistics delegates its share formula to the wire-owned aggregate helper (rust/src/public_stats.rs:787-798); the dashboard repository publishes the same share through that helper and derives its own denominator from the same canonical convention (rust/src/db/repositories.rs:1015-1036). The operator's historical repricing path reads uncached input and separate cache components (rust/src/operations/operator.rs:1008-1030).
- Streaming terminal success carries normalized and reported counts into finalization (rust/src/coordinator/streaming/terminal.rs:717-752), and storage persists the provider-reported field beside normalized counters (rust/src/coordinator/finalization.rs:450-505).
- No M011 schema migration, configuration leaf, tariff, price, or protocol was added; stored rows are not backfilled. The historical boundary is stated in ADR-0037 and the public/operator documentation cited above.

## 4. Verification executed

### Commands run

Restored-state focused commands (all exited 0):

    cargo test --manifest-path rust/Cargo.toml --test wire_qualification -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test billing_settlement -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test public_site_stats_period -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test dashboard_filters -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test on_prem_budgets -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test on_prem_global_budgets -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test operations_o007 -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test wire_codecs -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test wire_stream -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test coordinator_c009 stream_persists_uncached_input_and_provider_reported_prompt_count_separately -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test usage_accounting_consumers -- --test-threads=1
    cargo fmt --manifest-path rust/Cargo.toml --all -- --check
    cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
    cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
    cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings

The focused restored targets passed, including the streaming persistence regression and the three new acceptance regressions; the usage_accounting_consumers target reported 3 passed and 0 failed. Formatting, strict default Clippy, no-default check, and no-default Clippy passed.

The parent's complete serial command completed with exit 0:

    cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1

The run reported 123 test targets, 1,910 tests passed, 0 failed, and 2 ignored, and no target reported a failure.

One worker attempt at that command exceeded its own 300-second limit while public_member_surface was running, so that attempt produced no suite total and no suite result is claimed from it. The parent's completed run is the suite result named above.

### Deliberate-revert evidence

The following were temporary local demonstrations only. Each changed target was restored from its byte backup, cmp matched after restoration, and the focused restored-state target then passed.

D4 — temporarily reverted the canonical wire normalization and reran the affected targets:

    cargo test --manifest-path rust/Cargo.toml --test wire_qualification -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test billing_settlement -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test public_site_stats_period -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test dashboard_filters -- --test-threads=1

Observed: usage_zero_missing_and_cache_status_match_the_python_contract failed with left: Some(10), right: Some(7); the finite oracle test w012_compares_all_fifteen_finite_transformations_to_python also failed with an OpenAI prompt-token mismatch (12 versus 10). The paid-settlement test reported 57 instead of 48. The public-stats and dashboard targets unexpectedly exited 0 under this revert: their fixtures insert canonical stored rows directly, so this does not demonstrate a decoder-to-public-figure failure. In the wire oracle test, the input assertion failed before its later cache-share assertion ran.

D5 — temporarily reverted budget prompt accounting and reran:

    cargo test --manifest-path rust/Cargo.toml --test on_prem_budgets -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test on_prem_global_budgets -- --test-threads=1

Observed: concurrent_last_request_reservations_cannot_over_admit and global_retry_and_settlement_count_one_logical_request failed. The global assertion requires token_count == 57 and cost_microdollars == 25; no reverted bucket value is claimed beyond the captured test failure.

D6 — temporarily reverted operator repricing and reran:

    cargo test --manifest-path rust/Cargo.toml --test operations_o007 -- --test-threads=1

Observed: operator_repricing_uses_uncached_input_and_separate_cache_read failed; the reverted cost was 39 rather than the expected 48.

D7 temporarily reverted the same single derivation point, CanonicalUsage::uncached_input_tokens, and reran the three new acceptance regressions:

    cargo test --manifest-path rust/Cargo.toml --test usage_accounting_consumers -- --test-threads=1

All three failed, and the failing observations are the pre-correction disagreement itself:

<pre><code>running 3 tests
test canonical_usage_agrees_across_quota_settlement_public_share_and_console ... FAILED
test fully_cached_openai_and_anthropic_publish_equal_cache_share ... FAILED
test settlement_prices_reported_cache_reads_once_for_each_protocol ... FAILED

---- canonical_usage_agrees_across_quota_settlement_public_share_and_console stdout ----

thread &#39;canonical_usage_agrees_across_quota_settlement_public_share_and_console&#39; (13158889) panicked at tests/usage_accounting_consumers.rs&#58;169&#58;9:
assertion &#96;left == right&#96; failed: OpenAI uncached input
  left: Some(10)
 right: Some(7)

---- fully_cached_openai_and_anthropic_publish_equal_cache_share stdout ----

thread &#39;fully_cached_openai_and_anthropic_publish_equal_cache_share&#39; (13158890) panicked at tests/usage_accounting_consumers.rs&#58;303&#58;9:
assertion &#96;left == right&#96; failed: fully-cached-openai uncached input
  left: Some(100)
 right: Some(0)

---- settlement_prices_reported_cache_reads_once_for_each_protocol stdout ----

thread &#39;settlement_prices_reported_cache_reads_once_for_each_protocol&#39; (13158891) panicked at tests/usage_accounting_consumers.rs&#58;256&#58;9:
assertion &#96;left == right&#96; failed: OpenAI cache read is priced once
  left: 57
 right: 48

test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s</code></pre>

The 57 against the expected 48 is the double-billed cache read: the reverted derivation counted the OpenAI prompt's 10 tokens as regular uncached input on top of the 3 cache-read tokens, so the amount became 30 plus 24 plus 3 instead of 0 plus 24 plus 3.

The shared derivation was observed directly under the same revert:

    cargo test --manifest-path rust/Cargo.toml --test wire_qualification -- --test-threads=1

<pre><code>test usage_zero_missing_and_cache_status_match_the_python_contract ... FAILED
test w012_compares_all_fifteen_finite_transformations_to_python ... FAILED

---- usage_zero_missing_and_cache_status_match_the_python_contract stdout ----

thread &#39;usage_zero_missing_and_cache_status_match_the_python_contract&#39; (13160147) panicked at tests/wire_qualification.rs&#58;1226&#58;9:
assertion &#96;left == right&#96; failed
  left: Some(10)
 right: Some(7)

test result: FAILED. 14 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.06s</code></pre>

The second failure, the fifteen-transformation finite oracle, reports the same disagreement through the client-facing projection: the OpenAI prompt counter projected as 12 rather than 10, because the reverted derivation left the cached tokens inside the prompt count and then added them again as a cache read. The file was restored from its byte backup and cmp matched before the final restored-state run.

Restoration proof: byte comparisons passed after each temporary revert and on the final restored state. Final SHA-256 values were ir.rs 9c1c29d91da1e7b98a1fecfc944b8f8e4e23ed300af9f5f68cee0e63d6762dca, finalization.rs be3eb8b9c0a2e8fe2a0096d56f1f0d941250473639bf513f837253ac580cf4b6, and operator.rs 16add7c3dd3997d979260f03d33b7b859f83726e19dcafd6abf34155577d2dfd.

### Tooling gates and guard adjustments

The tooling suite, the ruff gates, the pyright gate, and the release-document validator are part of this milestone's gate matrix, and the parent's run reported all of them green: 517 tooling tests passed and 1 skipped, the ruff format and ruff check gates exited 0, pyright exited 0, and the release-document validator exited 0.

Two guard adjustments follow from this correction. Neither weakens the invariant its guard protects.

- The public statistics interaction guard requires each published methodology definition to be at most one sentence (tests/tooling/test_public_stats_interaction.py:477-500). The boundary sentence added for this milestone made the cache-read-share definition two sentences, so the definition was rewritten as a single sentence on the statistics page and on the model page, and the two Rust expectations were updated with it (rust/src/server/public_site.rs:4039-4044; rust/tests/public_site_stats_leaderboard.rs:427-433; rust/tests/public_site_model_pages.rs:280-286). The published wording still states the canonical denominator and the mixed-window boundary.
- The cache-share denominator guard required the bounded denominator to appear inside the body of public_stats::cache_read_share_pct (tests/tooling/test_public_stats_windows.py:133-152). The one derivation moved into the wire kernel, so the guard now asserts that the public projection delegates to the shared helper, that the shared helper is defined exactly once in the kernel, and that its denominator is still bounded. The invariant is unchanged and the assertion moved with the derivation.

Four pre-existing tooling test files were reformatted to satisfy the repository's ruff gate. The reformat is mechanical and changes no assertion and no expectation; it repairs a formatting defect that was present in the reviewed baseline and is not part of this milestone's behaviour. One test name did change in the same edit, and it is recorded here so the sentence is not read as covering it: the readers-path test was renamed at tests/tooling/test_member_client_configuration.py:133.

### Results contradicted after closure

An independent audit at baseline `b407ea6c` re-read this milestone's change set against the code it shipped and found four results this record overstates. The audit was a read-only review and changed no project file.

- The Anthropic streaming usage frame fails. The streaming usage validation requires the reported prompt count to contain the cache read (rust/crates/eggpool-wire/src/stream.rs:1246-1249, calling rust/crates/eggpool-wire/src/ir.rs:853), and the Anthropic arm supplies an input count that excludes the cache read by construction (rust/crates/eggpool-wire/src/stream.rs:1235-1244). A valid cached Anthropic response therefore fails as a malformed provider event (rust/crates/eggpool-wire/src/stream.rs:1313), while the finite Anthropic decoder performs no such subtraction (rust/crates/eggpool-wire/src/codecs.rs:1508-1523). The two paths disagree.
- A provider that reports no cache counter loses the client-facing total, because the canonical derivation zips the prompt size with the cache read (rust/crates/eggpool-wire/src/ir.rs:888-897) and the outbound projection emits a total only when one is present (rust/crates/eggpool-wire/src/codecs.rs:1541).
- The console publishes a second cache-read share. The per-account and per-model ratios are computed in SQL with the cache write inside the denominator (rust/src/db/repositories.rs:1085, rust/src/db/repositories.rs:1154), the overview card derives a third ratio in Rust (rust/src/server/dashboard/render/overview.rs:647-656), and the shared projection is read only by the cache page (rust/src/db/repositories.rs:1019-1022).
- The operator re-pricing path prices every stored row under the current convention (rust/src/operations/operator.rs:1009) and applies the result to the stored request (rust/src/operations/operator.rs:774), so a row written under the earlier convention is priced with its cached tokens counted twice.

The correction this milestone added is present and is not withdrawn: the canonical convention, the single derivation, the reported-count persistence, and the settlement and quota consumers are as this record describes. The four findings are boundary cases of the correction, and each one is assigned to a registered corrective milestone.

### Results not verified

- The suite total named in section 4 comes from one complete serial run of the reviewed tree. It was not repeated to obtain a second independent total.
- No live external-provider request, production charge, or downstream embedder build was performed, and no settlement amount and no published figure were measured moving. The settlement evidence is a loopback provider fixture with an intentionally unreachable delivery endpoint, and the published-share evidence is deterministic stored rows.
- Rows written before the change keep their earlier input convention. There is no backfill and no per-row marker, so a mixed window understates the published cache-read share for its pre-change portion. That is the boundary ADR-0037 decides, and the public and operator documentation state it.

## 5. Invariant review

- input_tokens means uncached input; the provider's original prompt/input count is retained separately (rust/crates/eggpool-wire/src/ir.rs:813-824).
- A reported cache counter is normalized with checked subtraction; a cached subset larger than its prompt fails closed. Missing cache counters remain absent, and the counter status represents what was reported (rust/crates/eggpool-wire/src/ir.rs:849-875; rust/crates/eggpool-wire/src/codecs.rs:1474-1492; rust/crates/eggpool-wire/src/additional_codecs.rs:1534-1546).
- The pure derivation keeps quota's saturating fold and derives prompt/total/share from the canonical components (rust/crates/eggpool-wire/src/ir.rs:887-935). Quota retains the saturating conversion at its owner (rust/src/routing/router.rs:612-624).
- Settlement still requires counters for priced components and preserves the existing amount and transaction owners (rust/src/billing/settlement.rs:16-57; rust/src/coordinator/finalization.rs:668-679).
- Native response bytes remain unchanged; only a transcode projects target-protocol counters (rust/tests/wire_codecs.rs:714-744; rust/tests/wire_qualification.rs:325-378).
- Old persisted rows are not reinterpreted or rewritten. The public mixed-window caveat is documented; the share is not called a hit rate (plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md:202-230; docs/api-reference.md:270-276).
- No secret, prompt, raw body, cache key, or diagnostic payload is added by this token-count convention; the new persisted fact is a provider-reported count alongside canonical counters (rust/crates/eggpool-wire/src/ir.rs:813-835; rust/src/coordinator/finalization.rs:450-505).

## 6. Failure and recovery review

- Malformed prompt/cache relationships fail during decode using checked subtraction; no clamp turns an invalid cache count into a plausible usage value (rust/crates/eggpool-wire/src/ir.rs:849-875; rust/crates/eggpool-wire/src/codecs.rs:1488-1492; rust/crates/eggpool-wire/src/additional_codecs.rs:1540-1545).
- An absent cache counter remains absent. Settlement continues to refuse a priced path when a required counter was not reported (rust/src/billing/settlement.rs:16-26).
- Finalization persists usage, settlement, budgets, and request status inside the existing transaction path; this change does not add a retry, async step, mutable convention state, or a new recovery queue (rust/src/coordinator/finalization.rs:450-505; :668-679; :766-820).
- The global-budget regression exercises a retry against one logical hold and a terminal cached usage record; its restored assertion expects two bucket projections with one logical request each (rust/tests/on_prem_global_budgets.rs:533-623).
- Restart behavior is code-owned: no new stored marker is introduced, and historical rows retain their written meaning. No backfill/recovery operation is provided or claimed (plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md:202-230).

## 7. Migration and compatibility review

No schema migration, configuration field, tariff revision, price change, or protocol was added by M011. The canonical convention is a code-level rule; input_tokens_reported is stored with the request accounting data, and earlier rows remain untouched (rust/src/coordinator/finalization.rs:450-505; plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md:202-230).

Native response bytes remain byte-identical. Transcoded response usage changes only where the target protocol's input count previously had the wrong cache inclusion convention (rust/tests/wire_codecs.rs:714-744; plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md:180-200). For rows written before the change, mixed-window public cache-read share can be understated; no backfill or per-row marker is present (plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md:202-230; docs/api-reference.md:270-276; docs/deployment.md:314-324).

## 8. Security review

No new endpoint, authority, credential path, or caller-controlled public parameter was introduced. The normalized and provider-reported usage fields are counters; no secret, prompt, raw body, or cache key is part of this derivation. The malformed-counter path fails closed, and settlement's existing unreported-counter gate is retained (rust/crates/eggpool-wire/src/ir.rs:849-875; rust/src/billing/settlement.rs:16-26). No live security exercise was performed.

## 9. Documentation and operations

ADR-0037 is accepted and records the convention, projection, and historical-row boundary (plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md:128-230). The public methodology and deployment documentation state that cache-read share is read tokens over canonical prompt tokens and warn that pre-change rows understate the share in mixed windows (docs/api-reference.md:270-276; docs/deployment.md:314-324). The dashboard derives its share from the shared public projection (rust/src/db/repositories.rs:1015-1036; rust/src/server/dashboard/render/cache.rs:213-248). No new operator command, migration procedure, or runbook recovery action was added.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| high | A valid cached Anthropic streaming response fails its usage frame as a malformed provider event (rust/crates/eggpool-wire/src/stream.rs:1235-1244, :1246-1249, :1313). | Routine cache-heavy Anthropic streaming traffic fails the whole stream before any client byte is produced, while the same traffic is accepted by the finite path. | Corrected by plans/implementation/request-admission-wire/012-canonical-usage-boundary-cases.md. |
| high | The console publishes a second cache-read share under a hit-rate label, and the per-account and per-model tables publish a third denominator (rust/src/server/dashboard/render/overview.rs:647-656, :464-468; rust/src/db/repositories.rs:1085, :1154). | An operator reads a cache figure on the console that does not equal the published share for the same rows, and the console calls a share a hit rate that ADR-0037 forbids. | Corrected by plans/implementation/dashboard/015-console-cache-read-share-unification.md. |
| medium | A provider that reports no cache counter yields no client-facing total token count (rust/crates/eggpool-wire/src/ir.rs:888-897; rust/crates/eggpool-wire/src/codecs.rs:1541). | The total disappears from the client-facing usage payload and from the persisted reported total for such a provider, where the pre-correction code published input plus output. | Corrected by plans/implementation/request-admission-wire/012-canonical-usage-boundary-cases.md. |
| medium | The operator re-pricing path prices a row written under the earlier convention as though it carried the current one (rust/src/operations/operator.rs:1009, :774). | A re-pricing run writes a cost that bills the cached tokens of a pre-change row twice, and no operator surface states the boundary. | Corrected by plans/implementation/operations-cli/004-operator-cost-repricing-convention-boundary.md. |
| low | The Anthropic cache-creation counter is no longer exercised by the qualification fixture (rust/tests/wire_qualification.rs:1196-1198). | The Anthropic creation-to-write projection is asserted nowhere in the qualification fixture. | Corrected by plans/implementation/request-admission-wire/012-canonical-usage-boundary-cases.md. |
| low | The implementation commit is described as the M010 to M012 corrective implementation in three closure records, and the coordinator-lifecycle milestone is called M012 in two of them (plans/closure/routing-selection/010-status.md:17; plans/closure/coordinator-lifecycle/001-status.md:17, :52). | The bare number names a milestone that does not exist in the subsystem it is used in, so a reader cannot tell which milestone a sentence is about. | Corrected by plans/implementation/planning-governance/003-milestone-identifier-and-closure-claim-discipline.md. |
| low | No live billed run was performed, and no published figure or billed amount was measured moving. | The settlement and share evidence is a loopback provider fixture and deterministic stored rows; it does not qualify a live provider's billed output or a production charge. | Treat as an explicit evidence boundary; perform live qualification only if a future operational claim requires it. |
| low | Rows written before the change keep their earlier input convention, and there is no backfill and no per-row marker (plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md:202-230). | A window mixing pre-change and post-change rows understates the published cache-read share for its pre-change portion, and the same applies to the console figure beside it. | None for this milestone: ADR-0037 decides the boundary and the public and operator documentation state it. A stored marker would be a separate, reviewed change. |
| low | The thirty-day published period publishes estimated time-to-first-token percentiles from the aggregate histogram rather than exact ones. | The published percentile is an estimate over the histogram's readable band, not a request-scan percentile, and the page says so. | None; the estimate and its disclosure are code-owned. |

## 11. Roadmap disposition

Milestone 011 is not closed; a corrective pass is required, and the next dependency may not treat it as closed. The implementation, the three work-package C acceptance regressions, and a deliberate-revert demonstration for each are present, and the parent's complete serial workspace suite and the tooling gates were green at the reviewed tree. The audit at baseline `b407ea6c` then found four boundary cases of the correction that the review did not cover, and each is assigned to a registered milestone: the Anthropic streaming usage frame and the total-token rule to plans/implementation/request-admission-wire/012-canonical-usage-boundary-cases.md, the console share to plans/implementation/dashboard/015-console-cache-read-share-unification.md, the operator re-pricing boundary to plans/implementation/operations-cli/004-operator-cost-repricing-convention-boundary.md, and the milestone identifier and closure-claim defects to plans/implementation/planning-governance/003-milestone-identifier-and-closure-claim-discipline.md. The roadmap milestone table and the registry rows now read closing and corrective pass required rather than closed, so the next agent is neither directed into re-implementing finished work nor told the milestone is finished. The boundary that remains besides the four findings is the evidence one named in section 10: no live billed run, no measurement of a figure or amount moving, and no repair of rows written before the change.

## 12. Registry updates

The M011 implementation plan is marked active rather than implemented, this closure record carries the disposition corrective pass required, the request-admission-wire roadmap milestone row reads closing, and the registry's recently-closed row for this milestone reads corrective pass required and names the four corrective plans. The four corrective plans are registered in the registry's dependency-ready implementation table with the status ready. Applied in the same change set as this registration. Beyond the implementation itself, this milestone edited the acceptance regressions in rust/tests/usage_accounting_consumers.rs, the published cache-read-share definition and its two Rust expectations in rust/src/server/public_site.rs, rust/tests/public_site_stats_leaderboard.rs, and rust/tests/public_site_model_pages.rs, the operator-facing wording in AGENTS.md, the documentation in docs/api-reference.md and docs/deployment.md, and the cache-share denominator guard in tests/tooling/test_public_stats_windows.py. No other plan, roadmap, registry, or closure record was edited for this milestone.
