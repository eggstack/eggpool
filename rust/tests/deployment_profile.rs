//! Public-deployment M001: deployment profile selection and fail-closed
//! prerequisites.
//!
//! The profile is a load-time posture decision. These tests cover the
//! configuration contract, paid-profile prerequisites, and the operator-visible
//! `check-config` outcome.

use std::{fs, path::Path, process::Command};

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
fn attested_operator_public_profiles_resolve_with_their_prerequisites() {
    let directory = tempdir().expect("temporary directory");
    for profile in ["public-invited", "public-paid"] {
        let path = config_path(
            directory.path(),
            &provider_config_body(profile, "redistribution_approved = true\n"),
        );
        let config = load(&path).expect("declared public-profile prerequisites resolve");
        assert_eq!(config.deployment_profile().as_str(), profile);
    }
}

#[test]
fn an_unattested_operator_public_profile_names_the_missing_prerequisite() {
    let directory = tempdir().expect("temporary directory");
    for profile in ["public-invited", "public-paid"] {
        let path = config_path(directory.path(), &provider_config_body(profile, ""));
        let error = load(&path).expect_err("an unattested public profile is rejected");
        let message = error.to_string();
        assert!(message.contains(profile), "{message}");
        assert!(
            message.contains("redistribution_approved = true"),
            "{message}"
        );
        assert!(message.contains("[[providers.<id>.accounts]]"), "{message}");
        assert!(!message.contains("not implemented"), "{message}");
    }
}

#[test]
fn paid_profile_requires_a_resolved_billing_credential() {
    let directory = tempdir().expect("temporary directory");
    let body = provider_config_body("public-paid", "redistribution_approved = true\n")
        .replace("token = \"fixture-billing-token\"\n", "");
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
    assert!(stdout.contains("Billing: not configured"), "{stdout}");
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
fn check_config_reports_the_attested_account_count() {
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
    assert!(stdout.contains("Attested accounts: 1 of 1"), "{stdout}");
}

#[test]
fn check_config_fails_for_an_unattested_operator_public_profile() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(directory.path(), &provider_config_body("public-paid", ""));
    let output = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&path)
        .arg("check-config")
        .output()
        .expect("check-config runs");
    assert!(!output.status.success(), "an unattested profile must fail");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(combined.contains("public-paid"), "{combined}");
    assert!(
        combined.contains("redistribution_approved = true"),
        "{combined}"
    );
}

#[test]
fn check_config_accepts_a_fully_configured_paid_profile() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(
        directory.path(),
        &provider_config_body("public-paid", "redistribution_approved = true\n"),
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
