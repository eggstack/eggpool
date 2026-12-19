"""Guard ADR-0036's declared public model offering and the model directory.

The published set is the operator's declaration intersected with the models
this instance can serve. It is never derived from the catalog, from
discovery, or from traffic, and the page family is bounded by the offering
constant rather than by the trailing-week leaderboard.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PUBLIC_SITE = ROOT / "rust" / "src" / "server" / "public_site.rs"
PUBLIC_READ_MODELS = ROOT / "rust" / "src" / "db" / "domains" / "public_read_models.rs"
MIDDLEWARE = ROOT / "rust" / "src" / "server" / "middleware.rs"
OFFERING = ROOT / "rust" / "src" / "public_offering.rs"
ENDPOINTS = ROOT / "rust" / "src" / "coordinator" / "endpoints.rs"


def _region(source: str, start: str, end: str) -> str:
    start_index = source.find(start)
    assert start_index >= 0, f"missing Rust source anchor: {start}"
    end_index = source.find(end, start_index + len(start))
    assert end_index >= 0, f"missing Rust source anchor after {start}: {end}"
    return source[start_index:end_index]


def test_the_offering_is_a_bounded_stored_declaration() -> None:
    """The offering is stored operator state under one code-owned bound."""
    offering = OFFERING.read_text(encoding="utf-8")
    assert re.search(
        r"pub const PUBLIC_OFFERING_MODEL_LIMIT: usize = 100;", offering
    ), "the offering bound must stay one hundred declared model ids"
    assert "read_declared" in offering
    assert "read_published" in offering
    assert "disagreements" in offering, (
        "a declared model the instance cannot serve must be reported, not dropped"
    )


def test_one_served_projection_owns_the_servable_set() -> None:
    """The servable set is computed once by the routing owner."""
    endpoints = ENDPOINTS.read_text(encoding="utf-8")
    assert "pub fn servable_model_ids(" in endpoints
    accessor = _region(
        endpoints,
        "pub fn servable_model_ids(",
        "pub fn max_body_bytes(",
    )
    assert "catalog_snapshot().provider_model_keys" in accessor
    assert "servable_model_ids_from_pairs(" in accessor
    # The accessor is additive: discovery keeps its own projection.
    assert "pub fn discovery_model_ids_with(" in endpoints
    assert "pub fn authorized_discovery_model_ids_with(" in endpoints


def test_the_public_surface_resolves_models_from_the_offering() -> None:
    """Publication comes from the declaration, never from the catalog."""
    site = PUBLIC_SITE.read_text(encoding="utf-8")
    assert "published_week_models" not in site, (
        "the trailing-week leaderboard no longer decides page eligibility"
    )
    assert "current_catalog_model_ids" not in site, (
        "the catalog id projection is not the served projection"
    )
    assert "catalog_model_ids" not in site, (
        "the public surface must not derive eligibility from the catalog"
    )
    assert "crate::db::domains::public_read_models::published_page_inputs(" in site, (
        "the public surface must use its typed one-acquisition read"
    )
    repository = PUBLIC_READ_MODELS.read_text(encoding="utf-8")
    read = _region(
        repository,
        "pub(crate) async fn published_page_inputs(",
        "\nfn read_benchmarks(",
    )
    assert "public_offering::read_declared_on_connection(connection)" in read, (
        "the read must use the operator's declaration"
    )
    assert "published_from_declared(" in read, (
        "publication must intersect the declaration with the servable set"
    )

    handler = _region(
        site,
        "pub(in crate::server) async fn site_model(",
        "/// The fixed public comparison",
    )
    assert "published.is_published(&model_id)" in handler
    assert "return not_found();" in handler, (
        "an unpublished identifier must use the uniform non-reflecting response"
    )
    assert "html_escape(&model_id)" not in handler


def test_the_directory_is_an_exact_public_path_and_stays_profile_gated() -> None:
    """The directory is one exact literal behind the operator-public gate."""
    middleware = MIDDLEWARE.read_text(encoding="utf-8")
    unconditional = _region(
        middleware,
        "fn is_unconditionally_public(path: &str)",
        "/// Whether a path belongs to the public site surface.",
    )
    assert "/site/models" not in unconditional, (
        "model routes must remain behind the operator-public profile gate"
    )
    public_paths = _region(
        middleware,
        "fn is_public_site_path(path: &str)",
        "/// Whether a path names one operator-authored Markdown page.",
    )
    assert 'path == "/site/models"' in public_paths
    assert 'path == "/site/models/compare"' in public_paths
    assert "is_public_model_page_path(path)" in public_paths
    model_path = _region(
        middleware,
        "fn is_public_model_page_path(path: &str)",
        "/// Whether a path names one operator-authored Markdown page.",
    )
    assert 'path.strip_prefix("/site/models/")' in model_path
    assert "!model_id.is_empty()" in model_path
    assert "!model_id.contains('/')" in model_path
    assert 'model_id != "compare"' in model_path


def test_the_comparison_pair_is_bounded_and_never_reflected() -> None:
    """The pair comes from the published vocabulary and falls back."""
    site = PUBLIC_SITE.read_text(encoding="utf-8")
    offering = OFFERING.read_text(encoding="utf-8")
    resolution = _region(
        offering,
        "pub(crate) fn resolve_comparison_pair(",
        "/// Read the complete ordered declaration",
    )
    assert "published.len() < 2" in resolution
    assert "requested" in resolution
    assert "chosen" in resolution

    handler = _region(
        site,
        "pub(in crate::server) async fn site_model_compare(",
        "/// The public pricing page.",
    )
    assert "requested_comparison_pair(&uri)" in handler
    assert "PublishedRead::Comparison(requested)" in handler
    assert "resolve_comparison_pair(" not in handler, (
        "the pair resolves inside the published-set acquisition"
    )
    resolution_read = _region(
        PUBLIC_READ_MODELS.read_text(encoding="utf-8"),
        "fn read_benchmarks(",
        "\n}",
    )
    assert "resolve_comparison_pair(&offering.published_model_ids" in resolution_read
    assert "Path<" not in handler, "the comparison pair is not a path segment"

    response = _region(
        site,
        "fn model_page_response(",
        "fn published_percent(",
    )
    assert "Host" not in response and "headers" not in response, (
        "the comparison canonical must use the declared origin"
    )
    control = _region(
        site,
        "fn render_comparison_control(",
        "/// The options of one comparison select",
    )
    assert 'action="{MODEL_COMPARISON_PATH}"' in control
    assert 'name="model_a"' in control
    assert 'name="model_b"' in control
    assert "select" in control
    assert "<script" not in control, "the control stays script-free"


def test_the_sitemap_follows_the_offering_bound() -> None:
    """The sitemap advertises the directory and the published pages only."""
    site = PUBLIC_SITE.read_text(encoding="utf-8")
    paths = _region(site, "fn sitemap_paths(", "fn render_model_page(")
    assert "crate::public_offering::PUBLIC_OFFERING_MODEL_LIMIT" in paths
    assert "model_ids" in paths
    assert ".take(" in paths
    assert "paths.push(MODEL_DIRECTORY_PATH.to_owned())" in paths
    assert "paths.push(MODEL_COMPARISON_PATH.to_owned())" in paths
    assert "model_page_path(model_id)" in paths


def test_the_model_family_mount_is_one_path() -> None:
    """The mounted path is one named constant, not a copy in every producer."""
    site = PUBLIC_SITE.read_text(encoding="utf-8")
    constant = re.search(
        r'pub\(crate\) const MODEL_DIRECTORY_PATH: &str = "([^"]+)";', site
    )
    assert constant is not None, (
        "the public surface must name the model family's mount point once"
    )
    router = (ROOT / "rust" / "src" / "server" / "mod.rs").read_text(encoding="utf-8")
    mounted = re.search(r'\.route\("([^"]+)", get\(site_models\)\)', router)
    assert mounted is not None, "the router must mount the model directory"
    assert constant.group(1) == mounted.group(1), (
        "the mounted route and the code-owned constant must be the same path"
    )
    comparison = re.search(
        r'pub\(crate\) const MODEL_COMPARISON_PATH: &str = "([^"]+)";', site
    )
    assert comparison is not None
    mounted_comparison = re.search(
        r'\.route\("([^"]+)", get\(site_model_compare\)\)', router
    )
    assert mounted_comparison is not None
    assert comparison.group(1) == mounted_comparison.group(1), (
        "the mounted comparison route and the code-owned constant must agree"
    )
