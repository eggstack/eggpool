"""Guard the public front door: its profile gate, its two surfaces, and its scope.

Under an operator-public deployment profile the instance root answers with the public
site for a visitor who is not a signed-in operator, and with the console for one who
is. A closed profile keeps the console at the apex. These checks keep the gate
profile-aware, keep the front door out of the profile-blind public list, and keep the
router from mounting the apex twice.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
SERVER = RUST_SRC / "server"
SERVER_MOD = SERVER / "mod.rs"
MIDDLEWARE = SERVER / "middleware.rs"
SURFACE = SERVER / "public_site.rs"
OVERVIEW = ROOT / "architecture" / "overview.md"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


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


def test_the_front_door_gate_is_profile_aware() -> None:
    middleware = _read(MIDDLEWARE)
    body = _function_body(middleware, "is_public_front_door", MIDDLEWARE)
    assert "deployment_profile.is_operator_public()" in body, (
        "the front door gate must be profile-aware"
    )
    assert 'path == "/"' in body, "the front door gate must name the apex exactly"


def test_the_front_door_stays_out_of_the_profile_blind_lists() -> None:
    middleware = _read(MIDDLEWARE)
    unconditional = _function_body(middleware, "is_unconditionally_public", MIDDLEWARE)
    assert 'path == "/"' not in unconditional, (
        "the front door must not enter the profile-blind unconditional-public list"
    )
    public_site = _function_body(middleware, "is_public_site_path", MIDDLEWARE)
    assert 'path == "/"' not in public_site, (
        "the front door must not be folded into the /site path predicate"
    )


def test_an_anonymous_front_door_skips_the_sign_in_handoff() -> None:
    middleware = _read(MIDDLEWARE)
    body = middleware.split("pub(super) async fn authenticate", 1)[-1]
    gate = body.find("is_public_front_door(&path, request.method(), &state.server)")
    assert gate != -1, "authenticate must consult the front-door gate"
    handoff = body.find("sign_in_handoff_applies")
    assert handoff != -1, "authenticate must still own the sign-in handoff"
    assert gate < handoff, (
        "the front-door gate must precede the sign-in handoff, or an anonymous "
        "visitor is redirected to the sign-in page instead of the public site"
    )


def test_the_router_mounts_the_apex_exactly_once() -> None:
    server = _read(SERVER_MOD)
    body = server.split("pub fn build_router", 1)[-1]
    assert "get(site_front_door)" in body, (
        "the router must mount the front door under an operator-public profile"
    )
    assert "get(overview)" in body, (
        "the router must keep the console at the apex under a closed profile"
    )
    mounts = re.findall(r'\.route\("/", get\((\w+)\)\)', body)
    assert mounts == ["site_front_door", "overview"], (
        f"the apex must be mounted once per profile branch; found {mounts}"
    )
    exclusive = re.search(
        r"if public_site \{[^}]*get\(site_front_door\)[^}]*\}"
        r" else if dashboard \{[^}]*get\(overview\)",
        body,
    )
    assert exclusive is not None, (
        "the front door and the console must be mutually exclusive branches of "
        "one if, so the apex is mounted exactly once at runtime"
    )


def test_the_front_door_serves_both_surfaces() -> None:
    surface = _read(SURFACE)
    body = _function_body(surface, "site_front_door", SURFACE)
    assert "overview_page" in body, (
        "the front door must render the console for a signed-in operator"
    )
    assert "site_landing" in body, (
        "the front door must render the public site for a visitor"
    )
    assert 'role == "admin"' in body, (
        "only an operator session may reach the console at the front door"
    )


def test_the_route_topology_documents_the_front_door() -> None:
    overview = _read(OVERVIEW)
    matches = re.findall(
        r"^Route topology[^\n]*:.*?(?=\n\n)",
        overview,
        re.MULTILINE | re.DOTALL,
    )
    assert len(matches) == 1, "the review index must state exactly one route topology"
    assert "front door" in matches[0], (
        "the route topology must document the front door's two surfaces"
    )
