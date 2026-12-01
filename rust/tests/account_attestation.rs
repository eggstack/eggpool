//! Public-deployment M004: upstream redistribution attestation and profile
//! eligibility.
//!
//! The attestation is an operator fact about its own upstream's terms, not a
//! durable record. These tests cover the configuration contract, the profile
//! prerequisite and its precedence against the not-implemented arm, the
//! identity and selection plumbing, and the secrecy of every diagnostic the
//! refusal produces.

use std::{fs, path::Path};

use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::{ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
    config::{AccountConfig, ProviderAuthConfig, ProviderConfig},
    db::Account,
    deployment::{DeploymentProfile, DeploymentProfileError, attested_account_count, resolve},
    health::HealthManager,
    quota::{AccountQuota, QuotaEstimator},
    routing::{EligibilityPolicy, RoutingRequestFacts, RoutingRouter},
};
use tempfile::tempdir;

const SENTINEL_SECRET: &str = "sentinel-upstream-secret-value";

fn account(name: &str, approved: bool) -> AccountConfig {
    AccountConfig {
        name: name.into(),
        redistribution_approved: approved,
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

fn config_path(directory: &Path, body: &str) -> std::path::PathBuf {
    let path = directory.join("config.toml");
    fs::write(&path, body).expect("config written");
    path
}

fn load(path: &Path) -> Result<Config, eggpool::config::ConfigError> {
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
///
/// The durable rows carry no attestation, so any attestation the registry
/// reports must have come from the configuration snapshot.
fn router_for(config: &Config, rows: &[Account]) -> RoutingRouter {
    let registry = AccountRegistry::from_config(config, rows, &CredentialStore::default())
        .expect("registry builds");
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
fn an_absent_attestation_key_means_not_approved() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(directory.path(), &config_body("local", ""));
    let config = load(&path).expect("configuration loads");
    let configured = config
        .all_accounts()
        .into_iter()
        .next()
        .expect("one account");
    assert!(!configured.redistribution_approved);
}

#[test]
fn an_explicit_attestation_key_parses() {
    let directory = tempdir().expect("temporary directory");
    let path = config_path(
        directory.path(),
        &config_body("local", "redistribution_approved = true\n"),
    );
    let config = load(&path).expect("configuration loads");
    let configured = config
        .all_accounts()
        .into_iter()
        .next()
        .expect("one account");
    assert!(configured.redistribution_approved);
}

#[test]
fn a_misspelled_attestation_key_is_rejected() {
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
fn a_local_profile_resolves_with_no_attested_account() {
    let config = config_with(vec![account("account-a", false)]);
    assert_eq!(resolve("local", &config), Ok(DeploymentProfile::Local));
    assert_eq!(attested_account_count(&config), 0);
}

#[test]
fn an_operator_public_profile_without_attestation_names_the_missing_prerequisite() {
    let config = config_with(vec![account("account-a", false)]);
    let error =
        resolve("public-invited", &config).expect_err("an unattested public profile fails closed");
    assert!(matches!(
        error,
        DeploymentProfileError::MissingPrerequisite { .. }
    ));
    let message = error.to_string();
    assert!(message.contains("public-invited"), "{message}");
    assert!(
        message.contains("redistribution_approved = true"),
        "{message}"
    );
    assert!(message.contains("[[providers.<id>.accounts]]"), "{message}");
    assert!(!message.contains("account-a"), "{message}");
}

#[test]
fn an_attested_paid_profile_without_a_billing_endpoint_names_it() {
    let config = config_with(vec![account("account-a", true)]);
    let error = resolve("public-paid", &config).expect_err("a paid profile needs a destination");
    assert_eq!(
        error,
        DeploymentProfileError::MissingPrerequisite {
            profile: "public-paid",
            prerequisite: "a valid `[billing].endpoint` HTTPS URL (or loopback HTTP)",
        }
    );
    let message = error.to_string();
    assert!(message.contains("public-paid"), "{message}");
    assert!(message.contains("[billing].endpoint"), "{message}");
    assert!(!message.contains("account-a"), "{message}");
}

#[test]
fn an_attested_but_disabled_account_does_not_satisfy_the_prerequisite() {
    let mut config = config_with(vec![account("account-a", true)]);
    config
        .providers
        .get_mut("provider-a")
        .expect("provider")
        .accounts[0]
        .enabled = false;
    assert_eq!(attested_account_count(&config), 0);
    assert!(matches!(
        resolve("public-invited", &config),
        Err(DeploymentProfileError::MissingPrerequisite { .. })
    ));
}

#[test]
fn the_attested_account_count_counts_only_enabled_attested_accounts() {
    let config = config_with(vec![
        account("a", true),
        account("b", true),
        account("c", false),
    ]);
    assert_eq!(attested_account_count(&config), 2);
}

#[test]
fn the_precedence_is_unknown_then_local_then_prerequisite() {
    let attested = config_with(vec![account("account-a", true)]);
    let unattested = config_with(vec![account("account-a", false)]);
    assert!(matches!(
        resolve("nope", &attested),
        Err(DeploymentProfileError::Unknown { .. })
    ));
    assert_eq!(resolve("local", &unattested), Ok(DeploymentProfile::Local));
    assert!(matches!(
        resolve("public-invited", &unattested),
        Err(DeploymentProfileError::MissingPrerequisite { .. })
    ));
    // An attested account satisfies the attestation arm, so the invited
    // refusal is now the registration declaration that follows it.
    let invited = resolve("public-invited", &attested).expect_err("registration is missing");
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
fn the_registry_carries_the_attestation_from_the_configuration_snapshot() {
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
    assert!(
        registry
            .get("account-a")
            .expect("identity exists")
            .redistribution_approved
    );
    assert!(
        !registry
            .get("account-b")
            .expect("identity exists")
            .redistribution_approved
    );
    // The registry still describes the configured topology: an unattested
    // account is not hidden from health, quota, or the dashboard.
    assert_eq!(registry.all().count(), 2);
}

#[test]
fn an_operator_public_policy_never_offers_an_unattested_candidate() {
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
        .expect("the unattested account is excluded");
    assert_eq!(exclusion.reason_code, "redistribution_unattested");
}

#[test]
fn a_local_policy_ignores_the_attestation_entirely() {
    let rows = [
        durable_account(1, "account-a", true),
        durable_account(2, "account-b", true),
    ];
    let attested = config_with(vec![account("account-a", true), account("account-b", true)]);
    let plain = config_with(vec![
        account("account-a", false),
        account("account-b", false),
    ]);
    let attested_plan = router_for(&attested, &rows).build_routing_plan(&routing_facts());
    let plain_plan = router_for(&plain, &rows).build_routing_plan(&routing_facts());
    assert_eq!(
        serde_json::to_string(&attested_plan).expect("plan serializes"),
        serde_json::to_string(&plain_plan).expect("plan serializes")
    );
    assert_eq!(attested_plan.eligible_account_names.len(), 2);
}

#[test]
fn a_refusal_never_echoes_a_credential_or_an_account_name() {
    let mut config = config_with(vec![AccountConfig {
        name: "account-a".into(),
        api_key: Some(SENTINEL_SECRET.into()),
        ..AccountConfig::default()
    }]);
    config.deployment.profile = "public-invited".into();
    let error =
        resolve("public-invited", &config).expect_err("an unattested public profile fails closed");
    let message = error.to_string();
    assert!(!message.contains(SENTINEL_SECRET), "{message}");
    assert!(!message.contains("account-a"), "{message}");
}
