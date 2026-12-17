"""Guard the public surface's discovery metadata and its one declared origin.

ADR-0025 gives the surface a meta description, a canonical and social tags built
from the one origin the operator declares, two code-owned discovery documents,
instance-aware documentation, and a same-origin fallback icon. These checks keep
a published URL from ever coming out of a request header, keep the two new paths
inside the profile gate, and keep the placeholder domain from returning.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
SERVER = RUST_SRC / "server"
SURFACE = SERVER / "public_site.rs"
ROUTES = SERVER / "mod.rs"
MIDDLEWARE = SERVER / "middleware.rs"
RESPONSE = SERVER / "dashboard" / "response.rs"
DOCS = RUST_SRC / "public_site_docs.rs"

# The two documents, each named exactly. A prefix rule would make every future
# /site route public by accident.
DISCOVERY_PATHS = ("/site/robots.txt", "/site/sitemap.xml")

# The one origin token the documentation carries where a host belongs.
ORIGIN_TOKEN = "DOC_ORIGIN_TOKEN"


def _body(source: str, name: str, path: Path) -> str:
    """The body of one Rust function, from its signature to its closing brace."""
    marker = f"fn {name}("
    assert marker in source, f"{path.relative_to(ROOT)} must define {name}"
    start = source.index(marker)
    depth = 0
    opened = False
    for index in range(start, len(source)):
        character = source[index]
        if character == "{":
            depth += 1
            opened = True
        elif character == "}":
            depth -= 1
            if opened and depth == 0:
                return source[start : index + 1]
    raise AssertionError(f"{path.relative_to(ROOT)} leaves {name} unclosed")


def test_the_discovery_documents_join_the_public_gate_and_never_the_blind_one() -> None:
    """Both paths are inside the profile gate, not the unconditional one."""
    middleware = MIDDLEWARE.read_text(encoding="utf-8")
    predicate = _body(middleware, "is_public_site_path", MIDDLEWARE)
    for path in DISCOVERY_PATHS:
        assert f'path == "{path}"' in predicate, (
            f"{MIDDLEWARE.relative_to(ROOT)} must name {path} exactly in "
            "is_public_site_path"
        )

    unconditional = _body(middleware, "is_unconditionally_public", MIDDLEWARE)
    for path in (*DISCOVERY_PATHS, "/site"):
        assert path not in unconditional, (
            f"{MIDDLEWARE.relative_to(ROOT)} must keep {path} out of the "
            "profile-blind list"
        )


def test_the_router_mounts_both_documents_with_the_surface_they_describe() -> None:
    """A closed profile mounts neither document, so neither can advertise a page."""
    routes = ROUTES.read_text(encoding="utf-8")
    for path, handler in (
        ("/site/robots.txt", "site_robots"),
        ("/site/sitemap.xml", "site_sitemap"),
    ):
        mounted = f'.route("{path}", get({handler}))'
        assert mounted in routes, (
            f"{ROUTES.relative_to(ROOT)} must mount {handler} at {path}"
        )

    surface = SURFACE.read_text(encoding="utf-8")
    for handler in ("site_robots", "site_sitemap"):
        assert f"pub(in crate::server) async fn {handler}(" in surface, (
            f"{SURFACE.relative_to(ROOT)} must declare {handler} for the server router"
        )


def test_no_request_header_reaches_a_published_url() -> None:
    """The Host header is caller-controlled, so it never becomes a published fact."""
    surface = SURFACE.read_text(encoding="utf-8")
    for forbidden in ("header::HOST", '"host"', "HOST"):
        assert forbidden not in surface, (
            f"{SURFACE.relative_to(ROOT)} must not read the host header: {forbidden}"
        )

    # Every absolute URL comes from the projected configuration leaf instead.
    assert "site.origin" in surface, (
        f"{SURFACE.relative_to(ROOT)} must build absolute URLs from the declared origin"
    )
    assert "state.server.public_origin()" in surface, (
        f"{SURFACE.relative_to(ROOT)} must read the projected origin"
    )
    assert "fn public_origin(" in ROUTES.read_text(encoding="utf-8"), (
        f"{ROUTES.relative_to(ROOT)} must project the declared origin from the leaf"
    )


def test_every_absolute_tag_appears_only_where_an_origin_is_known() -> None:
    """The canonical and the social tags live inside the origin match, not beside it."""
    surface = SURFACE.read_text(encoding="utf-8")
    shell = _body(surface, "render_shell", SURFACE)
    gate = shell.find("match page.path.zip(site.origin.as_deref())")
    assert gate != -1, (
        f"{SURFACE.relative_to(ROOT)} render_shell must gate every absolute tag on "
        "the declared origin"
    )
    assert "None => (String::new(), String::new())" in shell, (
        "a page without an origin must publish no canonical and no social tag"
    )
    for tag in ('rel="canonical"', "og:", "twitter:"):
        assert tag in shell[gate:], f"the gate must own {tag}"
        assert tag not in shell[:gate], f"{tag} must not be emitted before the gate"
    assert '<meta name="description"' in shell, (
        f"{SURFACE.relative_to(ROOT)} render_shell must always state a description"
    )


def test_the_documentation_names_the_declared_origin_and_no_placeholder_domain() -> (
    None
):
    """A compiled example reaches the reader's host through one token."""
    docs = DOCS.read_text(encoding="utf-8")
    assert f"pub const {ORIGIN_TOKEN}" in docs, (
        f"{DOCS.relative_to(ROOT)} must define the origin token the renderer replaces"
    )
    assert "pub fn with_origin(" in docs, (
        f"{DOCS.relative_to(ROOT)} must own the substitution, not the renderer"
    )
    assert "gateway.example.com" not in docs, (
        f"{DOCS.relative_to(ROOT)} must not name a placeholder domain"
    )
    surface = SURFACE.read_text(encoding="utf-8")
    assert "gateway.example.com" not in surface, (
        f"{SURFACE.relative_to(ROOT)} must not name a placeholder domain"
    )


def test_the_fallback_icon_is_served_same_origin_under_the_unchanged_policy() -> None:
    """A data URI would be blocked by img-src self, so the fallback is a route."""
    surface = SURFACE.read_text(encoding="utf-8")
    assert "FALLBACK_FAVICON_DIGEST" in surface, (
        f"{SURFACE.relative_to(ROOT)} must define the code-owned icon digest"
    )
    assert "/site/static/favicon/" in surface, (
        "the fallback icon must be linked from the route the policy admits"
    )
    assert "data:image" not in surface, (
        f"{SURFACE.relative_to(ROOT)} must not embed a data URI icon"
    )

    policy = RESPONSE.read_text(encoding="utf-8")
    match = re.search(r'\bconst\s+PUBLIC_CSP\s*:\s*&str\s*=\s*"(?P<csp>[^"]+)"', policy)
    assert match is not None, (
        f"{RESPONSE.relative_to(ROOT)} must define the public content security policy"
    )
    csp = match.group("csp")
    assert "img-src 'self'" in csp, (
        "the public policy must admit only same-origin images"
    )
    assert "data:" not in csp, "the public policy must not admit a data URI"


def test_the_sitemap_is_derived_from_the_mounted_vocabulary() -> None:
    """The sitemap cannot drift: it reads the page slugs and the topic paths."""
    surface = SURFACE.read_text(encoding="utf-8")
    paths = _body(surface, "sitemap_paths", SURFACE)
    assert "PAGE_SLUGS" in paths, (
        f"{SURFACE.relative_to(ROOT)} sitemap_paths must read the stored slugs"
    )
    assert "topic_path" in paths, (
        f"{SURFACE.relative_to(ROOT)} sitemap_paths must read the topic vocabulary"
    )
    assert "local_page_path" in paths, (
        "a sitemap entry must be this instance's own route"
    )
    # A second literal list of pages would be a copy that can disagree.
    assert len(re.findall(r'"/site/[a-z]*"', paths)) <= 1, (
        f"{SURFACE.relative_to(ROOT)} sitemap_paths must not hard-code a page list"
    )
    # The model family's mount point is a named constant, so the sitemap and
    # the router cannot drift apart.
    assert "MODEL_DIRECTORY_PATH" in paths, (
        f"{SURFACE.relative_to(ROOT)} sitemap_paths must take the model mount "
        "from the code-owned constant"
    )
    assert '"/site/models"' not in paths, (
        f"{SURFACE.relative_to(ROOT)} sitemap_paths must not hard-code the model mount"
    )
