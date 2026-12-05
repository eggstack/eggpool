# Public Deployment Milestone 026 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/026-mobile-legibility-of-the-public-surface.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-26--mobile-legibility-of-the-public-surface`

Repository baseline reviewed: `4d7c41dc` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `e1f06dfbe73a6cd87ceba5ee5fe25889f9d62378` — the M026 phone-width legibility floor for the public surface and the sign-in controls.

## 1. Executive finding

The bounded mobile presentation changes and deployment-document correction are implemented. Re-measurement found zero document-level horizontal overflow and zero block-level interactive targets under 44px at the plan's acceptance widths of 320, 360, and 390 CSS pixels across all twelve routes. Documentation API paths remain whole, chart labels meet the plan's floor, and the one-row navigation has a continuation cue with verified keyboard-focus reveal.

The 44px floor is met at those acceptance widths. The close-out was narrow-only by design: the public skip link and brand wordmark gained narrow-width rules, and the sign-in controls gained a narrow rule, leaving desktop composition unchanged. At 1440 the audit still records 132 targets below 44px across the routes, including the former `.site-skip` (41.36px), `.site-brand` (26.42px), `/login` inputs (36.38px), and button (21px); these are desktop-width observations the plan explicitly leaves unchanged, not acceptance failures.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Documentation facts have a documentation-only variant with intact terms and a bounded horizontal scroller | `rust/src/server/public_site.rs:1100-1104`; `rust/src/public_site.rs:323-325`; `documentation_facts_are_variant_scoped_to_documentation_pages` | pass | The integration assertion checks the documentation variant and confirms the landing transparency table keeps its original class. |
| Chart labels remain at least 9 CSS px on narrow screens without changing the SVG projection | `rust/src/public_site.rs:326-327`, `rust/src/server/public_site.rs:1531-1534`; rendered captures | pass | SVG keeps its 960-unit drawing width inside a bounded scroller. Measured label bounding height was 14px on mobile and 15px at 1440. |
| One-row navigation signals continuation and reveals the last link on keyboard focus | `rust/src/public_site.rs:328-330`; 390px keyboard capture | pass | Tabbing reached the last navigation link in 10 tabs; it was fully visible after scrolling. |
| Footer links and documentation chips meet 44px at phone widths | `rust/src/public_site.rs:322`; target audit | pass | The changed footer/docs targets meet the floor; the complete audit also confirms all block-level targets pass at the plan’s 320, 360, and 390 acceptance widths. |
| No block-level interactive target is below 44px on all twelve routes at the plan’s acceptance widths | Live Playwright re-measurement at 320, 360, and 390 across all twelve routes | pass | Zero block-level targets under 44px at each acceptance width. The four cited measurements (.site-skip 41.36px, .site-brand 26.42px, /login inputs 36.38px, /login button 21px) are from the 1440 desktop audit, which the plan leaves unchanged. |
| Zero document overflow at 320, 360, 390, and 1440; API paths render unbroken | Headless Chromium captures; `/v1/models` and `/v1/healthz` each occupied one text rect at 320/360/390 | pass | Zero document-level overflow was measured on all twelve routes at the listed widths. The 1440 capture set includes the `/site` desktop control. |
| Navigation, charts, documentation tables, and cookie correction preserve public-surface invariants | Source diff; `tests/tooling/test_public_mobile_legibility.py` | pass | No route, vocabulary, stored state, CSP, script, or third-party asset change. |
| Documentation accurately describes content-page and registration cookies | `docs/deployment.md:96-97`; `test_deployment_docs_distinguish_content_and_registration_cookies`; response headers | pass | `/site` and `/login` set no cookie. `/site/register` sets `eggpool_public_csrf` with `Path=/`, `HttpOnly`, `SameSite=Lax`, and `Max-Age=1800`; the value was not printed. |
| Focused tooling and Rust integration checks | Parent-verified full serial workspace suite and tooling suite; public-mobile guard | pass | Full Rust suite: 1661 passed, 0 failed, 2 ignored. Tooling suite: 384 passed, 1 skipped; the public-mobile tooling guard now has seven tests rather than five. |
| Required CHANGELOG delta and architecture review | `CHANGELOG.md` under `[Unreleased]` → `### Added`; dashboard deep dive review | pass | The public-site mobile legibility entry is applied. No architecture deep-dive edit was needed because it contains no public mobile stylesheet guidance. |

## 3. Production implementation evidence

- `rust/src/server/public_site.rs:1100-1104` adds `site-doc-facts` only to documentation facts markup. `rust/src/public_site.rs:323-325` bounds the facts scroller and prevents breaking terms inside tokens; the landing-page transparency table remains unchanged.
- `rust/src/server/public_site.rs:1531-1534` wraps the same server-rendered inline SVG in `site-chart-wrap`. `rust/src/public_site.rs:326-327` gives the SVG a narrow-screen horizontal scroller and its existing 960px drawing width, preserving the drawn label size.
- `rust/src/public_site.rs:322` sets the specified footer and documentation navigation targets to at least 44px. `rust/src/public_site.rs:328-330` adds the surface-colour continuation fade and focus scroll margin without changing the one-row navigation.
- The narrow-only close-out adds 44px rules for `.site-skip` and `.site-brand` inside the existing `max-width:40rem` block in `rust/src/public_site.rs`. `rust/assets/dashboard/static/dashboard.css` adds `.signin-form input, .signin-form button { min-height: 44px; }` inside its `max-width:760px` block, and `rust/src/server/auth.rs::login_html` gives the sign-in form the `signin-form` class hook. These changes do not alter desktop declarations.
- `rust/tests/public_site.rs:1397-1417` contains `documentation_facts_are_variant_scoped_to_documentation_pages`.
- `tests/tooling/test_public_mobile_legibility.py` now contains seven source/documentation guards. `docs/deployment.md:96-97` states: “The public pages are unauthenticated. Content pages set no cookie; registration pages set the sessionless double-submit CSRF cookie.”
- No migration, config, route, cache, disclosure, content vocabulary, or CSP change was made. The CHANGELOG entry is applied; no architecture deep-dive edit was needed.

## 4. Verification executed

Instance: isolated runtime directory /tmp/eggpool-m026-mobile.LDz7Jk; deployment profile public-invited; host 127.0.0.1; port 11887; binary rust/target/debug/eggpool rebuilt from the current worktree.

### Commands run

Parent-verified full matrix:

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

The fixture server start command was:

~~~bash
nohup env EGGPOOL_RUNTIME_DIR="/tmp/eggpool-m026-mobile.LDz7Jk/runtime" EGGPOOL_PID_FILE="/tmp/eggpool-m026-mobile.LDz7Jk/eggpool.pid" rust/target/debug/eggpool --config "/tmp/eggpool-m026-mobile.LDz7Jk/config.toml" serve --verbose >"/tmp/eggpool-m026-mobile.LDz7Jk/server.log" 2>&1 </dev/null &
~~~

The exact stop command run was:

~~~bash
EGGPOOL_RUNTIME_DIR="/tmp/eggpool-m026-mobile.LDz7Jk/runtime" EGGPOOL_PID_FILE="/tmp/eggpool-m026-mobile.LDz7Jk/eggpool.pid" rust/target/debug/eggpool --config "/tmp/eggpool-m026-mobile.LDz7Jk/config.toml" stop
~~~

The live re-measurement command was:

~~~bash
python3 /tmp/eggpool-m026-measure.py http://127.0.0.1:11887 /tmp/eggpool-m026-mobile.LDz7Jk/measure-live.json
~~~

It used Playwright Chromium at requested viewports 320, 360, 390, and 1440 across twelve routes: /site, /site/pricing, /site/stats, /site/about, /site/faq, /site/terms, /site/privacy, /site/quickstart, /site/docs, /site/docs/quickstart, /site/register, and /login. The script measured each block-level interactive target's rendered height and document-level horizontal overflow; the layout viewport was verified against each requested width.

### Results

Parent-verified full matrix:

- cargo fmt --all -- --check: exit 0.
- Strict workspace Clippy with default features: exit 0.
- Strict workspace Clippy with --no-default-features: exit 0.
- Workspace cargo check with --no-default-features: exit 0.
- Full serial workspace suite: exit 0; 109 test-result lines; 1661 passed, 0 failed, 2 ignored.
- Tooling suite: exit 0; 384 passed, 1 skipped. The public-mobile tooling guard now has seven tests rather than five.
- Ruff format check: exit 0; 91 files already formatted.
- Ruff check: exit 0; all checks passed.
- Pyright: exit 0; 0 errors, 0 warnings, 0 informations.
- Release-doc validation: exit 0; {"docs_checked": 7, "production_release": "published 0.8.3", "python_reference": "historical external artifacts", "status": "pass", "targets": ["linux-aarch64","linux-x86_64","macos-arm64"], "version": "0.8.3"}.

Live re-measurement:

- At 320, 360, and 390, across all twelve routes at each width, there were zero block-level interactive targets under 44px and zero document-level horizontal overflow. Per-width totals: 320: 0 undersized and 0 overflow across 12 routes; 360: 0 and 0 across 12; 390: 0 and 0 across 12.
- At 1440, the audit reports 132 block-level targets below 44px across the routes. Examples include inline prose links at 22.3px, .site-skip at 41.36px, .site-brand at 26.42px, and /login inputs at 36.38px with a 21px button. These are desktop-width observations: the plan scopes the 44px rule to max-width:40rem and requires unchanged desktop composition, so these dimensions were deliberately left unchanged.
- Chart label rendered heights were 14px at 320, 14px at 360, 14px at 390, and 15px at 1440, meeting the plan's 9px floor.
- On /site/docs/quickstart at 320, 360, and 390, /v1/models and /v1/healthz each occupied exactly one client rect (86.5px wide at 320); neither path breaks mid-token. Each is in a th scope=row cell.
- At 320, 360, and 390, navigation had six links and navScrollWidth 547 against navClientWidth 286, 326, and 356 respectively. The trailing fade was present; focusing FAQ scrolled it fully into view at every width (visibleAfterFocus true), with its right edge at 303, 343, and 373 against nav right edges 304, 344, and 374.
- Thirteen close-out PNGs are under /tmp/eggpool-m026-mobile.LDz7Jk/captures-closeout/: 390-site.png, 390-site-pricing.png, 390-site-stats.png, 390-site-about.png, 390-site-faq.png, 390-site-terms.png, 390-site-privacy.png, 390-site-quickstart.png, 390-site-docs.png, 390-site-docs-quickstart.png, 390-site-register.png, 390-login.png, and desktop control 1440-site.png.

Earlier capture-session facts: the recorded browser was Playwright with Chromium headless shell at /Users/davidbowman/Library/Caches/ms-playwright/chromium_headless_shell-1254/chrome-headless-shell, version 158.0.8127.18, with innerWidth matching requested viewports. Earlier captures remain under /tmp/eggpool-m026-mobile.LDz7Jk/captures/: twelve 390-*.png route captures and 1440-site-home.png. The exact invocation for those earlier captures was not retained; the close-out measurement command above is recorded.

After the close-out fixture was stopped with the CLI, no EggPool-named process or listener on port 11887 remained, and the runtime directory was removed. The implementation change set is committed as `e1f06dfbe73a6cd87ceba5ee5fe25889f9d62378`.

## 5. Invariant review

- The public page remains script-free and uses no third-party asset; public CSP, route gates, stored page slugs, documentation topic vocabulary, and palette derivation are unchanged.
- The landing transparency facts table remains outside the new documentation-only selector. Charts remain server-rendered inline SVG, and navigation remains one row.
- CSS changes are narrow-width-only; no desktop CSS declaration was added outside the existing phone media rule. A 1440px `/site` capture was retained; no pixel-baseline diff was run.
- The 44px floor is met for all block-level interactive targets at the plan’s 320, 360, and 390 acceptance widths. The close-out added only narrow-width rules; at 1440, 132 below-44px measurements remain as the plan-sanctioned desktop-width observation, with desktop composition unchanged.

## 6. Failure and recovery review

The change is static markup/CSS and a documentation sentence; it adds no request-time failure path, cache, task, lock, retry, or persistence behavior. The render fixture used a disposable database and isolated runtime directory. It was stopped using the CLI, its runtime directory was removed, and no EggPool listener or control socket remained. Screenshots were kept under the temporary capture directory; no repository `artifacts/` files were touched.

## 7. Migration and compatibility review

No schema, migration, configuration leaf, route, protocol, or stored state changed. The facts, chart, and public-surface narrow-width behavior is constrained to `max-width:40rem`; the sign-in form's 44px control rule is within its `max-width:760px` dashboard breakpoint. The landing transparency table and wider-screen public rules are not given the narrow-width variants. No rollback or migration operation is required.

## 8. Security review

The public response policy and unauthenticated route boundaries are unchanged. The registration response’s sessionless double-submit cookie was verified by header attributes only; its value was not recorded. No credential, prompt, request body, or token value was added to source, diagnostics, or this record. The disposable server and database were isolated under `/tmp/eggpool-m026-mobile.LDz7Jk/`.

## 9. Documentation and operations

`docs/deployment.md` contains the corrected sentence at lines 96-97. `scripts/validate_release_docs.py` passed. The checked dashboard deep dive contains no mobile/public stylesheet description needing an update. `CHANGELOG.md` has the applied entry under `[Unreleased]` → `### Added`; its substance is quoted below. The exact invocation was not retained for the earlier session's captures only; the parent session's close-out measurement command and results are recorded in section 4. The fixture start/stop commands and post-stop process, listener, and runtime-directory results are also listed there.

### 9a. Applied CHANGELOG.md entry

Applied under `[Unreleased]` → `### Added`:

> **Public-site mobile legibility.** The skip link, brand wordmark, footer links, documentation chips, and sign-in inputs and button grow to the 44px floor at narrow widths.

The applied entry describes the bounded mobile correction; the 1440 desktop composition remains unchanged.

## 10. Unresolved findings

The following findings from the prior record are discharged:

- The 44px-floor finding is discharged: the narrow-only close-out landed and the re-measurement in section 4 records zero undersized block-level targets at 320, 360, and 390. The residual is the 1440 desktop-width observation: 132 targets below 44px, including the previously cited skip link, brand wordmark, and sign-in controls. The plan scopes the 44px rule to `max-width:40rem` and requires unchanged desktop composition, so these values are deliberately unchanged.
- The restart-classification leaf-count finding is discharged: the oracle now carries 198 observations, 134 of them restart-required, including the `registration.invitations_enabled` row.
- The strict-Clippy finding is discharged: parent-verified strict Clippy passes with default features and with `--no-default-features`; `cargo check --no-default-features` also passes.
- The formatting finding is discharged: `cargo fmt --all -- --check` exits 0.
- The CHANGELOG finding is discharged: the entry is applied under `[Unreleased]` → `### Added` as recorded in section 9a.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The exact Playwright capture invocation was not retained for the earlier session's captures. | Those earlier captures cannot be replayed byte-for-byte from that session's trace; the parent session's current close-out measurement command, results, and captures are recorded in section 4. | No inference about the earlier invocation; use the recorded close-out command for any future re-measurement. |

## 11. Roadmap disposition

M026 is closed: the plan's 44px floor is met at 320, 360, and 390 across all twelve routes; the documented overflow, API-path, chart-label, and navigation-focus checks pass; and the verified full matrix passes. The 1440 below-44px measurements are the desktop-width observation explicitly sanctioned by the plan, not an outstanding mobile acceptance condition. The CHANGELOG entry is applied.

## 12. Registry updates

The M026 implementation plan was changed from ready to implemented; no other plan text was changed. This closure record is corrected to closed. The parent session reconciled `plans/registry.md` and the roadmap section-12 cell in the same change set; this worker did not edit either file. The implementation change set is committed as `e1f06dfbe73a6cd87ceba5ee5fe25889f9d62378`.
