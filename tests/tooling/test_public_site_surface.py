"""Guard the public site surface: its two gates, its rows, and its vocabulary."""

import re
from pathlib import Path

ROOT = Path(__file__).parents[2]
RUST_SRC = ROOT / "rust" / "src"
SERVER = RUST_SRC / "server"
BRANDING = RUST_SRC / "public_site.rs"
SURFACE = SERVER / "public_site.rs"
MIDDLEWARE = SERVER / "middleware.rs"
POLICY = RUST_SRC / "config_reload_policy.rs"

OPERATOR_PUBLIC_LITERALS = ("public-invited", "public-paid")

PUBLIC_SITE_LEAVES = (
    "accent_color",
    "assets_dir",
    "brand_name",
    "intro",
    "primary_color",
    "pricing_copy",
    "privacy_url",
    "tagline",
    "terms_url",
)


def test_the_public_site_is_not_in_the_profile_blind_public_list() -> None:
    middleware = MIDDLEWARE.read_text(encoding="utf-8")
    block = middleware.split("fn is_unconditionally_public", 1)[-1].split("}", 1)[0]
    assert '"/site"' not in block, (
        "/site must not enter the profile-blind unconditional-public list"
    )
    assert "fn is_public_site_path" in middleware, (
        "the public site needs its own state-aware path predicate"
    )


def test_the_public_surface_is_gated_before_the_access_state_read() -> None:
    middleware = MIDDLEWARE.read_text(encoding="utf-8")
    body = middleware.split("pub(super) async fn authenticate", 1)[-1]
    early = body.find("is_public_site_path(&path)")
    access_state = body.find("crate::identity::access_state(&state.database)")
    assert early != -1, "authenticate must return early for a public site path"
    assert access_state != -1, "authenticate must still read the access state"
    assert early < access_state, (
        "the public site early return must precede the access-state read"
    )
    assert "state.server.deployment_profile.is_operator_public()" in body, (
        "the public site gate must be profile-aware"
    )


def test_the_mount_is_profile_gated() -> None:
    server = (SERVER / "mod.rs").read_text(encoding="utf-8")
    body = server.split("pub fn build_router", 1)[-1]
    assert "state.server.deployment_profile.is_operator_public()" in body, (
        "the router must gate the public site on the deployment profile"
    )
    assert '"/site"' in body and '"/site/pricing"' in body


def test_every_public_site_leaf_is_restart_required() -> None:
    policy = POLICY.read_text(encoding="utf-8")
    for leaf in PUBLIC_SITE_LEAVES:
        assert re.search(
            rf'"public_site\.{leaf}",\s*ReloadDisposition::RestartRequired', policy
        ), f"public_site.{leaf} must be classified RestartRequired"
    assert policy.count("public_site.") == len(PUBLIC_SITE_LEAVES), (
        "the public site must not grow a second key list"
    )


def test_no_profile_literal_leaves_the_profile_owner() -> None:
    for path in (BRANDING, SURFACE):
        text = path.read_text(encoding="utf-8")
        for literal in OPERATOR_PUBLIC_LITERALS:
            assert literal not in text, (
                f"{path.relative_to(ROOT).as_posix()} repeats the profile literal "
                f"{literal!r}"
            )
        assert "DeploymentProfile::Local" not in text, (
            f"{path.relative_to(ROOT).as_posix()} must use is_operator_public()"
        )


def test_the_public_site_is_a_snapshot_of_published_generation_data() -> None:
    generation = (RUST_SRC / "runtime_lifecycle" / "generation.rs").read_text(
        encoding="utf-8"
    )
    assert "pub fn public_site(&self)" in generation, (
        "the generation must expose the branding snapshot"
    )
    assert "crate::public_site::resolve(&config, deployment_profile)" in generation, (
        "the factory must resolve the branding exactly once"
    )
    assert generation.count("crate::public_site::resolve(") == 1, (
        "there must be exactly one branding resolution implementation"
    )
