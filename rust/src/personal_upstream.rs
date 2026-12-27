//! Secret-free personal upstream grants and bindings.
//!
//! The plaintext provider secret is written only to the config-adjacent
//! environment file. SQLite records who may select the account. Routing reads
//! a generation snapshot of those rows and never a credential.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use crate::{
    config::ClusterMode,
    config_reload_policy::ConfigTransition,
    db::{Database, DatabaseError},
    operations::config_mutation::{
        ApplyMode, ApplyOutcome, MutationError, apply_after_mutation,
        install_personal_account_files, omit_personal_account_files,
    },
};
use sha2::{Digest, Sha256};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PersonalUpstreamError {
    #[error("administrator required")]
    AdministratorRequired,
    #[error("user was not found")]
    UserNotFound,
    #[error("provider is not a bundled profile")]
    UnknownProvider,
    #[error("account name is already in use")]
    NameCollision,
    #[error("upstream secret was rejected")]
    SecretRejected,
    #[error("self-service is not allowed")]
    GrantDenied,
    #[error(
        "personal upstream mutation is unavailable in multi-instance mode; configuration is operator-owned"
    )]
    MultiInstanceMutationUnavailable,
    #[error("binding was not found")]
    BindingNotFound,
    #[error("publication failed and the previous files were restored")]
    PublicationRestored,
    #[error("the account is not routable and the files need operator repair")]
    RepairRequired,
    #[error(transparent)]
    Database(#[from] DatabaseError),
    #[error("{0}")]
    Configuration(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantEffect {
    Allow,
    Deny,
    Inherit,
}

impl GrantEffect {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "allow" => Some(Self::Allow),
            "deny" => Some(Self::Deny),
            "inherit" => Some(Self::Inherit),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Deny => "deny",
            Self::Inherit => "inherit",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum BindingState {
    Active(String),
    Withdrawn,
    Ambiguous,
}

/// Generation-scoped view of personal bindings. No row means the account is
/// shared. The snapshot stores no secret.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PersonalUpstreamSnapshot {
    bindings: BTreeMap<(String, String), BindingState>,
}

impl PersonalUpstreamSnapshot {
    pub fn excludes(
        &self,
        provider_id: &str,
        account_name: &str,
        principal_user_id: Option<&str>,
    ) -> bool {
        match self
            .bindings
            .get(&(provider_id.to_owned(), account_name.to_owned()))
        {
            None => false,
            Some(BindingState::Withdrawn | BindingState::Ambiguous) => true,
            Some(BindingState::Active(owner)) => principal_user_id != Some(owner.as_str()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalBinding {
    pub provider_id: String,
    pub account_name: String,
    pub user_id: String,
    pub state: String,
    pub env_var: String,
}

pub fn upstream_env_var(provider_id: &str, account_name: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(provider_id.as_bytes());
    hasher.update([0]);
    hasher.update(account_name.as_bytes());
    let digest = hasher.finalize();
    let hex = digest.iter().take(8).fold(String::new(), |mut text, byte| {
        text.push_str(&format!("{byte:02x}"));
        text
    });
    format!("EGGPOOL_UPSTREAM_{hex}")
}

pub fn personal_env_path(config_path: &Path) -> PathBuf {
    if let Some(explicit) = std::env::var_os("EGGPOOL_ENV") {
        return PathBuf::from(explicit);
    }
    config_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(".env")
}

pub async fn instance_grant(database: &Database) -> Result<GrantEffect, PersonalUpstreamError> {
    let effect = crate::db::domains::personal_upstream::instance_grant(database).await?;
    Ok(GrantEffect::parse(&effect).unwrap_or(GrantEffect::Deny))
}

pub async fn effective_grant(
    database: &Database,
    user_id: &str,
) -> Result<GrantEffect, PersonalUpstreamError> {
    let stored =
        crate::db::domains::personal_upstream::effective_grant(database, user_id.to_owned())
            .await?;
    let effect = match stored.0.as_deref().and_then(GrantEffect::parse) {
        Some(GrantEffect::Inherit) | None => {
            GrantEffect::parse(&stored.1).unwrap_or(GrantEffect::Deny)
        }
        Some(effect) => effect,
    };
    Ok(match effect {
        GrantEffect::Inherit => GrantEffect::Deny,
        other => other,
    })
}

pub async fn stored_user_grant(
    database: &Database,
    user_id: &str,
) -> Result<GrantEffect, PersonalUpstreamError> {
    let stored =
        crate::db::domains::personal_upstream::stored_user_grant(database, user_id.to_owned())
            .await?;
    Ok(stored
        .as_deref()
        .and_then(GrantEffect::parse)
        .unwrap_or(GrantEffect::Inherit))
}

pub async fn admin_stored_user_grants(
    database: &Database,
) -> Result<std::collections::BTreeMap<String, GrantEffect>, PersonalUpstreamError> {
    let stored = crate::db::domains::personal_upstream::admin_stored_user_grants(database).await?;
    Ok(stored
        .into_iter()
        .map(|(user_id, effect)| {
            (
                user_id,
                GrantEffect::parse(&effect).unwrap_or(GrantEffect::Inherit),
            )
        })
        .collect())
}

pub async fn admin_bindings(
    database: &Database,
) -> Result<std::collections::BTreeMap<String, Vec<PersonalBinding>>, PersonalUpstreamError> {
    let rows = crate::db::domains::personal_upstream::admin_list_bindings(database).await?;
    Ok(rows
        .into_iter()
        .map(|(user_id, records)| {
            (
                user_id,
                records
                    .into_iter()
                    .map(|row| {
                        let env_var = upstream_env_var(&row.provider_id, &row.account_name);
                        PersonalBinding {
                            provider_id: row.provider_id,
                            account_name: row.account_name,
                            user_id: row.user_id,
                            state: row.state,
                            env_var,
                        }
                    })
                    .collect(),
            )
        })
        .collect())
}

pub async fn set_instance_grant(
    database: &Database,
    actor_id: &str,
    effect: GrantEffect,
) -> Result<(), PersonalUpstreamError> {
    if !matches!(effect, GrantEffect::Allow | GrantEffect::Deny) {
        return Err(PersonalUpstreamError::Configuration(
            "instance grant must be allow or deny".into(),
        ));
    }
    match crate::db::domains::personal_upstream::set_instance_grant(
        database,
        actor_id.to_owned(),
        effect.as_str().to_owned(),
    )
    .await?
    {
        crate::db::domains::personal_upstream::GrantWriteOutcome::Saved => Ok(()),
        crate::db::domains::personal_upstream::GrantWriteOutcome::AdministratorRequired => {
            Err(PersonalUpstreamError::AdministratorRequired)
        }
        crate::db::domains::personal_upstream::GrantWriteOutcome::UserNotFound => {
            Err(PersonalUpstreamError::UserNotFound)
        }
    }
}

pub async fn set_user_grant(
    database: &Database,
    actor_id: &str,
    user_id: &str,
    effect: GrantEffect,
) -> Result<(), PersonalUpstreamError> {
    if GrantEffect::parse(effect.as_str()).is_none() {
        return Err(PersonalUpstreamError::Configuration(
            "user grant must be allow, deny, or inherit".into(),
        ));
    }
    match crate::db::domains::personal_upstream::set_user_grant(
        database,
        actor_id.to_owned(),
        user_id.to_owned(),
        effect.as_str().to_owned(),
    )
    .await?
    {
        crate::db::domains::personal_upstream::GrantWriteOutcome::Saved => Ok(()),
        crate::db::domains::personal_upstream::GrantWriteOutcome::AdministratorRequired => {
            Err(PersonalUpstreamError::AdministratorRequired)
        }
        crate::db::domains::personal_upstream::GrantWriteOutcome::UserNotFound => {
            Err(PersonalUpstreamError::UserNotFound)
        }
    }
}

pub async fn list_bindings(
    database: &Database,
    user_id: Option<&str>,
) -> Result<Vec<PersonalBinding>, PersonalUpstreamError> {
    let rows =
        crate::db::domains::personal_upstream::list_bindings(database, user_id.map(str::to_owned))
            .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let env_var = upstream_env_var(&row.provider_id, &row.account_name);
            PersonalBinding {
                provider_id: row.provider_id,
                account_name: row.account_name,
                user_id: row.user_id,
                state: row.state,
                env_var,
            }
        })
        .collect())
}

pub async fn load_snapshot(
    database: &Database,
) -> Result<PersonalUpstreamSnapshot, PersonalUpstreamError> {
    let rows = crate::db::domains::personal_upstream::load_snapshot(database).await?;
    let mut bindings = BTreeMap::new();
    for row in rows {
        let key = (row.provider_id, row.account_name);
        let next = match row.state.as_str() {
            "active" => BindingState::Active(row.user_id),
            "withdrawn" => BindingState::Withdrawn,
            _ => BindingState::Ambiguous,
        };
        match bindings.get(&key) {
            Some(_) => {
                bindings.insert(key, BindingState::Ambiguous);
            }
            None => {
                bindings.insert(key, next);
            }
        }
    }
    Ok(PersonalUpstreamSnapshot { bindings })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishMode {
    Live,
    Fail,
}

/// One personal-account add or remove. The secret is borrowed only for the
/// write and is never stored on the binding.
pub struct PersonalAccountWrite<'a> {
    pub actor_id: &'a str,
    pub user_id: &'a str,
    pub provider_id: &'a str,
    pub account_name: &'a str,
    pub secret: &'a str,
    pub config_path: &'a Path,
    pub env_path: &'a Path,
    /// The process-fixed cluster mode projected from validated configuration.
    pub cluster_mode: ClusterMode,
    /// True only for a member's own self-service mutation. Operator
    /// provisioning is permitted to keep node configuration in sync.
    pub require_self_service: bool,
}

pub async fn add_personal_account(
    database: &Database,
    write: PersonalAccountWrite<'_>,
) -> Result<(), PersonalUpstreamError> {
    add_personal_account_publishing(database, write, PublishMode::Live).await
}

pub async fn add_personal_account_publishing(
    database: &Database,
    write: PersonalAccountWrite<'_>,
    publish: PublishMode,
) -> Result<(), PersonalUpstreamError> {
    refuse_member_mutation_in_multi(write.cluster_mode, write.require_self_service)?;
    let PersonalAccountWrite {
        actor_id,
        user_id,
        provider_id,
        account_name,
        secret,
        config_path,
        env_path,
        require_self_service,
        ..
    } = write;
    validate_names(provider_id, account_name)?;
    if !bundled_provider(provider_id) {
        return Err(PersonalUpstreamError::UnknownProvider);
    }
    if !acceptable_secret(secret) {
        return Err(PersonalUpstreamError::SecretRejected);
    }
    authorize(database, actor_id, user_id, require_self_service).await?;
    if name_is_bound(database, provider_id, account_name).await? {
        return Err(PersonalUpstreamError::NameCollision);
    }
    insert_binding(
        database,
        actor_id,
        user_id,
        provider_id,
        account_name,
        "active",
        "upstream_add",
    )
    .await?;
    let env_var = upstream_env_var(provider_id, account_name);
    let published = install_personal_account_files(
        config_path,
        env_path,
        provider_id,
        account_name,
        &env_var,
        secret,
    );
    let (rollback, transition) = match published {
        Ok(value) => value,
        Err(error) => {
            let _ = delete_binding(database, provider_id, account_name).await;
            return Err(configuration_error(secret, error));
        }
    };
    if run_publish(publish, config_path, &transition)
        .await
        .is_err()
    {
        let _ = rollback.restore();
        let _ = delete_binding(database, provider_id, account_name).await;
        return Err(PersonalUpstreamError::PublicationRestored);
    }
    Ok(())
}

pub async fn remove_personal_account(
    database: &Database,
    write: PersonalAccountWrite<'_>,
) -> Result<(), PersonalUpstreamError> {
    remove_personal_account_publishing(database, write, PublishMode::Live).await
}

pub async fn remove_personal_account_publishing(
    database: &Database,
    write: PersonalAccountWrite<'_>,
    publish: PublishMode,
) -> Result<(), PersonalUpstreamError> {
    refuse_member_mutation_in_multi(write.cluster_mode, write.require_self_service)?;
    let PersonalAccountWrite {
        actor_id,
        user_id,
        provider_id,
        account_name,
        config_path,
        env_path,
        require_self_service,
        ..
    } = write;
    validate_names(provider_id, account_name)?;
    authorize(database, actor_id, user_id, require_self_service).await?;
    if !binding_is_active(database, provider_id, account_name, user_id).await? {
        return Err(PersonalUpstreamError::BindingNotFound);
    }
    withdraw_binding(database, actor_id, provider_id, account_name).await?;
    let env_var = upstream_env_var(provider_id, account_name);
    let published =
        omit_personal_account_files(config_path, env_path, provider_id, account_name, &env_var);
    let (rollback, transition) = match published {
        Ok(value) => value,
        Err(_) => return Err(PersonalUpstreamError::RepairRequired),
    };
    if run_publish(publish, config_path, &transition)
        .await
        .is_err()
    {
        let _ = rollback.restore();
        return Err(PersonalUpstreamError::RepairRequired);
    }
    delete_binding(database, provider_id, account_name).await
}

fn refuse_member_mutation_in_multi(
    cluster_mode: ClusterMode,
    require_self_service: bool,
) -> Result<(), PersonalUpstreamError> {
    if cluster_mode == ClusterMode::Multi && require_self_service {
        Err(PersonalUpstreamError::MultiInstanceMutationUnavailable)
    } else {
        Ok(())
    }
}

impl PersonalUpstreamError {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::AdministratorRequired => "administrator_required",
            Self::UserNotFound => "user_not_found",
            Self::UnknownProvider => "unknown_provider",
            Self::NameCollision => "name_collision",
            Self::SecretRejected => "secret_rejected",
            Self::GrantDenied => "grant_denied",
            Self::MultiInstanceMutationUnavailable => "multi_instance_mutation_unavailable",
            Self::BindingNotFound => "binding_not_found",
            Self::PublicationRestored => "publication_restored",
            Self::RepairRequired => "repair_required",
            Self::Database(_) => "database",
            Self::Configuration(_) => "configuration",
        }
    }
}

async fn run_publish(
    mode: PublishMode,
    path: &Path,
    transition: &ConfigTransition,
) -> Result<(), ()> {
    match mode {
        PublishMode::Fail => Err(()),
        PublishMode::Live => live_publish(path, transition).await,
    }
}

async fn live_publish(path: &Path, transition: &ConfigTransition) -> Result<(), ()> {
    match apply_after_mutation(path, ApplyMode::LiveOrReport, transition).await {
        Ok(
            ApplyOutcome::RehashApplied | ApplyOutcome::RehashNoop | ApplyOutcome::ServerNotRunning,
        ) => Ok(()),
        _ => Err(()),
    }
}

fn validate_names(provider_id: &str, account_name: &str) -> Result<(), PersonalUpstreamError> {
    let valid = |value: &str| {
        !value.is_empty()
            && value.len() <= 96
            && value.chars().all(|character| {
                character.is_ascii_alphanumeric() || character == '-' || character == '_'
            })
    };
    if valid(provider_id) && valid(account_name) {
        Ok(())
    } else {
        Err(PersonalUpstreamError::Configuration(
            "provider id or account name contains unsafe characters".into(),
        ))
    }
}

fn acceptable_secret(secret: &str) -> bool {
    !secret.is_empty()
        && secret.len() <= 4096
        && !secret.chars().any(|character| character.is_control())
}

fn bundled_provider(provider_id: &str) -> bool {
    crate::provider_profile::bundled_profile(provider_id).is_ok()
}

fn configuration_error(secret: &str, error: MutationError) -> PersonalUpstreamError {
    let message = error.to_string().replace(secret, "[redacted]");
    if message.contains("already configured") || message.contains("already defined") {
        PersonalUpstreamError::NameCollision
    } else if message.contains("not a bundled profile") {
        PersonalUpstreamError::UnknownProvider
    } else if message.contains("secret was rejected") {
        PersonalUpstreamError::SecretRejected
    } else {
        PersonalUpstreamError::Configuration(message)
    }
}

async fn authorize(
    database: &Database,
    actor_id: &str,
    user_id: &str,
    require_self_service: bool,
) -> Result<(), PersonalUpstreamError> {
    let facts = crate::db::domains::personal_upstream::authorization_facts(
        database,
        actor_id.to_owned(),
        user_id.to_owned(),
    )
    .await?;
    if require_self_service {
        if !facts.actor_is_active_user {
            return Err(PersonalUpstreamError::GrantDenied);
        }
        let effect = effective_grant(database, user_id).await?;
        if effect != GrantEffect::Allow {
            return Err(PersonalUpstreamError::GrantDenied);
        }
        return Ok(());
    }
    if !facts.administrator {
        return Err(PersonalUpstreamError::AdministratorRequired);
    }
    if !facts.target_exists {
        return Err(PersonalUpstreamError::UserNotFound);
    }
    Ok(())
}

async fn name_is_bound(
    database: &Database,
    provider_id: &str,
    account_name: &str,
) -> Result<bool, PersonalUpstreamError> {
    Ok(crate::db::domains::personal_upstream::name_is_bound(
        database,
        provider_id.to_owned(),
        account_name.to_owned(),
    )
    .await?)
}

async fn binding_is_active(
    database: &Database,
    provider_id: &str,
    account_name: &str,
    user_id: &str,
) -> Result<bool, PersonalUpstreamError> {
    Ok(crate::db::domains::personal_upstream::binding_is_active(
        database,
        provider_id.to_owned(),
        account_name.to_owned(),
        user_id.to_owned(),
    )
    .await?)
}

async fn insert_binding(
    database: &Database,
    actor_id: &str,
    user_id: &str,
    provider_id: &str,
    account_name: &str,
    state: &str,
    action: &str,
) -> Result<(), PersonalUpstreamError> {
    let outcome = crate::db::domains::personal_upstream::insert_binding(
        database,
        actor_id.to_owned(),
        user_id.to_owned(),
        provider_id.to_owned(),
        account_name.to_owned(),
        state.to_owned(),
        action.to_owned(),
    )
    .await;
    match outcome {
        Ok(()) => Ok(()),
        Err(DatabaseError::Query { source, .. })
            if matches!(
                source.as_ref(),
                crate::db::sql::Error::Constraint { conflict: true, .. }
            ) =>
        {
            Err(PersonalUpstreamError::NameCollision)
        }
        Err(error) => Err(PersonalUpstreamError::Database(error)),
    }
}

async fn withdraw_binding(
    database: &Database,
    actor_id: &str,
    provider_id: &str,
    account_name: &str,
) -> Result<(), PersonalUpstreamError> {
    crate::db::domains::personal_upstream::withdraw_binding(
        database,
        actor_id.to_owned(),
        provider_id.to_owned(),
        account_name.to_owned(),
    )
    .await?;
    Ok(())
}

async fn delete_binding(
    database: &Database,
    provider_id: &str,
    account_name: &str,
) -> Result<(), PersonalUpstreamError> {
    crate::db::domains::personal_upstream::delete_binding(
        database,
        provider_id.to_owned(),
        account_name.to_owned(),
    )
    .await?;
    Ok(())
}
