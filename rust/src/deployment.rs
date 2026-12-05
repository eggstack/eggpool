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
}
