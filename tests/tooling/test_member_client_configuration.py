"""Guard the member's own client configuration.

A member of an operator-public instance cannot run the operator's command:
the operator has the configuration file, the key, and a LAN address, and a
member has none of them. The instance therefore renders the configuration
for the member, and the rendered text names the environment variable the
member's own key belongs in rather than a resolved key.

These checks hold that treatment in place. They read the member-facing
source and the code-owned documentation topic, so a topic that tells a
reader to run the operator's command, a member path that reaches for the
integration resolver's LAN fallback, or a snippet context that carries a
resolved key fails here rather than in review.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
INTEGRATIONS = RUST_SRC / "operations" / "integrations.rs"
MEMBER_SURFACE = RUST_SRC / "server" / "member_surface.rs"
DOCS = RUST_SRC / "public_site_docs.rs"

# The resolvers that answer with a LAN address. A configuration a member
# copies has to work from outside the operator's network, so the member
# path never reaches for them.
LAN_RESOLVERS = ("detect_lan_ip", "resolve_advertised_base_url")

# The operator's own command-line tools. They belong to the operator.
OPERATOR_COMMANDS = ("configsetup", "configremote")


def _blank_literals(source: str) -> str:
    """The source with every string literal's contents blanked out.

    Brace counting is only meaningful when a literal's braces are hidden.
    """
    out: list[str] = []
    index = 0
    length = len(source)
    while index < length:
        char = source[index]
        if char == "r":
            probe = index + 1
            hashes = 0
            while probe < length and source[probe] == "#":
                hashes += 1
                probe += 1
            if probe < length and source[probe] == '"':
                terminator = '"' + "#" * hashes
                end = source.find(terminator, probe + 1)
                end = length if end == -1 else end + len(terminator)
                out.append(" " * (end - index))
                index = end
                continue
        if char == "'":
            probe = index + 1
            if probe < length and source[probe] == "\\":
                probe += 2
            else:
                probe += 1
            if probe < length and source[probe] == "'":
                out.append(" " * (probe + 1 - index))
                index = probe + 1
                continue
        if char == '"':
            start = index
            index += 1
            while index < length:
                if source[index] == "\\":
                    index += 2
                    continue
                if source[index] == '"':
                    index += 1
                    break
                index += 1
            out.append(" " * (index - start))
            continue
        out.append(char)
        index += 1
    return "".join(out)


def _item_body(source: str, name: str) -> str:
    """One Rust item's body, by its name.

    The body is found by brace matching over a copy of the source in which
    every string literal has been blanked out, so a brace inside a literal
    cannot end the item early.
    """
    match = re.search(
        r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?"
        r"(?:struct|enum|impl|fn|trait)\s+" + re.escape(name) + r"\b",
        source,
    )
    assert match is not None, f"{name} must exist in the source"
    blanked = _blank_literals(source)
    start = blanked.index("{", match.end())
    depth = 0
    for index in range(start, len(blanked)):
        if blanked[index] == "{":
            depth += 1
        elif blanked[index] == "}":
            depth -= 1
            if depth == 0:
                return source[start : index + 1]
    raise AssertionError(f"{name} has no closing brace")


def _doc_topic(source: str, slug: str) -> str:
    """One code-owned documentation topic, by its slug."""
    start = source.index(f'slug: "{slug}"')
    end = source.find("DocTopic {", start)
    assert end != -1, f"the {slug} topic must be followed by another topic"
    return source[start:end]


def _doc_sections(topic: str) -> dict[str, str]:
    """One documentation topic's sections, by heading."""
    sections: dict[str, str] = {}
    for match in re.finditer(r'heading:\s*"((?:[^"\\]|\\.)*)"', topic):
        start = match.end()
        following = topic.find("heading:", start)
        end = len(topic) if following == -1 else following
        sections[match.group(1)] = topic[start:end]
    assert sections, "the topic must carry sections"
    return sections


def test_the_clients_topic_hides_the_operator_command_from_the_reader_path() -> None:
    """The operator's command appears only in the section that marks it."""
    topic = _doc_topic(DOCS.read_text(encoding="utf-8"), "clients")
    sections = _doc_sections(topic)
    operator_sections = [
        heading for heading in sections if "operator" in heading.lower()
    ]
    assert operator_sections, (
        "the clients topic must mark the operator's own command-line path"
    )
    for heading, body in sections.items():
        if heading in operator_sections:
            continue
        for command in OPERATOR_COMMANDS:
            assert command not in body, (
                f"the clients topic's {heading!r} section must not name {command}"
            )


def test_the_clients_topic_points_the_member_at_the_member_path() -> None:
    """The reader is told where the instance renders a configuration."""
    topic = _doc_topic(DOCS.read_text(encoding="utf-8"), "clients")
    assert "/my-account/clients" in topic, (
        "the clients topic must name the member's configuration page"
    )


def test_the_member_snippet_path_never_resolves_a_lan_base_url() -> None:
    """The member path reads the declared public origin and nothing else."""
    source = INTEGRATIONS.read_text(encoding="utf-8")
    for name in ("member_snippet_context", "render_member_target"):
        body = _item_body(source, name)
        for resolver in LAN_RESOLVERS:
            assert resolver not in body, f"{name} must not reach for {resolver}"


def test_the_member_snippet_context_carries_no_resolved_key() -> None:
    """The narrow context holds a credential reference, never a key."""
    source = INTEGRATIONS.read_text(encoding="utf-8")
    struct = _item_body(source, "SnippetContext")
    assert "api_key" not in struct, "the snippet context carries no resolved key"
    constant = re.search(r"pub const MEMBER_API_KEY_ENV:\s*&str\s*=\s*([^;]+);", source)
    assert constant is not None, "the member key environment variable is named once"
    assert "EGGPOOL_API_KEY" in constant.group(1), (
        "the member key environment variable is EGGPOOL_API_KEY"
    )


def test_member_snippet_context_uses_shared_base_url_root_derivation() -> None:
    """The member context shares the API-root derivation."""
    source = INTEGRATIONS.read_text(encoding="utf-8")
    context = _item_body(source, "member_snippet_context")
    assert "derive_base_url_root" in context, (
        "the member snippet context must use derive_base_url_root"
    )
    assert "trim_end_matches" not in context, (
        "the member snippet context must not derive its root with trim_end_matches"
    )
    assert "strip_suffix" not in context, (
        "the member snippet context must not derive its root with strip_suffix"
    )
    derivation = _item_body(source, "derive_base_url_root")
    assert 'strip_suffix("/v1")' in derivation, (
        "derive_base_url_root must remove the /v1 suffix from a base URL"
    )


def test_member_model_chooser_urlencodes_its_query_value() -> None:
    """Chooser links encode the model query parameter, not just its label."""
    source = MEMBER_SURFACE.read_text(encoding="utf-8")
    body = _item_body(source, "client_target_body")
    assert "urlencode" in body, (
        "the member model chooser must URL-encode its model query value"
    )
    assert "?model={model}" not in body, (
        "the member model chooser must not interpolate an unencoded model value"
    )


def test_the_client_index_uses_native_disclosures_and_keeps_standalone_links() -> None:
    """Eleven native disclosures remain reachable from an index without script."""
    source = MEMBER_SURFACE.read_text(encoding="utf-8")
    body = _item_body(source, "client_configuration_body")
    assert '<nav aria-label="Client configurations">' in body
    assert 'href="#client-config-{slug}"' in body
    assert '<details class="site-card" id="client-config-{slug}">' in body
    assert "<summary>{label}</summary>" in body
    assert "Open this configuration on its own page" in body
    assert "<script" not in body
