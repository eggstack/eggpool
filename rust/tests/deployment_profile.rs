//! Public-deployment M001: deployment profile selection and fail-closed
//! prerequisites.
//!
//! The profile is a load-time posture decision. These tests cover the
//! configuration contract, paid-profile prerequisites, and the operator-visible
//! `check-config` outcome.

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use eggpool::{Config, deployment::DeploymentProfile};
use tempfile::tempdir;

const LOCAL_SECTION: &str = "[deployment]\nprofile = \"local\"\n";

fn config_path(directory: &Path, deployment: &str) -> std::path::PathBuf {
    let path = directory.join("config.toml");
    let body = format!(
        "{deployment}[server]\nhost = \"127.0.0.1\"\nport = 11300\n\n\
         [database]\npath = \"usage.sqlite3\"\n"
    );
    fs::write(&path, body).expect("config written");
    path
}

fn config_path_with_bind(directory: &Path, deployment: &str, host: &str, port: u16) -> PathBuf {
    let path = directory.join("config.toml");
    let body = format!(
        "{deployment}[server]\nhost = {host:?}\nport = {port}\n\n[database]\npath = \"usage.sqlite3\"\n"
    );
    fs::write(&path, body).expect("config written");
    path
}

fn serve_config_path(
    directory: &Path,
    profile: &str,
    host: &str,
    trusted_proxy: Option<&str>,
) -> (PathBuf, u16) {
    let port = TcpListener::bind(("127.0.0.1", 0))
        .expect("temporary port is available")
        .local_addr()
        .expect("temporary port is readable")
        .port();
    let deployment = provider_config_body(profile, "").replace(
        "http://127.0.0.1:11300",
        &format!("http://127.0.0.1:{port}"),
    );
    let path = config_path_with_bind(directory, &deployment, host, port);
    let contents = fs::read_to_string(&path).expect("serve config reads");
    let database_path = directory.join("usage.sqlite3");
    let database_setting = format!("path = {:?}\n", database_path.to_string_lossy());
    let mut contents = contents.replace("path = \"usage.sqlite3\"\n", &database_setting);
    if let Some(proxy) = trusted_proxy {
        contents.push_str(&format!("\n[security]\ntrusted_proxies = [{proxy:?}]\n"));
    }
    fs::write(&path, contents).expect("serve config updates");
    bootstrap_test_admin(&path);
    (path, port)
}

fn bootstrap_test_admin(config_path: &Path) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(config_path)
        .args(["users", "bootstrap", "admin", "--password-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("admin bootstrap starts");
    child
        .stdin
        .take()
        .expect("admin bootstrap stdin is piped")
        .write_all(b"M027 integration admin password passphrase\n")
        .expect("admin password is sent over stdin");
    let output = child.wait_with_output().expect("admin bootstrap completes");
    assert!(
        output.status.success(),
        "admin bootstrap failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn start_serve_until_ready(
    config_path: &Path,
    runtime_dir: &Path,
) -> (Child, Vec<String>, Receiver<String>, Vec<JoinHandle<()>>) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(config_path)
        .args(["serve", "--verbose", "--as-root"])
        .env("EGGPOOL_RUNTIME_DIR", runtime_dir)
        .env("EGGPOOL_PID_FILE", runtime_dir.join("eggpool.pid"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("serve process starts");
    let stdout = child.stdout.take().expect("serve stdout is piped");
    let stderr = child.stderr.take().expect("serve stderr is piped");
    let (sender, receiver) = mpsc::channel();
    let stdout_sender = sender.clone();
    let stdout_reader = thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if stdout_sender.send(line).is_err() {
                break;
            }
        }
    });
    let stderr_reader = thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            if sender.send(line).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(30);
    let mut logs = Vec::new();
    let mut ready = false;
    while !ready {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match receiver.recv_timeout(remaining) {
            Ok(line) => {
                ready = line.contains("Rust development server listening");
                logs.push(line);
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("serve did not become ready ({error}); logs: {logs:?}");
            }
        }
    }
    (child, logs, receiver, vec![stdout_reader, stderr_reader])
}

fn stop_serve(mut child: Child, receiver: Receiver<String>, readers: Vec<JoinHandle<()>>) {
    let _ = child.kill();
    let _ = child.wait().expect("serve process stops");
    drop(receiver);
    for reader in readers {
        reader.join().expect("serve log reader stops");
    }
}
fn get_http(host: &str, port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect((host, port)).expect("server accepts local request");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("HTTP read timeout sets");
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: attacker.example.test\r\nConnection: close\r\n\r\n"
    )
    .expect("HTTP request writes");
    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .expect("HTTP response reads");
    String::from_utf8_lossy(&response).into_owned()
}

fn load(path: &Path) -> Result<Config, eggpool::config::ConfigError> {
    Config::from_toml_bytes(path, fs::read(path).expect("config read").as_slice())
}

#[test]
fn an_absent_deployment_section_resolves_to_local() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(directory.path(), "");
    let config = load(&path).expect("configuration without a deployment section loads");
    assert_eq!(config.deployment.profile, "local");
    assert_eq!(config.deployment_profile(), DeploymentProfile::Local);
}

#[test]
fn an_explicit_local_profile_is_the_same_instance() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(directory.path(), LOCAL_SECTION);
    let config = load(&path).expect("explicit local profile loads");
    assert_eq!(config.deployment_profile(), DeploymentProfile::Local);
    assert!(!config.deployment_profile().is_operator_public());
}

/// A configuration body with one provider and one account.
fn provider_config_body(profile: &str, account_lines: &str) -> String {
    format!(
        r#"[deployment]
profile = "{profile}"

[providers.provider-a]
id = "provider-a"
base_url = "https://provider-a.invalid/v1"
protocols = ["openai"]

[[providers.provider-a.accounts]]
name = "account-a"
{account_lines}

[providers.provider-a.auth]
mode = "none"

[registration]
enabled = true
base_url = "http://127.0.0.1:11300"
verification_required = false

[billing]
endpoint = "http://127.0.0.1:11300/billing"
token = "fixture-billing-token"
"#
    )
}

#[test]
fn operator_public_profiles_resolve_with_enabled_accounts_and_no_attestation() {
    let directory = tempdir().expect("temporary directory");
    for profile in ["public-invited", "public-paid"] {
        let path = config_path(directory.path(), &provider_config_body(profile, ""));
        let config = load(&path).expect("declared public-profile prerequisites resolve");
        assert_eq!(config.deployment_profile().as_str(), profile);
    }
}

#[test]
fn an_operator_public_profile_without_an_enabled_account_names_the_prerequisite() {
    let directory = tempdir().expect("temporary directory");
    for profile in ["public-invited", "public-paid"] {
        let path = config_path(
            directory.path(),
            &provider_config_body(profile, "enabled = false\n"),
        );
        let error =
            load(&path).expect_err("a public profile without an enabled account is rejected");
        let message = error.to_string();
        assert!(message.contains(profile), "{message}");
        assert!(
            message.contains("at least one enabled upstream account"),
            "{message}"
        );
        assert!(message.contains("[[providers.<id>.accounts]]"), "{message}");
        assert!(!message.contains("redistribution_approved"), "{message}");
        assert!(!message.contains("not implemented"), "{message}");
    }
}

#[test]
fn paid_profile_requires_a_resolved_billing_credential() {
    let directory = tempdir().expect("temporary directory");
    let body =
        provider_config_body("public-paid", "").replace("token = \"fixture-billing-token\"\n", "");
    let path = config_path(directory.path(), &body);
    let error = load(&path).expect_err("a paid profile without a credential fails closed");
    let message = error.to_string();
    assert!(message.contains("public-paid"), "{message}");
    assert!(message.contains("billing].token"), "{message}");
    assert!(!message.contains("fixture-billing-token"), "{message}");
}

#[test]
fn an_unknown_profile_lists_the_accepted_values() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(directory.path(), "[deployment]\nprofile = \"Public\"\n");
    let error = load(&path).expect_err("an unknown profile is rejected");
    let message = error.to_string();
    assert!(message.contains("unknown deployment profile"), "{message}");
    for accepted in ["local", "public-invited", "public-paid"] {
        assert!(message.contains(accepted), "{message}");
    }
}

#[test]
fn check_config_reports_the_resolved_profile() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(directory.path(), "");
    let output = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&path)
        .arg("check-config")
        .output()
        .expect("check-config runs");
    assert!(
        output.status.success(),
        "check-config failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Deployment profile: local"), "{stdout}");
    assert!(
        stdout.contains("Listener: loopback bind; trusted proxy: not declared"),
        "{stdout}"
    );
    assert!(stdout.contains("Billing: not configured"), "{stdout}");
}

#[test]
fn public_paid_requires_the_declared_origin() {
    let directory = tempdir().expect("temporary directory");
    let body = provider_config_body("public-paid", "")
        .replace("base_url = \"http://127.0.0.1:11300\"", "base_url = \"\"");
    let path = config_path(directory.path(), &body);
    let error = load(&path).expect_err("paid profile without an origin fails closed");
    let message = error.to_string();
    assert!(message.contains("public-paid"), "{message}");
    assert!(message.contains("[registration].base_url"), "{message}");
    assert!(!message.contains("fixture-billing-token"), "{message}");
}

#[test]
fn check_config_fails_for_an_operator_public_profile() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(
        directory.path(),
        "[deployment]\nprofile = \"public-paid\"\n",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&path)
        .arg("check-config")
        .output()
        .expect("check-config runs");
    assert!(
        !output.status.success(),
        "an unimplemented profile must fail"
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(combined.contains("public-paid"), "{combined}");
}

#[test]
fn check_config_reports_wildcard_listener_without_echoing_proxy_or_secret() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path_with_bind(
        directory.path(),
        &provider_config_body("public-invited", ""),
        "0.0.0.0",
        11300,
    );
    let mut contents = fs::read_to_string(&path).expect("config reads");
    contents.push_str("\n[security]\ntrusted_proxies = [\"203.0.113.29\"]\n");
    fs::write(&path, contents).expect("proxy config writes");
    let output = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&path)
        .arg("check-config")
        .output()
        .expect("check-config runs");
    assert!(
        output.status.success(),
        "check-config failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Deployment profile: public-invited"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Listener: wildcard bind; trusted proxy: declared"),
        "{stdout}"
    );
    assert!(!stdout.contains("203.0.113.29"), "{stdout}");
    assert!(!stdout.contains("fixture-billing-token"), "{stdout}");
}

#[test]
fn check_config_reports_enabled_accounts_and_retired_keys() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(
        directory.path(),
        &provider_config_body("local", "redistribution_approved = true\n"),
    );
    let output = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&path)
        .arg("check-config")
        .output()
        .expect("check-config runs");
    assert!(
        output.status.success(),
        "check-config failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Enabled accounts: 1 of 1"), "{stdout}");
    assert!(
        stdout.contains("Retired keys: providers.<id>.accounts.redistribution_approved"),
        "{stdout}"
    );
    assert!(stdout.contains("0.9.1"), "{stdout}");
    assert!(
        !stdout.contains("redistribution_approved = true"),
        "{stdout}"
    );

    // A file without the retired key reports none.
    let clean = config_path(directory.path(), &provider_config_body("local", ""));
    let output = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&clean)
        .arg("check-config")
        .output()
        .expect("check-config runs");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Enabled accounts: 1 of 1"), "{stdout}");
    assert!(stdout.contains("Retired keys: none"), "{stdout}");
}

#[test]
fn check_config_fails_for_an_operator_public_profile_without_enabled_accounts() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(
        directory.path(),
        &provider_config_body("public-paid", "enabled = false\n"),
    );
    let output = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&path)
        .arg("check-config")
        .output()
        .expect("check-config runs");
    assert!(
        !output.status.success(),
        "a profile without an enabled account must fail"
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(combined.contains("public-paid"), "{combined}");
    assert!(
        combined.contains("at least one enabled upstream account"),
        "{combined}"
    );
    assert!(!combined.contains("redistribution_approved"), "{combined}");
}

#[test]
fn check_config_accepts_a_fully_configured_paid_profile() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(directory.path(), &provider_config_body("public-paid", ""));
    let output = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&path)
        .arg("check-config")
        .output()
        .expect("check-config runs");
    assert!(
        output.status.success(),
        "check-config failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Deployment profile: public-paid"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Billing: configured (host=127.0.0.1, loopback http)"),
        "{stdout}"
    );
    assert!(!stdout.contains("/billing"), "{stdout}");
    assert!(!stdout.contains("fixture-billing-token"), "{stdout}");
}

#[test]
fn serve_warns_once_only_for_public_non_loopback_without_a_proxy() {
    const WARNING: &str = "Warning: inference credentials traverse this operator-public listener in clear text; terminate TLS in front of the instance and declare the proxy peer in [security].trusted_proxies.";
    let directory = tempdir().expect("temporary directory");
    let cases = [
        ("wildcard-public", "public-invited", "0.0.0.0", None, 1),
        ("loopback-public", "public-invited", "127.0.0.1", None, 0),
        (
            "proxied-public",
            "public-invited",
            "0.0.0.0",
            Some("203.0.113.41"),
            0,
        ),
        ("wildcard-local", "local", "0.0.0.0", None, 0),
    ];
    for (name, profile, host, proxy, expected_count) in cases {
        let scenario = directory.path().join(name);
        fs::create_dir_all(&scenario).expect("scenario directory creates");
        let (path, _port) = serve_config_path(&scenario, profile, host, proxy);
        let runtime_dir = scenario.join("runtime");
        let (child, logs, receiver, reader) = start_serve_until_ready(&path, &runtime_dir);
        let warning_count = logs.iter().filter(|line| line.as_str() == WARNING).count();
        stop_serve(child, receiver, reader);
        assert_eq!(warning_count, expected_count, "{name}: {logs:?}");
    }
}

#[test]
fn a_paid_profile_serves_a_sitemap_and_canonical_from_its_declared_origin() {
    let directory = tempdir().expect("temporary directory");
    let scenario = directory.path();
    let (path, port) = serve_config_path(scenario, "public-paid", "127.0.0.1", None);
    let config = load(&path).expect("operator-public config without a capacity leaf loads");
    assert_eq!(
        config.capacity().expect("inherited capacity resolves"),
        eggpool::deployment::ResolvedCapacity {
            posture: eggpool::deployment::CapacityPosture::Public,
            declaration: eggpool::deployment::CapacityDeclaration::Inherited,
        }
    );
    let runtime_dir = scenario.join("runtime");
    let (child, logs, receiver, reader) = start_serve_until_ready(&path, &runtime_dir);

    let origin = format!("http://127.0.0.1:{port}");
    let sitemap = get_http("127.0.0.1", port, "/site/sitemap.xml");
    let page = get_http("127.0.0.1", port, "/site");
    let sitemap_ok =
        sitemap.starts_with("HTTP/1.1 200") && sitemap.contains(&format!("{origin}/site"));
    let canonical_ok = page.starts_with("HTTP/1.1 200")
        && page.contains(&format!("<link rel=\"canonical\" href=\"{origin}/site\""))
        && !page.contains("attacker.example.test");
    stop_serve(child, receiver, reader);
    assert!(
        sitemap_ok,
        "sitemap must use the declared origin: {sitemap}; logs={logs:?}"
    );
    assert!(
        canonical_ok,
        "canonical must use the declared origin, not Host: {page}; logs={logs:?}"
    );
}

#[test]
fn check_config_fails_for_an_unknown_profile() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(directory.path(), "[deployment]\nprofile = \"nope\"\n");
    let output = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&path)
        .arg("check-config")
        .output()
        .expect("check-config runs");
    assert!(!output.status.success(), "an unknown profile must fail");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(combined.contains("public-invited"), "{combined}");
}
