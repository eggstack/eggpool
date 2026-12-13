//! Deployment profiles: the single authority for an instance's exposure
//! posture.
//!
//! `local` is canonical and the default. Operator-public profiles are opt-in,
//! additive, and inert unless selected *and* fully configured, so this module
//! owns both the vocabulary and the per-profile prerequisite check. No other
//! module may repeat the profile literals or decide separately whether an
//! instance is allowed to be public.
//!
//! A profile is resolved in three places that must agree by construction:
//! configuration validation at load, `eggpool check-config`, and generation
//! construction before a candidate is published. All three call
//! [`resolve`], so a value that loads cannot be rejected later for a
//! different reason.

use thiserror::Error;

use crate::config::Config;

/// Resolved upstream capacity posture. This is independent of the deployment
/// profile: the profile describes exposure, while this value describes intent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapacityPosture {
    Local,
    Public,
}

impl CapacityPosture {
    /// Every accepted resolved posture, in parsing order.
    pub const ALL: [Self; 2] = [Self::Local, Self::Public];

    /// The canonical spelling used in operator diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Public => "public",
        }
    }

    /// Parse one resolved posture. The inherited marker is not a posture.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|posture| posture.as_str() == value)
    }

    /// Render the resolved posture vocabulary.
    pub fn accepted_values() -> String {
        Self::ALL.map(Self::as_str).join(", ")
    }
}

/// Whether the posture comes from the deployment profile or an explicit leaf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapacityDeclaration {
    Inherited,
    Declared,
}

impl CapacityDeclaration {
    /// The declaration state used in `check-config`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inherited => "inherited",
            Self::Declared => "declared",
        }
    }
}

/// The effective capacity posture and whether the operator declared it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedCapacity {
    pub posture: CapacityPosture,
    pub declaration: CapacityDeclaration,
}

impl ResolvedCapacity {
    /// Whether this is a declared public capacity posture.
    ///
    /// An inherited posture never qualifies, however public the deployment
    /// profile is: an existing operator-public instance keeps its current
    /// behaviour until the operator writes the leaf. This is the one
    /// condition under which the code-owned admission defaults apply.
    pub const fn is_declared_public(&self) -> bool {
        matches!(self.posture, CapacityPosture::Public)
            && matches!(self.declaration, CapacityDeclaration::Declared)
    }
}

/// Default value for `[deployment].capacity`; kept here with its vocabulary.
pub const fn capacity_inherit_value() -> &'static str {
    "inherit"
}

/// Configuration key used by diagnostics that invite an explicit declaration.
pub const fn capacity_config_key() -> &'static str {
    "[deployment].capacity"
}

/// Longest operator-supplied profile value echoed in a diagnostic. A profile
/// is not a secret, but a key pasted into the wrong field must not be printed
/// verbatim into logs.
const MAX_DIAGNOSTIC_VALUE_BYTES: usize = 64;

/// Selected deployment profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeploymentProfile {
    /// Canonical default: an operator-hosted instance with no public surface,
    /// no self-registration, and no billing.
    #[default]
    Local,
    /// Opt-in public deployment with operator-approved member intake.
    PublicInvited,
    /// Opt-in public deployment with plans and a settlement boundary.
    PublicPaid,
}

impl DeploymentProfile {
    /// Every accepted value, in parsing order.
    pub const ALL: [Self; 3] = [Self::Local, Self::PublicInvited, Self::PublicPaid];

    /// The exact literal this profile accepts in `[deployment].profile`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::PublicInvited => "public-invited",
            Self::PublicPaid => "public-paid",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|profile| profile.as_str() == value)
    }

    /// The accepted vocabulary rendered for a diagnostic.
    pub fn accepted_values() -> String {
        Self::ALL.map(Self::as_str).join(", ")
    }

    /// Whether this profile reaches people the operator did not create
    /// offline. Only `local` is closed.
    pub const fn is_operator_public(self) -> bool {
        !matches!(self, Self::Local)
    }

    /// The declared prerequisite set for this profile.
    ///
    /// Each profile's startup prerequisites are declared here so the
    /// configuration validator, CLI, and generation builder share one gate.
    fn check_prerequisites(self, config: &Config) -> Result<(), DeploymentProfileError> {
        match self {
            Self::Local => Ok(()),
            Self::PublicInvited => {
                if attested_account_count(config) == 0 {
                    return Err(DeploymentProfileError::MissingPrerequisite {
                        profile: self.as_str(),
                        prerequisite: REDISTRIBUTION_APPROVAL_PREREQUISITE,
                    });
                }
                // A public instance needs at least one configured member
                // intake path; either registration or invitations is enough.
                if !config.registration.enabled && !config.registration.invitations_enabled {
                    return Err(DeploymentProfileError::MissingPrerequisite {
                        profile: self.as_str(),
                        prerequisite: INTAKE_PREREQUISITE,
                    });
                }
                if config.registration.base_url.trim().is_empty() {
                    return Err(DeploymentProfileError::MissingPrerequisite {
                        profile: self.as_str(),
                        prerequisite: REGISTRATION_BASE_URL_PREREQUISITE,
                    });
                }
                // Any enabled invitation path must be able to deliver mail;
                // registration needs mail only when verification is required.
                let invitation_mail_required = config.registration.invitations_enabled;
                let verification_mail_required =
                    config.registration.enabled && config.registration.verification_required;
                if (invitation_mail_required || verification_mail_required)
                    && !matches!(
                        crate::email::EmailSettings::from_config(&config.email),
                        Ok(Some(_))
                    )
                {
                    return Err(DeploymentProfileError::MissingPrerequisite {
                        profile: self.as_str(),
                        prerequisite: if invitation_mail_required {
                            INVITATION_EMAIL_PREREQUISITE
                        } else {
                            EMAIL_PREREQUISITE
                        },
                    });
                }
                Ok(())
            }
            Self::PublicPaid => {
                if attested_account_count(config) == 0 {
                    return Err(DeploymentProfileError::MissingPrerequisite {
                        profile: self.as_str(),
                        prerequisite: REDISTRIBUTION_APPROVAL_PREREQUISITE,
                    });
                }
                if !config.billing.endpoint_is_usable() {
                    return Err(DeploymentProfileError::MissingPrerequisite {
                        profile: self.as_str(),
                        prerequisite: BILLING_ENDPOINT_PREREQUISITE,
                    });
                }
                if config.billing.resolved_token().is_none() {
                    return Err(DeploymentProfileError::MissingPrerequisite {
                        profile: self.as_str(),
                        prerequisite: BILLING_TOKEN_PREREQUISITE,
                    });
                }
                // Discovery metadata uses the same declared origin as
                // registration links; a paid public site must not silently
                // disappear from canonical metadata and the sitemap.
                if config.registration.base_url.trim().is_empty() {
                    return Err(DeploymentProfileError::MissingPrerequisite {
                        profile: self.as_str(),
                        prerequisite: REGISTRATION_BASE_URL_PREREQUISITE,
                    });
                }
                if config.registration.invitations_enabled
                    && !matches!(
                        crate::email::EmailSettings::from_config(&config.email),
                        Ok(Some(_))
                    )
                {
                    return Err(DeploymentProfileError::MissingPrerequisite {
                        profile: self.as_str(),
                        prerequisite: INVITATION_EMAIL_PREREQUISITE,
                    });
                }
                Ok(())
            }
        }
    }
}

/// The prerequisite every operator-public profile declares, rendered for a
/// diagnostic. It names the configuration path and never an account: a
/// diagnostic must not become a topology disclosure.
const REDISTRIBUTION_APPROVAL_PREREQUISITE: &str = "at least one enabled upstream account with \
`redistribution_approved = true` under `[[providers.<id>.accounts]]`";

/// At least one member-intake arm must be declared by an invited instance.
const INTAKE_PREREQUISITE: &str =
    "either `[registration].enabled = true` or `[registration].invitations_enabled = true`";

/// The one declared public origin every operator-public instance needs.
const REGISTRATION_BASE_URL_PREREQUISITE: &str = "a `[registration].base_url` absolute http(s) URL";

/// The mail declaration a verifying instance needs.
const EMAIL_PREREQUISITE: &str = "a usable `[email]` section (host, sender, and a resolved \
`password` or `password_env`), because `[registration].verification_required` is true";

const INVITATION_EMAIL_PREREQUISITE: &str = "a usable `[email]` section (host, sender, and a resolved \
`password` or `password_env`), because `[registration].invitations_enabled` is true";

const BILLING_ENDPOINT_PREREQUISITE: &str =
    "a valid `[billing].endpoint` HTTPS URL (or loopback HTTP)";
const BILLING_TOKEN_PREREQUISITE: &str =
    "a resolved `[billing].token` or `[billing].token_env` credential";

/// Minimum enabled-account upstream fan-in for a declared public capacity posture.
pub const PUBLIC_MIN_UPSTREAM_FAN_IN: usize = 64;
/// Maximum provider pool wait for a declared public capacity posture.
pub const PUBLIC_MAX_POOL_TIMEOUT_S: f64 = 10.0;

/// The code-owned short-window admission ceiling for one caller on a declared
/// public capacity posture.
///
/// This is the fairness share one principal may take of the instance. It is
/// deliberately far below the global backstop: the global rate is the
/// instance's capacity, and this is the share of it that one caller gets.
///
/// The value applies only where the operator configured no rate and the
/// member's own tier supplies none either. An explicit operator value is
/// never overridden by it.
pub const PUBLIC_REQUESTS_PER_MINUTE_PER_PRINCIPAL: u32 = 120;

/// The code-owned instance-wide short-window admission backstop for a
/// declared public capacity posture.
///
/// 180,000 requests per minute is 3,000 requests per second, the order of
/// magnitude a public deployment is sized for, so the default bounds a
/// runaway without throttling the intended load. An operator that wants a
/// different envelope configures it explicitly.
pub const PUBLIC_GLOBAL_REQUESTS_PER_MINUTE: u32 = 180_000;

/// A code-owned illustrative scenario input, not a measurement, observed mean,
/// or benchmark result.
pub const PUBLIC_CAPACITY_DIAGNOSTIC_SCENARIO_SECONDS: u32 = 1;

/// Declared-public admission-rate scenario facts.
///
/// This is a calculation from the effective global rate and a labelled
/// illustrative duration, not a measurement or statement of available
/// capacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeclaredCapacityScenario {
    /// Exact configured/effective global admission rate.
    pub effective_global_requests_per_minute: u32,
    /// Per-minute rate converted to requests per second, rounded up.
    pub effective_global_requests_per_second: u32,
    /// Code-owned one-second illustrative scenario duration.
    pub scenario_seconds: u32,
    /// Rate-derived request concurrency for the illustrative scenario only.
    pub scenario_concurrency: u64,
}

/// Project a declared-public capacity posture into an illustrative rate scenario.
///
/// The effective global rate comes from the admission policy's single
/// precedence authority. No projection is produced for local or inherited
/// capacity postures.
pub fn declared_capacity_scenario(
    config: &Config,
    capacity: &ResolvedCapacity,
) -> Option<DeclaredCapacityScenario> {
    if !capacity.is_declared_public() {
        return None;
    }

    let effective_global_requests_per_minute =
        crate::request::resolve_effective_policy(&config.admission_fairness, None, true)
            .global_requests_per_minute?;
    let effective_global_requests_per_second = effective_global_requests_per_minute.div_ceil(60);
    let scenario_seconds = PUBLIC_CAPACITY_DIAGNOSTIC_SCENARIO_SECONDS;

    Some(DeclaredCapacityScenario {
        effective_global_requests_per_minute,
        effective_global_requests_per_second,
        scenario_seconds,
        scenario_concurrency: u64::from(effective_global_requests_per_second)
            * u64::from(scenario_seconds),
    })
}

/// The code-owned process-wide ceiling on retained raw inference request
/// bytes for a declared public capacity posture.
///
/// This is a resource bound, not an authorization or a rate limit. It is
/// deliberately independent of `server.max_request_body_bytes`: the
/// configured per-request maximum is an upper bound on one accepted body, and
/// the aggregate ceiling bounds what the process retains at once. A
/// configured request limit above this ceiling is therefore refused by the
/// byte budget rather than admitted.
///
/// The value is a code-owned design choice for a declared public posture.
/// It is not derived from a representative-memory measurement, and it is not
/// an exact process-RSS bound.
pub const PUBLIC_RAW_BODY_AGGREGATE_BUDGET_BYTES: usize = 512 * 1024 * 1024;

/// The code-owned per-user share of the declared public raw-body ceiling.
///
/// One eighth of the aggregate ceiling. A principal may not hold more than
/// this share of retained raw request bytes, including the bytes an internal
/// selector serialization retains on its behalf.
///
/// The aggregate ceiling stays authoritative: when it is exhausted, every
/// principal is refused until reservations are released. This constant
/// bounds one principal; it never reserves capacity for another.
pub const PUBLIC_RAW_BODY_PER_USER_BUDGET_BYTES: usize = PUBLIC_RAW_BODY_AGGREGATE_BUDGET_BYTES / 8;

// `MissingPrerequisite` deliberately retains its existing static diagnostic
// contract. These schema paths avoid revealing an account or provider secret.
const CAPACITY_FAN_IN_PREREQUISITE: &str =
    "providers.<id>.max_connections (at least 64 enabled-account connections required)";
const CAPACITY_POOL_TIMEOUT_PREREQUISITE: &str =
    "providers.<id>.pool_timeout_s (maximum 10.0 seconds)";
const CAPACITY_ADMISSION_RATE_PREREQUISITE: &str = "either
`[admission_fairness].requests_per_minute_per_principal > 0` or
`[admission_fairness].global_requests_per_minute > 0`";

/// The number of configured accounts an operator has attested may be
/// redistributed.
///
/// The count is taken from [`Config::all_accounts`], which is exactly the set
/// [`crate::accounts::AccountRegistry::from_config`] turns into routing
/// identities, so the gate and the selector cannot disagree about which
/// accounts exist. An account that is disabled does not satisfy the
/// prerequisite: a disabled account is never a candidate.
pub fn attested_account_count(config: &Config) -> usize {
    config
        .all_accounts()
        .into_iter()
        .filter(|account| account.enabled && account.redistribution_approved)
        .count()
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DeploymentProfileError {
    #[error("unknown deployment profile {value:?}; accepted values are {accepted}")]
    Unknown { value: String, accepted: String },
    #[error("deployment profile {profile:?} requires {prerequisite}")]
    MissingPrerequisite {
        profile: &'static str,
        prerequisite: &'static str,
    },
    /// A declared capacity posture refused a fact it depends on.
    ///
    /// The profile variants above name a deployment profile; this one names
    /// the posture, so an operator reading the refusal is sent to the
    /// capacity leaf rather than to a profile that was never at fault.
    #[error("capacity posture {posture:?} requires {prerequisite}")]
    MissingCapacityPrerequisite {
        posture: &'static str,
        prerequisite: &'static str,
    },
    /// An unrecognised capacity posture, listed with the accepted set.
    #[error("unknown capacity posture {value:?}; accepted values are {accepted}")]
    UnknownCapacity { value: String, accepted: String },
}

impl DeploymentProfileError {
    fn unknown(value: &str) -> Self {
        Self::Unknown {
            value: bounded_value(value),
            accepted: DeploymentProfile::accepted_values(),
        }
    }
}

/// Resolve a configured value into a profile whose prerequisites hold.
///
/// The precedence is deliberate and both refusal arms are reachable:
///
/// 1. an unknown value is `Unknown`, because the value cannot be classified
///    and nothing else can be said about it;
/// 2. `local` resolves, because it has no prerequisite;
/// 3. an operator-public profile with no enabled attested account is
///    `MissingPrerequisite`, which is the operator's first actionable fact;
/// 4. `public-paid` additionally requires its configured delivery endpoint
///    and resolved bearer credential.
pub fn resolve(value: &str, config: &Config) -> Result<DeploymentProfile, DeploymentProfileError> {
    let profile =
        DeploymentProfile::parse(value).ok_or_else(|| DeploymentProfileError::unknown(value))?;
    profile.check_prerequisites(config)?;
    Ok(profile)
}

/// Resolve the capacity posture independently from the deployment profile.
///
/// Inheritance is total and never runs capacity checks. Explicit public intent
/// is checked at load and candidate validation, while an explicit local value
/// stays compatible with today's behavior.
pub fn resolve_capacity(config: &Config) -> Result<ResolvedCapacity, DeploymentProfileError> {
    let capacity = config.deployment.capacity.as_str();
    if capacity == capacity_inherit_value() {
        let posture = if config.deployment_profile().is_operator_public() {
            CapacityPosture::Public
        } else {
            CapacityPosture::Local
        };
        return Ok(ResolvedCapacity {
            posture,
            declaration: CapacityDeclaration::Inherited,
        });
    }

    let posture = CapacityPosture::parse(capacity).ok_or_else(|| {
        DeploymentProfileError::UnknownCapacity {
            value: bounded_value(capacity),
            accepted: format!(
                "{}, {}",
                capacity_inherit_value(),
                CapacityPosture::accepted_values()
            ),
        }
    })?;
    if posture == CapacityPosture::Public {
        check_capacity_prerequisites(config)?;
    }
    Ok(ResolvedCapacity {
        posture,
        declaration: CapacityDeclaration::Declared,
    })
}

fn check_capacity_prerequisites(config: &Config) -> Result<(), DeploymentProfileError> {
    let largest_provider_fan_in = config
        .providers
        .values()
        .filter_map(|provider| {
            let enabled_accounts = provider
                .accounts
                .iter()
                .filter(|account| account.enabled)
                .count();
            (enabled_accounts > 0).then(|| {
                enabled_accounts
                    .saturating_mul(usize::try_from(provider.max_connections).unwrap_or(usize::MAX))
            })
        })
        .max()
        .unwrap_or(0);
    if largest_provider_fan_in < PUBLIC_MIN_UPSTREAM_FAN_IN {
        return Err(DeploymentProfileError::MissingCapacityPrerequisite {
            posture: CapacityPosture::Public.as_str(),
            prerequisite: CAPACITY_FAN_IN_PREREQUISITE,
        });
    }

    for provider in config.providers.values() {
        let enabled = provider.accounts.iter().any(|account| account.enabled);
        if enabled && provider.pool_timeout_s > PUBLIC_MAX_POOL_TIMEOUT_S {
            return Err(DeploymentProfileError::MissingCapacityPrerequisite {
                posture: CapacityPosture::Public.as_str(),
                prerequisite: CAPACITY_POOL_TIMEOUT_PREREQUISITE,
            });
        }
    }

    let declared_admission_rate = config
        .admission_fairness
        .requests_per_minute_per_principal
        .is_some_and(|rate| rate > 0)
        || config
            .admission_fairness
            .global_requests_per_minute
            .is_some_and(|rate| rate > 0);
    if !declared_admission_rate {
        return Err(DeploymentProfileError::MissingCapacityPrerequisite {
            posture: CapacityPosture::Public.as_str(),
            prerequisite: CAPACITY_ADMISSION_RATE_PREREQUISITE,
        });
    }
    Ok(())
}

fn bounded_value(value: &str) -> String {
    if value.len() <= MAX_DIAGNOSTIC_VALUE_BYTES {
        return value.to_owned();
    }
    let mut end = MAX_DIAGNOSTIC_VALUE_BYTES;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &value[..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AccountConfig, ProviderConfig};

    /// A configuration whose provider carries `count` enabled, attested
    /// accounts.
    fn config_with_attested_accounts(count: usize) -> Config {
        let mut config = Config::default();
        let accounts = (0..count)
            .map(|index| AccountConfig {
                name: format!("attested-{index}"),
                enabled: true,
                redistribution_approved: true,
                ..AccountConfig::default()
            })
            .collect::<Vec<_>>();
        config.providers.insert(
            "provider".to_owned(),
            ProviderConfig {
                id: "provider".to_owned(),
                accounts,
                ..ProviderConfig::default()
            },
        );
        config
    }

    fn capacity_ready_config(enabled_accounts: usize) -> Config {
        let mut config = Config::default();
        let accounts = (0..enabled_accounts)
            .map(|index| AccountConfig {
                name: format!("capacity-account-{index}"),
                ..AccountConfig::default()
            })
            .collect();
        config.providers.insert(
            "provider".to_owned(),
            ProviderConfig {
                id: "provider".to_owned(),
                max_connections: 32,
                pool_timeout_s: PUBLIC_MAX_POOL_TIMEOUT_S,
                accounts,
                ..ProviderConfig::default()
            },
        );
        config.admission_fairness.global_requests_per_minute = Some(1);
        config
    }

    #[test]
    fn default_profile_is_local_and_closed() {
        let profile = DeploymentProfile::default();
        assert_eq!(profile, DeploymentProfile::Local);
        assert_eq!(profile.as_str(), "local");
        assert!(!profile.is_operator_public());
    }

    #[test]
    fn every_accepted_literal_round_trips() {
        for profile in DeploymentProfile::ALL {
            assert_eq!(DeploymentProfile::parse(profile.as_str()), Some(profile));
        }
        assert_eq!(
            DeploymentProfile::accepted_values(),
            "local, public-invited, public-paid"
        );
    }

    #[test]
    fn operator_public_profiles_are_the_public_values() {
        assert!(!DeploymentProfile::Local.is_operator_public());
        assert!(DeploymentProfile::PublicInvited.is_operator_public());
        assert!(DeploymentProfile::PublicPaid.is_operator_public());
    }

    #[test]
    fn local_resolves_without_prerequisites() {
        assert_eq!(
            resolve("local", &Config::default()),
            Ok(DeploymentProfile::Local)
        );
    }

    #[test]
    fn an_operator_public_profile_without_attestation_names_the_missing_prerequisite() {
        for profile in [
            DeploymentProfile::PublicInvited,
            DeploymentProfile::PublicPaid,
        ] {
            let error = resolve(profile.as_str(), &Config::default())
                .expect_err("an unattested public profile fails closed");
            assert_eq!(
                error,
                DeploymentProfileError::MissingPrerequisite {
                    profile: profile.as_str(),
                    prerequisite: REDISTRIBUTION_APPROVAL_PREREQUISITE,
                }
            );
            let message = error.to_string();
            assert!(message.contains(profile.as_str()), "{message}");
            assert!(
                message.contains("redistribution_approved = true"),
                "{message}"
            );
            assert!(message.contains("[[providers.<id>.accounts]]"), "{message}");
        }
    }

    /// A configuration an invited instance can start under.
    fn config_for_invited() -> Config {
        let mut config = config_with_attested_accounts(1);
        config.registration.enabled = true;
        config.registration.base_url = "https://pool.example.test".to_owned();
        config.registration.verification_required = false;
        config
    }

    #[test]
    fn paid_profile_requires_billing_and_public_origin_without_printing_the_secret() {
        let mut config = config_with_attested_accounts(1);
        let endpoint_error = resolve("public-paid", &config).expect_err("endpoint is missing");
        assert_eq!(
            endpoint_error,
            DeploymentProfileError::MissingPrerequisite {
                profile: "public-paid",
                prerequisite: BILLING_ENDPOINT_PREREQUISITE,
            }
        );

        config.billing.endpoint = "https://billing.example.test/settlements".to_owned();
        let token_error = resolve("public-paid", &config).expect_err("token is missing");
        assert_eq!(
            token_error,
            DeploymentProfileError::MissingPrerequisite {
                profile: "public-paid",
                prerequisite: BILLING_TOKEN_PREREQUISITE,
            }
        );
        assert!(!token_error.to_string().contains("billing-test-secret"));

        config.billing.token = Some(crate::config::SecretString::from(
            "billing-test-secret".to_owned(),
        ));
        let origin_error = resolve("public-paid", &config).expect_err("origin is missing");
        assert_eq!(
            origin_error,
            DeploymentProfileError::MissingPrerequisite {
                profile: "public-paid",
                prerequisite: REGISTRATION_BASE_URL_PREREQUISITE,
            }
        );
        assert!(!origin_error.to_string().contains("billing-test-secret"));

        config.registration.base_url = "https://pool.example.test".to_owned();
        assert_eq!(
            resolve("public-paid", &config),
            Ok(DeploymentProfile::PublicPaid)
        );
    }

    #[test]
    fn an_attested_invited_profile_names_each_missing_registration_fact() {
        let mut config = config_with_attested_accounts(1);
        let error = resolve("public-invited", &config).expect_err("registration is missing");
        assert_eq!(
            error,
            DeploymentProfileError::MissingPrerequisite {
                profile: "public-invited",
                prerequisite: INTAKE_PREREQUISITE,
            }
        );

        config.registration.enabled = true;
        let error = resolve("public-invited", &config).expect_err("the base URL is missing");
        assert_eq!(
            error,
            DeploymentProfileError::MissingPrerequisite {
                profile: "public-invited",
                prerequisite: REGISTRATION_BASE_URL_PREREQUISITE,
            }
        );

        config.registration.base_url = "https://pool.example.test".to_owned();
        // Verification is the fail-safe baseline, so an instance that does not
        // need mail says so explicitly.
        config.registration.verification_required = false;
        assert_eq!(
            resolve("public-invited", &config),
            Ok(DeploymentProfile::PublicInvited),
            "verification is off, so no mail section is needed"
        );

        config.registration.verification_required = true;
        let error = resolve("public-invited", &config).expect_err("email is missing");
        assert_eq!(
            error,
            DeploymentProfileError::MissingPrerequisite {
                profile: "public-invited",
                prerequisite: EMAIL_PREREQUISITE,
            }
        );

        config.email = crate::config::EmailConfig {
            enabled: true,
            host: "smtp.example.test".to_owned(),
            from_address: "noreply@example.test".to_owned(),
            ..crate::config::EmailConfig::default()
        };
        assert_eq!(
            resolve("public-invited", &config),
            Ok(DeploymentProfile::PublicInvited)
        );
    }

    #[test]
    fn the_precedence_order_is_unknown_then_local_then_prerequisite_then_unimplemented() {
        assert!(matches!(
            resolve("nope", &config_with_attested_accounts(1)),
            Err(DeploymentProfileError::Unknown { .. })
        ));
        assert_eq!(
            resolve("local", &Config::default()),
            Ok(DeploymentProfile::Local)
        );
        assert!(matches!(
            resolve("public-invited", &Config::default()),
            Err(DeploymentProfileError::MissingPrerequisite { .. })
        ));
        assert_eq!(
            resolve("public-invited", &config_for_invited()),
            Ok(DeploymentProfile::PublicInvited)
        );
        assert!(matches!(
            resolve("public-paid", &config_with_attested_accounts(1)),
            Err(DeploymentProfileError::MissingPrerequisite {
                prerequisite: BILLING_ENDPOINT_PREREQUISITE,
                ..
            })
        ));
    }

    #[test]
    fn a_disabled_attested_account_does_not_satisfy_the_prerequisite() {
        let mut config = config_with_attested_accounts(1);
        for account in config
            .providers
            .values_mut()
            .flat_map(|provider| provider.accounts.iter_mut())
        {
            account.enabled = false;
        }
        assert_eq!(attested_account_count(&config), 0);
        assert!(matches!(
            resolve("public-invited", &config),
            Err(DeploymentProfileError::MissingPrerequisite { .. })
        ));
    }

    #[test]
    fn the_attested_account_count_ignores_disabled_and_unattested_accounts() {
        assert_eq!(attested_account_count(&Config::default()), 0);
        assert_eq!(attested_account_count(&config_with_attested_accounts(3)), 3);
    }

    #[test]
    fn unknown_profile_lists_the_accepted_values() {
        let error = resolve("Public", &Config::default()).expect_err("unknown profile is rejected");
        assert_eq!(
            error,
            DeploymentProfileError::Unknown {
                value: "Public".to_owned(),
                accepted: "local, public-invited, public-paid".to_owned(),
            }
        );
        let message = error.to_string();
        for expected in ["local", "public-invited", "public-paid"] {
            assert!(message.contains(expected), "{message}");
        }
    }

    #[test]
    fn overlong_unknown_value_is_bounded_in_the_diagnostic() {
        let value = "x".repeat(MAX_DIAGNOSTIC_VALUE_BYTES + 16);
        let error = resolve(&value, &Config::default()).expect_err("unknown profile is rejected");
        let DeploymentProfileError::Unknown { value: echoed, .. } = error else {
            panic!("expected unknown-profile error");
        };
        assert_eq!(echoed.len(), MAX_DIAGNOSTIC_VALUE_BYTES + 3);
        assert!(echoed.ends_with("..."));
    }

    #[test]
    fn capacity_vocabulary_round_trips_and_is_exact() {
        assert_eq!(capacity_inherit_value(), "inherit");
        assert_eq!(CapacityPosture::accepted_values(), "local, public");
        assert_eq!(CapacityPosture::parse("inherit"), None);
        for posture in CapacityPosture::ALL {
            assert_eq!(CapacityPosture::parse(posture.as_str()), Some(posture));
        }
    }

    #[test]
    fn all_capacity_values_resolve_for_all_profiles() {
        for profile in DeploymentProfile::ALL {
            let mut config = capacity_ready_config(2);
            config.deployment.profile = profile.as_str().to_owned();
            config.deployment.capacity = capacity_inherit_value().to_owned();
            assert_eq!(
                resolve_capacity(&config),
                Ok(ResolvedCapacity {
                    posture: if profile.is_operator_public() {
                        CapacityPosture::Public
                    } else {
                        CapacityPosture::Local
                    },
                    declaration: CapacityDeclaration::Inherited,
                })
            );

            for posture in CapacityPosture::ALL {
                config.deployment.capacity = posture.as_str().to_owned();
                assert_eq!(
                    resolve_capacity(&config),
                    Ok(ResolvedCapacity {
                        posture,
                        declaration: CapacityDeclaration::Declared,
                    })
                );
            }
        }
    }

    #[test]
    fn inherited_public_capacity_never_runs_prerequisites() {
        for profile in [
            DeploymentProfile::PublicInvited,
            DeploymentProfile::PublicPaid,
        ] {
            let config = Config {
                deployment: crate::config::DeploymentConfig {
                    profile: profile.as_str().to_owned(),
                    capacity: capacity_inherit_value().to_owned(),
                },
                ..Config::default()
            };
            assert_eq!(
                resolve_capacity(&config),
                Ok(ResolvedCapacity {
                    posture: CapacityPosture::Public,
                    declaration: CapacityDeclaration::Inherited,
                })
            );
        }
    }

    #[test]
    fn explicit_local_capacity_needs_no_prerequisites() {
        let mut config = Config::default();
        config.deployment.capacity = CapacityPosture::Local.as_str().to_owned();
        assert_eq!(
            resolve_capacity(&config),
            Ok(ResolvedCapacity {
                posture: CapacityPosture::Local,
                declaration: CapacityDeclaration::Declared,
            })
        );
    }

    #[test]
    fn public_capacity_requires_one_provider_with_sufficient_enabled_fan_in() {
        let mut config = capacity_ready_config(1);
        config.deployment.capacity = CapacityPosture::Public.as_str().to_owned();
        let error = resolve_capacity(&config).expect_err("one default pool is too small");
        assert_eq!(
            error,
            DeploymentProfileError::MissingCapacityPrerequisite {
                posture: CapacityPosture::Public.as_str(),
                prerequisite: CAPACITY_FAN_IN_PREREQUISITE,
            }
        );
        let diagnostic = error.to_string();
        for forbidden in ["capacity-account-0", "api_key", "https://", "secret"] {
            assert!(!diagnostic.contains(forbidden), "{diagnostic}");
        }

        let mut satisfied = capacity_ready_config(2);
        satisfied.deployment.capacity = CapacityPosture::Public.as_str().to_owned();
        assert!(resolve_capacity(&satisfied).is_ok());
    }

    #[test]
    fn public_capacity_checks_pool_timeout_only_for_enabled_providers() {
        let mut config = capacity_ready_config(2);
        config.deployment.capacity = CapacityPosture::Public.as_str().to_owned();
        config
            .providers
            .get_mut("provider")
            .expect("provider exists")
            .pool_timeout_s = PUBLIC_MAX_POOL_TIMEOUT_S + 1.0;
        let error = resolve_capacity(&config).expect_err("enabled provider wait is too long");
        assert_eq!(
            error,
            DeploymentProfileError::MissingCapacityPrerequisite {
                posture: CapacityPosture::Public.as_str(),
                prerequisite: CAPACITY_POOL_TIMEOUT_PREREQUISITE,
            }
        );

        let mut disabled_provider = capacity_ready_config(2);
        disabled_provider.deployment.capacity = CapacityPosture::Public.as_str().to_owned();
        let provider = disabled_provider
            .providers
            .get_mut("provider")
            .expect("provider exists");
        for account in &mut provider.accounts {
            account.enabled = false;
        }
        provider.pool_timeout_s = PUBLIC_MAX_POOL_TIMEOUT_S + 1.0;
        disabled_provider.providers.insert(
            "active".to_owned(),
            ProviderConfig {
                id: "active".to_owned(),
                max_connections: 64,
                pool_timeout_s: PUBLIC_MAX_POOL_TIMEOUT_S,
                accounts: vec![AccountConfig::default()],
                ..ProviderConfig::default()
            },
        );
        assert!(resolve_capacity(&disabled_provider).is_ok());
    }

    #[test]
    fn public_capacity_requires_a_positive_declared_admission_rate() {
        let mut config = capacity_ready_config(2);
        config.deployment.capacity = CapacityPosture::Public.as_str().to_owned();
        config.admission_fairness.global_requests_per_minute = None;
        let error = resolve_capacity(&config).expect_err("no rate is declared");
        assert_eq!(
            error,
            DeploymentProfileError::MissingCapacityPrerequisite {
                posture: CapacityPosture::Public.as_str(),
                prerequisite: CAPACITY_ADMISSION_RATE_PREREQUISITE,
            }
        );
        assert!(
            error
                .to_string()
                .contains("requests_per_minute_per_principal")
        );
        assert!(error.to_string().contains("global_requests_per_minute"));

        config.admission_fairness.requests_per_minute_per_principal = Some(1);
        assert!(resolve_capacity(&config).is_ok());
    }

    #[test]
    fn unknown_capacity_lists_only_the_accepted_values_and_is_bounded() {
        let mut config = Config::default();
        config.deployment.capacity = "other".to_owned();
        let error = resolve_capacity(&config).expect_err("unknown capacity value is rejected");
        let DeploymentProfileError::UnknownCapacity { accepted, .. } = error else {
            panic!("expected the bounded unknown-capacity error");
        };
        assert_eq!(accepted, "inherit, local, public");
    }

    #[test]
    fn the_public_admission_defaults_have_their_documented_values() {
        assert_eq!(PUBLIC_REQUESTS_PER_MINUTE_PER_PRINCIPAL, 120);
        assert_eq!(PUBLIC_GLOBAL_REQUESTS_PER_MINUTE, 180_000);
        // The global backstop is the instance's capacity and the per-principal
        // value is one caller's share of it: fifteen hundred callers reach the
        // instance's own envelope.
        assert_eq!(
            PUBLIC_GLOBAL_REQUESTS_PER_MINUTE,
            PUBLIC_REQUESTS_PER_MINUTE_PER_PRINCIPAL * 1_500
        );
    }

    #[test]
    fn only_declared_public_posture_qualifies_for_public_admission_defaults() {
        let cases = [
            (
                "declared public",
                ResolvedCapacity {
                    posture: CapacityPosture::Public,
                    declaration: CapacityDeclaration::Declared,
                },
                true,
            ),
            (
                "explicit local",
                ResolvedCapacity {
                    posture: CapacityPosture::Local,
                    declaration: CapacityDeclaration::Declared,
                },
                false,
            ),
            (
                "inherited local",
                ResolvedCapacity {
                    posture: CapacityPosture::Local,
                    declaration: CapacityDeclaration::Inherited,
                },
                false,
            ),
            (
                "inherited public-profile",
                ResolvedCapacity {
                    posture: CapacityPosture::Public,
                    declaration: CapacityDeclaration::Inherited,
                },
                false,
            ),
        ];
        for (name, capacity, expected) in cases {
            assert_eq!(
                capacity.is_declared_public(),
                expected,
                "{name} posture qualification"
            );
        }
    }

    #[test]
    fn an_inherited_public_posture_never_qualifies() {
        let mut config = Config::default();
        config.deployment.profile = DeploymentProfile::PublicInvited.as_str().to_owned();
        config.deployment.capacity = capacity_inherit_value().to_owned();
        let capacity = resolve_capacity(&config).expect("an inherited posture resolves");
        assert_eq!(capacity.posture, CapacityPosture::Public);
        assert!(!capacity.is_declared_public());
    }

    #[test]
    fn declared_public_scenario_uses_the_effective_global_rate_and_one_second() {
        let mut config = Config::default();
        let capacity = ResolvedCapacity {
            posture: CapacityPosture::Public,
            declaration: CapacityDeclaration::Declared,
        };

        let scenario = declared_capacity_scenario(&config, &capacity)
            .expect("declared public posture gets the scenario");
        assert_eq!(scenario.effective_global_requests_per_minute, 180_000);
        assert_eq!(scenario.effective_global_requests_per_second, 3_000);
        assert_eq!(scenario.scenario_seconds, 1);
        assert_eq!(scenario.scenario_concurrency, 3_000);

        config.admission_fairness.global_requests_per_minute = Some(1);
        let rounded_up = declared_capacity_scenario(&config, &capacity)
            .expect("an explicit global rate remains available");
        assert_eq!(rounded_up.effective_global_requests_per_second, 1);
        assert_eq!(rounded_up.scenario_concurrency, 1);
    }

    #[test]
    fn local_and_inherited_postures_do_not_get_a_scenario() {
        let config = Config::default();
        for capacity in [
            ResolvedCapacity {
                posture: CapacityPosture::Local,
                declaration: CapacityDeclaration::Declared,
            },
            ResolvedCapacity {
                posture: CapacityPosture::Local,
                declaration: CapacityDeclaration::Inherited,
            },
            ResolvedCapacity {
                posture: CapacityPosture::Public,
                declaration: CapacityDeclaration::Inherited,
            },
        ] {
            assert_eq!(declared_capacity_scenario(&config, &capacity), None);
        }
    }
}
