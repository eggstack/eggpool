//! Native Rust application boundary for EggPool.
//!
//! The executable and reusable Rust crates own production behavior. Python is
//! retained only for repository, release, and validation tooling.

#![forbid(unsafe_code)]

pub mod accounts;
pub mod billing;
pub mod catalog;
mod cli;
pub mod commercial_plan;
pub mod config;
pub mod config_reload_policy;
pub(crate) mod coordination;
pub mod coordinator;
pub mod db;
pub mod deployment;
pub mod email;
mod error;
pub mod health;
pub mod identity;
pub mod instance_budget;
pub mod model_policy;
pub mod model_router;
pub mod operations;
pub mod personal_upstream;
pub mod provider_profile;
pub mod providers;
pub mod public_latency;
pub mod public_model_facts;
pub mod public_offering;
pub mod public_site;
pub mod public_site_content;
pub mod public_site_docs;
pub mod public_site_markdown;
pub mod public_stats;
pub mod quota;
pub mod registration;
pub mod reload;
pub mod request;
pub mod routing;
pub mod routing_policy;
mod runtime;
pub mod runtime_lifecycle;
mod secret;
pub(crate) mod security_events;
pub mod server;
pub mod task_supervisor;
pub mod theme;
pub mod user_budget;
pub mod version;
pub mod web_session;
pub mod wire;

pub use cli::{Cli, Command};
pub use config::{AppConfig, Config, ConfigError};
pub use error::{AppError, BootstrapError};

/// Run EggPool with an explicit argument iterator.
pub async fn run<I, T>(args: I) -> Result<(), AppError>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let cli = match cli::parse(args) {
        Ok(cli) => cli,
        Err(error) if cli::is_display_probe(&error) => {
            error
                .print()
                .map_err(|source| AppError::from(BootstrapError::Output { source }))?;
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    runtime::run(cli).await.map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use clap::{Parser, error::ErrorKind};

    use super::{AppError, BootstrapError, Cli, Command, cli, version};

    #[test]
    fn parser_supports_help_and_version_probes() {
        let help = Cli::try_parse_from(["eggpool", "--help"])
            .expect_err("--help should be handled by clap");
        assert_eq!(help.kind(), ErrorKind::DisplayHelp);

        let version = Cli::try_parse_from(["eggpool", "--version"])
            .expect_err("--version should be handled by clap");
        assert_eq!(version.kind(), ErrorKind::DisplayVersion);
    }

    #[test]
    fn audit_export_and_local_check_parse_without_tool_commands() {
        let audit = Cli::try_parse_from(["eggpool", "audit", "export", "--limit", "10"])
            .expect("audit export parses");
        match audit.command {
            Some(Command::Audit(cli::AuditCommand::Export(args))) => {
                assert_eq!(args.limit, 10);
                assert_eq!(args.actor, "admin");
            }
            other => panic!("unexpected command: {other:?}"),
        }
        let local =
            Cli::try_parse_from(["eggpool", "check-config", "--local"]).expect("local flag");
        match local.command {
            Some(Command::CheckConfig(args)) => assert!(args.local),
            other => panic!("unexpected command: {other:?}"),
        }
        assert!(Cli::try_parse_from(["eggpool", "tools", "doctor"]).is_err());
    }

    #[test]
    fn version_is_exposed_from_cargo_metadata() {
        assert_eq!(version::PACKAGE_VERSION, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn top_level_error_display_is_operator_safe() {
        let error = AppError::from(BootstrapError::Output {
            source: std::io::Error::other("permission denied"),
        });

        assert_eq!(
            error.to_string(),
            "Rust bootstrap output failed: permission denied"
        );
        assert!(!error.to_string().contains("BootstrapError"));
    }
}
