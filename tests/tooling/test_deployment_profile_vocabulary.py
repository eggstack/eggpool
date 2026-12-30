"""Guard the deployment-profile vocabulary and its single resolution path."""

import re
from pathlib import Path

ROOT = Path(__file__).parents[2]
RUST = ROOT / "rust"
RUST_SRC = RUST / "src"
OWNER = RUST_SRC / "deployment.rs"

OPERATOR_PUBLIC_LITERALS = ("public-invited", "public-paid")

AS_STR = re.compile(
    r"pub const fn as_str\(self\) -> &'static str \{(?P<arms>.*?)\n    \}",
    re.DOTALL,
)
AS_STR_ARM = re.compile(r'Self::(?P<variant>\w+) => "(?P<value>[^"]+)"')

EXPECTED_ARMS = [
    ("Local", "local"),
    ("PublicInvited", "public-invited"),
    ("PublicPaid", "public-paid"),
]


def as_str_arms(text: str, marker: str) -> list[tuple[str, str]]:
    """The arms of the `as_str` that renders `marker`.

    `rust/src/deployment.rs` owns more than one vocabulary, so a parser is
    identified by the literal it renders rather than by its position in the
    file.
    """
    for match in AS_STR.finditer(text):
        arms = [
            (arm.group("variant"), arm.group("value"))
            for arm in AS_STR_ARM.finditer(match.group("arms"))
        ]
        if any(value == marker for _, value in arms):
            return arms
    raise AssertionError(f"no as_str renders {marker!r}")


def test_profile_literals_have_one_owner() -> None:
    assert OWNER.exists(), "rust/src/deployment.rs must own the profile vocabulary"
    offenders: list[str] = []
    for path in sorted(RUST_SRC.rglob("*.rs")):
        text = path.read_text(encoding="utf-8")
        for literal in OPERATOR_PUBLIC_LITERALS:
            if literal in text and path != OWNER:
                offenders.append(
                    f"{path.relative_to(ROOT).as_posix()} repeats {literal!r}"
                )
    assert not offenders, (
        "operator-public profile literals must live only in rust/src/deployment.rs:\n"
        + "\n".join(offenders)
    )


def test_profile_vocabulary_is_the_documented_set() -> None:
    source = OWNER.read_text(encoding="utf-8")
    arms = as_str_arms(source, "public-invited")
    assert arms == EXPECTED_ARMS, f"unexpected deployment profile arms: {arms!r}"
    assert "pub const fn is_operator_public" in source
    assert "!matches!(self, Self::Local)" in source, (
        "is_operator_public must mean exactly 'not local'"
    )


def test_every_load_path_resolves_through_the_owner() -> None:
    config = (RUST_SRC / "config.rs").read_text(encoding="utf-8")
    assert len(re.findall(r"self\.deployment\.resolve(?:_near)?\(", config)) == 1, (
        "Config::validate must resolve the profile exactly once"
    )
    generation = (RUST_SRC / "runtime_lifecycle/generation.rs").read_text(
        encoding="utf-8"
    )
    assert (
        len(re.findall(r"config\.deployment\.resolve(?:_near)?\(", generation)) == 1
    ), "generation construction must re-check the profile before publication"


def test_profile_changes_require_a_restart() -> None:
    policy = (RUST_SRC / "config_reload_policy.rs").read_text(encoding="utf-8")
    assert re.search(
        r'"deployment\.profile",\s*ReloadDisposition::RestartRequired', policy
    ), "deployment.profile must be classified RestartRequired"


def test_example_configuration_keeps_local_as_the_default() -> None:
    example = (RUST / "config.example.toml").read_text(encoding="utf-8")
    assert "[deployment]" in example
    assert 'profile = "local"' in example


def test_the_retired_attestation_key_is_tolerated_but_not_a_field() -> None:
    config = (RUST_SRC / "config.rs").read_text(encoding="utf-8")
    assert "pub redistribution_approved: bool," not in config, (
        "AccountConfig must not carry a live attestation field"
    )
    assert '#[serde(skip_serializing, rename = "redistribution_approved")]' in config, (
        "the retired key must stay out of the serialized shape"
    )
    assert "pub retired_redistribution_approved: Option<bool>," in config, (
        "AccountConfig must tolerate the retired boolean for one release"
    )
    assert "retired_redistribution_approved: None," in config, (
        "the retired field must default to absent"
    )
    compact = " ".join(config.split())
    assert (
        "pub const RETIRED_REDISTRIBUTION_APPROVED_KEY: &str = "
        '"providers.<id>.accounts.redistribution_approved";'
    ) in compact
    assert (
        "pub const RETIRED_REDISTRIBUTION_APPROVED_LAST_ACCEPTED_RELEASE: "
        '&str = "0.9.1";'
    ) in compact
    example = (RUST / "config.example.toml").read_text(encoding="utf-8")
    assert "redistribution_approved" not in example, (
        "the example configuration must not document the retired key"
    )


def test_the_retired_attestation_leaf_is_not_classified_or_used() -> None:
    policy = (RUST_SRC / "config_reload_policy.rs").read_text(encoding="utf-8")
    assert "redistribution_approved" not in policy, (
        "the reload policy must carry no row for the retired key"
    )
    assert policy.count("const FIELD_DISPOSITIONS") == 1, (
        "the disposition table must remain the only exact-path table"
    )
    eligibility = (RUST_SRC / "routing/eligibility.rs").read_text(encoding="utf-8")
    assert "require_redistribution_approval" not in eligibility, (
        "the eligibility policy must not carry the retired requirement"
    )
    assert '"redistribution_unattested"' not in eligibility, (
        "the retired exclusion reason must be gone"
    )
    registry = (RUST_SRC / "accounts/registry.rs").read_text(encoding="utf-8")
    assert "redistribution_approved" not in registry, (
        "routing identity must carry no attestation field"
    )
    for path in sorted((RUST_SRC / "server/dashboard").rglob("*.rs")):
        body = path.read_text(encoding="utf-8")
        assert "redistribution_approved" not in body, (
            f"{path.relative_to(ROOT).as_posix()} must not read the retired key"
        )
        assert ">Attested</th>" not in body, (
            f"{path.relative_to(ROOT).as_posix()} must not render the retired column"
        )


def test_the_enabled_account_prerequisite_is_factual() -> None:
    deployment = (RUST_SRC / "deployment.rs").read_text(encoding="utf-8")
    assert "pub fn enabled_account_count" in deployment, (
        "the prerequisite must count enabled upstream accounts"
    )
    assert "attested_account_count" not in deployment
    assert "REDISTRIBUTION_APPROVAL_PREREQUISITE" not in deployment
    assert "at least one enabled upstream account under" in deployment
    runtime = (RUST_SRC / "runtime.rs").read_text(encoding="utf-8")
    assert "Enabled accounts: {enabled_accounts} of {total_accounts}" in runtime, (
        "check-config must report the enabled-account count"
    )
    assert "Attested accounts:" not in runtime, (
        "check-config must not report an attestation count"
    )
    assert "RETIRED_REDISTRIBUTION_APPROVED_KEY" in runtime, (
        "startup and check-config must report the retired key to the operator"
    )


CAPACITY_VOCABULARY = (
    "CapacityPosture",
    "CapacityDeclaration",
    "ResolvedCapacity",
    "capacity_inherit_value",
    "resolve_capacity",
)


def test_capacity_vocabulary_has_one_owner() -> None:
    owners: list[str] = []
    # Match whole identifiers: the routing capacity waiter method
    # (`resolve_capacity_wait`) is not the deployment-capacity posture
    # vocabulary even though it shares a prefix.
    patterns = [re.compile(rf"\b{re.escape(name)}\b") for name in CAPACITY_VOCABULARY]
    for path in sorted(RUST_SRC.rglob("*.rs")):
        text = path.read_text(encoding="utf-8")
        if any(pattern.search(text) for pattern in patterns):
            owners.append(path.relative_to(ROOT).as_posix())
    assert owners == [
        "rust/src/config.rs",
        "rust/src/config_reload_policy.rs",
        "rust/src/deployment.rs",
        "rust/src/runtime.rs",
        # The generation projects the resolved posture, so the request path
        # reads a resolved value instead of re-resolving it per request.
        "rust/src/runtime_lifecycle/generation.rs",
        # The console states the effective admission ceiling, so it reads
        # the same resolved posture rather than re-deriving one.
        "rust/src/server/dashboard/render/admin.rs",
    ], f"unexpected capacity vocabulary owners: {owners!r}"


def test_the_capacity_vocabulary_is_exactly_the_documented_set() -> None:
    source = OWNER.read_text(encoding="utf-8")
    arms = as_str_arms(source, "public")
    assert arms == [("Local", "local"), ("Public", "public")], (
        f"unexpected capacity posture arms: {arms!r}"
    )
    assert "pub const fn capacity_inherit_value() -> &'static str {" in source
    assert '"inherit"' in source
    assert "CapacityPosture::accepted_values()" in source
    assert "pub const fn capacity_config_key() -> &'static str {" in source
    assert '"[deployment].capacity"' in source


def test_capacity_posture_changes_require_a_restart() -> None:
    policy = (RUST_SRC / "config_reload_policy.rs").read_text(encoding="utf-8")
    assert re.search(
        r'"deployment\.capacity",\s*ReloadDisposition::RestartRequired', policy
    ), "deployment.capacity must be classified RestartRequired"


def test_the_example_configuration_documents_the_capacity_leaf() -> None:
    example = (RUST / "config.example.toml").read_text(encoding="utf-8")
    assert "[deployment]" in example
    assert '# capacity = "inherit"' in example


def public_admission_defaults() -> dict[str, int]:
    """The two code-owned public admission defaults, read from their owner.

    The constants live in `rust/src/deployment.rs`; the template states the
    same decimal values so an operator reads the number the instance will
    use instead of discovering it at runtime.
    """
    owner = (RUST_SRC / "deployment.rs").read_text(encoding="utf-8")
    values: dict[str, int] = {}
    for name in (
        "PUBLIC_REQUESTS_PER_MINUTE_PER_PRINCIPAL",
        "PUBLIC_GLOBAL_REQUESTS_PER_MINUTE",
    ):
        match = re.search(rf"pub const {name}: u32 = ([\d_]+);", owner)
        assert match, f"{name} must be a u32 constant in rust/src/deployment.rs"
        values[name] = int(match.group(1).replace("_", ""))
    return values


def test_the_example_configuration_documents_the_public_admission_defaults() -> None:
    example = (RUST / "config.example.toml").read_text(encoding="utf-8")
    assert "[admission_fairness]" in example
    for name, value in public_admission_defaults().items():
        assert re.search(rf"(?<![\d]){value}(?![\d])", example), (
            f"the template must document the code-owned default {name}={value}"
        )
