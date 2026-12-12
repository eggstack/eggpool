//! Deployment Capacity M005: the retired `database.worker_threads` key.
//!
//! The leaf has left the configuration surface. The loader keeps accepting
//! the key for one release so an existing operator file still loads, ignores
//! the value entirely, and reports the key together with the release in
//! which it stops being accepted. These tests pin the tolerance, the
//! absence of the key from the configuration facts, and the two operator
//! renderings.

use std::{fs, path::Path, process::Command};

use eggpool::config::{
    Config, RETIRED_WORKER_THREADS_KEY, RETIRED_WORKER_THREADS_LAST_ACCEPTED_RELEASE,
};
use eggpool::config_reload_policy::{classify_transition, field_dispositions, schema_paths};
use tempfile::tempdir;

/// The release in which the retired key stops being accepted.
const LAST_ACCEPTED_RELEASE: &str = "0.9.1";

/// The value an operator file carries. It is distinctive so an echoed value
/// cannot hide inside a digest or a port number.
const RETIRED_VALUE: u8 = 7;

/// A configuration body that carries the retired key when asked.
fn config_body(with_retired_key: Option<u8>) -> String {
    let mut body = String::new();
    body.push_str("[deployment]\nprofile = \"local\"\n\n");
    body.push_str("[server]\nhost = \"127.0.0.1\"\nport = 11300\n\n");
    body.push_str("[database]\npath = \"usage.sqlite3\"\n");
    if let Some(value) = with_retired_key {
        body.push_str(&format!("worker_threads = {value}\n"));
    }
    body.push_str("\n[providers.provider-a]\nid = \"provider-a\"\n");
    body.push_str("base_url = \"https://provider-a.invalid/v1\"\n");
    body.push_str("protocols = [\"openai\"]\nmax_connections = 32\npool_timeout_s = 30.0\n\n");
    body.push_str("[[providers.provider-a.accounts]]\nname = \"account-0\"\nenabled = true\n\n");
    body.push_str("[providers.provider-a.auth]\nmode = \"none\"\n");
    body
}

fn write_config(directory: &Path, name: &str, body: &str) -> std::path::PathBuf {
    let path = directory.join(name);
    fs::write(&path, body).expect("config written");
    path
}

/// The combined stdout and stderr of `eggpool check-config`.
fn check_config(path: &Path) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(path)
        .arg("check-config")
        .output()
        .expect("check-config runs");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

/// Assert that a rendering never echoes the retired value beside the key.
fn assert_value_not_echoed(output: &str, value: u8) {
    for (index, _) in output.match_indices("worker_threads") {
        let rest = &output[index + "worker_threads".len()..];
        let echoed = [
            format!(" = {value}"),
            format!(": {value}"),
            format!("={value}"),
        ]
        .iter()
        .any(|suffix| rest.starts_with(suffix.as_str()));
        assert!(!echoed, "the retired value was echoed: {output}");
    }
}

#[test]
fn a_file_carrying_the_retired_key_still_loads() {
    let directory = tempdir().expect("temporary directory");
    let path = write_config(
        directory.path(),
        "config.toml",
        &config_body(Some(RETIRED_VALUE)),
    );
    let config = Config::from_toml(&path).expect("the retired key is tolerated");
    assert_eq!(config.database.retired_worker_threads, Some(RETIRED_VALUE));
}

#[test]
fn a_file_without_the_retired_key_loads_unchanged() {
    let directory = tempdir().expect("temporary directory");
    let path = write_config(directory.path(), "config.toml", &config_body(None));
    let config = Config::from_toml(&path).expect("a clean file loads");
    assert_eq!(config.database.retired_worker_threads, None);
}

#[test]
fn the_retired_key_is_not_a_configuration_fact() {
    let paths = schema_paths().expect("schema paths");
    assert!(
        !paths.iter().any(|path| path == RETIRED_WORKER_THREADS_KEY),
        "the retired key is still a schema path: {paths:?}"
    );
    assert!(
        !field_dispositions()
            .iter()
            .any(|(path, _)| *path == RETIRED_WORKER_THREADS_KEY),
        "the retired key still carries a reload row"
    );
}

#[test]
fn the_retired_value_is_never_read() {
    let directory = tempdir().expect("temporary directory");
    let carrying = write_config(
        directory.path(),
        "carrying.toml",
        &config_body(Some(RETIRED_VALUE)),
    );
    let clean = write_config(directory.path(), "clean.toml", &config_body(None));
    let with_key = Config::from_toml(&carrying).expect("the retired key is tolerated");
    let without = Config::from_toml(&clean).expect("a clean file loads");
    assert_eq!(
        serde_json::to_value(&with_key).expect("serialized"),
        serde_json::to_value(&without).expect("serialized"),
        "the retired key changed the configuration"
    );
    let transition = classify_transition(&without, &with_key).expect("classified transition");
    assert!(
        transition.diff().changes.is_empty(),
        "the retired key produced a configuration change: {:?}",
        transition.diff().changes
    );
}

#[test]
fn check_config_names_the_retired_key_and_the_release() {
    let directory = tempdir().expect("temporary directory");
    let path = write_config(
        directory.path(),
        "config.toml",
        &config_body(Some(RETIRED_VALUE)),
    );
    let (success, output) = check_config(&path);
    assert!(success, "check-config failed: {output}");
    assert!(
        output.contains(RETIRED_WORKER_THREADS_KEY),
        "the retired key is not named: {output}"
    );
    assert!(
        output.contains(LAST_ACCEPTED_RELEASE),
        "the last accepted release is not named: {output}"
    );
    assert_eq!(
        RETIRED_WORKER_THREADS_LAST_ACCEPTED_RELEASE,
        LAST_ACCEPTED_RELEASE
    );
    assert_eq!(RETIRED_WORKER_THREADS_KEY, "database.worker_threads");
    assert_value_not_echoed(&output, RETIRED_VALUE);
}

#[test]
fn check_config_reports_no_retired_key_for_a_clean_file() {
    let directory = tempdir().expect("temporary directory");
    let path = write_config(directory.path(), "config.toml", &config_body(None));
    let (success, output) = check_config(&path);
    assert!(success, "check-config failed: {output}");
    assert!(
        output.contains("Retired keys: none"),
        "a clean file does not report an empty retired-key line: {output}"
    );
    assert!(
        !output.contains(RETIRED_WORKER_THREADS_KEY),
        "a clean file names the retired key: {output}"
    );
}

#[test]
fn a_retired_key_value_never_reaches_an_operator_rendering() {
    let directory = tempdir().expect("temporary directory");
    let path = write_config(
        directory.path(),
        "config.toml",
        &config_body(Some(RETIRED_VALUE)),
    );
    let (success, output) = check_config(&path);
    assert!(success, "check-config failed: {output}");
    assert_value_not_echoed(&output, RETIRED_VALUE);
}
