//! Documentation-to-parser drift guard for the operator `modelinfo` commands.
//!
//! Every `eggpool modelinfo` invocation printed in the CLI reference table or
//! the deployment Model information block is expanded (optional groups and
//! placeholder alternations), substituted with fixed safe values, and parsed
//! by the real clap parser. The test also asserts that the obsolete positional
//! forms and the per-source hide form are rejected, and that the rendered help
//! states the implemented semantics.

use std::collections::BTreeSet;

use clap::{Parser, error::ErrorKind};
use eggpool::{Cli, Command as EggpoolCommand};

const CLI_REFERENCE: &str = include_str!("../../docs/cli-reference.md");
const DEPLOYMENT: &str = include_str!("../../docs/deployment.md");

const MODEL_ID: &str = "model-1";
const BENCHMARK_NAME: &str = "bench-name";
const BENCHMARK_SCORE: &str = "87.5";
const BENCHMARK_SOURCE: &str = "bench-source";
const OBSERVED_AT: &str = "2026-01-02T03:04:05Z";
const FAMILY: &str = "family-value";
const LICENSE: &str = "MIT";
const DISPLAY_NAME: &str = "display-name-value";
const OPERATOR_NOTE: &str = "operator-note-value";
const STATUS: &str = "fresh";
const LIMIT: &str = "7";

const EXPECTED_SHAPES: [&str; 9] = [
    "aliases",
    "list",
    "refresh",
    "repair",
    "show",
    "fact set",
    "benchmark set",
    "benchmark clear",
    "hide-benchmarks",
];

fn normalize_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn unescape_pipes(text: &str) -> String {
    text.replace("\\|", "|")
}

fn split_table_cells(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            current.push('\\');
            current.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '|' {
            cells.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    if escaped {
        current.push('\\');
    }
    cells.push(current);
    cells
}

fn extract_table_command(cell: &str) -> Option<String> {
    let cell = cell.trim();
    let rest = cell.strip_prefix('`')?;
    let end = rest.find('`')?;
    let inner = &rest[..end];
    inner
        .starts_with("eggpool modelinfo ")
        .then(|| unescape_pipes(inner))
}

fn extract_documented_commands(doc: &str) -> Vec<String> {
    let mut commands = Vec::new();
    let mut in_fence = false;
    for line in doc.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            let candidate = trimmed.strip_prefix("$ ").unwrap_or(trimmed);
            if candidate.starts_with("eggpool modelinfo ") {
                commands.push(unescape_pipes(candidate));
            }
            continue;
        }
        if trimmed.starts_with('|') {
            for cell in split_table_cells(trimmed) {
                if let Some(command) = extract_table_command(&cell) {
                    commands.push(command);
                }
            }
        }
    }
    assert!(!in_fence, "unterminated fenced block in documentation");
    commands
}

fn expand_optionals(template: &str) -> Vec<String> {
    if let Some(open) = template.find('[') {
        let close = template[open + 1..]
            .find(']')
            .map(|offset| open + 1 + offset)
            .unwrap_or_else(|| {
                panic!("unbalanced optional group in documented command: {template}")
            });
        let inner = &template[open + 1..close];
        assert!(
            !inner.contains('['),
            "nested optional group in documented command: {template}"
        );
        let before = &template[..open];
        let after = &template[close + 1..];
        let omitted = normalize_whitespace(&format!("{before} {after}"));
        let included = normalize_whitespace(&format!("{before} {inner} {after}"));
        let mut variants = expand_optionals(&omitted);
        variants.extend(expand_optionals(&included));
        variants
    } else {
        assert!(
            !template.contains(']'),
            "unbalanced optional group in documented command: {template}"
        );
        vec![normalize_whitespace(template)]
    }
}

fn expand_alternations(command: &str) -> Vec<String> {
    let Some(open) = command.find('<') else {
        return vec![command.to_owned()];
    };
    let close = command[open..]
        .find('>')
        .map(|offset| open + offset)
        .unwrap_or_else(|| panic!("unbalanced placeholder in documented command: {command}"));
    let inner = &command[open + 1..close];
    if inner.contains('|') {
        let before = &command[..open];
        let after = &command[close + 1..];
        let mut variants = Vec::new();
        for choice in inner.split('|') {
            let candidate = format!("{before}{choice}{after}");
            variants.extend(expand_alternations(&candidate));
        }
        variants
    } else {
        let prefix = &command[..=close];
        expand_alternations(&command[close + 1..])
            .into_iter()
            .map(|tail| format!("{prefix}{tail}"))
            .collect()
    }
}

fn substitute_placeholders(command: &str) -> String {
    let mut output = String::with_capacity(command.len());
    let mut remaining = command;
    while let Some(open) = remaining.find('<') {
        output.push_str(&remaining[..open]);
        let close = remaining[open..]
            .find('>')
            .map(|offset| open + offset)
            .unwrap_or_else(|| panic!("unbalanced placeholder in documented command: {command}"));
        let token = &remaining[open + 1..close];
        let key = token.trim().to_ascii_lowercase().replace('-', "_");
        let value = match key.as_str() {
            "model_id" => MODEL_ID,
            "name" => BENCHMARK_NAME,
            "score" => BENCHMARK_SCORE,
            "source" => BENCHMARK_SOURCE,
            "observed_at" => OBSERVED_AT,
            "family" => FAMILY,
            "license" => LICENSE,
            "display_name" => DISPLAY_NAME,
            "operator_note" => OPERATOR_NOTE,
            "status" => STATUS,
            "n" | "limit" => LIMIT,
            "true_false" => "true",
            other => panic!("undocumented placeholder <{other}> in documented command: {command}"),
        };
        output.push_str(value);
        remaining = &remaining[close + 1..];
    }
    output.push_str(remaining);
    assert!(
        !output.contains('|') && !output.contains('[') && !output.contains(']'),
        "unexpanded syntax in documented command: {output}"
    );
    output
}

fn documented_variants() -> Vec<(String, Vec<String>)> {
    let mut variants = Vec::new();
    for (source_name, doc) in [
        ("docs/cli-reference.md", CLI_REFERENCE),
        ("docs/deployment.md", DEPLOYMENT),
    ] {
        let commands = extract_documented_commands(doc);
        assert!(
            !commands.is_empty(),
            "{source_name} must document eggpool modelinfo commands"
        );
        for command in commands {
            for expanded in expand_optionals(&command) {
                for alternate in expand_alternations(&expanded) {
                    let substituted = substitute_placeholders(&alternate);
                    let tokens = substituted
                        .split_whitespace()
                        .map(str::to_owned)
                        .collect::<Vec<_>>();
                    assert_eq!(
                        tokens.first().map(String::as_str),
                        Some("eggpool"),
                        "{source_name}: {command}"
                    );
                    variants.push((format!("{source_name}: {command}"), tokens));
                }
            }
        }
    }
    variants
}

fn debug_option_str(value: Option<&str>) -> String {
    match value {
        Some(value) => format!("Some({value:?})"),
        None => "None".to_owned(),
    }
}

fn option_value<'a>(tokens: &'a [String], flag: &str) -> Option<&'a str> {
    tokens
        .windows(2)
        .find(|pair| pair[0] == flag)
        .map(|pair| pair[1].as_str())
}

fn expected_debug(tokens: &[String]) -> (&'static str, String) {
    assert_eq!(tokens.first().map(String::as_str), Some("modelinfo"));
    let subcommand = tokens
        .get(1)
        .map(String::as_str)
        .unwrap_or_else(|| panic!("missing modelinfo subcommand in {tokens:?}"));
    let json = if tokens.iter().any(|token| token == "--json") {
        "true"
    } else {
        "false"
    };
    match subcommand {
        "aliases" => {
            assert_eq!(tokens.get(2).map(String::as_str), Some(MODEL_ID));
            let source = option_value(tokens, "--source");
            (
                "aliases",
                format!(
                    "Modelinfo(Aliases {{ model_id: {MODEL_ID:?}, source: {} }})",
                    debug_option_str(source)
                ),
            )
        }
        "list" => {
            let status = option_value(tokens, "--status");
            (
                "list",
                format!("Modelinfo(List {{ status: {} }})", debug_option_str(status)),
            )
        }
        "refresh" => {
            let enabled = tokens
                .iter()
                .any(|token| token == "--provider-catalog-only");
            (
                "refresh",
                format!("Modelinfo(Refresh {{ provider_catalog_only: {enabled} }})"),
            )
        }
        "repair" => {
            let limit = match option_value(tokens, "--limit") {
                Some(value) => format!("Some({value})"),
                None => "None".to_owned(),
            };
            ("repair", format!("Modelinfo(Repair {{ limit: {limit} }})"))
        }
        "show" => {
            assert_eq!(tokens.get(2).map(String::as_str), Some(MODEL_ID));
            (
                "show",
                format!("Modelinfo(Show {{ model_id: {MODEL_ID:?} }})"),
            )
        }
        "hide-benchmarks" => {
            assert_eq!(tokens.get(2).map(String::as_str), Some(MODEL_ID));
            let hidden =
                option_value(tokens, "--hidden").expect("hide-benchmarks must document --hidden");
            assert!(
                hidden == "true" || hidden == "false",
                "unexpected --hidden value {hidden}"
            );
            (
                "hide-benchmarks",
                format!(
                    "Modelinfo(HideBenchmarks {{ model_id: {MODEL_ID:?}, hidden: {hidden}, json: {json} }})"
                ),
            )
        }
        "fact" => {
            assert_eq!(tokens.get(2).map(String::as_str), Some("set"));
            assert_eq!(tokens.get(3).map(String::as_str), Some(MODEL_ID));
            (
                "fact set",
                format!(
                    "Modelinfo(Fact(ModelInfoFactArgs {{ command: Set {{ model_id: {MODEL_ID:?}, family: {}, license: {}, display_name: {}, operator_note: {}, json: {json} }} }}))",
                    debug_option_str(option_value(tokens, "--family")),
                    debug_option_str(option_value(tokens, "--license")),
                    debug_option_str(option_value(tokens, "--display-name")),
                    debug_option_str(option_value(tokens, "--operator-note")),
                ),
            )
        }
        "benchmark" => {
            let action = tokens
                .get(2)
                .map(String::as_str)
                .unwrap_or_else(|| panic!("missing benchmark action in {tokens:?}"));
            match action {
                "set" => {
                    assert_eq!(tokens.get(3).map(String::as_str), Some(MODEL_ID));
                    let name =
                        option_value(tokens, "--name").expect("benchmark set must document --name");
                    let score = option_value(tokens, "--score")
                        .expect("benchmark set must document --score");
                    let source = option_value(tokens, "--source")
                        .expect("benchmark set must document --source");
                    let observed_at = option_value(tokens, "--observed-at")
                        .expect("benchmark set must document --observed-at");
                    (
                        "benchmark set",
                        format!(
                            "Modelinfo(Benchmark(ModelInfoBenchmarkArgs {{ command: Set {{ model_id: {MODEL_ID:?}, name: {name:?}, score: {score}, source: {source:?}, observed_at: {observed_at:?}, json: {json} }} }}))"
                        ),
                    )
                }
                "clear" => {
                    assert_eq!(tokens.get(3).map(String::as_str), Some(MODEL_ID));
                    (
                        "benchmark clear",
                        format!(
                            "Modelinfo(Benchmark(ModelInfoBenchmarkArgs {{ command: Clear {{ model_id: {MODEL_ID:?}, name: {}, source: {}, json: {json} }} }}))",
                            debug_option_str(option_value(tokens, "--name")),
                            debug_option_str(option_value(tokens, "--source")),
                        ),
                    )
                }
                other => panic!("undocumented benchmark action {other}"),
            }
        }
        other => panic!("undocumented modelinfo subcommand {other}"),
    }
}

#[test]
fn every_documented_modelinfo_command_parses_to_the_expected_shape() {
    assert!(
        DEPLOYMENT.contains("## Model information"),
        "docs/deployment.md must keep the Model information section"
    );
    assert!(
        extract_documented_commands(DEPLOYMENT).len() >= 8,
        "docs/deployment.md Model information block must print the operator commands"
    );
    assert!(
        extract_documented_commands(CLI_REFERENCE).len() >= 9,
        "docs/cli-reference.md must print every modelinfo command row"
    );

    let variants = documented_variants();
    let mut shapes = BTreeSet::new();
    let mut presence = BTreeSet::new();
    for (origin, tokens) in variants {
        let parsed = Cli::try_parse_from(&tokens)
            .unwrap_or_else(|error| panic!("{origin}: {tokens:?} failed to parse: {error}"));
        let Some(EggpoolCommand::Modelinfo(_)) = parsed.command else {
            panic!("{origin}: parsed a non-modelinfo command from {tokens:?}");
        };
        let debug = format!("{:?}", parsed.command);
        let (shape, expected) = expected_debug(&tokens[1..]);
        assert!(
            debug.contains(&expected),
            "{origin}: parsed {debug} did not match expected fragment {expected}"
        );
        shapes.insert(shape.to_owned());
        for flag in [
            "--source",
            "--status",
            "--provider-catalog-only",
            "--limit",
            "--json",
            "--family",
            "--license",
            "--display-name",
            "--operator-note",
        ] {
            presence.insert((
                shape.to_owned(),
                flag.to_owned(),
                tokens.iter().any(|token| token == flag),
            ));
        }
    }

    let expected_shapes = EXPECTED_SHAPES
        .into_iter()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        shapes, expected_shapes,
        "documented modelinfo command coverage"
    );
    for (shape, flag) in [
        ("aliases", "--source"),
        ("list", "--status"),
        ("refresh", "--provider-catalog-only"),
        ("repair", "--limit"),
        ("fact set", "--json"),
        ("fact set", "--family"),
        ("fact set", "--license"),
        ("fact set", "--display-name"),
        ("fact set", "--operator-note"),
        ("benchmark set", "--json"),
        ("benchmark clear", "--json"),
        ("hide-benchmarks", "--json"),
    ] {
        assert!(
            presence.contains(&(shape.to_owned(), flag.to_owned(), true)),
            "{shape} must document {flag}"
        );
        assert!(
            presence.contains(&(shape.to_owned(), flag.to_owned(), false)),
            "{shape} must document the omission of {flag}"
        );
    }
}

#[test]
fn obsolete_positional_and_per_source_hide_forms_are_rejected() {
    let obsolete: [(&str, &[&str]); 4] = [
        (
            "fact set positionals",
            &[
                "eggpool",
                "modelinfo",
                "fact",
                "set",
                "model-1",
                "family",
                "value",
            ],
        ),
        (
            "benchmark set positionals",
            &[
                "eggpool",
                "modelinfo",
                "benchmark",
                "set",
                "model-1",
                "bench-name",
                "87.5",
                "bench-source",
            ],
        ),
        (
            "hide-benchmarks source without --hidden",
            &["eggpool", "modelinfo", "hide-benchmarks", "bench-source"],
        ),
        (
            "per-source hide flag",
            &[
                "eggpool",
                "modelinfo",
                "hide-benchmarks",
                "model-1",
                "--source",
                "bench-source",
                "--hidden",
                "true",
            ],
        ),
    ];
    for (name, args) in obsolete {
        let error = Cli::try_parse_from(args).expect_err(name);
        assert_ne!(error.kind(), ErrorKind::DisplayHelp, "{name}");
        assert_ne!(error.kind(), ErrorKind::DisplayVersion, "{name}");
    }
    let error = Cli::try_parse_from(["eggpool", "modelinfo", "hide-benchmarks", "bench-source"])
        .expect_err("hide-benchmarks requires --hidden");
    assert_eq!(error.kind(), ErrorKind::MissingRequiredArgument);
}

fn help_output(args: &[&str]) -> String {
    let error = Cli::try_parse_from(args).expect_err("--help exits with a display-help error");
    assert_eq!(error.kind(), ErrorKind::DisplayHelp, "args: {args:?}");
    error.to_string()
}

fn require_phrases(label: &str, text: &str, phrases: &[&str]) {
    for phrase in phrases {
        assert!(
            text.contains(phrase),
            "{label} help must state {phrase:?}\n{text}"
        );
    }
}

#[test]
fn rendered_modelinfo_help_states_the_implemented_semantics() {
    let help = help_output(&["eggpool", "modelinfo", "--help"]);
    for phrase in [
        "aliases",
        "list",
        "refresh",
        "repair",
        "show",
        "benchmark",
        "fact",
        "hide-benchmarks",
    ] {
        assert!(
            help.contains(phrase),
            "modelinfo help must list {phrase}\n{help}"
        );
    }

    let refresh = help_output(&["eggpool", "modelinfo", "refresh", "--help"]);
    require_phrases(
        "refresh",
        &refresh,
        &[
            "--provider-catalog-only",
            "skip canonical and alias work",
            "counts are zero",
            "max_models_per_cycle",
        ],
    );

    let list = help_output(&["eggpool", "modelinfo", "list", "--help"]);
    require_phrases(
        "list",
        &list,
        &[
            "fresh",
            "partial",
            "sparse_new",
            "stale",
            "conflicting",
            "unmatched",
        ],
    );

    let aliases = help_output(&["eggpool", "modelinfo", "aliases", "--help"]);
    require_phrases("aliases", &aliases, &["bounded", "alias rows", "--source"]);

    let show = help_output(&["eggpool", "modelinfo", "show", "--help"]);
    require_phrases("show", &show, &["Show one canonical model-info row"]);

    let repair = help_output(&["eggpool", "modelinfo", "repair", "--help"]);
    require_phrases("repair", &repair, &["--limit", "default 200"]);

    let fact = help_output(&["eggpool", "modelinfo", "fact", "set", "--help"]);
    require_phrases(
        "fact set",
        &fact,
        &[
            "At least one field is required",
            "must already exist in the catalog",
            "omitted",
            "blank value is refused",
            "audited",
        ],
    );

    let benchmark_set = help_output(&["eggpool", "modelinfo", "benchmark", "set", "--help"]);
    require_phrases(
        "benchmark set",
        &benchmark_set,
        &[
            "--name",
            "--score",
            "--source",
            "--observed-at",
            "At most 32",
            "audited",
        ],
    );

    let benchmark_clear = help_output(&["eggpool", "modelinfo", "benchmark", "clear", "--help"]);
    require_phrases(
        "benchmark clear",
        &benchmark_clear,
        &[
            "pair --name with --source",
            "omit both",
            "only one",
            "audited",
        ],
    );

    let hide = help_output(&["eggpool", "modelinfo", "hide-benchmarks", "--help"]);
    require_phrases(
        "hide-benchmarks",
        &hide,
        &[
            "--hidden",
            "every benchmark source",
            "stored rows are kept",
            "audited",
        ],
    );
}
