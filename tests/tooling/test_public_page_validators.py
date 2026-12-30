"""Guard the public page reads: one acquisition each, and fresh validators.

Three rules are enforced here, because each of them is a structural property
rather than a rendered one, and a behavioural test can only observe it through
a helper that a later change could remove.

* Neither the plan listing nor the active tariff's rates may be cached,
  precomputed, or reused across requests. The pricing page reads both on every
  request, and no process-local cache may hold either projection.
* Every eligible public HTML handler keeps its conditional response, and no
  eligible handler falls back to an unconditional one.
* A response that carries session, CSRF, or per-request state gains no
  validator and no shared cache header.
"""

import hashlib
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
SERVER = RUST_SRC / "server"
SURFACE = SERVER / "public_site.rs"
CONTENT = RUST_SRC / "public_site_content.rs"
PUBLIC_READ_MODELS = RUST_SRC / "db" / "domains" / "public_read_models.rs"
PUBLIC_SITE_CONTENT = RUST_SRC / "db" / "domains" / "public_site_content.rs"
OFFERING = RUST_SRC / "public_offering.rs"
MEMBER_SURFACE = SERVER / "member_surface.rs"
REGISTRATION = SERVER / "registration.rs"
DASHBOARD = SERVER / "dashboard"

# The handlers that render a visitor-independent document. The landing, the
# documentation index, every documentation topic, the model family, the fixed
# informational pages, and an operator's own page are the eligible set.
ELIGIBLE_HANDLERS = (
    "site_landing",
    "site_models",
    "site_model",
    "site_model_compare",
    "site_docs_index",
    "documentation_page",
    "informational_page",
    "site_markdown_page",
)

# The handlers that must never carry one: the statistics page keeps its own
# cache and read budget, the pricing page reads both projections per request,
# and the registration surface carries a one-time token.
INELIGIBLE_HANDLERS = (
    "site_stats",
    "site_pricing",
    "registration_document",
    "public_model_message",
    "site_robots",
    "site_sitemap",
)

VALIDATOR_MARKERS = (
    "conditional_public_html_response",
    "ETAG",
    "if-none-match",
    "IF_NONE_MATCH",
)

PRESENTATION_SOURCES = (RUST_SRC / "public_site.rs", SURFACE, MEMBER_SURFACE)
PRESENTATION_REVISION_MARKER = "PUBLIC_PRESENTATION_REVISION"


def _presentation_revision() -> str:
    """Digest the normalized presentation sources in their fixed order."""
    normalized = "\n".join(
        "\n".join(
            line
            for line in path.read_text(encoding="utf-8").splitlines()
            if PRESENTATION_REVISION_MARKER not in line
        )
        for path in PRESENTATION_SOURCES
    )
    return hashlib.sha256(normalized.encode("utf-8")).hexdigest()[:16]


def test_the_public_presentation_revision_tracks_its_renderers() -> None:
    """A code-only presentation edit must change the public page validator."""
    branding = PRESENTATION_SOURCES[0].read_text(encoding="utf-8")
    revision = re.search(
        r"(?m)^pub\(crate\) const PUBLIC_PRESENTATION_REVISION: &str = "
        r'"([0-9a-f]{16})";$',
        branding,
    )
    assert revision is not None, (
        "the public presentation revision is one pinned 16-digit digest"
    )
    assert revision.group(1) == _presentation_revision(), (
        "the presentation revision must match the normalized renderer sources"
    )


def test_public_page_validators_fold_provenance_and_hidden_benchmark_state() -> None:
    """Model provenance and benchmark visibility changes invalidate validators."""
    surface = SURFACE.read_text(encoding="utf-8")
    model = _function_body(surface, "stamp_model", SURFACE)
    assert '"fact.class"' in model and "fact.class.label()" in model, (
        "the model validator must fold the rendered fact class"
    )
    comparison = _function_body(surface, "stamp_comparison", SURFACE)
    assert '"fact.label"' in comparison, (
        "the comparison validator must fold the rendered fact label"
    )
    benchmarks = _function_body(surface, "stamp_benchmarks", SURFACE)
    assert (
        '"benchmark.sources_hidden"' in benchmarks and "sources_hidden" in benchmarks
    ), "the benchmark validator must fold hidden-source state even without rows"


def test_the_comparison_validator_folds_the_published_option_vocabulary() -> None:
    """Adding, removing, or reordering a published model invalidates compare."""
    surface = SURFACE.read_text(encoding="utf-8")
    comparison = _function_body(surface, "stamp_comparison", SURFACE)
    assert "self.published_model_ids" in comparison, (
        "the comparison validator must fold the complete published vocabulary"
    )
    assert (
        '"comparison.option"' in comparison
        and '"comparison.option_value"' in comparison
    ), "the comparison validator must fold each rendered option id and value"
    assert "percent_encode(" in comparison, (
        "the comparison validator must fold the option value the select renders"
    )


def test_public_page_validators_fold_every_rendered_directory_field_and_asset() -> None:
    """Directory facts and operator assets stay folded into their validators."""
    surface = SURFACE.read_text(encoding="utf-8")
    directory = _function_body(surface, "stamp_directory", SURFACE)
    for field in ("model_id", "display_name", "author", "context", "output", "price"):
        assert f'"directory.{field}"' in directory and f"&line.{field}" in directory, (
            f"the directory validator must fold the rendered field {field}"
        )
    shell = _function_body(surface, "stamp_shell", SURFACE)
    for slot in ("logo", "favicon"):
        for field in ("present", "digest", "media_type"):
            assert f'"snapshot.{slot}.{field}"' in shell, (
                f"the shell validator must fold snapshot {slot} {field}"
            )


def _matching_brace(source: str, opening: int) -> int | None:
    depth = 0
    in_string = False
    escaped = False
    for index in range(opening, len(source)):
        character = source[index]
        if in_string:
            if escaped:
                escaped = False
            elif character == "\\":
                escaped = True
            elif character == '"':
                in_string = False
            continue
        if character == '"':
            in_string = True
        elif character == "{":
            depth += 1
        elif character == "}":
            depth -= 1
            if depth == 0:
                return index
    return None


def _function_body(source: str, name: str, path: Path) -> str:
    match = re.search(rf"\bfn\s+{re.escape(name)}\s*\(", source)
    assert match is not None, f"{path.relative_to(ROOT)} must define {name}"
    opening = source.find("{", match.end())
    assert opening != -1, f"{path.relative_to(ROOT)} {name} must open its body"
    closing = _matching_brace(source, opening)
    assert closing is not None, f"{path.relative_to(ROOT)} {name} body must close"
    return source[opening + 1 : closing]


def test_the_pricing_page_reads_both_projections_on_every_request() -> None:
    surface = SURFACE.read_text(encoding="utf-8")
    body = _function_body(surface, "site_pricing", SURFACE)
    assert "listed_plans(" in body, "the public offer is read on every request"
    assert "PublishedRead::Directory" in body, (
        "the pricing page resolves labels inside its published-set read"
    )
    published = _function_body(surface, "published_models", SURFACE)
    assert (
        "crate::db::domains::public_read_models::published_page_inputs(" in published
    ), "the page must read its projections on every request"
    read_models = PUBLIC_READ_MODELS.read_text(encoding="utf-8")
    read = _function_body(read_models, "published_page_inputs", PUBLIC_READ_MODELS)
    assert "read_public_rates_on_connection(connection)" in read, (
        "the active rate projection is composed into the per-request read"
    )
    assert read.count(".sql_call(") == 1, (
        "the pricing page reads its published set and rates in one acquisition"
    )
    assert "conditional_public_html_response(" not in body, (
        "the pricing page publishes projections, so it keeps serving a whole body"
    )


def test_no_process_local_cache_holds_a_pricing_projection() -> None:
    for path in (SURFACE, CONTENT, OFFERING):
        source = path.read_text(encoding="utf-8")
        relative = path.relative_to(ROOT).as_posix()
        for pattern in ("LazyLock", "thread_local!", "OnceLock"):
            occurrences = source.count(pattern)
            if path is SURFACE and pattern == "OnceLock":
                # The one allowed static is the statistics page's read
                # budget, which is not a pricing projection. A declaration
                # mentions the type and the constructor, so the declarations
                # are what bound the process-local statics.
                declarations = re.findall(
                    r"static\s+([A-Z_]+)\s*:\s*[^=]*OnceLock", source
                )
                assert len(declarations) == 1, (
                    f"{relative} may hold only the read budget"
                )
                assert declarations[0] == "PUBLIC_STATS_READ_BUDGET", (
                    f"{relative} must not hold a second process-local static"
                )
                continue
            assert occurrences == 0, (
                f"{relative} must not add {pattern}, because neither the"
                " listing nor the rates may be cached across requests"
            )


def test_the_published_set_is_read_inside_one_acquisition() -> None:
    surface = SURFACE.read_text(encoding="utf-8")
    repository = PUBLIC_READ_MODELS.read_text(encoding="utf-8")
    body = _function_body(repository, "published_page_inputs", PUBLIC_READ_MODELS)
    for name in (
        "read_declared_on_connection",
        "read_models_on_connection",
        "read_public_rates_on_connection",
    ):
        assert name in body, f"the published set must compose {name} in one acquisition"
    assert body.count(".sql_call(") == 1, (
        "the published set must take one gate acquisition"
    )
    assert "crate::db::domains::public_read_models::published_page_inputs(" in surface
    page = _function_body(surface, "published_models", SURFACE)
    assert "list_models(" not in page and "read_published(" not in page, (
        "the public surface must not take a second acquisition"
    )
    page = _function_body(surface, "published_models", SURFACE)
    assert "parse_published_facts(&rows, &parse_ids)" in page, (
        "catalog JSON is parsed only for the rows the page reads"
    )
    assert "parse_published_facts(&rows, &offering.published_model_ids)" not in page, (
        "catalog JSON must not be parsed for the whole published set"
    )
    scope = _function_body(surface, "catalog_rows_to_parse", SURFACE)
    for marker in (
        "PublishedRead::Directory",
        "PublishedRead::Sitemap",
        "PublishedRead::Model",
        "PublishedRead::Comparison",
    ):
        assert marker in scope, f"the parse scope must cover {marker}"
    shell = _function_body(surface, "site_content", SURFACE)
    assert (
        "crate::db::domains::public_site_content::read_shell(&state.database)" in shell
    ), "the public shell must use its typed persistence operation"
    repository = PUBLIC_SITE_CONTENT.read_text(encoding="utf-8")
    read_shell = _function_body(repository, "read_shell", PUBLIC_SITE_CONTENT)
    assert read_shell.count(".sql_call(") == 1, (
        "the stored site content must take one gate acquisition"
    )


def test_every_eligible_handler_keeps_its_conditional_response() -> None:
    surface = SURFACE.read_text(encoding="utf-8")
    for name in ELIGIBLE_HANDLERS:
        body = _function_body(surface, name, SURFACE)
        assert "conditional_public_html_response(" in body, (
            f"{name} must answer with a fresh validator"
        )
        bare = re.search(r"(?<!\w)public_html_response\(", body)
        assert bare is None, f"{name} must not fall back to an unconditional response"


def test_no_ineligible_handler_gains_a_validator() -> None:
    surface = SURFACE.read_text(encoding="utf-8")
    for name in INELIGIBLE_HANDLERS:
        body = _function_body(surface, name, SURFACE)
        for marker in VALIDATOR_MARKERS:
            assert marker not in body, (
                f"{name} must not gain {marker}: its response carries"
                " session state, a one-time token, or its own cache rule"
            )


def test_session_bearing_surfaces_carry_no_validator() -> None:
    for path in (MEMBER_SURFACE, REGISTRATION):
        source = path.read_text(encoding="utf-8")
        relative = path.relative_to(ROOT).as_posix()
        for marker in VALIDATOR_MARKERS:
            assert marker not in source, (
                f"{relative} must not gain {marker}: a member surface is"
                " signed-in state, not a visitor-independent document"
            )
    for path in sorted(DASHBOARD.rglob("*.rs")):
        source = path.read_text(encoding="utf-8")
        assert "conditional_public_html_response" not in source, (
            f"{path.relative_to(ROOT).as_posix()} is a console surface and"
            " must not gain a shared validator"
        )


def test_the_conditional_answer_keeps_the_security_headers() -> None:
    surface = SURFACE.read_text(encoding="utf-8")
    body = _function_body(surface, "conditional_public_html_response", SURFACE)
    assert "StatusCode::NOT_MODIFIED" in body, "a matching validator must answer 304"
    assert "apply_public_html_security_headers(" in body, (
        "the 304 answer must keep the public security headers"
    )
    marker = _function_body(surface, "insert_validator", SURFACE)
    assert "PUBLIC_REVALIDATION_CACHE_CONTROL" in marker, (
        "both answers must carry the revalidation policy"
    )
