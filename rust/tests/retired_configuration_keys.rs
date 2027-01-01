//! Deployment Capacity M005: the retired `database.worker_threads` key.
//!
//! The leaf has left the configuration surface. The loader keeps accepting
//! the key for one release so an existing operator file still loads, ignores
//! the value entirely, and reports the key together with the release in
//! which it stops being accepted. These tests pin the tolerance, the
//! absence of the key from the configuration facts, and the two operator
//! renderings.

use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use eggpool::config::{
    Config, RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_KEY,
    RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_LAST_ACCEPTED_RELEASE,
    RETIRED_MODEL_INFO_REFRESH_INTERVAL_KEY,
    RETIRED_MODEL_INFO_REFRESH_INTERVAL_LAST_ACCEPTED_RELEASE,
    RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_KEY,
    RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_LAST_ACCEPTED_RELEASE, RETIRED_WORKER_THREADS_KEY,
    RETIRED_WORKER_THREADS_LAST_ACCEPTED_RELEASE,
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

/// M066: the three retired model-info keys.
fn model_info_config_body(with_retired_keys: bool) -> String {
    let mut body = config_body(None);
    body.push_str("\n[model_info]\n");
    if with_retired_keys {
        body.push_str(
            "refresh_interval_s = 12345\ninclude_in_models_endpoint = false\nstore_raw_observations = true\n",
        );
    }
    body
}

fn model_info_retired_keys() -> [&'static str; 3] {
    [
        RETIRED_MODEL_INFO_REFRESH_INTERVAL_KEY,
        RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_KEY,
        RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_KEY,
    ]
}

#[test]
fn a_file_carrying_the_retired_model_info_keys_still_loads() {
    let directory = tempdir().expect("temporary directory");
    let path = write_config(
        directory.path(),
        "config.toml",
        &model_info_config_body(true),
    );
    let config = Config::from_toml(&path).expect("the retired model-info keys are tolerated");
    assert_eq!(config.model_info.retired_refresh_interval_s, Some(12345));
    assert_eq!(
        config.model_info.retired_include_in_models_endpoint,
        Some(false)
    );
    assert_eq!(config.model_info.retired_store_raw_observations, Some(true));
}

#[test]
fn a_clean_model_info_file_loads_unchanged() {
    let directory = tempdir().expect("temporary directory");
    let path = write_config(
        directory.path(),
        "config.toml",
        &model_info_config_body(false),
    );
    let config = Config::from_toml(&path).expect("a clean file loads");
    assert_eq!(config.model_info.retired_refresh_interval_s, None);
    assert_eq!(config.model_info.retired_include_in_models_endpoint, None);
    assert_eq!(config.model_info.retired_store_raw_observations, None);
}

#[test]
fn the_retired_model_info_keys_are_not_configuration_facts() {
    let paths = schema_paths().expect("schema paths");
    let dispositions = field_dispositions();
    for key in model_info_retired_keys() {
        assert!(
            !paths.iter().any(|path| path == key),
            "the retired key is still a schema path: {key}"
        );
        assert!(
            !dispositions.iter().any(|(path, _)| *path == key),
            "the retired key still carries a reload row: {key}"
        );
    }
}

#[test]
fn the_retired_model_info_values_are_never_read_or_serialized() {
    let directory = tempdir().expect("temporary directory");
    let carrying = write_config(
        directory.path(),
        "carrying.toml",
        &model_info_config_body(true),
    );
    let clean = write_config(
        directory.path(),
        "clean.toml",
        &model_info_config_body(false),
    );
    let with_keys = Config::from_toml(&carrying).expect("the retired keys are tolerated");
    let without = Config::from_toml(&clean).expect("a clean file loads");
    assert_eq!(
        serde_json::to_value(&with_keys).expect("serialized"),
        serde_json::to_value(&without).expect("serialized"),
        "the retired model-info keys changed the configuration"
    );
    let serialized_toml = toml::to_string(&with_keys).expect("toml serialized");
    let parsed_toml: toml::Value =
        toml::from_str(&serialized_toml).expect("serialized configuration is valid TOML");
    let model_info = parsed_toml
        .as_table()
        .and_then(|root| root.get("model_info"))
        .and_then(toml::Value::as_table)
        .expect("serialized [model_info] table");
    for key in [
        "refresh_interval_s",
        "include_in_models_endpoint",
        "store_raw_observations",
    ] {
        assert!(
            !model_info.contains_key(key),
            "the retired key {key} is still serialized: {serialized_toml}"
        );
    }
    let transition = classify_transition(&without, &with_keys).expect("classified transition");
    assert!(
        transition.diff().changes.is_empty(),
        "the retired model-info keys produced a configuration change: {:?}",
        transition.diff().changes
    );
}

#[test]
fn check_config_names_each_retired_model_info_key_once_and_the_release() {
    let directory = tempdir().expect("temporary directory");
    let path = write_config(
        directory.path(),
        "config.toml",
        &model_info_config_body(true),
    );
    let (success, output) = check_config(&path);
    assert!(success, "check-config failed: {output}");
    assert!(output.contains("Retired keys:"), "{output}");
    for key in model_info_retired_keys() {
        assert_eq!(
            output.matches(key).count(),
            1,
            "check-config must name {key} exactly once: {output}"
        );
    }
    for release in [
        RETIRED_MODEL_INFO_REFRESH_INTERVAL_LAST_ACCEPTED_RELEASE,
        RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_LAST_ACCEPTED_RELEASE,
        RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_LAST_ACCEPTED_RELEASE,
    ] {
        assert_eq!(release, LAST_ACCEPTED_RELEASE);
        assert!(output.contains(release), "{output}");
    }
    assert!(
        !output.contains("12345"),
        "the retired value was echoed: {output}"
    );
}

#[test]
fn an_unknown_model_info_key_is_still_rejected() {
    let directory = tempdir().expect("temporary directory");
    let mut body = model_info_config_body(false);
    body.push_str("unknown_model_info_key = true\n");
    let path = write_config(directory.path(), "config.toml", &body);
    let error = Config::from_toml(&path).expect_err("an unknown key is rejected");
    let message = error.to_string();
    assert!(
        message.contains("unknown_model_info_key"),
        "the unknown key is not named: {message}"
    );
}

#[test]
fn startup_emits_one_secret_free_notice_per_retired_model_info_key() {
    let directory = tempdir().expect("temporary directory");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("free port");
    let port = listener.local_addr().expect("bound address").port();
    drop(listener);
    let body = format!(
        "[deployment]\nprofile = \"local\"\n\n[server]\nhost = \"127.0.0.1\"\nport = {port}\napi_key = \"test-key-m066-retired\"\n\n[models]\nstartup_refresh = false\nrefresh_interval_s = 0\n\n[model_info]\nenabled = false\nrefresh_interval_s = 12345\ninclude_in_models_endpoint = false\nstore_raw_observations = true\n"
    );
    let path = write_config(directory.path(), "config.toml", &body);
    let runtime_dir = directory.path().join(format!("runtime-{port}"));
    fs::create_dir_all(&runtime_dir).expect("runtime directory");
    let pid_file = directory.path().join(format!("eggpool-{port}.pid"));
    let log_file = directory.path().join(format!("eggpool-{port}.log"));
    let stderr_file = directory.path().join("startup-stderr.log");
    let stderr = fs::File::create(&stderr_file).expect("stderr file");
    let mut child = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&path)
        .args(["serve", "--verbose", "--as-root"])
        .current_dir(directory.path())
        .env("HOME", directory.path())
        .env("EGGPOOL_CONFIG", &path)
        .env("EGGPOOL_RUNTIME_DIR", &runtime_dir)
        .env("EGGPOOL_PID_FILE", &pid_file)
        .env("EGGPOOL_LOG_FILE", &log_file)
        .env_remove("XDG_RUNTIME_DIR")
        .env_remove("XDG_STATE_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_DATA_HOME")
        .stdout(Stdio::null())
        .stderr(Stdio::from(stderr))
        .spawn()
        .expect("serve starts");
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut output = String::new();
    let mut saw_notices = false;
    while Instant::now() < deadline {
        output = fs::read_to_string(&stderr_file).unwrap_or_default();
        if model_info_retired_keys()
            .iter()
            .all(|key| output.contains(key))
        {
            saw_notices = true;
            break;
        }
        if child.try_wait().expect("child state").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    assert!(
        saw_notices,
        "startup did not emit the retired-key notices: {output}"
    );
    for key in model_info_retired_keys() {
        assert_eq!(
            output.matches(key).count(),
            1,
            "startup must name {key} exactly once: {output}"
        );
        for line in output.lines().filter(|line| line.contains(key)) {
            assert!(
                !line.contains("12345"),
                "the retired value was echoed: {line}"
            );
            assert!(
                !line.contains("= true") && !line.contains("= false"),
                "the retired boolean value was echoed: {line}"
            );
            assert!(line.contains(LAST_ACCEPTED_RELEASE), "{line}");
        }
    }
}
