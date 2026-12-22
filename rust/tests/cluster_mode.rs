//! M007 cluster-mode configuration validation and refusal contracts.

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

use eggpool::{Config, config::ClusterMode, config_reload_policy};
use tempfile::tempdir;

const UNKNOWN_MODE_MESSAGE: &str = "cluster.mode must be one of single, multi; got clustered";
const LOCAL_PROFILE_MESSAGE: &str =
    "cluster.mode = \"multi\" requires an operator-public deployment profile";
const SQLITE_BACKEND_MESSAGE: &str =
    "cluster.mode = \"multi\" requires database.backend = \"postgres\"";
#[cfg(not(feature = "postgres"))]
const POSTGRES_FEATURE_MESSAGE: &str = "cluster.mode = \"multi\" requires the 'postgres' feature";
const NO_ENABLED_ACCOUNT_MESSAGE: &str = concat!(
    "deployment profile \"public-invited\" requires at least one enabled upstream account under ",
    "\u{60}[[providers.<id>.accounts]]\u{60}"
);
const SECRET_URL: &str =
    "postgres://cluster-test-user:cluster-url-secret-sentinel@db.invalid/eggpool?sslmode=require";

static NEXT_URL_ENV: AtomicUsize = AtomicUsize::new(1);

fn unique_url_env() -> String {
    format!(
        "EGGPOOL_TEST_CLUSTER_MODE_URL_{}",
        NEXT_URL_ENV.fetch_add(1, Ordering::Relaxed)
    )
}

fn config_toml(
    mode: &str,
    profile: &str,
    backend: &str,
    url_env: &str,
    enabled_account: bool,
) -> String {
    let mut body = format!(
        "[deployment]\nprofile = {profile:?}\n\n[cluster]\nmode = {mode:?}\n\n[database]\nbackend = {backend:?}\nurl_env = {url_env:?}\n"
    );
    if profile == "public-invited" {
        body.push_str(
            "\n[registration]\nenabled = true\nverification_required = false\nbase_url = \"https://pool.example.test\"\n",
        );
    }
    if enabled_account {
        body.push_str(
            "\n[providers.provider-a]\nid = \"provider-a\"\nbase_url = \"https://provider-a.invalid/v1\"\nprotocols = [\"openai\"]\n\n[[providers.provider-a.accounts]]\nname = \"account-a\"\nenabled = true\n\n[providers.provider-a.auth]\nmode = \"none\"\n",
        );
    }
    body
}

fn parse_config(body: &str) -> Result<Config, String> {
    Config::from_toml_bytes("cluster-mode-test.toml", body.as_bytes())
        .map_err(|error| error.to_string())
}

fn assert_validation_error(body: &str, expected_detail: &str) {
    let error = parse_config(body).expect_err("configuration must be rejected");
    assert_eq!(
        error,
        format!("Configuration validation failed: {expected_detail}"),
        "validation errors stay typed and exact"
    );
}

fn write_config(directory: &Path, name: &str, body: &str) -> PathBuf {
    let path = directory.join(name);
    std::fs::write(&path, body).expect("configuration fixture writes");
    path
}

fn check_config(path: &Path, url_env: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(path)
        .arg("check-config")
        .env(url_env, SECRET_URL)
        .output()
        .expect("check-config subprocess runs")
}

fn serve(path: &Path, directory: &Path, url_env: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(path)
        .args(["serve", "--verbose", "--as-root"])
        .current_dir(directory)
        .env("EGGPOOL_RUNTIME_DIR", directory)
        .env("EGGPOOL_PID_FILE", directory.join("eggpool.pid"))
        .env(url_env, SECRET_URL)
        .output()
        .expect("invalid serve configuration exits before starting a server")
}

fn combined_output(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn assert_secret_redacted(output: &Output) {
    for stream in [&output.stdout, &output.stderr] {
        let text = String::from_utf8_lossy(stream);
        assert!(
            !text.contains("cluster-url-secret-sentinel"),
            "database URL credential leaked: {text}"
        );
        assert!(!text.contains(SECRET_URL), "database URL leaked: {text}");
    }
}

#[test]
fn cluster_mode_defaults_and_vocabulary_are_closed_and_round_trip() {
    assert_eq!(Config::default().cluster.mode, "single");
    assert_eq!(ClusterMode::default(), ClusterMode::Single);
    assert_eq!(ClusterMode::accepted_values(), "single, multi");

    for mode in [ClusterMode::Single, ClusterMode::Multi] {
        assert_eq!(ClusterMode::parse(mode.as_str()), Some(mode));
    }
    assert_eq!(ClusterMode::parse("clustered"), None);
}

#[test]
fn cluster_validation_refuses_unknown_local_and_unmet_public_modes() {
    let url_env = unique_url_env();
    assert_validation_error(
        &config_toml("clustered", "local", "sqlite", &url_env, false),
        UNKNOWN_MODE_MESSAGE,
    );
    assert_validation_error(
        &config_toml("multi", "local", "postgres", &url_env, false),
        LOCAL_PROFILE_MESSAGE,
    );
    assert_validation_error(
        &config_toml("multi", "public-invited", "postgres", &url_env, false),
        NO_ENABLED_ACCOUNT_MESSAGE,
    );
    assert_validation_error(
        &config_toml("multi", "public-invited", "sqlite", &url_env, true),
        SQLITE_BACKEND_MESSAGE,
    );
}

#[cfg(feature = "postgres")]
#[test]
fn a_valid_multi_cluster_configuration_passes_validation() {
    let url_env = unique_url_env();
    let config = parse_config(&config_toml(
        "multi",
        "public-invited",
        "postgres",
        &url_env,
        true,
    ))
    .expect("public-invited multi/PostgreSQL config validates");
    assert_eq!(config.cluster.mode, "multi");
    assert_eq!(config.resolved_cluster_mode(), ClusterMode::Multi);
}

#[cfg(not(feature = "postgres"))]
#[test]
fn multi_cluster_configuration_requires_the_postgres_feature() {
    let url_env = unique_url_env();
    assert_validation_error(
        &config_toml("multi", "public-invited", "postgres", &url_env, true),
        POSTGRES_FEATURE_MESSAGE,
    );
}

#[test]
fn cluster_mode_is_restart_required_and_present_in_reload_schema() {
    let old = Config::default();
    let mut new = old.clone();
    new.cluster.mode = "multi".to_owned();

    let transition = config_reload_policy::classify_transition(&old, &new)
        .expect("cluster-mode transition classifies");
    assert_eq!(
        transition.restart_required_paths(),
        vec!["cluster.mode".to_owned()]
    );
    assert!(
        config_reload_policy::schema_paths()
            .expect("reload schema resolves")
            .iter()
            .any(|path| path == "cluster.mode")
    );
}

#[cfg(feature = "postgres")]
#[test]
fn check_config_reports_valid_multi_mode_and_redacts_postgres_url() {
    let directory = tempdir().expect("temporary directory");
    let url_env = unique_url_env();
    let path = write_config(
        directory.path(),
        "valid-multi.toml",
        &config_toml("multi", "public-invited", "postgres", &url_env, true),
    );

    let output = check_config(&path, &url_env);
    assert!(
        output.status.success(),
        "valid multi check-config failed: {}",
        combined_output(&output)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("public-invited"), "{stdout}");
    assert!(stdout.contains("postgres (url_env:"), "{stdout}");
    assert!(
        stdout.contains("Cluster mode: multi"),
        "check-config should report the resolved cluster mode: {stdout}"
    );
    assert_secret_redacted(&output);
}

#[cfg(feature = "postgres")]
#[test]
fn check_config_refuses_invalid_cluster_mode_combinations_without_leaking_url() {
    let directory = tempdir().expect("temporary directory");
    let url_env = unique_url_env();
    let cases = [
        (
            "unknown-mode.toml",
            config_toml("clustered", "local", "postgres", &url_env, false),
            UNKNOWN_MODE_MESSAGE,
        ),
        (
            "multi-local.toml",
            config_toml("multi", "local", "postgres", &url_env, false),
            LOCAL_PROFILE_MESSAGE,
        ),
        (
            "multi-sqlite.toml",
            config_toml("multi", "public-invited", "sqlite", &url_env, true),
            SQLITE_BACKEND_MESSAGE,
        ),
    ];

    for (name, body, expected) in cases {
        let path = write_config(directory.path(), name, &body);
        let output = check_config(&path, &url_env);
        let text = combined_output(&output);
        assert!(!output.status.success(), "{name} should fail: {text}");
        assert!(
            text.contains(expected),
            "{name}: expected {expected:?}: {text}"
        );
        assert_secret_redacted(&output);
    }
}

#[cfg(feature = "postgres")]
#[test]
fn serve_refuses_multi_local_and_multi_sqlite_before_startup() {
    let directory = tempdir().expect("temporary directory");
    let url_env = unique_url_env();
    let cases = [
        (
            "serve-multi-local.toml",
            config_toml("multi", "local", "postgres", &url_env, false),
            LOCAL_PROFILE_MESSAGE,
        ),
        (
            "serve-multi-sqlite.toml",
            config_toml("multi", "public-invited", "sqlite", &url_env, true),
            SQLITE_BACKEND_MESSAGE,
        ),
    ];

    for (name, body, expected) in cases {
        let path = write_config(directory.path(), name, &body);
        let output = serve(&path, directory.path(), &url_env);
        let text = combined_output(&output);
        assert!(!output.status.success(), "{name} should fail: {text}");
        assert!(
            text.contains(expected),
            "{name}: expected {expected:?}: {text}"
        );
        assert_secret_redacted(&output);
    }
}

#[cfg(not(feature = "postgres"))]
#[test]
fn check_config_and_serve_refuse_multi_without_postgres_feature() {
    let directory = tempdir().expect("temporary directory");
    let url_env = unique_url_env();
    let path = write_config(
        directory.path(),
        "multi-without-postgres.toml",
        &config_toml("multi", "public-invited", "postgres", &url_env, true),
    );

    for output in [
        check_config(&path, &url_env),
        serve(&path, directory.path(), &url_env),
    ] {
        let text = combined_output(&output);
        assert!(
            !output.status.success(),
            "multi mode must be refused: {text}"
        );
        assert!(
            text.contains(POSTGRES_FEATURE_MESSAGE),
            "expected {POSTGRES_FEATURE_MESSAGE:?}: {text}"
        );
        assert_secret_redacted(&output);
    }
}
