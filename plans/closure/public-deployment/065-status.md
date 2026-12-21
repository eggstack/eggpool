# Public Deployment Milestone 065 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/065-member-shell-scroll-gutter-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-65--member-shell-scroll-gutter-corrective`

Repository baseline reviewed: `6c385b86` (branch `feat-auto-20261217-281a7a49`).

Implementation commits or pull requests:

- `7b351e4f` — registered Public deployment M065 as the corrective for the classic-scrollbar shortfall in the member shell.
- `6c385b86` — adds `scrollbar-width:thin` to the base `.site-nav` rule, updates `PUBLIC_PRESENTATION_REVISION`, extends the member-surface tooling guard, and records the thin gutter in the dashboard architecture note.

## 1. Executive finding

Milestone 065 is closed. Public deployment M061's compact member-shell
acceptance criterion bounds the header plus both navigation rows to 220px of the
first 844px at 390. On a host that draws classic scrollbars, the horizontally
scrolling `.site-nav` rows each carried a full 24px scrollbar gutter, so the
shell measured 229.65px and missed the bound by about 10px even though the
navigation worked.

The base `.site-nav` rule now carries `scrollbar-width:thin` beside
`overflow-x:auto`, so a classic gutter is reduced and the header plus both rows
measures 217.03px at 390x844 while every destination remains at least 44px high
and both rows remain horizontally scrollable. At 1280x800 the shell measures
209.31px with no row scroll needed. No destination, label, route, target size,
content, public figure, window, query, palette colour, asset, script, stored
value, schema, migration, configuration leaf, or dependency changed. The
presentation revision moved so the eligible public validator changes while the
stored-input `304` path is unchanged.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| On a classic-scrollbar host, the member landing header plus both navigation rows occupies no more than 220px of the first 844px at 390, while every destination remains at least 44px high and the rows remain horizontally scrollable | rust/src/public_site.rs:120-121, rust/src/server/member_surface.rs:894-911, tests/tooling/test_public_site_member_surface.py:164-171 | pass | All 8 member routes for both checked members at 390x844 measure header plus nav 217.03px; the public row has 7 links at 44px and overflow 191px, the member row has 8 links at 44px and overflow 284px, and both rows report scrollable with zero page overflow. |
| The public and member routes keep zero page-level overflow at 390x844, 1280x800, 1600x900, and 1920x1080 | rust/src/public_site.rs:120-121 | pass | The 32 public records (8 routes across 4 viewports) and the 32 member records (8 routes across 2 viewports for Maya and Leo) all report 0 document overflow and 0 measured page-state defects; the member shell measures 209.31px at 1280x800 with both rows not scrolling and overflow 0. |
| The base `.site-nav` rule keeps `overflow-x:auto` and carries `scrollbar-width:thin`; the tooling guard passes and fails on a deliberate removal | rust/src/public_site.rs:120-121, tests/tooling/test_public_site_member_surface.py:167 | pass | The guard reads `.site-nav`, requires both declarations, and keeps the never-hidden assertion; removing `scrollbar-width:thin` made `test_the_member_navigation_is_reachable_on_a_phone` fail at tests/tooling/test_public_site_member_surface.py:167, and restoring the line passed it. |
| `PUBLIC_PRESENTATION_REVISION` matches the tooling digest; M060's validator, `304`, acquisition, and excluded-handler behavior is unchanged; the palette digest, 52-variable vocabulary, and assets are unchanged | rust/src/public_site.rs:63, tests/tooling/test_public_page_validators.py:82, rust/src/server/public_site.rs:1502-1510 | pass | The revision guard recomputes the normalized digest from the three presentation sources; `public_site` 74 passed and the public/member tooling group passed 101 tests, including the palette, appearance, theme, and mobile-legibility guards. |
| The focused member and public tests, the tooling guards, the full serial workspace suite, strict Clippy in both profiles, the no-default check, and the documentation validator pass | rust/tests/public_member_surface.rs:1 | pass | Commands and results are in section 4; the serial workspace run reported 137 test binaries and 2,199 passed tests with 0 failed. |
| The member navigation still renders all eight destinations in the public shell and the guard keeps them reachable | tests/tooling/test_public_site_member_surface.py:167, rust/src/server/member_surface.rs:911 | pass | The member navigation remains `<nav class="site-nav site-member-nav" aria-label="Your account">`; the 390x844 browser records report 8 links of 44px and no hidden navigation. |

## 3. Production implementation evidence

- `rust/src/public_site.rs:120-121` is the base `.site-nav` rule:
  `display:flex;align-items:center;gap:.15rem;min-width:0;margin:0 0 2.5rem;padding:0 0 .35rem;`
  and
  `border-bottom:1px solid var(--site-border);overflow-x:auto;scrollbar-width:thin;overscroll-behavior-x:contain;-webkit-overflow-scrolling:touch}`.
  It keeps the horizontal scroll, the edge cue's overscroll containment, and
  the phone rule at `rust/src/public_site.rs:606`.
- `rust/src/public_site.rs:122-126` keeps each destination at
  `min-height:44px` and `flex:0 0 auto`; the public and member rows are
  joined through `.site-public-nav` and `.site-member-nav` at
  `rust/src/public_site.rs:133-134`.
- `rust/src/public_site.rs:63` carries the presentation revision. The
  implementation commit moved it from `dc433eca7d637d1a` to
  `fe5b2e8c1ea8e4d7`, which matches the normalized digest on the reviewed
  tree at `tests/tooling/test_public_page_validators.py:69-79`.
- `tests/tooling/test_public_site_member_surface.py:167` now requires
  `scrollbar-width:thin` in `.site-nav` beside the existing
  `overflow-x:auto` assertion, and keeps the assertion that
  `.site-member-nav` is never hidden. The rendered member navigation is at
  `rust/src/server/member_surface.rs:911`.
- `architecture/deep-dive-dashboard.md:271-272` states that the navigation row
  uses a thin scrollbar gutter while every destination remains a 44px target.
- No destination, label, route, target height, content, figure, window, query,
  palette, asset, script, stored value, schema, migration, configuration leaf,
  or dependency changed. No stylesheet asset was added; the rule lives in the
  code-owned `SITE_CSS` constant.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-test-state.XXXX) && XDG_STATE_HOME=$TMPH/state EGGPOOL_RUNTIME_DIR=$TMPH/runtime cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1
uv run pytest tests/tooling/test_public_site_member_surface.py tests/tooling/test_public_page_validators.py tests/tooling/test_public_mobile_legibility.py -q --tb=short --maxfail=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- Formatting, strict default Clippy, no-default check, and no-default Clippy: exit 0.
- Full isolated serial workspace suite: 137 test binaries reported `test result: ok`; 2,199 passed, 0 failed.
- `public_member_surface`: 19 passed, 0 failed; `public_site`: 74 passed, 0 failed; `public_site_models`: 26 passed, 0 failed.
- Focused tooling set: 26 passed, 0 failed.
- Full tooling suite: 626 passed, 1 skipped in 134.24s.
- Deliberate-revert demonstration: removing `scrollbar-width:thin` from `rust/src/public_site.rs:121` made `test_the_member_navigation_is_reachable_on_a_phone` fail at `tests/tooling/test_public_site_member_surface.py:167` with `a classic scrollbar gutter stays thin so the member shell keeps its height`; the file was restored and the focused guard passed.
- `validate_release_docs.py`: status pass over 7 documents.
- `git diff --check`: exit 0.

## 5. Invariant review

- Horizontal navigation remains scrollable on a narrow viewport and every
  destination remains reachable and at least 44px high; no destination, order,
  label, route, or aria-label changed (`rust/src/public_site.rs:120-126`,
  `rust/src/server/member_surface.rs:911`).
- The public surface remains script-free with its own content security policy;
  no third-party asset, web font, palette colour, or stylesheet asset was added.
- The public palette derivation, the bundled theme public palette digest, and
  the 52-variable vocabulary stay as Public deployment M061 left them.
- M061's methodology headings, footer columns, comparison form, benchmark
  scalar, plan-limit phrase, model section order, metric strip, block-link
  targets, compact shell, sticky table column, and presentation revision guard
  stay in place; M060's validator, acquisition, `304`, and excluded-handler
  matrix stay intact.
- No figure, window, query, route, form field, stored value, schema,
  migration, configuration leaf, or dependency changed.

## 6. Failure and recovery review

- A rendering failure keeps each page's existing fallback; the gutter
  declaration changes only CSS and cannot fail a read.
- A canceled render drops its string with no cleanup; no request state, cache,
  migration, or stored value is added.
- Restart loses nothing because the rule is a code constant; a browser that
  ignores `scrollbar-width` keeps its previous scrollbar and scroll behavior.
- Contention stays the existing single SQLite gate per read; no lock is held
  across rendering or stylesheet generation.

## 7. Migration and compatibility review

No migration, schema change, configuration leaf, route, query change, stored
value, or API change. The code-only presentation change moves
`PUBLIC_PRESENTATION_REVISION`, so an eligible public HTML validator changes
on the next request while M060's stored-input freshness, `304` path, security
headers, acquisition bounds, and excluded-handler matrix stay unchanged. The
public palette digest, 52-variable vocabulary, and asset set are unchanged; no
public stylesheet asset was added.

## 8. Security review

- No new endpoint, authority, credential path, or caller-controlled input was
  introduced; the change is one CSS declaration in the code-owned stylesheet
  constant.
- No secret, session cookie, prompt, or credential appears in the browser
  evidence, tests, or this record; the browser records contain only geometry,
  labels, and viewport metadata.
- The public surface stays script-free under its own content security policy;
  no script, third-party asset, web font, or inline event handler was added.

## 9. Documentation and operations

- `architecture/deep-dive-dashboard.md:271-272` states that the public and
  member navigation rows use a thin scrollbar gutter so they stay compact on
  classic-scrollbar hosts while every destination remains a 44px target.
- `plans/implementation/public-deployment/065-member-shell-scroll-gutter-corrective.md`
  moves its header to `Status: implemented`; the public-deployment roadmap
  section 12 row and milestone body state the closure; and `plans/registry.md`
  is updated in the same commit as this record.
- No operator command, configuration leaf, or runbook changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The browser measurement covers the member routes at 390x844 and 1280x800 and the public routes at 390x844, 1280x800, 1600x900, and 1920x1080 on the local fixture only. | No claim is made for 768/1024, real devices, non-default themes, contrast, or performance. | None for this milestone; the plan's measured set is the one recorded in section 4. |
| low | A browser that does not support `scrollbar-width` keeps its prior classic scrollbar gutter. | The 220px shell bound is measured on the fixture host that applies the thin gutter; an unsupported browser keeps the previous gutter and scroll behavior. | None for this milestone; the declaration degrades safely, the navigation stays scrollable, and every destination keeps its 44px target. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 065 is closed. The member shell now measures 217.03px at 390x844 on a
classic-scrollbar host, inside M061's 220px bound, with both navigation rows
still horizontally scrollable and every destination 44px high; all public and
member measured routes keep zero page overflow. Public deployment M061's two
corrective prerequisites, Public deployment M064 and this milestone, are closed;
M061's own closure record follows and names their closure baselines. The
public-deployment roadmap remains active for Public deployment M008 and M010.

## 12. Registry updates

`plans/registry.md`, the public-deployment roadmap, the implementation plan,
and this record are updated in the same commit: the dependency-ready Public
deployment M065 row reads `implemented` with a closed-through note; the
implementation plan header reads `Status: implemented`; the public-deployment
roadmap section 12 row reads `closed` with this record and a dash blocker; the
roadmap body states the closure; the registry's active public-deployment
roadmap row records the M065 closure; the recently-closed table gains the Public
deployment M065 row. No historical closure record is rewritten.
