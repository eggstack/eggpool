"""Guard config-surface authority and provider-kind behavior."""

import re
from pathlib import Path

ROOT = Path(__file__).parents[2]
RUST = ROOT / "rust"
RUST_SRC = RUST / "src"
EXPOSURE_OWNER = RUST_SRC / "db/routing_policy.rs"
EXPOSURE_MAPPING = re.compile(r'"(?P<value>consolidated|separate)"\s*=>')
EXPOSURE_PARSE = re.compile(
    r"pub\s+fn\s+parse\(value:\s*&str\)\s*->\s*Option<Self>\s*"
    r"\{\s*match\s+value\s*\{(?P<arms>.*?)\n\s*\}\s*\}",
    re.DOTALL,
)
EXPOSURE_PARSE_ARM = re.compile(
    r'"(?P<value>[^"]+)"\s*=>\s*Some\(Self::(?P<variant>\w+)\)'
)
EXPOSURE_SOURCE_ALLOWLIST = {
    RUST_SRC / "config.rs",
    RUST_SRC / "config_reload_policy.rs",
}

PROVIDER_KIND_MODULES = {
    "rust/src/coordinator/attempt.rs",
    "rust/src/coordinator/finite.rs",
    "rust/src/coordinator/streaming/coordinator.rs",
    "rust/src/wire/runtime.rs",
}
PROVIDER_KIND_VALIDATION = re.compile(
    r"context\s*\.\s*provider_kind\s*"
    r"\.as_ref\(\)\s*"
    r"\.is_some_and\(\s*\|value\|\s*"
    r"value\.is_empty\(\)\s*\|\|\s*"
    r"value\.len\(\)\s*>\s*MAX_PROVIDER_KIND_BYTES\s*\)"
)
PROVIDER_KIND_BRANCH = re.compile(
    r"\b(?:if|match)\b[^{};]*\bprovider_kind\b"
    r"|\bprovider_kind\b[^;{}]*\s(?:==|!=|<=|>=|<|>)\s"
    r"|\s(?:==|!=|<=|>=|<|>)\s[^;{}]*\bprovider_kind\b",
    re.DOTALL,
)


def _is_test_file(path: Path) -> bool:
    relative = path.relative_to(RUST)
    return "tests" in relative.parts[:-1] or path.stem.startswith("test_")


def test_exposure_vocabulary_has_one_live_owner() -> None:
    mentions: list[str] = []
    duplicate_mappings: list[str] = []
    mappings: list[tuple[str, str]] = []

    for path in sorted(RUST_SRC.rglob("*.rs")):
        text = path.read_text(encoding="utf-8")
        relative = path.relative_to(ROOT).as_posix()
        if "expose_mode" in text and path not in EXPOSURE_SOURCE_ALLOWLIST:
            mentions.append(f"{relative} mentions expose_mode")
        for match in EXPOSURE_MAPPING.finditer(text):
            value = match.group("value")
            mappings.append((relative, value))
            if path != EXPOSURE_OWNER:
                duplicate_mappings.append(
                    f"{relative} maps exposure string {value!r} outside the owner"
                )

    assert not mentions, (
        "expose_mode may only be parsed/reload-classified in config modules:\n"
        + "\n".join(mentions)
    )
    assert not duplicate_mappings, (
        "exposure strings must map only in rust/src/db/routing_policy.rs:\n"
        + "\n".join(duplicate_mappings)
    )
    assert mappings == [
        ("rust/src/db/routing_policy.rs", "consolidated"),
        ("rust/src/db/routing_policy.rs", "separate"),
    ], f"unexpected live exposure mappings: {mappings!r}"

    source = EXPOSURE_OWNER.read_text(encoding="utf-8")
    parse = EXPOSURE_PARSE.search(source)
    assert parse, "ExposureMode::parse must remain the live vocabulary parser"
    accepted = [
        (match.group("value"), match.group("variant"))
        for match in EXPOSURE_PARSE_ARM.finditer(parse.group("arms"))
    ]
    assert sorted(accepted) == [
        ("consolidated", "Consolidated"),
        ("separate", "Separate"),
    ], (
        "ExposureMode::parse must accept exactly consolidated|separate, "
        f"found {accepted!r}"
    )


def test_provider_kind_has_no_behavioral_reader() -> None:
    offenders: list[str] = []
    for path in sorted(RUST.rglob("*.rs")):
        text = path.read_text(encoding="utf-8")
        if "provider_kind" not in text or _is_test_file(path):
            continue
        relative = path.relative_to(ROOT).as_posix()
        if relative not in PROVIDER_KIND_MODULES:
            offenders.append(
                f"{relative} mentions provider_kind outside an allowed module"
            )

    assert not offenders, (
        "provider_kind may only be carried by the listed runtime modules and tests:\n"
        + "\n".join(offenders)
    )

    runtime = (RUST_SRC / "wire/runtime.rs").read_text(encoding="utf-8")
    production = runtime.split("#[cfg(test)]", maxsplit=1)[0]
    validation = PROVIDER_KIND_VALIDATION.search(production)
    assert validation, (
        "wire/runtime.rs must retain provider_kind presence and length validation"
    )
    without_validation = (
        production[: validation.start()] + production[validation.end() :]
    )
    code = re.sub(r"//[^\n]*|/\*.*?\*/", "", without_validation, flags=re.DOTALL)
    branch = PROVIDER_KIND_BRANCH.search(code)
    assert not branch, (
        "wire/runtime.rs must not compare, match, or branch on provider_kind "
        "beyond presence/bound validation: "
        + (branch.group(0).strip().replace("\n", " ") if branch else "")
    )
