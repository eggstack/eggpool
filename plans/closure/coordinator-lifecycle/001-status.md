# Coordinator Lifecycle Milestone 001 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/coordinator-lifecycle/001-content-coding-integrity.md

Source subsystem roadmap:

- plans/subsystems/coordinator-lifecycle-roadmap.md#7-milestones

Repository baseline reviewed: 5628614ad3530d7fb60e964ab8220c523a1da8a8 on branch feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- `ef9e897594d303bdd96c66a1d952f41351b02ac5` — the implementation commit that carries the routing-selection M010, the request-admission-wire M011, and the coordinator-lifecycle M001 change sets. The baseline reviewed for this milestone is `5628614ad3530d7fb60e964ab8220c523a1da8a8`.

## 1. Executive finding

The content-coding correction is implemented at the intended lifecycle boundary. Incoming non-identity Content-Encoding claims are refused before provider contact. On the response side, the shared filter rejects a provider response declaring a non-identity coding before the finite response is returned or the streaming response is committed; EggPool-generated bodies have their provider coding claim removed, while native identity/uncoded bodies retain their meaning. The decision remains in the existing admission and attempt-failure vocabularies, without a decoder, new status code, migration, or provider-transport change (plans/implementation/coordinator-lifecycle/001-content-coding-integrity.md:289-303; rust/src/coordinator/finite.rs:2743-2800; rust/src/coordinator/streaming/coordinator.rs:599-626).

The focused regressions pass after restoration, and the format, strict Clippy, and no-default gates pass. Deliberate reverts produced the expected inbound and outbound failures; the outbound revert also exposed three native-identity assertions when it removed every coding claim. No live compressing provider or production incident was exercised. The parent's complete serial workspace suite is green at the reviewed tree: 123 test targets reported, 1,910 tests passed, 0 failed, and 2 ignored, and the tooling suite is green at 517 passed and 1 skipped.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| A request declaring a non-identity coding on an identity body is refused before any provider attempt. | rust/src/request/admission.rs:285-303; rust/src/server/inference.rs:552-585; rust/tests/server_transport.rs:1603-1680 | pass | The loopback transport regression checks the refusal and zero provider contacts. |
| A provider response declaring a non-identity coding never reaches a client with that declaration removed and the unchanged body. | rust/src/coordinator/finite.rs:1374-1405; rust/src/coordinator/streaming/coordinator.rs:599-626; rust/tests/coordinator_c007.rs:1098-1188 | partial | Both paths use an in-process provider fixture that declares gzip. No live provider that actually compresses unprompted was contacted. |
| A body EggPool produced carries no coding claim. | rust/src/coordinator/finite.rs:2756-2784; rust/tests/coordinator_c007.rs:1189-1245 | pass | The generated-body test checks the response header projection. |
| The hop-by-hop and internal header filtering, the streaming commit point, and the native body bytes remain unchanged; the Content-Encoding handling is this milestone's own change. | rust/src/coordinator/finite.rs:2756-2800; rust/src/coordinator/streaming/coordinator.rs:599-626; rust/tests/coordinator_c007.rs:1039-1095; rust/tests/coordinator_c007.rs:1246-1295 | pass | The shared filter preserves native identity claims, and the native response fixture asserts body bytes are unchanged. An audit at baseline `b407ea6c` corrected the wording of this row: it previously claimed that the existing header filtering remained unchanged, and the same commit changed the Content-Encoding handling, because content-encoding was removed from the internal header list so a native identity claim is preserved instead of stripped (rust/src/coordinator/finite.rs:2744-2755). The hop-by-hop and internal filtering, the streaming commit point, and the native body bytes are unchanged, as the cited evidence shows. |
| WP A: the subsystem roadmap exists and names the single response-side enforcement owner. | plans/subsystems/coordinator-lifecycle-roadmap.md:16-40; plans/subsystems/coordinator-lifecycle-roadmap.md:163-220; plans/implementation/coordinator-lifecycle/001-content-coding-integrity.md:149-171 | pass | The owner is filter_response_headers, which both execution paths call. |
| WP A: the plan moved from blocked to ready in the same change that recorded the ownership decision. | plans/implementation/coordinator-lifecycle/001-content-coding-integrity.md:3; plans/implementation/coordinator-lifecycle/001-content-coding-integrity.md:149-171 | partial | The current uncommitted plan records the decision and reads implemented; the prior blocked-to-ready state transition is not independently reconstructable from this snapshot. |
| WP B: content-encoding is request-local and non-identity declarations use the existing admission refusal before attempt preparation. | rust/src/server/inference.rs:552-585; rust/src/coordinator/attempt.rs:622-657; rust/src/request/admission.rs:59; rust/src/request/admission.rs:285-303 | pass | The ingress filter blocks the header, the attempt filter keeps it local, and the refusal uses UnsupportedContent. |
| WP B: gzip on an identity body is refused and consumes no provider attempt. | rust/tests/server_transport.rs:1603-1680 | pass | The restored test observes the refusal and an unchanged provider-contact count. |
| WP B: the coding header is not copied upstream, and absent or identity coding is admitted without changing the body. | rust/src/coordinator/attempt.rs:622-657; rust/tests/server_transport.rs:1603-1680 | pass | The same real-socket fixture checks absent/identity requests and captured forwarded headers/body. |
| WP C: a finite coded provider response becomes a typed failure with no provider body returned. | rust/src/coordinator/finite.rs:1374-1405; rust/tests/coordinator_c007.rs:1098-1137 | partial | The in-process fixture declares gzip over its response; this proves the header gate, not behavior against a live compressor. |
| WP C: a coded streaming response fails before commit and starts no provider stream. | rust/src/coordinator/streaming/coordinator.rs:599-626; rust/tests/coordinator_c007.rs:1140-1187 | partial | The in-process fixture and deliberate revert prove the pre-handoff check; no live compressing provider was used. |
| WP C: EggPool-reencoded output has no coding claim, while native output remains unchanged. | rust/src/coordinator/finite.rs:2756-2784; rust/tests/coordinator_c007.rs:1189-1295 | pass | The generated-body and native-body tests exercise both projections. |
| WP D: formatting, strict Clippy, and no-default check/Clippy parity gates pass. | Commands and exit codes in section 4 | pass | All four locally run gates exited 0. |
| WP D: the required full serial workspace suite completes. | cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1 | pass | The parent's serial run completed with exit 0: 123 test targets reported, 1,910 tests passed, 0 failed, and 2 ignored. |

## 3. Production implementation evidence

The roadmap assigns the client-facing response contract to coordinator-lifecycle and names filter_response_headers as the single enforcement point. The function preserves absent/identity coding on native bodies, refuses non-identity coding when the body is provider-native, and removes Content-Encoding only when the body EggPool generated is identity. Content-Encoding is not in RESPONSE_INTERNAL_HEADERS, so native identity claims are not stripped by a blanket rule (plans/subsystems/coordinator-lifecycle-roadmap.md:16-40; rust/src/coordinator/finite.rs:2743-2800).

The finite path applies that shared check to provider headers before constructing a client response; a rejected header enters the existing Fatal attempt category and BAD_GATEWAY handling. The streaming path applies the same check before its “upstream headers accepted, downstream not started” phase, then routes failure through the existing pre-handoff terminal path. No response body or client stream is handed off on the coded-response branch (rust/src/coordinator/finite.rs:1374-1405; rust/src/coordinator/streaming/coordinator.rs:599-626; rust/src/coordinator/streaming/coordinator.rs:1114-1167).

On ingress, validate_content_encoding accepts absent or identity-only values and maps other declarations to AdmissionError::UnsupportedContent. The inference refusal adapts that existing error; its 15-name blocked-header list also prevents forwarding the claim. The attempt LOCAL_HEADERS list keeps both content-encoding and accept-encoding local (rust/src/request/admission.rs:59; rust/src/request/admission.rs:285-303; rust/src/server/inference.rs:552-585; rust/src/coordinator/attempt.rs:622-657).

The finite usage-to-storage projection remains a separate finalization concern and is not part of this coding rule (rust/src/coordinator/finite.rs:2410-2455). Coordinator lifecycle M001 adds no provider transport, wire-codec, dependency, configuration, schema, or storage behavior (plans/implementation/coordinator-lifecycle/001-content-coding-integrity.md:252-255).

## 4. Verification executed

### Commands run

    cargo test --manifest-path rust/Cargo.toml --test server_transport -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test coordinator_c007 -- --test-threads=1
    cargo fmt --manifest-path rust/Cargo.toml --all -- --check
    cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
    cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
    cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
    git diff --check

### Restored-state results

- server_transport: exit 0; 17 passed, 0 failed, 0 ignored.
- coordinator_c007: exit 0; 19 passed, 0 failed, 0 ignored.
- cargo fmt --manifest-path rust/Cargo.toml --all -- --check: exit 0, no output.
- Default strict Clippy: exit 0.
- No-default cargo check: exit 0.
- No-default strict Clippy: exit 0.
- git diff --check: exit 0, no output.

### Deliberate-revert evidence

D7 temporarily changed validate_content_encoding to accept any coding unconditionally. The specified server_transport target exited 101 (16 passed, 1 failed). The actual failing test and assertion output were:

<pre><code>test content_encoding_is_rejected_before_provider_contact_and_identity_is_local ... FAILED

---- content_encoding_is_rejected_before_provider_contact_and_identity_is_local stdout ----

thread 'content_encoding_is_rejected_before_provider_contact_and_identity_is_local' (12900966) panicked at tests/server_transport.rs&#58;1640&#58;5:
HTTP/1.1 200 OK
content-type: application/json
x-proxy-request-id: proxy-18f054f6dc572ac0-8
x-proxy-attempt-count: 1
x-eggpool-request-id: proxy-18f054f6dc572ac0-8
content-length: 253
date: Fri, 11 Dec 2026 22:54:30 GMT
connection: close

{"id":"resp-compact-1","object":"response","model":"compact-fixture","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"compact checkpoint summary"}]}],"usage":{"input_tokens":12,"output_tokens":4,"total_tokens":16}}

test result: FAILED. 16 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 15.95s</code></pre>

D8+D9 were one combined revert in finite.rs: content_encoding_is_identity returned true unconditionally, and the generated-body condition was removed from response-header filtering so Content-Encoding was stripped for every body while the provider body passed through. The specified coordinator_c007 target exited 101 (14 passed, 5 failed). The two intended failures and three additional native-identity failures were:

<pre><code>test finite_generated_body_removes_provider_coding_claim ... FAILED
test finite_header_filtering_drops_hop_by_hop_and_internal_headers ... FAILED
test finite_native_uncoded_response_preserves_body_bytes ... FAILED
test finite_non_identity_provider_coding_fails_before_returning_body ... FAILED
test stream_non_identity_provider_coding_fails_before_stream_commit ... FAILED

---- finite_generated_body_removes_provider_coding_claim stdout ----

thread 'finite_generated_body_removes_provider_coding_claim' (12914344) panicked at tests/coordinator_c007.rs&#58;1197&#58;5:
assertion failed: native_identity.iter().any(|(name, value)|
        { name == http::header::CONTENT_ENCODING && value == "identity" })

---- finite_header_filtering_drops_hop_by_hop_and_internal_headers stdout ----

thread 'finite_header_filtering_drops_hop_by_hop_and_internal_headers' (12914346) panicked at tests/coordinator_c007.rs&#58;1082&#58;5:
assertion failed: native.iter().any(|(name, value)|
        { name == http::header::CONTENT_ENCODING && value == "identity" })

---- finite_native_uncoded_response_preserves_body_bytes stdout ----

thread 'finite_native_uncoded_response_preserves_body_bytes' (12914368) panicked at tests/coordinator_c007.rs&#58;1254&#58;5:
assertion failed: native_identity.iter().any(|(name, value)|
        { name == http::header::CONTENT_ENCODING && value == "identity" })

---- finite_non_identity_provider_coding_fails_before_returning_body stdout ----

thread 'finite_non_identity_provider_coding_fails_before_returning_body' (12914369) panicked at tests/coordinator_c007.rs&#58;1124&#58;5:
assertion &#96;left == right&#96; failed
  left: 200
 right: 502

---- stream_non_identity_provider_coding_fails_before_stream_commit stdout ----

thread 'stream_non_identity_provider_coding_fails_before_stream_commit' (12915103) panicked at tests/coordinator_c007.rs&#58;1169&#58;5:
no provider stream is committed

test result: FAILED. 14 passed; 5 failed; 0 ignored; 0 measured; 0 filtered out; finished in 7.98s</code></pre>

The actual coordinator_c007 assertion output used backticks around left == right; HTML source uses numeric character references solely to preserve those literal backticks in the code block.

After D7, the admission source was restored from its byte backup and cmp returned 0. After D8+D9, finite.rs was restored from its byte backup and cmp returned 0. Final cmp checks also returned 0 for both files. Final SHA-256 values matched the required bytes:

    84fdd888d7300da8a40c23b8fc19f6c33acfc35bb97d31826054228f5f839804  rust/src/request/admission.rs
    00f6e60a09c1abc1a13d5ed8a59350870fe689d181271e416a1bd36e40bfac05  rust/src/coordinator/finite.rs

### What was not verified

- No live compressing provider was exercised. The evidence is an in-process fixture whose response declares a non-identity coding. No real provider that compresses unprompted was contacted.
- The full serial workspace suite was not run by this worker. Its result is parent-reported: the parent's run of cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1 completed with exit 0 and reported 123 test targets, 1,910 tests passed, 0 failed, and 2 ignored.
- No production incident of the pre-correction defect was reproduced.

## 5. Invariant review

- One owner applies the client-facing coding rule. Finite and streaming paths both call filter_response_headers; neither has a separate second coding policy (rust/src/coordinator/finite.rs:2756-2800; rust/src/coordinator/streaming/coordinator.rs:599-626).
- A native body with absent or identity coding remains eligible for forwarding; its bytes are not decoded or rewritten. A generated body loses the provider coding claim only on the generated-body path (rust/src/coordinator/finite.rs:2756-2800; rust/tests/coordinator_c007.rs:1189-1295).
- A provider's non-identity declaration is rejected before finite response construction or streaming handoff. The current typed failure path is exercised by the finite and streaming tests, and both fail on the combined revert (rust/src/coordinator/finite.rs:1374-1405; rust/src/coordinator/streaming/coordinator.rs:599-626; rust/tests/coordinator_c007.rs:1098-1188).
- An incoming non-identity request claim cannot be sent to provider selection: admission refuses it, ingress blocks the name, and attempt preparation marks it local (rust/src/request/admission.rs:285-303; rust/src/server/inference.rs:552-585; rust/src/coordinator/attempt.rs:622-657).
- Native and generated response handling does not alter the separate usage-to-storage projection (rust/src/coordinator/finite.rs:2410-2455).

## 6. Failure and recovery review

An inbound refusal uses the existing admission error response and occurs before a provider attempt. The transport test observes zero provider contacts for gzip and successful, unchanged forwarding for absent/identity values (rust/src/server/inference.rs:552-585; rust/tests/server_transport.rs:1603-1680).

A coded provider response is a pre-commit attempt failure. The finite path assigns the existing Fatal category and the streaming path routes the rejection through pre_handoff_content_coding_terminal before its downstream-not-started phase; the two regression tests verify the body/stream is not handed to the client (rust/src/coordinator/finite.rs:1374-1405; rust/src/coordinator/streaming/coordinator.rs:599-626; rust/src/coordinator/streaming/coordinator.rs:1114-1167; rust/tests/coordinator_c007.rs:1098-1188). The fixture observes one provider attempt under the current fatal classification; this record does not claim a new retry policy or separate failover qualification.

The correction adds no task, lock, buffer, persisted state, or recovery procedure. The failure follows existing attempt cleanup/finalization. No cancellation, restart, or contention behavior was changed.

## 7. Migration and compatibility review

There is no schema, migration, configuration, or storage change. No decoder or transport capability is enabled, and no public status code, error body shape, or response header set is added (plans/implementation/coordinator-lifecycle/001-content-coding-integrity.md:252-255; plans/implementation/coordinator-lifecycle/001-content-coding-integrity.md:289-303).

The intentional compatibility changes are bounded: a client that labels an identity body as gzip now receives the existing admission refusal, and a provider that compresses unprompted now produces the existing typed attempt failure instead of a success with a false header/body relationship. These are the planned corrections, not unresolved defects.

## 8. Security review

The request-side check prevents a caller-controlled coding declaration from reaching a provider alongside bytes EggPool did not encode. The response-side check prevents a provider body with an unsupported coding from reaching the client with its declaration removed. The streaming rejection is pre-handoff, so it exposes neither a partial coded body nor a started client stream (rust/src/server/inference.rs:552-585; rust/src/coordinator/attempt.rs:622-657; rust/src/coordinator/streaming/coordinator.rs:599-626).

The change introduces no credential, prompt, body, or coding-value logging; no new persistent fields; and no new unauthenticated route or privilege boundary. Error handling uses existing bounded response and diagnostic paths.

## 9. Documentation and operations

The coordinator-lifecycle roadmap now states the client-facing ownership boundary and the milestone rule; the plan explicitly requires no operator-documentation change because there is no configuration, route, or response-shape change (plans/subsystems/coordinator-lifecycle-roadmap.md:16-40; plans/subsystems/coordinator-lifecycle-roadmap.md:163-220; plans/implementation/coordinator-lifecycle/001-content-coding-integrity.md:281-287).

The implementation plan also calls for an architecture deep-dive note beside response filtering. The request-lifecycle deep dive now carries that rule in its own section beside the filter it governs: the request-local inbound refusal, the single `filter_response_headers` owner, the finite failure point and the streaming pre-handoff failure point, and the generated-body exception (architecture/deep-dive-request-lifecycle.md:236-260). No operator document changed, because there is no configuration, route, or response-shape change; no new command, diagnostic, or operator procedure is required.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The suite total comes from one complete serial run of the reviewed tree, reported by the parent rather than by the worker that wrote this record. | A single run establishes no second independent total, so a later change to the tree is not covered by it. | Repeat the command when the tree changes; nothing else is required for this milestone. |
| low | No live provider that compresses unprompted and no production incident were exercised. | In-process fixtures prove the pre-commit header gate, but do not qualify a real provider's compression behavior or reproduce an incident. | Treat as an explicit evidence boundary; perform live qualification only if a future operational claim requires it. |
| low | The plan's prior blocked-to-ready transition cannot be reconstructed from the current uncommitted snapshot. | Current plan status is implemented and the ownership decision is present; the historical transition is not independently audited here. | Preserve the decision and current implemented state; no production change is indicated. |

A client currently sending a false coding claim is intentionally refused. A provider that compresses unprompted intentionally produces a typed attempt failure. Neither behavior is treated as a defect.

## 11. Roadmap disposition

Milestone 001 of the coordinator-lifecycle subsystem is closed; the next dependency may proceed. The request-side refusal and shared finite/streaming response boundary are implemented, the focused regressions and local format/Clippy/no-default gates pass, the parent's complete serial workspace suite and the tooling gates are green at the reviewed tree, and the remaining evidence and documentation boundaries are named above.

Two factual corrections were applied to this record after it was first written: the architecture deep-dive note named in section 9 was added to the request-lifecycle deep dive, and the unresolved finding that reported its absence was removed from section 10. No other statement was changed.

## 12. Registry updates

The status rows were already applied and were not modified in this task: the implementation plan header reads implemented (plans/implementation/coordinator-lifecycle/001-content-coding-integrity.md:3); the roadmap's M001 row reads closed and points to this closure record (plans/subsystems/coordinator-lifecycle-roadmap.md:297); and plans/registry.md contains the coordinator-lifecycle plan row and a recently-closed entry (plans/registry.md:390; plans/registry.md:624). No roadmap, registry, or source-plan file was changed by this closure-record task.
