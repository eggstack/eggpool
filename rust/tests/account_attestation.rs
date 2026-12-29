//! Public-production M001: upstream redistribution attestation is retired.
//!
//! The retired per-account key is tolerated for one release, ignored, and
//! never read. These tests cover the tolerant parse, malformed rejection,
//! the factual enabled-account prerequisite, routing eligibility without an
//! attestation predicate, and the member personal-account path that the old
//! attestation used to exclude.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::{ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
    config::{AccountConfig, ConfigError, ProviderAuthConfig, ProviderConfig},
    db::Account,
    deployment::{DeploymentProfile, DeploymentProfileError, enabled_account_count, resolve},
    health::HealthManager,
    operations::config_mutation::install_personal_account_files,
    personal_upstream::personal_env_path,
    quota::{AccountQuota, QuotaEstimator},
    routing::{EligibilityPolicy, RoutingRequestFacts, RoutingRouter},
};
use tempfile::tempdir;

const SENTINEL_SECRET: &str = "sentinel-upstream-secret-value";

fn account(name: &str, enabled: bool) -> AccountConfig {
    AccountConfig {
        name: name.into(),
        enabled,
        ..AccountConfig::default()
    }
}

fn config_with(accounts: Vec<AccountConfig>) -> Config {
    let mut config = Config::default();
    let provider = ProviderConfig {
        id: "provider-a".into(),
        base_url: "https://provider-a.invalid/v1".into(),
        protocols: vec!["openai".into()],
        auth: ProviderAuthConfig {
            mode: "none".into(),
            ..Default::default()
        },
        accounts,
        ..Default::default()
    };
    config.providers.insert("provider-a".into(), provider);
    config
}

fn durable_account(id: i64, name: &str, enabled: bool) -> Account {
    Account {
        id,
        name: name.into(),
        api_key_env: format!("{name}_KEY"),
        enabled,
        weight: 1.0,
        provider_id: "provider-a".into(),
    }
}

fn config_path(directory: &Path, body: &str) -> PathBuf {
    let path = directory.join("config.toml");
    fs::write(&path, body).expect("config written");
    path
}

fn load(path: &Path) -> Result<Config, ConfigError> {
    Config::from_toml_bytes(path, fs::read(path).expect("config read").as_slice())
}

/// A configuration file body with one provider and one account.
fn config_body(profile: &str, account_lines: &str) -> String {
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
"#
    )
}

fn routing_facts() -> RoutingRequestFacts {
    let mut facts = RoutingRequestFacts::new("model-a");
    facts.requested_protocol = Some("openai".into());
    facts.projected_tokens = 128;
    facts.now = 1_700_000_000;
    facts
}

/// A router over the given configuration and durable account rows.
fn router_for(config: &Config, rows: &[Account]) -> RoutingRouter {
    let credentials = CredentialStore::from_config(config);
    let registry =
        AccountRegistry::from_config(config, rows, &credentials).expect("registry builds");
    let mut catalog = ModelCatalogCache::default();
    let mut quotas = Vec::new();
    for identity in registry.all() {
        catalog.set_account_provider(&identity.account_name, &identity.provider_id);
        let mut model = ModelInput::new("model-a");
        model.protocol = Some("openai".into());
        model.protocol_source = Some("fixture".into());
        model.resolution_status = ProtocolResolutionStatus::Resolved;
        catalog
            .update_from_account(
                &identity.account_name,
                &identity.provider_id,
                &[model],
                true,
                true,
            )
            .expect("catalog account");
        quotas.push(AccountQuota::new(identity.account_name.clone()));
    }
    let estimator = QuotaEstimator::new(quotas);
    let health = HealthManager::new();
    for identity in registry.all() {
        health.register_account(identity.account_id, &identity.account_name);
    }
    RoutingRouter::new(
        registry,
        catalog,
        estimator,
        Some(health),
        EligibilityPolicy::from_config(config),
    )
}

#[test]
fn an_absent_retired_key_is_none_and_is_not_serialized() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(directory.path(), &config_body("local", ""));
    let config = load(&path).expect("configuration loads");
    let configured = config
        .all_accounts()
        .into_iter()
        .next()
        .expect("one account");
    assert!(configured.retired_redistribution_approved.is_none());
    let serialized = serde_json::to_string(&config).expect("config serializes");
    assert!(
        !serialized.contains("redistribution_approved"),
        "{serialized}"
    );
}

#[test]
fn a_retired_attestation_key_is_tolerated_ignored_and_not_serialized() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(
        directory.path(),
        &config_body("local", "redistribution_approved = true\n"),
    );
    let config = load(&path).expect("the retired key is tolerated");
    let configured = config
        .all_accounts()
        .into_iter()
        .next()
        .expect("one account");
    // Presence is all the loader keeps; the value is never read.
    assert!(configured.retired_redistribution_approved.is_some());
    let serialized = serde_json::to_string(&config).expect("config serializes");
    assert!(
        !serialized.contains("redistribution_approved"),
        "{serialized}"
    );
}

#[test]
fn a_malformed_retired_attestation_value_is_still_rejected() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(
        directory.path(),
        &config_body("local", "redistribution_approved = \"yes\"\n"),
    );
    let error = load(&path).expect_err("a malformed retired value is rejected");
    let message = error.to_string();
    assert!(
        message.contains("redistribution_approved") || message.contains("invalid type"),
        "{message}"
    );
}

#[test]
fn a_misspelled_account_key_is_rejected() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(
        directory.path(),
        &config_body("local", "redistribution_approvedd = true\n"),
    );
    let error = load(&path).expect_err("an unknown account key is rejected");
    let message = error.to_string();
    assert!(message.contains("redistribution_approvedd"), "{message}");
}

#[test]
fn a_local_profile_resolves_with_no_enabled_account() {
    let config = config_with(vec![account("account-a", false)]);
    assert_eq!(resolve("local", &config), Ok(DeploymentProfile::Local));
    assert_eq!(enabled_account_count(&config), 0);
}

#[test]
fn an_operator_public_profile_without_an_enabled_account_names_the_prerequisite() {
    let config = config_with(vec![account("account-a", false)]);
    for profile in ["public-invited", "public-paid"] {
        let error = resolve(profile, &config).expect_err("a public profile fails closed");
        assert!(matches!(
            &error,
            DeploymentProfileError::MissingPrerequisite { prerequisite, .. }
                if prerequisite.contains("at least one enabled upstream account")
        ));
        let message = error.to_string();
        assert!(message.contains(profile), "{message}");
        assert!(
            message.contains("at least one enabled upstream account"),
            "{message}"
        );
        assert!(message.contains("[[providers.<id>.accounts]]"), "{message}");
        assert!(!message.contains("redistribution_approved"), "{message}");
        assert!(!message.contains("account-a"), "{message}");
    }
}

#[test]
fn an_enabled_account_without_attestation_satisfies_the_prerequisite() {
    let mut config = config_with(vec![account("account-a", true)]);
    config.registration.enabled = true;
    config.registration.base_url = "https://pool.example.test".to_owned();
    config.registration.verification_required = false;
    assert_eq!(
        resolve("public-invited", &config),
        Ok(DeploymentProfile::PublicInvited)
    );

    // The paid profile passes the account prerequisite and reaches its next
    // factual prerequisite: the billing endpoint.
    let error = resolve("public-paid", &config).expect_err("a paid profile needs a destination");
    assert_eq!(
        error,
        DeploymentProfileError::MissingPrerequisite {
            profile: "public-paid",
            prerequisite: "a valid `[billing].endpoint` HTTPS URL (or loopback HTTP)",
        }
    );
}

#[test]
fn the_enabled_account_count_counts_only_enabled_accounts() {
    let config = config_with(vec![
        account("a", true),
        account("b", true),
        account("c", false),
    ]);
    assert_eq!(enabled_account_count(&config), 2);
    assert_eq!(enabled_account_count(&Config::default()), 0);
}

#[test]
fn the_precedence_is_unknown_then_local_then_prerequisite() {
    let enabled = config_with(vec![account("account-a", true)]);
    let disabled = config_with(vec![account("account-a", false)]);
    assert!(matches!(
        resolve("nope", &enabled),
        Err(DeploymentProfileError::Unknown { .. })
    ));
    assert_eq!(resolve("local", &disabled), Ok(DeploymentProfile::Local));
    assert!(matches!(
        resolve("public-invited", &disabled),
        Err(DeploymentProfileError::MissingPrerequisite { .. })
    ));
    let invited = resolve("public-invited", &enabled).expect_err("registration is missing");
    assert!(matches!(
        invited,
        DeploymentProfileError::MissingPrerequisite { .. }
    ));
    assert!(
        invited.to_string().contains("[registration].enabled"),
        "{invited}"
    );
}

#[test]
fn the_registry_identity_carries_no_attestation_field() {
    let config = config_with(vec![
        account("account-a", true),
        account("account-b", false),
    ]);
    let rows = [
        durable_account(1, "account-a", true),
        durable_account(2, "account-b", true),
    ];
    let registry = AccountRegistry::from_config(&config, &rows, &CredentialStore::default())
        .expect("registry builds");
    let identity = registry.get("account-a").expect("identity exists");
    assert!(identity.enabled);
    assert!(!registry.get("account-b").expect("identity exists").enabled);
    let serialized = serde_json::to_string(identity).expect("identity serializes");
    assert!(
        !serialized.contains("redistribution_approved"),
        "{serialized}"
    );
    // The registry still describes the configured topology: an account is not
    // hidden from health, quota, or the dashboard.
    assert_eq!(registry.all().count(), 2);
}

#[test]
fn an_operator_public_policy_offers_every_enabled_account() {
    let mut config = config_with(vec![account("account-a", true), account("account-b", true)]);
    config.deployment.profile = "public-invited".into();
    let rows = [
        durable_account(1, "account-a", true),
        durable_account(2, "account-b", true),
    ];
    let router = router_for(&config, &rows);
    let plan = router.build_routing_plan(&routing_facts());
    assert_eq!(plan.eligible_account_names.len(), 2, "{plan:?}");
    assert!(
        plan.eligible_account_names
            .contains(&"account-a".to_owned())
    );
    assert!(
        plan.eligible_account_names
            .contains(&"account-b".to_owned())
    );
    assert!(
        plan.exclusions
            .iter()
            .all(|exclusion| exclusion.reason_code != "redistribution_unattested"),
        "{plan:?}"
    );
}

#[test]
fn a_disabled_account_is_still_excluded_for_its_real_reason() {
    let mut config = config_with(vec![
        account("account-a", true),
        account("account-b", false),
    ]);
    config.deployment.profile = "public-invited".into();
    let rows = [
        durable_account(1, "account-a", true),
        durable_account(2, "account-b", true),
    ];
    let router = router_for(&config, &rows);
    let plan = router.build_routing_plan(&routing_facts());
    assert_eq!(plan.eligible_account_names, vec!["account-a".to_owned()]);
    let exclusion = plan
        .exclusions
        .iter()
        .find(|exclusion| exclusion.account_name == "account-b")
        .expect("the disabled account is excluded");
    assert_eq!(exclusion.reason_code, "disabled");
}

#[test]
fn a_personal_account_installed_on_a_public_profile_is_eligible() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("config.toml");
    fs::write(
        &path,
        r#"[deployment]
profile = "public-invited"

[registration]
enabled = true
base_url = "https://pool.example.test"
verification_required = false

[providers.provider-a]
id = "provider-a"
base_url = "https://provider-a.invalid/v1"
protocols = ["openai"]

[providers.provider-a.auth]
mode = "none"

[[providers.provider-a.accounts]]
name = "existing"
"#,
    )
    .expect("config written");
    let env_path = personal_env_path(&path);
    let env_var = "EGGPOOL_PERSONAL_TEST_KEY";
    let (rollback, _transition) = install_personal_account_files(
        &path,
        &env_path,
        "opencode-go",
        "member-account",
        env_var,
        "personal-secret-value",
    )
    .expect("personal account installs");
    let config = Config::from_toml(&path).expect("installed config loads");
    assert!(
        enabled_account_count(&config) >= 2,
        "the installed account is enabled"
    );
    let installed = config
        .all_accounts()
        .into_iter()
        .find(|account| account.name == "member-account")
        .expect("the personal account is configured");
    assert!(installed.enabled);
    assert!(installed.retired_redistribution_approved.is_none());

    let rows = [
        Account {
            id: 1,
            name: "existing".into(),
            api_key_env: String::new(),
            enabled: true,
            weight: 1.0,
            provider_id: "provider-a".into(),
        },
        Account {
            id: 2,
            name: "member-account".into(),
            api_key_env: env_var.into(),
            enabled: true,
            weight: 1.0,
            provider_id: "opencode-go".into(),
        },
    ];
    // The shipped credential resolution path reads the adjacent environment
    // file the installer wrote.
    let credentials = CredentialStore::from_config_near(&config, Some(&path));
    let registry = AccountRegistry::from_config(&config, &rows, &credentials)
        .expect("registry builds with the installed credential");
    let identity = registry.get("member-account").expect("identity exists");
    assert!(identity.enabled);
    assert!(identity.has_usable_credentials);

    let mut catalog = ModelCatalogCache::default();
    let mut quotas = Vec::new();
    for identity in registry.all() {
        catalog.set_account_provider(&identity.account_name, &identity.provider_id);
        let mut model = ModelInput::new("model-a");
        model.protocol = Some("openai".into());
        model.protocol_source = Some("fixture".into());
        model.resolution_status = ProtocolResolutionStatus::Resolved;
        catalog
            .update_from_account(
                &identity.account_name,
                &identity.provider_id,
                &[model],
                true,
                true,
            )
            .expect("catalog account");
        quotas.push(AccountQuota::new(identity.account_name.clone()));
    }
    let estimator = QuotaEstimator::new(quotas);
    let health = HealthManager::new();
    for identity in registry.all() {
        health.register_account(identity.account_id, &identity.account_name);
    }
    let router = RoutingRouter::new(
        registry,
        catalog,
        estimator,
        Some(health),
        EligibilityPolicy::from_config(&config),
    );
    let plan = router.build_routing_plan(&routing_facts());
    assert!(
        plan.eligible_account_names
            .contains(&"member-account".to_owned()),
        "{plan:?}"
    );

    // The real credential gate still fails closed: without a resolved
    // credential the enabled personal account cannot enter the registry.
    let missing = AccountRegistry::from_config(&config, &rows, &CredentialStore::default())
        .expect_err("a missing credential fails closed");
    assert!(missing.to_string().contains("member-account"), "{missing}");

    rollback.restore().expect("rollback restores the files");
}

#[test]
fn a_refusal_never_echoes_a_credential_or_an_account_name() {
    let mut config = config_with(vec![AccountConfig {
        name: "account-a".into(),
        enabled: false,
        api_key: Some(SENTINEL_SECRET.into()),
        ..AccountConfig::default()
    }]);
    config.deployment.profile = "public-invited".into();
    let error = resolve("public-invited", &config).expect_err("a public profile fails closed");
    let message = error.to_string();
    assert!(!message.contains(SENTINEL_SECRET), "{message}");
    assert!(!message.contains("account-a"), "{message}");
}

#[cfg(unix)]
#[test]
fn a_rejected_config_path_leaves_the_personal_env_file_untouched() {
    use std::os::unix::fs::symlink;

    let directory = tempdir().expect("temporary directory");
    let real = directory.path().join("config.toml");
    fs::write(
        &real,
        r#"[deployment]
profile = "public-invited"

[registration]
enabled = true
base_url = "https://pool.example.test"
verification_required = false

[providers.provider-a]
id = "provider-a"
base_url = "https://provider-a.invalid/v1"
protocols = ["openai"]

[providers.provider-a.auth]
mode = "none"

[[providers.provider-a.accounts]]
name = "existing"
"#,
    )
    .expect("config written");
    let linked = directory.path().join("linked.toml");
    symlink(&real, &linked).expect("config symlink");
    let env_path = directory.path().join("profile.env");
    let result = install_personal_account_files(
        &linked,
        &env_path,
        "opencode-go",
        "member-account",
        "EGGPOOL_PERSONAL_TEST_KEY",
        "personal-secret-value",
    );
    assert!(result.is_err(), "the symlinked config path is rejected");
    assert!(
        !env_path.exists(),
        "a rejected config path must not leave an env file behind"
    );
}

fn check_config_body(env_var: &str) -> String {
    format!(
        r#"[deployment]
profile = "local"

[providers.provider-a]
id = "provider-a"
base_url = "https://provider-a.invalid/v1"
protocols = ["openai"]

[[providers.provider-a.accounts]]
name = "account-a"
api_key_env = "{env_var}"

[providers.provider-a.auth]
mode = "bearer"
"#
    )
}

fn run_check_config(path: &Path, env_var: &str, home: &Path, explicit_env: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_eggpool"));
    command
        .arg("--config")
        .arg(path)
        .arg("check-config")
        .env_remove(env_var)
        .env_remove("EGGPOOL_ENV")
        .env_remove("EGGPOOL_CONFIG")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("xdg-config"))
        .env("XDG_DATA_HOME", home.join("xdg-data"))
        .env("XDG_STATE_HOME", home.join("xdg-state"));
    if let Some(value) = explicit_env {
        command.env("EGGPOOL_ENV", value);
    }
    command.output().expect("check-config runs")
}

#[test]
fn check_config_reads_credentials_from_the_adjacent_env_file() {
    let directory = tempdir().expect("temporary directory");
    let home = directory.path().join("home");
    fs::create_dir_all(&home).expect("home directory");
    let env_var = format!("EGGPOOL_TEST_ADJACENT_ENV_{}", std::process::id());
    let path = config_path(directory.path(), &check_config_body(&env_var));
    fs::write(
        directory.path().join(".env"),
        format!("{env_var}=adjacent-secret-value\n"),
    )
    .expect("adjacent env file writes");

    let output = run_check_config(&path, &env_var, &home, None);
    assert!(
        output.status.success(),
        "check-config failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn check_config_prefers_a_tilde_expanded_env_override_over_the_adjacent_file() {
    let directory = tempdir().expect("temporary directory");
    let home = directory.path().join("home");
    fs::create_dir_all(&home).expect("home directory");
    let env_var = format!("EGGPOOL_TEST_OVERRIDE_ENV_{}", std::process::id());
    let path = config_path(directory.path(), &check_config_body(&env_var));
    fs::write(
        directory.path().join(".env"),
        "EGGPOOL_UNRELATED_KEY=adjacent-value\n",
    )
    .expect("adjacent env file writes");
    fs::write(
        home.join("override.env"),
        format!("{env_var}=override-secret-value\n"),
    )
    .expect("override env file writes");

    let output = run_check_config(&path, &env_var, &home, Some("~/override.env"));
    assert!(
        output.status.success(),
        "check-config failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
