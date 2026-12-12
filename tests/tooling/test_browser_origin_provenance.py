"""Guard the browser's own provenance on EggPool's own pages.

A browser derives the `Origin` header of its same-origin form post from the
referrer policy of the document that posted it. A document served with
`Referrer-Policy: no-referrer` therefore makes that post carry `Origin:
null`, and a request whose origin is opaque carries no provenance the
instance can read.

EggPool's own pages are documents a browser posts from: the sign-in page, the
account pages, and every console form. They are served with `same-origin`,
which withholds the referrer from every other origin — the leak the header
exists to prevent — and leaves the browser's own provenance intact.

These checks read the source that decides both halves, so a page that stops
carrying a readable origin, or a check that starts trusting an opaque one,
fails here rather than in review.
"""

from __future__ import annotations

from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
RESPONSE = RUST_SRC / "server" / "dashboard" / "response.rs"
AUTH = RUST_SRC / "server" / "auth.rs"

# The two header builders: the console's documents and the public member
# surface's documents.
HEADER_BUILDERS = (
    "apply_html_security_headers",
    "apply_public_html_security_headers",
)

# A served policy value that strips the browser's own provenance. The
# explanation of why it is not served names the policy, so the check reads
# the served value and not the prose around it.
FORBIDDEN_VALUES = (
    'HeaderValue::from_static("no-referrer")',
    '("referrer-policy", "no-referrer")',
    '("referrer-policy", HeaderValue::from_static("no-referrer"))',
)


def _builder_body(source: str, name: str) -> str:
    """The body of one header builder, by its exact name."""
    marker = f"fn {name}("
    assert marker in source, f"{name} must exist"
    start = source.index(marker)
    end = source.index("\n}", start)
    return source[start:end]


def test_the_documents_keep_the_browser_origin_intact() -> None:
    """Both header builders serve a policy that keeps the browser's origin."""
    source = RESPONSE.read_text(encoding="utf-8")
    for name in HEADER_BUILDERS:
        body = _builder_body(source, name)
        assert '"referrer-policy", HeaderValue::from_static("same-origin")' in body, (
            f"{name} must serve the referrer policy that keeps the browser's own "
            "origin, or a same-origin post arrives as an opaque origin"
        )


def test_the_sign_in_document_keeps_the_browser_origin_intact() -> None:
    """The sign-in document carries the same policy as every other page."""
    source = AUTH.read_text(encoding="utf-8")
    assert '("referrer-policy", "same-origin")' in source, (
        "the sign-in document must serve the policy that keeps the browser's own "
        "origin, or a sign-in made in a browser arrives as an opaque origin"
    )


def test_no_eggpool_document_is_served_without_a_referrer() -> None:
    """No session or console document strips the referrer outright."""
    for path in (RESPONSE, AUTH):
        source = path.read_text(encoding="utf-8")
        for value in FORBIDDEN_VALUES:
            assert value not in source, (
                f"{path.name} must not serve a policy that strips the browser's own "
                "origin from the post it makes"
            )


def test_an_opaque_origin_is_not_a_trusted_origin() -> None:
    """The origin check reads only an origin it can compare."""
    source = AUTH.read_text(encoding="utf-8")
    assert (
        'matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")' in source
    ), (
        "the origin parser must accept only an absolute http(s) origin, so an "
        "opaque origin is refused rather than trusted"
    )
    assert "fn same_origin(" in source, "the origin check needs one owner"
