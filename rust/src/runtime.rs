use std::{
    env, fs,
    io::{self, BufRead, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    process::Command as OsCommand,
    time::Duration,
};

use serde_json::{Value, json};
use tokio::{
    process::Command as TokioCommand,
    time::{Instant, sleep, timeout},
};

use crate::{
    BootstrapError, Cli, Command,
    cli::ServeArgs,
    config,
    config_reload_policy::classify_transition,
    operations::{
        backup::{self, BackupService},
        config_mutation::{self, ApplyMode, ApplyOutcome},
        lifecycle,
        paths::RuntimePaths,
        process,
        update::{
            InstallProvenance, PackageTransitionService, ProvenanceEnvironment, ReleaseTarget,
            ReleaseVersion, TransitionContext, TransitionGuard, TransitionRequest, UpdateError,
            UpdateService,
        },
    },
    version::PACKAGE_VERSION,
};

const EXIT_VALIDATION: u8 = 1;
const EXIT_RESTART_REQUIRED: u8 = 2;
const EXIT_CONTROL_UNAVAILABLE: u8 = 3;
const EXIT_RELOAD_BUSY: u8 = 4;
const EXIT_PREPARATION_FAILED: u8 = 5;
const EXIT_DIGEST_MISMATCH: u8 = 6;

/// Initialize process-local diagnostics and dispatch the operational CLI.
pub async fn run(cli: Cli) -> Result<(), BootstrapError> {
    let _ = tracing_subscriber::fmt()
        .with_target(false)
        .with_ansi(false)
        .try_init();
    tracing::debug!(
        version = PACKAGE_VERSION,
        "EggPool native runtime initialized"
    );

    let config_path = cli.resolved_config_path();
    match cli.command {
        Some(Command::Version) => println!("{PACKAGE_VERSION}"),
        Some(Command::CheckConfig(args)) => check_config(&config_path, args.local)?,
        Some(Command::Serve(args)) => serve(&config_path, &args).await?,
        Some(Command::Stop(args)) => stop(&config_path, args.timeout).await?,
        Some(Command::Restart(args)) => restart(&config_path, args.timeout).await?,
        Some(Command::Rehash { json }) => rehash(&config_path, json).await?,
        Some(Command::RuntimeStatus { json }) => runtime_status(&config_path, json).await?,
        Some(Command::Status { json }) => status(&config_path, json).await?,
        Some(Command::Croncheck) => croncheck(),
        Some(Command::EnsureRunning) => ensure_running(&config_path).await?,
        Some(Command::Update(args)) => update(&config_path, args).await?,
        Some(Command::InstallProvenance { shell }) => install_provenance(shell)?,
        Some(Command::Connect(args)) => connect(&config_path, args).await?,
        Some(Command::Logout { target }) => logout(&config_path, target.as_deref()).await?,
        Some(Command::Edit) => edit(&config_path)?,
        Some(Command::Getkey) => getkey(&config_path).await?,
        Some(Command::Newkey(args)) => {
            newkey(&config_path, args.show_old, args.show_secrets).await?
        }
        Some(Command::InitConfig { target, force }) => {
            init_config(target.as_deref(), &config_path, force)?
        }
        Some(Command::Set { key, value }) => set_config(&config_path, &key, &value).await?,
        Some(Command::Dashboard(crate::cli::DashboardCommand::Public(args))) => {
            dashboard_public(
                &config_path,
                args.on.then_some(true).or(args.off.then_some(false)),
            )
            .await?
        }
        Some(Command::Onboard(args)) => onboard(&config_path, args).await?,
        Some(Command::Users(command)) => users(&config_path, command).await?,
        Some(Command::Configsetup(command)) => configsetup(&config_path, command).await?,
        Some(Command::Configremote(args)) => configremote(&config_path, args).await?,
        Some(Command::Migrate) => migrate(&config_path).await?,
        Some(Command::Db(crate::cli::DbCommand::Vacuum)) => vacuum(&config_path).await?,
        Some(Command::Backup { output_dir }) => backup(&config_path, output_dir).await?,
        Some(Command::Recover { source }) => recover(&config_path, source).await?,
        Some(Command::Accounts(command)) => accounts(&config_path, command).await?,
        Some(Command::Models(crate::cli::ModelsCommand::Refresh)) => {
            models_refresh(&config_path).await?
        }
        Some(Command::Models(crate::cli::ModelsCommand::Offering { json })) => {
            models_offering(&config_path, json).await?
        }
        Some(Command::Modelinfo(command)) => modelinfo(&config_path, command).await?,
        Some(Command::Stats(command)) => stats(&config_path, command).await?,
        Some(Command::Audit(crate::cli::AuditCommand::Export(args))) => {
            audit_export(&config_path, args).await?
        }
        Some(Command::Settlements(crate::cli::SettlementsCommand::Export(args))) => {
            settlements_export(&config_path, args).await?
        }
        Some(Command::Tariff(crate::cli::TariffCommand::Export(args))) => {
            tariff_export(&config_path, args).await?
        }
        Some(Command::Deploy(args)) => deploy(&config_path, args).await?,
        Some(Command::Uninstall(args)) => uninstall(&config_path, args).await?,
        None => {
            println!("{}", crate::cli::help_text());
            println!("\nConfig file: {}", config_path.display());
        }
        Some(Command::Help) => println!("{}", crate::cli::help_text()),
    }
    Ok(())
}

async fn audit_export(
    path: &Path,
    args: crate::cli::AuditExportArgs,
) -> Result<(), BootstrapError> {
    let limit = crate::identity::normalize_audit_limit(args.limit)
        .map_err(|detail| command_error(EXIT_VALIDATION, detail))?;
    let config = config::Config::from_toml(path)?;
    let database = open_operational_database(&config, path, true).await?;
    let actor = policy_actor_id(&database, &args.actor).await;
    let export = match actor {
        Ok(_) => crate::identity::gateway_audit_export(&database, limit).await,
        Err(error) => {
            let _ = database.close().await;
            return Err(error);
        }
    };
    let _ = database.close().await;
    let export = export.map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    print!("{}", export.to_json_lines());
    Ok(())
}

async fn settlements_export(
    path: &Path,
    args: crate::cli::SettlementsExportArgs,
) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    let database = open_operational_database(&config, path, true).await?;
    let export = crate::billing::delivery::export_jsonl_range(
        &database,
        args.limit.clamp(1, 2000),
        args.since.as_deref(),
        args.until.as_deref(),
    )
    .await;
    let _ = database.close().await;
    let export = export.map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    if args.out == "-" {
        print!("{export}");
    } else {
        fs::write(&args.out, export)
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    }
    Ok(())
}

async fn tariff_export(
    path: &Path,
    args: crate::cli::TariffExportArgs,
) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    let database = open_operational_database(&config, path, true).await?;
    let export = crate::billing::tariff::export_listing_jsonl(&database).await;
    let _ = database.close().await;
    let export = export.map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    if args.out == "-" {
        print!("{export}");
    } else {
        fs::write(&args.out, export)
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    }
    Ok(())
}

async fn deploy(path: &Path, args: crate::cli::DeployArgs) -> Result<(), BootstrapError> {
    let Some(command) = args.command else {
        println!("Use `eggpool deploy systemd|cron|backup-cron|logrotate|all`.");
        return Ok(());
    };
    match command {
        crate::cli::DeployCommand::Systemd(args) => deploy_systemd(path, args).await,
        crate::cli::DeployCommand::Cron(args) => deploy_cron(path, args),
        crate::cli::DeployCommand::BackupCron(args) => deploy_backup_cron(path, args),
        crate::cli::DeployCommand::Logrotate(args) => deploy_logrotate(args),
        crate::cli::DeployCommand::All(args) => {
            deploy_systemd(
                path,
                crate::cli::DeploySystemdArgs {
                    install: args.install,
                    production: false,
                    as_root: false,
                },
            )
            .await?;
            deploy_logrotate(crate::cli::DeployLogrotateArgs {
                install: args.install,
            })?;
            deploy_cron(
                path,
                crate::cli::DeployCronArgs {
                    install: args.install,
                    uninstall: false,
                    interval: None,
                    user: None,
                },
            )?;
            println!(
                "Note: nightly backups are configured separately via `eggpool deploy backup-cron --install`."
            );
            Ok(())
        }
    }
}

async fn deploy_systemd(
    path: &Path,
    args: crate::cli::DeploySystemdArgs,
) -> Result<(), BootstrapError> {
    use crate::operations::deploy::{self as deployment, CommandRunner};

    let binary = if args.production {
        let binary = PathBuf::from(deployment::PRODUCTION_BINARY_PATH);
        validate_production_package_authority(&binary).map_err(deployment_error)?;
        binary
    } else {
        deployment::resolve_rust_binary().map_err(deployment_error)?
    };
    let mut runner = deployment::SystemCommandRunner;
    if args.production {
        #[cfg(unix)]
        if args.install && !nix::unistd::geteuid().is_root() {
            return Err(command_error(
                EXIT_VALIDATION,
                "production deployment requires root privileges",
            ));
        }
        let config = PathBuf::from(deployment::PRODUCTION_CONFIG_DIR).join("config.toml");
        let unit = deployment::render_production_systemd(&deployment::ProductionSystemdSpec {
            binary: binary.clone(),
        });
        println!("EggPool production systemd unit:\n\n{unit}");
        if !args.install {
            return Ok(());
        }
        if !prompt_confirmation("Provision the production EggPool layout and start the service?")? {
            println!("Aborted.");
            return Ok(());
        }
        if Path::new(deployment::SYSTEMD_UNIT_PATH).exists() {
            let stop = vec!["stop".to_owned(), deployment::SERVICE_NAME.to_owned()];
            let _ = runner.run("systemctl", &stop, None);
        }
        if RuntimePaths::resolve().pid_file.exists() {
            stop(path, 10.0).await?;
        }
        let id_args = vec!["-u".to_owned(), "eggpool".to_owned()];
        let user_exists = runner
            .run("id", &id_args, None)
            .map_err(deployment_error)?
            .status
            == 0;
        if !user_exists {
            let useradd = vec![
                "-r".to_owned(),
                "-s".to_owned(),
                "/usr/sbin/nologin".to_owned(),
                "-d".to_owned(),
                deployment::PRODUCTION_DATA_DIR.to_owned(),
                "eggpool".to_owned(),
            ];
            deployment::run_required(&mut runner, "useradd", &useradd, None)
                .map_err(deployment_error)?;
        }
        for (directory, mode, owner) in [
            (deployment::PRODUCTION_DATA_DIR, 0o750, "eggpool:eggpool"),
            (deployment::PRODUCTION_LOG_DIR, 0o750, "eggpool:eggpool"),
            (deployment::PRODUCTION_BACKUP_DIR, 0o750, "eggpool:eggpool"),
            (deployment::PRODUCTION_CONFIG_DIR, 0o755, "root:eggpool"),
        ] {
            fs::create_dir_all(directory)
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            fs::set_permissions(
                directory,
                std::os::unix::fs::PermissionsExt::from_mode(mode),
            )
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            let chown = vec![owner.to_owned(), directory.to_owned()];
            deployment::run_required(&mut runner, "chown", &chown, None)
                .map_err(deployment_error)?;
        }
        if !config.exists() {
            let source = fs::read(path).map_err(|error| {
                command_error(
                    EXIT_VALIDATION,
                    format!("production config is missing and could not be seeded: {error}"),
                )
            })?;
            deployment::write_atomic(&config, &source, 0o640).map_err(deployment_error)?;
            let chown = vec!["root:eggpool".to_owned(), config.display().to_string()];
            deployment::run_required(&mut runner, "chown", &chown, None)
                .map_err(deployment_error)?;
            println!("Seeded {} from {}.", config.display(), path.display());
        }
        let env_path = PathBuf::from(deployment::PRODUCTION_CONFIG_DIR).join("env");
        if !env_path.exists() {
            deployment::write_atomic(
                &env_path,
                b"# Environment for the Rust EggPool candidate.\n",
                0o640,
            )
            .map_err(deployment_error)?;
            let chown = vec!["root:eggpool".to_owned(), env_path.display().to_string()];
            deployment::run_required(&mut runner, "chown", &chown, None)
                .map_err(deployment_error)?;
            println!("Seeded {}.", env_path.display());
        }
        deployment::validate_config(&config).map_err(deployment_error)?;
        deployment::write_atomic(
            Path::new(deployment::SYSTEMD_UNIT_PATH),
            unit.as_bytes(),
            0o644,
        )
        .map_err(deployment_error)?;
        for args in [
            vec!["daemon-reload".to_owned()],
            vec!["enable".to_owned(), deployment::SERVICE_NAME.to_owned()],
            vec!["start".to_owned(), deployment::SERVICE_NAME.to_owned()],
        ] {
            deployment::run_required(&mut runner, "systemctl", &args, None)
                .map_err(deployment_error)?;
        }
        println!("Production systemd service installed and started.");
        return Ok(());
    }

    let user = deployment::DeployUser::current();
    if args.install && user.direct_root && !args.as_root {
        return Err(command_error(
            EXIT_VALIDATION,
            "refusing to install a personal systemd unit as direct root; pass --as-root or --production",
        ));
    }
    let paths = RuntimePaths::resolve();
    let config = fs::canonicalize(path)
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let env_file = crate::config::resolve_env_path(Some(&config));
    let unit = deployment::render_personal_systemd(&deployment::PersonalSystemdSpec {
        binary: binary.clone(),
        config: config.clone(),
        data_dir: paths.data_dir.clone(),
        env_file,
        home: user.home.clone(),
        user: user.name.clone(),
        group: user.group.clone(),
    });
    println!("EggPool personal systemd unit:\n\n{unit}");
    if !args.install {
        return Ok(());
    }
    if !prompt_confirmation("Install the personal EggPool systemd unit and start the service?")? {
        println!("Aborted.");
        return Ok(());
    }
    if paths.pid_file.exists() {
        stop(path, 10.0).await?;
    }
    let owner = format!("{}:{}", user.name, user.group);
    let directories = vec![
        (paths.config_dir, 0o700, owner.clone()),
        (paths.data_dir, 0o750, owner.clone()),
        (paths.state_dir, 0o700, owner.clone()),
    ];
    deployment::install_systemd(
        &mut runner,
        Path::new(deployment::SYSTEMD_UNIT_PATH),
        &unit,
        &config,
        &directories,
        true,
    )
    .map_err(deployment_error)?;
    println!("Personal systemd service installed and started.");
    Ok(())
}

fn validate_production_package_authority(
    binary: &Path,
) -> Result<(), crate::operations::deploy::DeployError> {
    use crate::operations::{deploy, update::InstallProvenance};

    if !binary.is_file() {
        return Err(crate::operations::deploy::DeployError::Requires(
            "a production pipx-managed /usr/local/bin/eggpool (install it with PIPX_HOME=/var/lib/eggpool/pipx and PIPX_BIN_DIR=/usr/local/bin first)",
        ));
    }
    let provenance = InstallProvenance::detect_with(
        &crate::operations::update::ProvenanceEnvironment {
            cwd: env::current_dir().ok(),
            home: Some(PathBuf::from(deploy::PRODUCTION_DATA_DIR)),
            path: [
                PathBuf::from("/usr/local/bin"),
                PathBuf::from("/usr/bin"),
                PathBuf::from("/bin"),
            ]
            .into_iter()
            .collect(),
        },
        binary,
    );
    let valid = match provenance {
        InstallProvenance::Pipx {
            manager: Some(manager),
            environment,
            ..
        } => {
            let manager =
                fs::canonicalize(manager).map_err(crate::operations::deploy::DeployError::Io)?;
            let expected_home = Path::new(deploy::PRODUCTION_PACKAGE_HOME);
            manager.is_absolute()
                && !manager.starts_with("/root")
                && environment.starts_with(expected_home)
        }
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(crate::operations::deploy::DeployError::Requires(
            "an explicit system-owned pipx production package authority; root-private uv/pipx and standalone binaries are not accepted",
        ))
    }
}

fn deploy_cron(path: &Path, args: crate::cli::DeployCronArgs) -> Result<(), BootstrapError> {
    use crate::operations::deploy as deployment;

    let binary = deployment::resolve_rust_binary().map_err(deployment_error)?;
    let config = fs::canonicalize(path)
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let paths = RuntimePaths::resolve();
    let interval = args.interval.unwrap_or(5);
    let block = deployment::render_watchdog_cron(&binary, &config, &paths.log_file, interval)
        .map_err(deployment_error)?;
    let user = args.user.unwrap_or_else(|| {
        env::var("SUDO_USER")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| env::var("USER").ok())
            .unwrap_or_else(|| "root".to_owned())
    });
    if args.install == args.uninstall {
        println!("EggPool watchdog cron:\n\n{block}");
        return Ok(());
    }
    if args.install {
        if !prompt_confirmation(&format!("Install watchdog cron for user {user}?"))? {
            println!("Aborted.");
            return Ok(());
        }
        let mut runner = deployment::SystemCommandRunner;
        deployment::install_cron_block(&mut runner, &user, &block).map_err(deployment_error)?;
        println!("Watchdog cron installed for {user}.");
    } else {
        let mut runner = deployment::SystemCommandRunner;
        deployment::uninstall_cron_blocks(&mut runner, &user).map_err(deployment_error)?;
        println!("EggPool cron blocks removed from {user}'s crontab.");
    }
    Ok(())
}

fn deploy_backup_cron(
    path: &Path,
    args: crate::cli::DeployBackupCronArgs,
) -> Result<(), BootstrapError> {
    use crate::operations::deploy as deployment;

    if let Ok(config) = config::Config::from_toml(path) {
        refuse_sqlite_only_command(&config, "deploy backup-cron")?;
    }
    let binary = if args.production {
        validate_production_package_authority(Path::new(deployment::PRODUCTION_BINARY_PATH))
            .map_err(deployment_error)?;
        PathBuf::from(deployment::PRODUCTION_BINARY_PATH)
    } else {
        deployment::resolve_rust_binary().map_err(deployment_error)?
    };
    let config = fs::canonicalize(path)
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let block = deployment::render_backup_cron(&binary, &config, args.production);
    let script = deployment::render_backup_script(&binary, &config);
    if args.install == args.uninstall {
        println!("EggPool backup cron:\n\n{block}");
        return Ok(());
    }
    let mut runner = deployment::SystemCommandRunner;
    let user = args.user.unwrap_or_else(|| {
        env::var("SUDO_USER")
            .or_else(|_| env::var("USER"))
            .unwrap_or_else(|_| "root".to_owned())
    });
    if args.production {
        #[cfg(unix)]
        if !nix::unistd::geteuid().is_root() {
            return Err(command_error(
                EXIT_VALIDATION,
                "production backup cron requires root privileges",
            ));
        }
        if args.install {
            deployment::write_atomic(
                Path::new(deployment::BACKUP_SCRIPT_PATH),
                script.as_bytes(),
                0o755,
            )
            .map_err(deployment_error)?;
            deployment::write_atomic(
                Path::new(deployment::PRODUCTION_CRON_PATH),
                block.as_bytes(),
                0o644,
            )
            .map_err(deployment_error)?;
            println!("Production backup cron installed.");
        } else {
            deployment::remove_artifact(Path::new(deployment::PRODUCTION_CRON_PATH))
                .map_err(deployment_error)?;
            deployment::remove_artifact(Path::new(deployment::BACKUP_SCRIPT_PATH))
                .map_err(deployment_error)?;
            println!("Production backup cron removed.");
        }
    } else if args.install {
        if !prompt_confirmation(&format!("Install backup cron for user {user}?"))? {
            println!("Aborted.");
            return Ok(());
        }
        deployment::install_cron_block(&mut runner, &user, &block).map_err(deployment_error)?;
        println!("Backup cron installed for {user}.");
    } else {
        deployment::uninstall_cron_blocks(&mut runner, &user).map_err(deployment_error)?;
        println!("EggPool backup cron blocks removed from {user}'s crontab.");
    }
    Ok(())
}

fn deploy_logrotate(args: crate::cli::DeployLogrotateArgs) -> Result<(), BootstrapError> {
    use crate::operations::deploy as deployment;

    let content = deployment::render_logrotate(Path::new(deployment::PRODUCTION_LOG_DIR));
    println!("EggPool logrotate configuration:\n\n{content}");
    if !args.install {
        return Ok(());
    }
    if !prompt_confirmation("Install the EggPool logrotate configuration?")? {
        println!("Aborted.");
        return Ok(());
    }
    let mut runner = deployment::SystemCommandRunner;
    if let Err(error) = deployment::install_logrotate(
        &mut runner,
        Path::new(deployment::LOGROTATE_PATH),
        &content,
        true,
    ) {
        if matches!(error, deployment::DeployError::Command { ref program, .. } if program == "logrotate")
            && !command_exists("logrotate")
        {
            eprintln!(
                "Warning: logrotate is not installed; configuration was written but not validated."
            );
            return Ok(());
        }
        return Err(deployment_error(error));
    }
    println!("Logrotate configuration installed.");
    Ok(())
}

async fn uninstall(path: &Path, args: crate::cli::UninstallArgs) -> Result<(), BootstrapError> {
    use crate::operations::deploy as deployment;

    let binary = deployment::resolve_rust_binary().map_err(deployment_error)?;
    if fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(command_error(
            EXIT_VALIDATION,
            "refusing to uninstall through a symlinked configuration path",
        ));
    }
    let config = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let production_config =
        PathBuf::from(crate::operations::deploy::PRODUCTION_CONFIG_DIR).join("config.toml");
    let production = config == production_config;
    let runtime_paths = RuntimePaths::resolve();
    let targets = deployment::UninstallTargets {
        binary,
        config: config.clone(),
        config_dir: production.then(|| PathBuf::from(deployment::PRODUCTION_CONFIG_DIR)),
        env: if production {
            Some(PathBuf::from(deployment::PRODUCTION_CONFIG_DIR).join("env"))
        } else {
            crate::config::resolve_env_path(Some(&config))
        },
        data_dir: if production {
            PathBuf::from(deployment::PRODUCTION_DATA_DIR)
        } else {
            runtime_paths.data_dir
        },
        state_dir: if production {
            PathBuf::from(deployment::PRODUCTION_LOG_DIR)
        } else {
            runtime_paths.state_dir
        },
        backup_dir: production.then(|| PathBuf::from(deployment::PRODUCTION_BACKUP_DIR)),
        systemd_unit: PathBuf::from(deployment::SYSTEMD_UNIT_PATH),
        logrotate: PathBuf::from(deployment::LOGROTATE_PATH),
        production_cron: PathBuf::from(deployment::PRODUCTION_CRON_PATH),
        backup_script: PathBuf::from(deployment::BACKUP_SCRIPT_PATH),
        shell_rc_files: home_rc_files(),
    };
    println!("EggPool uninstall targets:");
    println!("  binary: {}", targets.binary.display());
    println!("  config: {}", targets.config.display());
    println!("  data:   {}", targets.data_dir.display());
    if !args.yes && !prompt_confirmation("Remove the Rust EggPool installation and selected data?")?
    {
        println!("Aborted.");
        return Ok(());
    }
    let keep = deployment::KeepFlags {
        data: args.keep_data,
        config: args.keep_config,
        path: args.keep_path,
        deploy_artifacts: !args.deploy_artifacts,
    };
    let mut runner = deployment::SystemCommandRunner;
    let leftovers =
        deployment::uninstall(&mut runner, &targets, keep, true).map_err(deployment_error)?;
    if leftovers.is_empty() {
        println!("Rust EggPool uninstall completed; known targets are absent.");
    } else {
        eprintln!("Uninstall completed with leftovers; remove these after reviewing permissions:");
        for path in leftovers {
            eprintln!("  {}", path.display());
        }
    }
    Ok(())
}

fn deployment_error(error: crate::operations::deploy::DeployError) -> BootstrapError {
    command_error(EXIT_VALIDATION, error.to_string())
}

fn prompt_confirmation(message: &str) -> Result<bool, BootstrapError> {
    print!("{message} [y/N] ");
    io::stdout()
        .flush()
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let mut answer = String::new();
    io::stdin()
        .read_line(&mut answer)
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

fn command_exists(name: &str) -> bool {
    env::var_os("PATH")
        .map(|path| env::split_paths(&path).any(|directory| directory.join(name).is_file()))
        .unwrap_or(false)
}

fn home_rc_files() -> Vec<PathBuf> {
    let Some(home) = env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    [".zshrc", ".bashrc", ".bash_profile", ".profile"]
        .into_iter()
        .map(|name| home.join(name))
        .filter(|path| path.is_file())
        .collect()
}

fn refuse_sqlite_only_command(
    config: &config::Config,
    command: &str,
) -> Result<(), BootstrapError> {
    if config.database.backend == config::DatabaseBackend::Postgres {
        return Err(command_error(
            EXIT_VALIDATION,
            format!(
                "{command} is SQLite-only and is not available with database.backend = \"postgres\"; use PostgreSQL backup/PITR and maintenance tooling"
            ),
        ));
    }
    Ok(())
}

/// Whether the caller's SQLite file-existence check should treat the database
/// as absent without opening it.
///
/// `[database].path` is inert under PostgreSQL, so only a SQLite
/// configuration may short-circuit on a missing local file; a PostgreSQL
/// configuration must still open the configured database.
fn sqlite_database_file_absent(config: &config::Config) -> bool {
    config.database.backend == config::DatabaseBackend::Sqlite
        && !config::Config::runtime_path(&config.database.path).is_file()
}

/// The `exists()` variant of `sqlite_database_file_absent` used by the
/// onboarding preflight, preserving its original SQLite path semantics.
fn sqlite_database_path_absent(config: &config::Config) -> bool {
    config.database.backend == config::DatabaseBackend::Sqlite
        && !config::Config::runtime_path(&config.database.path).exists()
}

async fn open_maintenance_database(
    config: &config::Config,
    config_path: &Path,
    require_existing: bool,
) -> Result<crate::db::Database, BootstrapError> {
    if config.database.backend == config::DatabaseBackend::Postgres {
        // Fail closed through the PostgreSQL pool. Never resolve, create, or
        // inspect the SQLite path when the selected backend is PostgreSQL.
        let database_config =
            crate::db::DatabaseConfig::from_config_near(&config.database, Some(config_path));
        return crate::db::Database::open(database_config)
            .await
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()));
    }
    let path = config::Config::runtime_path(&config.database.path);
    if require_existing && !path.is_file() {
        return Err(command_error(
            EXIT_VALIDATION,
            format!("database not found: {}", path.display()),
        ));
    }
    if !require_existing {
        crate::operations::paths::ensure_parent_dir(&path).map_err(|error| {
            command_error(
                EXIT_VALIDATION,
                format!(
                    "database directory could not be prepared ({}): {error}",
                    path.display()
                ),
            )
        })?;
    }
    let mut database_config =
        crate::db::DatabaseConfig::from_config_near(&config.database, Some(config_path));
    database_config.path = path.display().to_string();
    crate::db::Database::open(database_config)
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))
}

async fn open_operational_database(
    config: &config::Config,
    config_path: &Path,
    require_existing: bool,
) -> Result<crate::db::Database, BootstrapError> {
    let path = config::Config::runtime_path(&config.database.path);
    if config.database.backend != config::DatabaseBackend::Postgres
        && path.exists()
        && std::fs::symlink_metadata(&path)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(true)
    {
        return Err(command_error(
            EXIT_VALIDATION,
            format!(
                "refusing symbolic-link or ambiguous database path: {}",
                path.display()
            ),
        ));
    }
    let database = open_maintenance_database(config, config_path, require_existing).await?;
    let migration_state = match crate::db::MigrationRunner::new(&database).run().await {
        Ok(state) => state,
        Err(error) => {
            let _ = database.close().await;
            return Err(command_error(EXIT_VALIDATION, error.to_string()));
        }
    };
    if migration_state.applied_this_run.len() == crate::db::MigrationRunner::migrations().len()
        && let Err(error) = crate::identity::mark_fresh_uninitialized(&database).await
    {
        let _ = database.close().await;
        return Err(command_error(EXIT_VALIDATION, error.to_string()));
    }
    Ok(database)
}

async fn users(path: &Path, command: crate::cli::UsersCommand) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    let cluster_mode = config.resolved_cluster_mode();
    let database = open_operational_database(&config, path, false).await?;
    match command {
        crate::cli::UsersCommand::EnableManaged(args) => {
            let actor = policy_actor_id(&database, &args.actor).await?;
            crate::identity::enable_managed(&database, &actor)
                .await
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            println!("Managed browser and personal-token access is enabled.");
            warn_managed_config_hygiene(&config, Some(path));
        }
        crate::cli::UsersCommand::List => {
            let users = crate::identity::list_users(&database)
                .await
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            if users.is_empty() {
                println!("No local users. Run `eggpool users bootstrap` on a new installation.");
            } else {
                for user in users {
                    println!(
                        "{}\t{}\t{}\tmust_change_password={}",
                        user.username, user.role, user.state, user.must_change_password
                    );
                }
            }
        }
        crate::cli::UsersCommand::Bootstrap(args) => {
            let password = read_user_password(
                args.password_stdin,
                true,
                "Administrator password",
                "--password-stdin",
            )?;
            let (user, credential) =
                crate::identity::bootstrap_admin(&database, &args.username, &password)
                    .await
                    .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            println!("Administrator {} created.", user.username);
            print_one_time_secret(&credential.token, args.show_secret);
        }
        crate::cli::UsersCommand::Add(args) => {
            let actor = policy_actor_id(&database, &args.actor).await?;
            let password = read_user_password(
                args.password_stdin,
                false,
                "Temporary member password",
                "--password-stdin",
            )?;
            let user = if args.no_profile {
                crate::identity::create_member_without_profile(
                    &database,
                    &actor,
                    &args.username,
                    &password,
                )
                .await
            } else {
                crate::identity::create_member_with_profile(
                    &database,
                    &actor,
                    &args.username,
                    &password,
                    args.profile_id.as_deref(),
                )
                .await
            }
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            println!(
                "Member {} created; the user must change the temporary password at first login.",
                user.username
            );
            println!(
                "Issue a personal inference token with `eggpool users token {}`.",
                user.username
            );
            warn_managed_config_hygiene(&config, Some(path));
        }
        crate::cli::UsersCommand::Disable(args) => {
            let actor = policy_actor_id(&database, &args.actor).await?;
            let user = crate::identity::get_user_by_name(&database, &args.username)
                .await
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?
                .ok_or_else(|| command_error(EXIT_VALIDATION, "user was not found"))?;
            crate::identity::set_user_enabled(&database, &actor, &user.id, false)
                .await
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            println!(
                "User {} disabled; browser sessions and personal tokens were revoked.",
                user.username
            );
        }
        crate::cli::UsersCommand::Enable(args) => {
            let actor = policy_actor_id(&database, &args.actor).await?;
            let user = crate::identity::get_user_by_name(&database, &args.username)
                .await
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?
                .ok_or_else(|| command_error(EXIT_VALIDATION, "user was not found"))?;
            crate::identity::set_user_enabled(&database, &actor, &user.id, true)
                .await
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            println!(
                "User {} enabled. Previously revoked credentials stay revoked; issue a new token with `eggpool users token {}`.",
                user.username, user.username
            );
        }
        crate::cli::UsersCommand::Show(args) => {
            let user = crate::identity::get_user_by_name(&database, &args.username)
                .await
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?
                .ok_or_else(|| command_error(EXIT_VALIDATION, "user was not found"))?;
            println!("username: {}", user.username);
            println!("role: {}", user.role);
            println!("state: {}", user.state);
            println!("must_change_password: {}", user.must_change_password);
        }
        crate::cli::UsersCommand::ResetPassword(args) => {
            let password = read_user_password(
                args.password_stdin,
                true,
                "Administrator password",
                "--password-stdin",
            )?;
            crate::identity::reset_password(&database, &args.username, &password)
                .await
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            println!(
                "Password reset for {}; existing API credentials were revoked.",
                args.username
            );
        }
        crate::cli::UsersCommand::Token(args) => {
            let credential =
                crate::identity::issue_api_token(&database, &args.username, &args.label)
                    .await
                    .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            println!("Personal API credential for {} created.", args.username);
            print_one_time_secret(&credential.token, args.show_secret);
        }
        crate::cli::UsersCommand::Revoke(args) => {
            let count = crate::identity::revoke_api_tokens(&database, &args.username)
                .await
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            println!("Revoked {count} API credential(s) for {}.", args.username);
        }
        crate::cli::UsersCommand::Policy(command) => {
            use crate::cli::UsersPolicyCommand as Policy;
            match command {
                Policy::Create(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    crate::model_policy::ModelPolicyService::new(database.clone())
                        .create_profile(
                            &args.id,
                            &args.name,
                            &args.default_effect,
                            crate::model_policy::ProfileRateTier::default(),
                            &actor,
                        )
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!("Model policy profile {} created.", args.id);
                }
                Policy::Rule(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    crate::model_policy::ModelPolicyService::new(database.clone())
                        .set_profile_rule(&args.profile_id, &args.model_id, &args.effect, &actor)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!("Model rule for {} updated.", args.profile_id);
                }
                Policy::Assign(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    let users = crate::identity::list_users(&database)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    let user = users
                        .iter()
                        .find(|user| user.username.eq_ignore_ascii_case(&args.username))
                        .ok_or_else(|| command_error(EXIT_VALIDATION, "user was not found"))?;
                    crate::model_policy::ModelPolicyService::new(database.clone())
                        .assign_profile(&user.id, &args.profile_id, &actor)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!("Model policy profile assigned to {}.", user.username);
                }
                Policy::Prefer(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    crate::model_policy::ModelPolicyService::new(database.clone())
                        .set_profile_preference(&args.profile_id, args.model_id.as_deref(), &actor)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!("Preferred model updated for {}.", args.profile_id);
                }
            }
        }
        crate::cli::UsersCommand::Defaults(command) => {
            use crate::cli::UsersDefaultsCommand as Defaults;
            let service = crate::model_policy::ModelPolicyService::new(database.clone());
            match command {
                Defaults::Show => {
                    let default_id = service
                        .default_member_profile()
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    if let Some(default_id) = default_id {
                        let profiles = service
                            .list_profiles()
                            .await
                            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                        if let Some(profile) =
                            profiles.iter().find(|profile| profile.id == default_id)
                        {
                            println!("default_member_profile: {} ({})", profile.id, profile.name);
                            println!("new members only: true");
                            println!("existing assignments changed: false");
                            let rate = |value: Option<u32>| {
                                value
                                    .map_or_else(|| "inherit".to_owned(), |value| value.to_string())
                            };
                            println!(
                                "rate ceilings: concurrent {}, requests/minute {}, tokens/second {} (source: profile)",
                                rate(profile.rate_tier.max_concurrent),
                                rate(profile.rate_tier.max_requests_per_minute),
                                rate(profile.rate_tier.max_tokens_per_second),
                            );
                        } else {
                            return Err(command_error(
                                EXIT_VALIDATION,
                                "default member profile is missing",
                            ));
                        }
                    } else {
                        println!("default_member_profile: none");
                        println!(
                            "new members remain deny-by-default unless a profile is selected explicitly."
                        );
                    }
                    println!(
                        "default budget template: none; user and instance budget rules are unchanged."
                    );
                }
                Defaults::Set(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    service
                        .set_default_member_profile(Some(&args.profile_id), &actor)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!(
                        "Default member profile set to {}; it applies to new members only.",
                        args.profile_id
                    );
                    println!("Existing assignments and all budget rules are unchanged.");
                }
                Defaults::Clear(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    service
                        .set_default_member_profile(None, &actor)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!(
                        "Default member profile cleared; future members without an explicit profile remain deny-by-default."
                    );
                    println!("Existing assignments and all budget rules are unchanged.");
                }
            }
        }
        crate::cli::UsersCommand::Upstream(command) => {
            use crate::cli::UsersUpstreamCommand as Upstream;
            use crate::personal_upstream::GrantEffect;
            let effect_of = |value: &str| match value {
                "allow" => Ok(GrantEffect::Allow),
                "deny" => Ok(GrantEffect::Deny),
                "inherit" => Ok(GrantEffect::Inherit),
                _ => Err(command_error(EXIT_VALIDATION, "invalid upstream grant")),
            };
            match command {
                Upstream::Default(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    crate::personal_upstream::set_instance_grant(
                        &database,
                        &actor,
                        effect_of(&args.effect)?,
                    )
                    .await
                    .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!("Personal upstream self-service default is {}.", args.effect);
                }
                Upstream::Grant(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    let user = crate::identity::get_user_by_name(&database, &args.username)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?
                        .ok_or_else(|| command_error(EXIT_VALIDATION, "user was not found"))?;
                    crate::personal_upstream::set_user_grant(
                        &database,
                        &actor,
                        &user.id,
                        effect_of(&args.effect)?,
                    )
                    .await
                    .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!(
                        "Personal upstream self-service for {} is {}.",
                        user.username, args.effect
                    );
                }
                Upstream::Add(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    let user = crate::identity::get_user_by_name(&database, &args.username)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?
                        .ok_or_else(|| command_error(EXIT_VALIDATION, "user was not found"))?;
                    let secret = read_user_password(
                        args.secret_stdin,
                        false,
                        "Upstream API key",
                        "--secret-stdin",
                    )?;
                    let env_path = crate::personal_upstream::personal_env_path(path);
                    crate::personal_upstream::add_personal_account(
                        &database,
                        crate::personal_upstream::PersonalAccountWrite {
                            actor_id: &actor,
                            user_id: &user.id,
                            provider_id: &args.provider,
                            account_name: &args.name,
                            secret: &secret,
                            config_path: path,
                            env_path: &env_path,
                            cluster_mode,
                            require_self_service: false,
                        },
                    )
                    .await
                    .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!(
                        "Personal upstream account {} on {} is available only to {}.",
                        args.name, args.provider, user.username
                    );
                }
                Upstream::List(args) => {
                    let user_id = if let Some(username) = args.username.as_deref() {
                        Some(
                            crate::identity::get_user_by_name(&database, username)
                                .await
                                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?
                                .ok_or_else(|| {
                                    command_error(EXIT_VALIDATION, "user was not found")
                                })?
                                .id,
                        )
                    } else {
                        None
                    };
                    let bindings =
                        crate::personal_upstream::list_bindings(&database, user_id.as_deref())
                            .await
                            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    if bindings.is_empty() {
                        println!("No personal upstream accounts.");
                    }
                    for binding in bindings {
                        println!(
                            "{} {} {} {} {}",
                            binding.user_id,
                            binding.provider_id,
                            binding.account_name,
                            binding.state,
                            binding.env_var
                        );
                    }
                }
                Upstream::Remove(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    let user = crate::identity::get_user_by_name(&database, &args.username)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?
                        .ok_or_else(|| command_error(EXIT_VALIDATION, "user was not found"))?;
                    let env_path = crate::personal_upstream::personal_env_path(path);
                    crate::personal_upstream::remove_personal_account(
                        &database,
                        crate::personal_upstream::PersonalAccountWrite {
                            actor_id: &actor,
                            user_id: &user.id,
                            provider_id: &args.provider,
                            account_name: &args.name,
                            secret: "",
                            config_path: path,
                            env_path: &env_path,
                            cluster_mode,
                            require_self_service: false,
                        },
                    )
                    .await
                    .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!(
                        "Personal upstream account {} on {} was removed for {}.",
                        args.name, args.provider, user.username
                    );
                }
            }
        }
        crate::cli::UsersCommand::Plan(command) => {
            use crate::cli::UsersPlanCommand as Plan;
            let service = crate::commercial_plan::CommercialPlanService::new(database.clone());
            match command {
                Plan::Create(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    let definition = plan_definition(&args)?;
                    service
                        .create(&actor, &definition)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!("Plan {} created.", args.plan_id);
                }
                Plan::Update(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    let definition = plan_definition(&args)?;
                    service
                        .update(&actor, &args.plan_id, &definition)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!("Plan {} updated.", args.plan_id);
                }
                Plan::List => {
                    let plans = service
                        .list()
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    if plans.is_empty() {
                        println!("No plans are defined.");
                    }
                    for plan in plans {
                        println!(
                            "{}  {}  price={} microdollars  grant={} microdollars  multiplier={}  interval={}  profile={}",
                            plan.id,
                            plan.name,
                            plan.price_microdollars,
                            plan.grant_microdollars,
                            plan.grant_multiplier_bps
                                .map_or_else(|| "-".to_owned(), |bps| format!("{bps} bps")),
                            plan.interval,
                            plan.policy_profile_id.as_deref().unwrap_or("-"),
                        );
                    }
                }
                Plan::Show(args) => {
                    let detail = service
                        .show(&args.plan_id)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!("Plan {}", detail.plan.id);
                    println!("  name: {}", detail.plan.name);
                    println!("  description: {}", detail.plan.description);
                    println!(
                        "  price: {} microdollars (display metadata, not an invoice)",
                        detail.plan.price_microdollars
                    );
                    println!("  grant: {} microdollars", detail.plan.grant_microdollars);
                    println!(
                        "  grant multiplier: {}",
                        detail
                            .plan
                            .grant_multiplier_bps
                            .map_or_else(|| "-".to_owned(), |bps| format!("{bps} bps"))
                    );
                    println!("  interval: {}", detail.plan.interval);
                    println!(
                        "  profile: {}",
                        detail.plan.policy_profile_id.as_deref().unwrap_or("-")
                    );
                    for limit in &detail.limits {
                        println!(
                            "  limit: model={} window={} requests={} tokens={} microdollars={} concurrent={} enforcement={}",
                            limit.model_id.as_deref().unwrap_or("(all models)"),
                            limit.window.as_str(),
                            limit
                                .max_requests
                                .map_or_else(|| "-".to_owned(), |v| v.to_string()),
                            limit
                                .max_tokens
                                .map_or_else(|| "-".to_owned(), |v| v.to_string()),
                            limit
                                .max_microdollars
                                .map_or_else(|| "-".to_owned(), |v| v.to_string()),
                            limit
                                .max_concurrent
                                .map_or_else(|| "-".to_owned(), |v| v.to_string()),
                            limit.enforcement.as_str(),
                        );
                    }
                }
                Plan::Assign(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    let user = plan_user(&database, &args.username).await?;
                    service
                        .assign(&actor, &user, &args.plan_id, args.expected_version)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!("Plan {} assigned to {}.", args.plan_id, args.username);
                }
                Plan::Unassign(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    let user = plan_user(&database, &args.username).await?;
                    service
                        .unassign(&actor, &user)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!("Plan cleared for {}.", args.username);
                }
                Plan::Remove(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    service
                        .remove(&actor, &args.plan_id)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!("Plan {} removed.", args.plan_id);
                }
            }
        }
        crate::cli::UsersCommand::Budget(command) => {
            use crate::cli::UsersBudgetCommand as Budget;
            match command {
                Budget::Set(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    let users = crate::identity::list_users(&database)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    let user = users
                        .iter()
                        .find(|user| user.username.eq_ignore_ascii_case(&args.username))
                        .ok_or_else(|| command_error(EXIT_VALIDATION, "user was not found"))?;
                    let window = crate::user_budget::BudgetWindow::parse(&args.window)
                        .ok_or_else(|| command_error(EXIT_VALIDATION, "invalid budget window"))?;
                    let enforcement = match args.enforcement.as_str() {
                        "hard" => crate::user_budget::BudgetEnforcement::Hard,
                        "estimated" => crate::user_budget::BudgetEnforcement::Estimated,
                        _ => {
                            return Err(command_error(
                                EXIT_VALIDATION,
                                "invalid budget enforcement",
                            ));
                        }
                    };
                    crate::user_budget::UserBudgetService::new(database.clone())
                        .set_rule(
                            &actor,
                            &user.id,
                            args.model_id.as_deref(),
                            window,
                            crate::user_budget::BudgetLimits {
                                requests: args.max_requests,
                                tokens: args.max_tokens,
                                microdollars: args.max_microdollars,
                                concurrent: args.max_concurrent,
                                enforcement,
                            },
                        )
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!(
                        "Budget rule for {} saved ({}).",
                        user.username,
                        enforcement.as_str()
                    );
                }
                Budget::Remove(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    let users = crate::identity::list_users(&database)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    let user = users
                        .iter()
                        .find(|user| user.username.eq_ignore_ascii_case(&args.username))
                        .ok_or_else(|| command_error(EXIT_VALIDATION, "user was not found"))?;
                    let window = crate::user_budget::BudgetWindow::parse(&args.window)
                        .ok_or_else(|| command_error(EXIT_VALIDATION, "invalid budget window"))?;
                    let removed = crate::user_budget::UserBudgetService::new(database.clone())
                        .remove_rule(&actor, &user.id, args.model_id.as_deref(), window)
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!(
                        "Budget rule for {} {}.",
                        user.username,
                        if removed { "removed" } else { "was absent" }
                    );
                }
            }
        }
        crate::cli::UsersCommand::GlobalBudget(command) => {
            use crate::cli::UsersGlobalBudgetCommand as GlobalBudget;
            let window_of = |window: &str| {
                crate::user_budget::BudgetWindow::parse(window)
                    .ok_or_else(|| command_error(EXIT_VALIDATION, "invalid budget window"))
            };
            let enforcement_of = |enforcement: &str| match enforcement {
                "hard" => Ok(crate::user_budget::BudgetEnforcement::Hard),
                "estimated" => Ok(crate::user_budget::BudgetEnforcement::Estimated),
                _ => Err(command_error(EXIT_VALIDATION, "invalid budget enforcement")),
            };
            match command {
                GlobalBudget::Set(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    let window = window_of(args.window.as_str())?;
                    let enforcement = enforcement_of(args.enforcement.as_str())?;
                    crate::instance_budget::InstanceBudgetService::new(database.clone())
                        .set_rule(
                            &actor,
                            args.model_id.as_deref(),
                            window,
                            crate::user_budget::BudgetLimits {
                                requests: args.max_requests,
                                tokens: args.max_tokens,
                                microdollars: args.max_microdollars,
                                concurrent: args.max_concurrent,
                                enforcement,
                            },
                        )
                        .await
                        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!("Instance budget ceiling saved ({}).", enforcement.as_str());
                }
                GlobalBudget::Remove(args) => {
                    let actor = policy_actor_id(&database, &args.actor).await?;
                    let window = window_of(args.window.as_str())?;
                    let removed =
                        crate::instance_budget::InstanceBudgetService::new(database.clone())
                            .remove_rule(&actor, args.model_id.as_deref(), window)
                            .await
                            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
                    println!(
                        "Instance budget ceiling {}.",
                        if removed { "removed" } else { "was absent" }
                    );
                }
            }
        }
    }
    database
        .close()
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    Ok(())
}

async fn policy_actor_id(
    database: &crate::db::Database,
    username: &str,
) -> Result<String, BootstrapError> {
    let users = crate::identity::list_users(database)
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    users
        .into_iter()
        .find(|user| {
            user.username.eq_ignore_ascii_case(username)
                && user.role == "admin"
                && user.state == "active"
        })
        .map(|user| user.id)
        .ok_or_else(|| command_error(EXIT_VALIDATION, "active administrator was not found"))
}

fn read_user_password(
    from_stdin: bool,
    confirm: bool,
    prompt: &str,
    stdin_flag: &str,
) -> Result<String, BootstrapError> {
    let password = if from_stdin {
        let mut value = String::new();
        io::stdin()
            .lock()
            .take(1026)
            .read_line(&mut value)
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        value.trim_end_matches(['\r', '\n']).to_owned()
    } else {
        if !io::stdin().is_terminal() {
            return Err(command_error(
                EXIT_VALIDATION,
                format!("secret input requires a TTY or {stdin_flag}"),
            ));
        }
        let first = rpassword::prompt_password(format!("{prompt}: "))
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        if confirm {
            let confirm_prompt = format!("Confirm {}: ", prompt.to_lowercase());
            let second = rpassword::prompt_password(confirm_prompt)
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            if first != second {
                return Err(command_error(EXIT_VALIDATION, "passwords do not match"));
            }
        }
        first
    };
    Ok(password)
}

fn warn_managed_config_hygiene(config: &config::Config, config_path: Option<&Path>) {
    if config.resolved_server_api_key_near(config_path).is_some() || config.dashboard.public {
        eprintln!(
            "Managed access is active and the legacy shared key is rejected. For configuration hygiene, remove server.api_key/api_key_env and set dashboard.public = false."
        );
    }
}

fn print_one_time_secret(secret: &str, explicitly_allowed: bool) {
    if io::stdout().is_terminal() || explicitly_allowed {
        println!("Save this personal API credential; it is shown once:\n{secret}");
    } else {
        println!(
            "Credential plaintext withheld because stdout is not a TTY. Reissue with `eggpool users token USER --show-secret` on a secure console."
        );
    }
}

async fn accounts(path: &Path, command: crate::cli::AccountsCommand) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    match command {
        crate::cli::AccountsCommand::List => {
            print_accounts_human(
                &crate::operations::operator::account_list_near(&config, Some(path)),
                false,
            );
        }
        crate::cli::AccountsCommand::Status => {
            print_accounts_human(
                &crate::operations::operator::account_status_near(&config, Some(path)),
                true,
            );
        }
        crate::cli::AccountsCommand::Explain(args) => {
            let model = args
                .model
                .as_deref()
                .ok_or_else(|| command_error(EXIT_VALIDATION, "the --model option is required"))?;
            let database = open_operational_database(&config, path, false).await?;
            let result = crate::operations::operator::explain_accounts_near(
                &config,
                Some(path),
                &database,
                model,
                args.provider.as_deref(),
                args.protocol.as_deref(),
                args.scores,
                args.gates,
            )
            .await
            .map_err(|error| command_error(EXIT_VALIDATION, error));
            let close = database.close().await;
            let value = result;
            close.map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            let value = value?;
            print_account_explain_human(&value);
        }
    }
    Ok(())
}

fn print_accounts_human(rows: &[Value], status: bool) {
    if rows.is_empty() {
        println!(
            "{}",
            if status {
                "No provider accounts configured."
            } else {
                "No configured accounts. Run `eggpool connect` to add one."
            }
        );
        return;
    }
    if !status {
        println!("Configured accounts:");
        for row in rows {
            println!(
                "  {}/{}",
                row["provider"].as_str().unwrap_or_default(),
                row["name"].as_str().unwrap_or_default()
            );
        }
        println!("\nTotal: {} accounts", rows.len());
        return;
    }
    for row in rows {
        println!(
            "  {}: provider={}, priority={}, enabled={}, weight={}, api_key_env={} (set={})",
            row["name"].as_str().unwrap_or_default(),
            row["provider"].as_str().unwrap_or_default(),
            row["routing_priority"].as_i64().unwrap_or_default(),
            row["enabled"].as_bool().unwrap_or(false),
            row["weight"].as_f64().unwrap_or_default(),
            row["api_key_env"].as_str().unwrap_or_default(),
            if row["credential_configured"].as_bool().unwrap_or(false) {
                "yes"
            } else {
                "no"
            }
        );
    }
    println!("\nTotal accounts: {}", rows.len());
}

fn print_account_explain_human(value: &Value) {
    println!(
        "Account eligibility for model {:?}:",
        value["model_id"].as_str().unwrap_or_default()
    );
    let Some(accounts) = value["accounts"].as_array() else {
        return;
    };
    println!("  Account                 Eligible  Reason");
    println!("  ----------------------  --------  ------------------------------");
    for account in accounts {
        println!(
            "  {:<22}  {:<8}  {}",
            account["name"].as_str().unwrap_or_default(),
            if account["eligible"].as_bool().unwrap_or(false) {
                "yes"
            } else {
                "no"
            },
            account["reason_code"].as_str().unwrap_or_default()
        );
        if let Some(gates) = account["gates"].as_object() {
            let rendered = gates
                .iter()
                .map(|(key, value)| format!("{key}={}", value))
                .collect::<Vec<_>>()
                .join(", ");
            println!("    gates: {rendered}");
        }
    }
    if let Some(candidates) = value["candidates"].as_array() {
        for candidate in candidates {
            if let Some(score) = candidate.get("score") {
                println!(
                    "    score {}: {}",
                    candidate["account_name"].as_str().unwrap_or_default(),
                    score
                );
            }
        }
    }
}

async fn models_refresh(path: &Path) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    let database = open_operational_database(&config, path, false).await?;
    let result = crate::operations::operator::refresh_catalog(&config, path, &database)
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error));
    let close = database.close().await;
    let summary = result;
    close.map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let summary = summary?;
    println!(
        "Refreshed catalog: {} models found ({} new, {} withdrawn; accounts: {} succeeded, {} failed, {} skipped)",
        summary.model_count,
        summary.new_model_count,
        summary.withdrawn_model_count,
        summary.successful_accounts,
        summary.failed_accounts,
        summary.skipped_accounts
    );
    Ok(())
}

/// Read the declared public model offering and its published set.
///
/// The command is read-only: it names the declaration, the published set, and
/// the declared models this instance cannot currently serve. The published
/// set comes from the routing owner's own servable projection, read from the
/// durable catalog and policy, so the command and the public pages agree.
async fn models_offering(path: &Path, json: bool) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    let database = open_operational_database(&config, path, false).await?;
    let result = offering_listing(&config, &database).await;
    let close = database.close().await;
    let listing = result.map_err(|error| command_error(EXIT_VALIDATION, error))?;
    close.map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&listing).unwrap_or_else(|_| "{}".to_owned())
        );
    } else {
        print_offering_human(&listing);
    }
    Ok(())
}

/// The read-only offering listing, as one secret-free JSON object.
async fn offering_listing(
    config: &config::Config,
    database: &crate::db::Database,
) -> Result<Value, String> {
    let known_providers: std::collections::BTreeSet<String> =
        config.providers.keys().cloned().collect();
    let policy = crate::routing_policy::RoutingPolicyService::new(database.clone())
        .snapshot()
        .await
        .map_err(|error| error.to_string())?;
    let pairs = crate::db::CatalogRepository::new(database)
        .list_provider_models()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|row| (row.model_id, row.provider_id))
        .collect::<Vec<_>>();
    let servable =
        crate::coordinator::servable_model_ids_from_pairs(&policy, &known_providers, &pairs, None);
    let offering = crate::public_offering::read_published(database, &servable)
        .await
        .map_err(|error| error.to_string())?;
    Ok(serde_json::json!({
        "declared": offering.declared_model_ids,
        "published": offering.published_model_ids,
        "disagreements": offering.disagreements,
        "declared_count": offering.declared_model_ids.len(),
        "published_count": offering.published_model_ids.len(),
        "disagreement_count": offering.disagreements.len(),
        "limit": crate::public_offering::PUBLIC_OFFERING_MODEL_LIMIT,
    }))
}

/// The human-readable shape of the offering listing.
fn print_offering_human(value: &Value) {
    let declared = value["declared"].as_array().cloned().unwrap_or_default();
    let published = value["published"].as_array().cloned().unwrap_or_default();
    let disagreements = value["disagreements"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if declared.is_empty() {
        println!("No model is declared. The public site publishes no model.");
        return;
    }
    println!("Declared models ({}):", declared.len());
    for (index, model_id) in declared.iter().enumerate() {
        let model_id = model_id.as_str().unwrap_or_default();
        let state = if published.iter().any(|row| row.as_str() == Some(model_id)) {
            "published"
        } else {
            "not currently served"
        };
        println!("  {:>3}. {}  ({state})", index + 1, model_id);
    }
    println!(
        "\nPublished: {} of {} declared. Disagreements: {}.",
        value["published_count"].as_u64().unwrap_or_default(),
        value["declared_count"].as_u64().unwrap_or_default(),
        value["disagreement_count"].as_u64().unwrap_or_default(),
    );
    for model_id in &disagreements {
        println!(
            "  declared but not served: {}",
            model_id.as_str().unwrap_or_default()
        );
    }
}

const MODEL_INFO_CLI_ACTOR: &str = "local-cli";

async fn modelinfo(
    path: &Path,
    command: crate::cli::ModelInfoCommand,
) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    if let crate::cli::ModelInfoCommand::List {
        status: Some(status),
    } = &command
    {
        crate::operations::operator::validate_model_info_status(status)
            .map_err(|error| command_error(EXIT_VALIDATION, error))?;
    }
    let json_output = match &command {
        crate::cli::ModelInfoCommand::Benchmark(args) => match &args.command {
            crate::cli::ModelInfoBenchmarkCommand::Set { json, .. }
            | crate::cli::ModelInfoBenchmarkCommand::Clear { json, .. } => *json,
        },
        crate::cli::ModelInfoCommand::Fact(args) => match &args.command {
            crate::cli::ModelInfoFactCommand::Set { json, .. } => *json,
        },
        crate::cli::ModelInfoCommand::HideBenchmarks { json, .. } => *json,
        _ => false,
    };
    let database = open_operational_database(&config, path, false).await?;
    let result: Result<(&str, Value), String> = async {
        match command {
        crate::cli::ModelInfoCommand::Aliases { model_id, source } => {
            crate::operations::operator::list_aliases(&database, &model_id, source.as_deref())
                .await
                .map(|rows| ("aliases", Value::Array(rows)))
                .map_err(|error| error.to_string())
        }
        crate::cli::ModelInfoCommand::List { status } => {
            crate::operations::operator::list_model_info(&database, status.as_deref())
                .await
                .map(|rows| ("model_info", Value::Array(rows)))
                .map_err(|error| error.to_string())
        }
        crate::cli::ModelInfoCommand::Show { model_id } => {
            crate::operations::operator::show_model_info(&database, &model_id)
                .await
                .map(|row| ("model_info", row.unwrap_or(Value::Null)))
                .map_err(|error| error.to_string())
        }
        crate::cli::ModelInfoCommand::Refresh {
            provider_catalog_only,
        } => {
            let catalog = crate::operations::operator::refresh_catalog(&config, path, &database)
                .await
                ?;
            let (created, updated, aliases) = if provider_catalog_only {
                (0, 0, 0)
            } else {
                let (created, updated) = crate::operations::operator::
                    refresh_model_info_from_catalog(&config, &database)
                        .await
                        .map_err(|error| error.to_string())?;
                let aliases = crate::operations::operator::seed_configured_aliases(
                    &config, &database,
                )
                .await
                .map_err(|error| error.to_string())?;
                (created, updated, aliases)
            };
            Ok((
                "refresh",
                json!({"catalog": catalog, "canonical_created": created, "canonical_updated": updated, "aliases": aliases}),
            ))
        }
        crate::cli::ModelInfoCommand::Repair { limit } => {
            let (scanned, upgraded, skipped, errors) =
                crate::operations::operator::repair_model_info(&database, limit.unwrap_or(200))
                    .await
                    .map_err(|error| error.to_string())?;
            Ok((
                "repair",
                json!({"scanned": scanned, "upgraded": upgraded, "skipped": skipped, "errors": errors}),
            ))
        }
        crate::cli::ModelInfoCommand::Benchmark(args) => match args.command {
            crate::cli::ModelInfoBenchmarkCommand::Set {
                model_id,
                name,
                score,
                source,
                observed_at,
                ..
            } => {
                crate::operations::model_info_facts::set_benchmark(
                    &database,
                    MODEL_INFO_CLI_ACTOR,
                    &model_id,
                    crate::operations::model_info_facts::BenchmarkInput {
                        name,
                        score,
                        source,
                        observed_at,
                    },
                )
                .await
                .map_err(|error| error.to_string())?;
                Ok((
                    "benchmark-set",
                    modelinfo_benchmark_set_result(&model_id),
                ))
            }
            crate::cli::ModelInfoBenchmarkCommand::Clear {
                model_id,
                name,
                source,
                ..
            } => {
                let removed = crate::operations::model_info_facts::clear_benchmarks(
                    &database,
                    MODEL_INFO_CLI_ACTOR,
                    &model_id,
                    name.as_deref(),
                    source.as_deref(),
                )
                .await
                .map_err(|error| error.to_string())?;
                Ok((
                    "benchmark-clear",
                    modelinfo_benchmark_clear_result(&model_id, removed),
                ))
            }
        },
        crate::cli::ModelInfoCommand::Fact(args) => match args.command {
            crate::cli::ModelInfoFactCommand::Set {
                model_id,
                family,
                license,
                display_name,
                operator_note,
                ..
            } => {
                let mut fields = Vec::new();
                if family.is_some() { fields.push("family"); }
                if license.is_some() { fields.push("license"); }
                if display_name.is_some() { fields.push("display_name"); }
                if operator_note.is_some() { fields.push("operator_note"); }
                crate::operations::model_info_facts::set_facts(
                    &database,
                    MODEL_INFO_CLI_ACTOR,
                    &model_id,
                    &crate::operations::model_info_facts::ModelFactsUpdate {
                        family,
                        license,
                        display_name,
                        operator_note,
                        ..Default::default()
                    },
                )
                .await
                .map_err(|error| error.to_string())?;
                Ok((
                    "fact-set",
                    modelinfo_fact_set_result(&model_id, &fields),
                ))
            }
        },
        crate::cli::ModelInfoCommand::HideBenchmarks { model_id, hidden, .. } => {
            crate::operations::model_info_facts::set_hide_benchmark_sources(
                &database,
                MODEL_INFO_CLI_ACTOR,
                &model_id,
                hidden,
            )
            .await
            .map_err(|error| error.to_string())?;
            Ok((
                "hide-benchmarks",
                modelinfo_benchmarks_hidden_result(&model_id, hidden),
            ))
        }
        }
    }
    .await;
    let close = database.close().await;
    let result = result;
    close.map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let (kind, value) = result.map_err(|error| command_error(EXIT_VALIDATION, error))?;
    if json_output {
        println!(
            "{}",
            serde_json::to_string_pretty(&value)
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?
        );
    } else if kind == "aliases" && value.as_array().is_some_and(Vec::is_empty) {
        return Err(command_error(EXIT_VALIDATION, "no aliases found"));
    } else if kind == "model_info" && value.as_array().is_some_and(Vec::is_empty) {
        println!("No model-info rows found.");
    } else if kind == "model_info" && value.is_null() {
        return Err(command_error(EXIT_VALIDATION, "model-info row not found"));
    } else {
        print_modelinfo_human(kind, &value);
    }
    Ok(())
}

fn modelinfo_benchmark_set_result(model_id: &str) -> Value {
    json!({"ok":true,"action":"benchmark.set","model_id":model_id})
}

fn modelinfo_benchmark_clear_result(model_id: &str, removed: usize) -> Value {
    json!({"ok":true,"action":"benchmark.clear","model_id":model_id,"removed":removed})
}

fn modelinfo_fact_set_result(model_id: &str, fields: &[&str]) -> Value {
    json!({"ok":true,"action":"fact.set","model_id":model_id,"fields":fields})
}

fn modelinfo_benchmarks_hidden_result(model_id: &str, hidden: bool) -> Value {
    json!({"ok":true,"action":"hide-benchmarks","model_id":model_id,"hidden":hidden})
}

fn modelinfo_mutation_human(kind: &str, value: &Value) -> String {
    let model_id = value["model_id"].as_str().unwrap_or_default();
    match kind {
        "benchmark-set" => format!("Benchmark observation saved for model {model_id}."),
        "benchmark-clear" => format!(
            "Removed {} benchmark observation(s) from model {model_id}.",
            value["removed"].as_u64().unwrap_or_default()
        ),
        "fact-set" => format!("Operator-supplied model facts updated for {model_id}."),
        "hide-benchmarks" => {
            let visibility = if value["hidden"].as_bool().unwrap_or(false) {
                "hidden"
            } else {
                "visible"
            };
            format!("Benchmark sources are {visibility} for model {model_id}.")
        }
        _ => String::new(),
    }
}

fn print_modelinfo_human(kind: &str, value: &Value) {
    match kind {
        "aliases" => {
            println!("Aliases:");
            if let Some(rows) = value.as_array() {
                for row in rows {
                    println!(
                        "  {}  {}  provider={} active={} confidence={}",
                        row["source"].as_str().unwrap_or_default(),
                        row["alias"].as_str().unwrap_or_default(),
                        row["provider_id"].as_str().unwrap_or("—"),
                        row["active"].as_bool().unwrap_or(false),
                        row["confidence"]
                    );
                }
            }
        }
        "model_info" if value.is_array() => {
            println!(
                "Model ID                                             Status           Sparse  Summary"
            );
            println!("{}", "-".repeat(110));
            if let Some(rows) = value.as_array() {
                for row in rows {
                    println!(
                        "{:<50} {:<16} {:<7} {}",
                        row["model_id"].as_str().unwrap_or_default(),
                        row["status"].as_str().unwrap_or_default(),
                        if row["sparse"].as_bool().unwrap_or(false) {
                            "yes"
                        } else {
                            "no"
                        },
                        row["summary"].as_str().unwrap_or_default()
                    );
                }
                println!("\nTotal: {}", rows.len());
            }
        }
        "model_info" if value.is_object() => {
            println!("Model: {}", value["model_id"].as_str().unwrap_or_default());
            println!("Status: {}", value["status"].as_str().unwrap_or_default());
            println!("Sparse: {}", value["sparse"].as_bool().unwrap_or(false));
            if let Some(summary) = value["summary"].as_str() {
                println!("Summary: {summary}");
            }
            println!("Detail: {}", value["detail"]);
            println!("Provenance: {}", value["provenance"]);
            if value["conflicts"]
                .as_object()
                .is_some_and(|object| !object.is_empty())
            {
                println!("Conflicts: {}", value["conflicts"]);
            }
            println!("First seen: {}", value["first_seen_at"]);
            println!("Last seen: {}", value["last_seen_at"]);
        }
        "refresh" => {
            println!("Refreshing provider catalog observations...");
            println!("  Catalog: {}", value["catalog"]);
            println!("  Canonical created: {}", value["canonical_created"]);
            println!("  Canonical updated: {}", value["canonical_updated"]);
            println!("  Aliases created: {}", value["aliases"]);
            println!("Done.");
        }
        "repair" => {
            println!("Running legacy detail backfill...");
            println!("  Scanned: {}", value["scanned"]);
            println!("  Upgraded: {}", value["upgraded"]);
            println!("  Skipped: {}", value["skipped"]);
            println!("  Errors: {}", value["errors"]);
            println!("Done.");
        }
        "benchmark-set" | "benchmark-clear" | "fact-set" | "hide-benchmarks" => {
            println!("{}", modelinfo_mutation_human(kind, value));
        }
        _ => println!("{value}"),
    }
}

async fn stats(path: &Path, command: crate::cli::StatsCommand) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    let database = open_operational_database(&config, path, false).await?;
    let json_output = match &command {
        crate::cli::StatsCommand::Transcoding(args) => args.json,
        crate::cli::StatsCommand::ExplainDashboard(args) => args.json,
        crate::cli::StatsCommand::RecomputeCosts(_) | crate::cli::StatsCommand::RepairCosts(_) => {
            false
        }
    };
    let apply = match &command {
        crate::cli::StatsCommand::RecomputeCosts(args) => args.apply,
        crate::cli::StatsCommand::RepairCosts(args) => args.apply,
        crate::cli::StatsCommand::Transcoding(_)
        | crate::cli::StatsCommand::ExplainDashboard(_) => false,
    };
    let result: Result<(&str, Value), String> = match command {
        crate::cli::StatsCommand::Transcoding(args) => {
            let period = args.period.unwrap_or_else(|| "24h".into());
            crate::operations::operator::transcoding_stats(
                &database,
                &period,
            )
            .await
            .map(|value| {
                let mut object = value.as_object().cloned().unwrap_or_default();
                object.insert("period".into(), Value::String(period));
                ("transcoding", Value::Object(object))
            })
            .map_err(|error| error.to_string())
        }
        crate::cli::StatsCommand::ExplainDashboard(args) => {
            let period = args.period.as_deref().unwrap_or("24h").to_owned();
            let bucket = args.bucket.as_deref().unwrap_or("hour").to_owned();
            let group_by = args
                .group_by
                .as_deref()
                .unwrap_or("provider_model")
                .to_owned();
            crate::operations::operator::explain_dashboard(
                &database,
                &period,
                &bucket,
                &group_by,
            )
            .await
            .map(|rows| ("explain-dashboard", json!({"period": period, "bucket": bucket, "group_by": group_by, "queries": rows})))
            .map_err(|error| error.to_string())
        }
        crate::cli::StatsCommand::RecomputeCosts(args) => crate::operations::operator::recompute_costs(
            &database,
            args.limit,
            args.apply,
        )
        .await
        .map(|summary| ("recompute-costs", json!({"scanned": summary.scanned, "updated": summary.updated, "skipped": summary.skipped, "skipped_no_snapshot": summary.skipped_no_snapshot, "skipped_missing_tokens": summary.skipped_missing_tokens, "old_total": summary.old_total, "new_total": summary.new_total, "pre_change_inclusive_rows": summary.pre_change_inclusive_rows, "canonical_uncached_input_rows": summary.canonical_uncached_input_rows, "input_convention_boundary": summary.input_convention_boundary, "changes": summary.changes})))
        .map_err(|error| error.to_string()),
        crate::cli::StatsCommand::RepairCosts(args) => crate::operations::operator::repair_costs(
            &database,
            args.provider.as_deref(),
            args.since.as_deref(),
            args.limit,
            args.apply,
        )
        .await
        .map(|summary| ("repair-costs", json!({"scanned": summary.scanned, "suspicious": summary.suspicious, "repaired": summary.repaired, "skipped_provider_reported": summary.skipped_provider_reported, "unchanged": summary.unchanged, "old_total": summary.old_total, "proposed_total": summary.proposed_total, "changes": summary.changes, "breakdown": summary.breakdown})))
        .map_err(|error| error.to_string()),
    };
    let close = database.close().await;
    let result = result;
    close.map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let (kind, value) = result.map_err(|error| command_error(EXIT_VALIDATION, error))?;
    if json_output {
        println!(
            "{}",
            serde_json::to_string_pretty(&value)
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?
        );
    } else {
        print_stats_human(kind, &value, apply);
    }
    Ok(())
}

fn print_stats_human(kind: &str, value: &Value, apply: bool) {
    match kind {
        "transcoding" => {
            println!("Period: {}", value["period"].as_str().unwrap_or("24h"));
            println!("Total requests: {}", value["total"].as_i64().unwrap_or(0));
            println!(
                "Native (no transcoding): {}",
                value["native_count"].as_i64().unwrap_or(0)
            );
            println!(
                "Transcoded: {}",
                value["transcoded_count"].as_i64().unwrap_or(0)
            );
            if let Some(directions) = value["per_direction"].as_object()
                && !directions.is_empty()
            {
                println!("\nDirection                         Count");
                println!("-------------------------------- ------");
                for (direction, count) in directions {
                    println!("{direction:<32} {:>6}", count.as_i64().unwrap_or_default());
                }
            }
        }
        "explain-dashboard" => {
            println!(
                "Period: {}  Bucket: {}  Group-by: {}",
                value["period"].as_str().unwrap_or("24h"),
                value["bucket"].as_str().unwrap_or("hour"),
                value["group_by"].as_str().unwrap_or("provider_model")
            );
            println!("{}", "─".repeat(70));
            if let Some(queries) = value["queries"].as_array() {
                for query in queries {
                    println!("{}:", query["name"].as_str().unwrap_or("query"));
                    if let Some(plan) = query["plan"].as_array() {
                        for line in plan.iter().filter_map(Value::as_str) {
                            println!("  {line}");
                        }
                    }
                    println!();
                }
            }
        }
        "recompute-costs" => {
            println!(
                "{}: scanned {} rows, updated {}, skipped {}",
                if apply { "APPLY" } else { "DRY-RUN" },
                value["scanned"].as_u64().unwrap_or_default(),
                value["updated"].as_u64().unwrap_or_default(),
                value["skipped"].as_u64().unwrap_or_default()
            );
            println!(
                "input convention: {} row(s) priced under the earlier OpenAI-family or Gemini convention, {} row(s) priced under the canonical uncached-input convention",
                value["pre_change_inclusive_rows"]
                    .as_u64()
                    .unwrap_or_default(),
                value["canonical_uncached_input_rows"]
                    .as_u64()
                    .unwrap_or_default()
            );
            println!(
                "boundary: {}",
                value["input_convention_boundary"]
                    .as_str()
                    .unwrap_or_default()
            );
            print_cost_changes(value);
        }
        "repair-costs" => {
            println!(
                "{}: scanned {} rows, flagged {} suspicious, repaired {}, skipped {} provider-reported, unchanged {}",
                if apply { "APPLY" } else { "DRY-RUN" },
                value["scanned"].as_u64().unwrap_or_default(),
                value["suspicious"].as_u64().unwrap_or_default(),
                value["repaired"].as_u64().unwrap_or_default(),
                value["skipped_provider_reported"]
                    .as_u64()
                    .unwrap_or_default(),
                value["unchanged"].as_u64().unwrap_or_default()
            );
            println!(
                "old total {} μ$  proposed total {} μ$",
                value["old_total"].as_i64().unwrap_or_default(),
                value["proposed_total"].as_i64().unwrap_or_default()
            );
            print_cost_changes(value);
        }
        _ => println!("{}", value),
    }
}

fn print_cost_changes(value: &Value) {
    if let Some(changes) = value["changes"].as_array() {
        for change in changes {
            println!(
                "  {} / {}: {} → {}",
                change["model_id"].as_str().unwrap_or_default(),
                change["provider_id"].as_str().unwrap_or_default(),
                change["old_cost"].as_i64().unwrap_or_default(),
                change["new_cost"].as_i64().unwrap_or_default()
            );
        }
    }
}

async fn migrate(path: &Path) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    let database = open_maintenance_database(&config, path, false).await?;
    let result = crate::db::MigrationRunner::new(&database).run().await;
    if result.as_ref().is_ok_and(|state| {
        state.applied_this_run.len() == crate::db::MigrationRunner::migrations().len()
    }) && let Err(error) = crate::identity::mark_fresh_uninitialized(&database).await
    {
        let _ = database.close().await;
        return Err(command_error(EXIT_VALIDATION, error.to_string()));
    }
    let close = database.close().await;
    match (result, close) {
        (Ok(state), Ok(())) => {
            println!(
                "Migrations completed successfully\n  Applied migrations: {}\n  Current schema: {}",
                state.applied_this_run.len(),
                state.applied_versions.last().copied().unwrap_or_default()
            );
            Ok(())
        }
        (Err(error), _) | (Ok(_), Err(error)) => {
            Err(command_error(EXIT_VALIDATION, error.to_string()))
        }
    }
}

async fn vacuum(path: &Path) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    refuse_sqlite_only_command(&config, "vacuum")?;
    let database = open_maintenance_database(&config, path, true).await?;
    let result = database.vacuum().await;
    let close = database.close().await;
    match (result, close) {
        (Ok(()), Ok(())) => {
            println!("Database vacuum completed successfully");
            Ok(())
        }
        (Err(error), _) | (Ok(()), Err(error)) => {
            Err(command_error(EXIT_VALIDATION, error.to_string()))
        }
    }
}

async fn backup(path: &Path, output_dir: Option<PathBuf>) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    refuse_sqlite_only_command(&config, "backup")?;
    let mut service = BackupService::from_config(path, &config);
    if let Some(output_dir) = output_dir {
        service = service.with_output_dir(output_dir);
    }
    let database = open_maintenance_database(&config, path, true).await?;
    let result = service.create(&database).await;
    let close = database.close().await;
    let result = match result {
        Ok(result) => {
            if let Err(error) = close {
                return Err(command_error(EXIT_VALIDATION, error.to_string()));
            }
            result
        }
        Err(error) => return Err(command_error(EXIT_VALIDATION, error.to_string())),
    };
    println!("Wrote backup: {}", result.archive.display());
    for member in result.members {
        println!("  included: {member}");
    }
    Ok(())
}

async fn recover(path: &Path, source: Option<PathBuf>) -> Result<(), BootstrapError> {
    // A damaged config must still be recoverable, so read it only when it is
    // valid. A valid PostgreSQL config is refused before any archive or
    // prompt work and never creates or inspects a local SQLite file.
    let config = config::Config::from_toml(path).ok();
    if let Some(config) = &config {
        refuse_sqlite_only_command(config, "recover")?;
    }
    let archive = match source {
        Some(source) => {
            let source =
                if let Some(tail) = source.to_str().and_then(|value| value.strip_prefix("~/")) {
                    std::env::var_os("HOME")
                        .map(PathBuf::from)
                        .unwrap_or_default()
                        .join(tail)
                } else {
                    source
                };
            if source.is_absolute() {
                source
            } else {
                backup::default_backup_dir().join(source)
            }
        }
        None => {
            let entries = backup::list_backups(&backup::default_backup_dir())
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            if entries.is_empty() {
                println!("No backups found in the default backup directory.");
                return Ok(());
            }
            println!("Available backups:");
            for (index, entry) in entries.iter().enumerate() {
                let size = fs::metadata(entry)
                    .map(|meta| meta.len())
                    .unwrap_or_default();
                println!("  {}. {} ({} bytes)", index + 1, entry.display(), size);
            }
            print!("Select a backup (blank to cancel): ");
            io::stdout()
                .flush()
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            let mut answer = String::new();
            io::stdin()
                .read_line(&mut answer)
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            let Ok(index) = answer.trim().parse::<usize>() else {
                println!("Aborted.");
                return Ok(());
            };
            entries
                .get(index.saturating_sub(1))
                .cloned()
                .ok_or_else(|| command_error(EXIT_VALIDATION, "invalid backup selection"))?
        }
    };
    if !archive.is_file() {
        return Err(command_error(
            EXIT_VALIDATION,
            format!("backup not found: {}", archive.display()),
        ));
    }
    backup::BackupService::validate_archive(&archive)
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    print!("Overwrite current configuration and database? [y/N] ");
    io::stdout()
        .flush()
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let mut answer = String::new();
    io::stdin()
        .read_line(&mut answer)
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        println!("Aborted.");
        return Ok(());
    }
    // Stop before replacement. The recovery service itself never touches a
    // running database and does not restart the process after success.
    let paths = RuntimePaths::resolve();
    if paths.pid_file.is_file() {
        stop(path, 10.0).await?;
    }
    let service = config
        .as_ref()
        .map(|config| BackupService::from_config(path, config))
        .unwrap_or_else(|| BackupService {
            paths: backup::BackupPaths {
                config: path.to_owned(),
                database: PathBuf::new(),
                env: None,
                output_dir: backup::default_backup_dir(),
            },
            include_env: true,
            install_method: "rust".to_owned(),
        });
    let restored = service
        .recover(&archive)
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    println!("Restore complete. Restart the server to load the new config.");
    println!(
        "  config: {}\n  db: {}",
        restored.config.display(),
        restored.database.display()
    );
    Ok(())
}

struct ResolvedLifecycle {
    apply: bool,
    sync: bool,
    check: bool,
    remove: bool,
    dry_run: bool,
    force: bool,
    model: Option<String>,
    host: Option<String>,
    base_url: Option<String>,
    print_secret: bool,
    no_clipboard: bool,
    output: Option<PathBuf>,
    write: bool,
}

struct GenericSnippet {
    print_secret: bool,
    no_clipboard: bool,
    force: bool,
    output: Option<PathBuf>,
    write: bool,
    model: Option<String>,
    base_url: Option<String>,
    host: Option<String>,
}

#[allow(clippy::too_many_arguments)]
fn lifecycle_options_from_args(
    apply: bool,
    sync: bool,
    check: bool,
    remove: bool,
    dry_run: bool,
    force: bool,
    model: Option<String>,
    host: Option<String>,
    base_url: Option<String>,
    print_secret: bool,
    no_clipboard: bool,
    _force_again: bool,
    output: Option<PathBuf>,
    write: bool,
) -> ResolvedLifecycle {
    ResolvedLifecycle {
        apply,
        sync,
        check,
        remove,
        dry_run,
        force,
        model,
        host,
        base_url,
        print_secret,
        no_clipboard,
        output,
        write,
    }
}

fn generic_options_from_args(args: &crate::cli::ConfigsetupArgs) -> GenericSnippet {
    GenericSnippet {
        print_secret: args.print_secret,
        no_clipboard: args.no_clipboard,
        force: args.force,
        output: args.output.clone(),
        write: args.write,
        model: args.model.clone(),
        base_url: args.base_url.clone(),
        host: args.host.clone(),
    }
}

async fn configsetup(
    path: &Path,
    command: crate::cli::ConfigsetupCommand,
) -> Result<(), BootstrapError> {
    use crate::operations::integrations::{self, SnippetOptions, Target};

    let pre_mutation_config = config::Config::from_toml(path)?;

    let (target, args, lifecycle) = match command {
        crate::cli::ConfigsetupCommand::Opencode(args) => (
            Target::Opencode,
            None,
            Some(lifecycle_options_from_args(
                args.apply,
                args.sync,
                args.check,
                args.remove,
                args.dry_run,
                args.force,
                args.model.clone(),
                args.host.clone(),
                args.base_url.clone(),
                args.print_secret,
                args.no_clipboard,
                args.force,
                args.output.clone(),
                args.write,
            )),
        ),
        crate::cli::ConfigsetupCommand::ClaudeCode => (Target::ClaudeCode, None, None),
        crate::cli::ConfigsetupCommand::Aider(args) => {
            (Target::Aider, Some(generic_options_from_args(&args)), None)
        }
        crate::cli::ConfigsetupCommand::Codex(args) => (
            Target::Codex,
            None,
            Some(lifecycle_options_from_args(
                args.apply,
                args.sync,
                args.check,
                args.remove,
                args.dry_run,
                args.force,
                args.model.clone(),
                args.host.clone(),
                args.base_url.clone(),
                args.print_secret,
                args.no_clipboard,
                args.force,
                args.output.clone(),
                args.write,
            )),
        ),
        crate::cli::ConfigsetupCommand::QwenCode(args) => (
            Target::QwenCode,
            Some(generic_options_from_args(&args)),
            None,
        ),
        crate::cli::ConfigsetupCommand::Kilo(args) => {
            (Target::Kilo, Some(generic_options_from_args(&args)), None)
        }
        crate::cli::ConfigsetupCommand::Continue(args) => (
            Target::Continue,
            Some(generic_options_from_args(&args)),
            None,
        ),
        crate::cli::ConfigsetupCommand::Cline(args) => {
            (Target::Cline, Some(generic_options_from_args(&args)), None)
        }
        crate::cli::ConfigsetupCommand::RooCode(args) => (
            Target::RooCode,
            Some(generic_options_from_args(&args)),
            None,
        ),
        crate::cli::ConfigsetupCommand::Goose(args) => {
            (Target::Goose, Some(generic_options_from_args(&args)), None)
        }
        crate::cli::ConfigsetupCommand::Openhands(args) => (
            Target::Openhands,
            Some(generic_options_from_args(&args)),
            None,
        ),
    };

    let personal_credential = integration_personal_credential(&pre_mutation_config, path).await?;

    let mut context = if target == Target::ClaudeCode {
        integrations::build_endpoint_context_with_credential(path, personal_credential.as_deref())
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?
    } else {
        integrations::build_integration_context_with_credential(
            path,
            personal_credential.as_deref(),
        )
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?
    };
    if context.config_mutated {
        eprintln!("Generated new server API key.");
    }

    if let Some(lifecycle_args) = lifecycle {
        return run_managed_configsetup(
            path,
            &pre_mutation_config,
            target,
            lifecycle_args,
            context,
        )
        .await;
    }

    if target == Target::ClaudeCode {
        let snippet = integrations::render_target(target, &context.snippet_context(), None)
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        let delivery = integrations::deliver(
            &snippet,
            target,
            &SnippetOptions {
                print_secret: false,
                no_clipboard: false,
                force: false,
                output: None,
                write: false,
            },
            None,
            Some("Paste into ~/.claude/settings.json or pass via --api-key and --base-url to the Claude Code CLI."),
        )
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        let copied = delivery
            .messages
            .iter()
            .any(|message| message == "Copied config to clipboard.");
        if !copied {
            eprintln!(
                "Could not copy to clipboard. Issue a personal token with `eggpool users token USER --show-secret` and pass it to the Claude Code CLI on a secure terminal."
            );
        }
        for message in delivery.messages {
            if !message.starts_with("Secret not printed") {
                eprintln!("{message}");
            }
        }
        return Ok(());
    }

    if let Some(args) = args {
        context =
            integrations::apply_overrides(context, args.host.as_deref(), args.base_url.as_deref())
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        let model = integrations::resolve_model(
            target,
            args.model.as_deref(),
            &context,
            args.write || args.output.is_some(),
        )
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        let snippet =
            integrations::render_target(target, &context.snippet_context(), model.as_deref())
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        let delivery = integrations::deliver(
            &snippet,
            target,
            &SnippetOptions {
                print_secret: args.print_secret,
                no_clipboard: args.no_clipboard,
                force: args.force,
                output: args.output,
                write: args.write,
            },
            integrations::default_path(target).as_deref(),
            integrations::paste_hint(target),
        )
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        if let Some(stdout) = delivery.stdout {
            println!("{stdout}");
        }
        for message in delivery.messages {
            eprintln!("{message}");
        }
        if context.config_mutated || context.transcoder_mutated {
            restart_after_integration_mutation(path, &pre_mutation_config).await?;
        }
    }
    Ok(())
}

/// Managed installs require an active personal token for local client setup.
/// Before identity bootstrap, preserve the legacy shared-key setup contract.
async fn integration_personal_credential(
    config: &config::Config,
    config_path: &Path,
) -> Result<Option<String>, BootstrapError> {
    if sqlite_database_file_absent(config) {
        return Ok(None);
    }
    let database = open_operational_database(config, config_path, true).await?;
    let state = crate::identity::access_state(&database)
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()));
    let close_result = database.close().await;
    let state = state?;
    close_result.map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    if !matches!(state.as_str(), "admin_initialized" | "managed") {
        return Ok(None);
    }
    let token = env::var("EGGPOOL_API_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let Some(token) = token else {
        return Err(command_error(
            EXIT_VALIDATION,
            "managed client setup requires the member's personal token in EGGPOOL_API_KEY; do not use eggpool getkey or the retired shared server key",
        ));
    };
    let database = open_operational_database(config, config_path, true).await?;
    let valid = crate::identity::verify_api_token(&database, &token)
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()));
    let close_result = database.close().await;
    let valid = valid?;
    close_result.map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    if !valid {
        return Err(command_error(
            EXIT_VALIDATION,
            "EGGPOOL_API_KEY is not an active personal credential for this installation",
        ));
    }
    Ok(Some(token))
}

async fn identity_is_initialized(
    config: &config::Config,
    config_path: &Path,
) -> Result<bool, BootstrapError> {
    if sqlite_database_file_absent(config) {
        return Ok(false);
    }
    let database = open_operational_database(config, config_path, true).await?;
    let state = crate::identity::access_state(&database)
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()));
    let close_result = database.close().await;
    let state = state?;
    close_result.map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    Ok(matches!(state.as_str(), "admin_initialized" | "managed"))
}

async fn run_managed_configsetup(
    path: &Path,
    pre_mutation_config: &config::Config,
    target: crate::operations::integrations::Target,
    lifecycle_args: ResolvedLifecycle,
    mut context: crate::operations::integrations::IntegrationContext,
) -> Result<(), BootstrapError> {
    use crate::operations::integrations::{
        self, LifecycleAction, LifecycleOptions, SnippetOptions,
    };

    context = integrations::apply_overrides(
        context,
        lifecycle_args.host.as_deref(),
        lifecycle_args.base_url.as_deref(),
    )
    .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;

    let lifecycle_mode = if lifecycle_args.apply {
        Some(LifecycleAction::Apply)
    } else if lifecycle_args.sync {
        Some(LifecycleAction::Sync)
    } else if lifecycle_args.check {
        Some(LifecycleAction::Check)
    } else if lifecycle_args.remove {
        Some(LifecycleAction::Remove)
    } else if lifecycle_args.dry_run {
        Some(LifecycleAction::DryRun)
    } else {
        None
    };

    // Snippet mode preserves the existing clipboard/output workflow.
    let Some(action) = lifecycle_mode else {
        if target == crate::operations::integrations::Target::Opencode {
            let snippet = integrations::render_target(target, &context.snippet_context(), None)
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            let delivery = integrations::deliver(
                &snippet,
                target,
                &SnippetOptions {
                    print_secret: lifecycle_args.print_secret,
                    no_clipboard: lifecycle_args.no_clipboard,
                    force: lifecycle_args.force,
                    output: lifecycle_args.output,
                    write: lifecycle_args.write,
                },
                None,
                Some("Paste into ~/.config/opencode/opencode.json. Set EGGPOOL_API_KEY in the environment that launches OpenCode."),
            )
            .await
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            if let Some(stdout) = delivery.stdout {
                println!("{stdout}");
            }
            for message in delivery.messages {
                eprintln!("{message}");
            }
            if !context.models.is_empty() {
                eprintln!("Generated config with {} models.", context.models.len());
            } else {
                eprintln!(
                    "Generated provider connection block (no model limits). Run 'eggpool models refresh' to populate model metadata."
                );
            }
            if context.config_mutated || context.transcoder_mutated {
                restart_after_integration_mutation(path, pre_mutation_config).await?;
            }
            return Ok(());
        }
        // Codex snippet mode: explicit model/alias is optional now that the
        // managed catalog enables picker discovery.
        let model = integrations::resolve_model(
            target,
            lifecycle_args.model.as_deref(),
            &context,
            lifecycle_args.write || lifecycle_args.output.is_some(),
        )
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        let snippet =
            integrations::render_target(target, &context.snippet_context(), model.as_deref())
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        let delivery = integrations::deliver(
            &snippet,
            target,
            &SnippetOptions {
                print_secret: lifecycle_args.print_secret,
                no_clipboard: lifecycle_args.no_clipboard,
                force: lifecycle_args.force,
                output: lifecycle_args.output,
                write: lifecycle_args.write,
            },
            integrations::default_path(target).as_deref(),
            integrations::paste_hint(target),
        )
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        if let Some(stdout) = delivery.stdout {
            println!("{stdout}");
        }
        for message in delivery.messages {
            eprintln!("{message}");
        }
        if context.config_mutated || context.transcoder_mutated {
            restart_after_integration_mutation(path, pre_mutation_config).await?;
        }
        return Ok(());
    };

    // Lifecycle mode and snippet output modes are mutually exclusive.
    if lifecycle_args.output.is_some() || lifecycle_args.write {
        return Err(command_error(
            EXIT_VALIDATION,
            "--output/--write cannot be combined with --apply/--sync/--check/--remove/--dry-run",
        ));
    }

    // For Codex, an explicit model is optional; with a rich catalog the user
    // can pick from the Codex UI/CLI. For OpenCode all models are exposed.
    let model = if target == crate::operations::integrations::Target::Codex {
        lifecycle_args.model.clone()
    } else {
        None
    };

    let options = LifecycleOptions {
        action,
        dry_run: lifecycle_args.dry_run,
        force: lifecycle_args.force,
        model,
    };

    let report = match target {
        crate::operations::integrations::Target::Codex => {
            integrations::codex_lifecycle(&context, &options, None, None)
        }
        crate::operations::integrations::Target::Opencode => {
            integrations::opencode_lifecycle(&context, &options, None, None)
        }
        other => {
            return Err(command_error(
                EXIT_VALIDATION,
                format!("lifecycle flags are not supported for {}", other.name()),
            ));
        }
    }
    .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;

    if let Some(diff) = report.diff.as_deref() {
        println!("{diff}");
    }
    for message in &report.messages {
        eprintln!("{message}");
    }
    if context.config_mutated || context.transcoder_mutated {
        restart_after_integration_mutation(path, pre_mutation_config).await?;
    }
    if action == LifecycleAction::Check && !report.up_to_date {
        return Err(command_error(
            EXIT_VALIDATION,
            format!(
                "{} check found drift; run with --sync or --apply to converge",
                report.target
            ),
        ));
    }
    Ok(())
}

async fn restart_after_integration_mutation(
    path: &Path,
    old_config: &config::Config,
) -> Result<(), BootstrapError> {
    let new_config = config::Config::from_toml(path)?;
    let transition = classify_transition(old_config, &new_config).map_err(|error| {
        command_error(
            EXIT_VALIDATION,
            format!("configuration transition could not be classified: {error}"),
        )
    })?;
    match config_mutation::apply_after_mutation(path, ApplyMode::RestartIfRunning, &transition)
        .await
        .map_err(|error| mutation_error(error, EXIT_VALIDATION))?
    {
        ApplyOutcome::Restarted => eprintln!("Server restarted to apply generated config."),
        ApplyOutcome::ServerNotRunning => {
            eprintln!("Start or restart the server to apply generated config.")
        }
        outcome => render_apply(outcome),
    }
    Ok(())
}

/// Read-only remote setup export (`eggpool configremote <target>`).
///
/// Generates a secret-free `epc1` connection profile from static config +
/// available stored projection. Never creates keys, mutates config, enables
/// transcoding, refreshes catalogs, or requires the service to be running.
/// The desktop detects reachability/auth during install.
async fn configremote(
    path: &Path,
    args: crate::cli::ConfigremoteArgs,
) -> Result<(), BootstrapError> {
    use crate::operations::integrations;
    let target = integrations::parse_remote_target(&args.target)
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let format = integrations::validate_remote_format(&args.format)
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let shell = integrations::validate_remote_shell(&args.shell)
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let target_name = args.target.trim().to_ascii_lowercase();
    let remote = integrations::build_remote_context(path, args.base_url.as_deref())
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let (_profile, token) = integrations::remote_connection_token(&remote, target)
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    match format.as_str() {
        "token" => {
            println!("{token}");
        }
        "json" => {
            let rendered = integrations::render_remote_json(&target_name, &remote, &token)
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
            println!("{rendered}");
        }
        _ => {
            let human = integrations::render_remote_human(
                &target_name,
                &remote,
                &token,
                &shell,
                args.no_bootstrap,
            );
            println!("{human}");
        }
    }
    Ok(())
}

fn command_error(code: u8, detail: impl Into<String>) -> BootstrapError {
    BootstrapError::Command {
        code,
        detail: detail.into(),
    }
}

fn lifecycle_error(error: lifecycle::LifecycleError) -> BootstrapError {
    command_error(EXIT_VALIDATION, error.to_string())
}

fn billing_config_line(config: &config::Config, config_path: Option<&Path>) -> String {
    if !config.billing.is_deliverable_near(config_path) {
        return "not configured".to_owned();
    }
    let Some((origin, _)) = config.billing.endpoint_parts() else {
        return "not configured".to_owned();
    };
    let Some((scheme, authority)) = origin.split_once("://") else {
        return "not configured".to_owned();
    };
    let host = if let Some(ipv6) = authority.strip_prefix('[') {
        ipv6.split(']').next().unwrap_or_default()
    } else {
        authority
            .rsplit_once(':')
            .filter(|(_, port)| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()))
            .map_or(authority, |(host, _)| host)
    };
    let transport = if scheme == "https" {
        "TLS on"
    } else {
        "loopback http"
    };
    format!("configured (host={host}, {transport})")
}

/// Report the accounting switch.
///
/// It is a boolean with no derived state, so the line prints exactly which
/// admission rule the published generation will use. Off is the default, and
/// the wording says what off means rather than leaving it to the reader.
fn accounting_config_line(config: &config::Config) -> &'static str {
    if config.billing.allowance_accounting {
        "enabled (plan allowance and prepaid balance fund admission)"
    } else {
        "disabled (no balance is read and no 402 is reachable)"
    }
}

/// Report which payment-boundary interfaces resolve, and nothing else.
///
/// Presence only: no URL, no amount, and no credential is a diagnostic, which
/// is the same rule the `[billing]` line follows. A section that is present but
/// incomplete reports the surfaces that did resolve, so an operator can see
/// which half of the contract is still missing.
fn payments_config_line(config: &config::Config) -> String {
    let payments = &config.payments;
    if !payments.is_configured() {
        return "not configured".to_owned();
    }
    let mut surfaces = Vec::new();
    if payments.checkout_configured() {
        surfaces.push("checkout");
    }
    if payments.grants_configured() {
        surfaces.push("grants");
    }
    if payments.topup_configured() {
        surfaces.push("auto top-up");
    }
    format!("configured ({})", surfaces.join(", "))
}

const PUBLIC_LISTENER_WARNING: &str = "Warning: inference credentials traverse this operator-public listener in clear text; terminate TLS in front of the instance and declare the proxy peer in [security].trusted_proxies.";

/// Classify the configured listener without echoing a specific bind address.
fn listener_bind_scope(host: &str) -> &'static str {
    let normalized = host.trim().trim_matches(['[', ']']);
    if config::is_loopback_host(normalized) {
        "loopback"
    } else if matches!(normalized, "0.0.0.0" | "::") {
        "wildcard"
    } else {
        "specific host"
    }
}

fn listener_summary(host: &str, trusted_proxy_declared: bool) -> String {
    let proxy = if trusted_proxy_declared {
        "declared"
    } else {
        "not declared"
    };
    format!("{} bind; trusted proxy: {proxy}", listener_bind_scope(host))
}

fn should_warn_public_listener(
    profile: crate::deployment::DeploymentProfile,
    bind_host: &str,
    trusted_proxies: &[String],
) -> bool {
    profile.is_operator_public()
        && listener_bind_scope(bind_host) != "loopback"
        && trusted_proxies.is_empty()
}

fn warn_public_listener_posture(config: &config::Config) {
    if should_warn_public_listener(
        config.deployment_profile(),
        &config.server.host,
        &config.security.trusted_proxies,
    ) {
        eprintln!("{PUBLIC_LISTENER_WARNING}");
    }
}

fn should_warn_inherited_capacity_posture(
    profile: crate::deployment::DeploymentProfile,
    declaration: crate::deployment::CapacityDeclaration,
) -> bool {
    profile.is_operator_public() && declaration == crate::deployment::CapacityDeclaration::Inherited
}

fn inherited_capacity_notice_near(
    config: &config::Config,
    config_path: Option<&Path>,
) -> Option<String> {
    let capacity = config.capacity_near(config_path).ok()?;
    should_warn_inherited_capacity_posture(config.deployment_profile(), capacity.declaration)
        .then(|| {
            format!(
                "Warning: this operator-public instance inherits its capacity posture; set {} explicitly to declare it.",
                crate::deployment::capacity_config_key()
            )
        })
}

fn warn_inherited_capacity_posture_near(config: &config::Config, config_path: Option<&Path>) {
    if let Some(notice) = inherited_capacity_notice_near(config, config_path) {
        eprintln!("{notice}");
    }
}

fn declared_capacity_scenario_line(
    config: &config::Config,
    capacity: &crate::deployment::ResolvedCapacity,
) -> Option<String> {
    let scenario = crate::deployment::declared_capacity_scenario(config, capacity)?;
    let second_suffix = if scenario.scenario_seconds == 1 {
        ""
    } else {
        "s"
    };
    Some(format!(
        "Declared-public scenario (not a measurement): effective global admission rate = {} requests/minute; scenario duration assumption = {} second{} (illustrative); scenario concurrency = {} requests.",
        scenario.effective_global_requests_per_minute,
        scenario.scenario_seconds,
        second_suffix,
        scenario.scenario_concurrency
    ))
}

/// The notice for retired configuration keys that the loader still accepts.
///
/// Each key is ignored, so the notice names the key and the release in which
/// the key stops being accepted. It never echoes the configured value. When
/// more than one key is present the lines are joined into one bounded notice.
fn retired_configuration_notice(config: &config::Config) -> Option<String> {
    let mut notices = Vec::new();
    if config.database.retired_worker_threads.is_some() {
        notices.push(format!(
            "Warning: {} is retired and ignored; it stops being accepted in {}.",
            config::RETIRED_WORKER_THREADS_KEY,
            config::RETIRED_WORKER_THREADS_LAST_ACCEPTED_RELEASE,
        ));
    }
    if config
        .all_accounts()
        .iter()
        .any(|account| account.retired_redistribution_approved.is_some())
    {
        notices.push(format!(
            "Warning: {} is retired and ignored; it stops being accepted in {}.",
            config::RETIRED_REDISTRIBUTION_APPROVED_KEY,
            config::RETIRED_REDISTRIBUTION_APPROVED_LAST_ACCEPTED_RELEASE,
        ));
    }
    for (present, key, last_accepted) in [
        (
            config.model_info.retired_refresh_interval_s.is_some(),
            config::RETIRED_MODEL_INFO_REFRESH_INTERVAL_KEY,
            config::RETIRED_MODEL_INFO_REFRESH_INTERVAL_LAST_ACCEPTED_RELEASE,
        ),
        (
            config
                .model_info
                .retired_include_in_models_endpoint
                .is_some(),
            config::RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_KEY,
            config::RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_LAST_ACCEPTED_RELEASE,
        ),
        (
            config.model_info.retired_store_raw_observations.is_some(),
            config::RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_KEY,
            config::RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_LAST_ACCEPTED_RELEASE,
        ),
    ] {
        if present {
            notices.push(format!(
                "Warning: {key} is retired and ignored; it stops being accepted in {last_accepted}.",
            ));
        }
    }
    (!notices.is_empty()).then(|| notices.join("\n"))
}

fn warn_retired_configuration_keys(config: &config::Config) {
    if let Some(notice) = retired_configuration_notice(config) {
        eprintln!("{notice}");
    }
}

/// The `check-config` line for the retired configuration keys a file carries.
fn retired_configuration_check_line(config: &config::Config) -> String {
    let mut keys = Vec::new();
    if config.database.retired_worker_threads.is_some() {
        keys.push(format!(
            "{} (retired, ignored; no longer accepted after {})",
            config::RETIRED_WORKER_THREADS_KEY,
            config::RETIRED_WORKER_THREADS_LAST_ACCEPTED_RELEASE
        ));
    }
    if config
        .all_accounts()
        .iter()
        .any(|account| account.retired_redistribution_approved.is_some())
    {
        keys.push(format!(
            "{} (retired, ignored; no longer accepted after {})",
            config::RETIRED_REDISTRIBUTION_APPROVED_KEY,
            config::RETIRED_REDISTRIBUTION_APPROVED_LAST_ACCEPTED_RELEASE
        ));
    }
    for (present, key, last_accepted) in [
        (
            config.model_info.retired_refresh_interval_s.is_some(),
            config::RETIRED_MODEL_INFO_REFRESH_INTERVAL_KEY,
            config::RETIRED_MODEL_INFO_REFRESH_INTERVAL_LAST_ACCEPTED_RELEASE,
        ),
        (
            config
                .model_info
                .retired_include_in_models_endpoint
                .is_some(),
            config::RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_KEY,
            config::RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_LAST_ACCEPTED_RELEASE,
        ),
        (
            config.model_info.retired_store_raw_observations.is_some(),
            config::RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_KEY,
            config::RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_LAST_ACCEPTED_RELEASE,
        ),
    ] {
        if present {
            keys.push(format!(
                "{key} (retired, ignored; no longer accepted after {last_accepted})"
            ));
        }
    }
    if keys.is_empty() {
        "none".to_owned()
    } else {
        keys.join(", ")
    }
}

fn warn_inert_sqlite_database_settings(config: &config::Config) {
    if config.database.backend == config::DatabaseBackend::Postgres {
        eprintln!(
            "database.backend = \"postgres\": SQLite-only path, busy_timeout_ms, wal, synchronous, and journal_size_limit are ignored; SQLite checkpoint and automatic backup tasks are disabled. Use PostgreSQL backup/PITR and maintenance tooling."
        );
    }
}

fn warn_inert_external_model_info_sources(config: &config::Config) {
    if let Some(notice) = config.model_info.sources.external_source_notice() {
        eprintln!("{notice}");
    }
}

fn model_info_sources_check_line(config: &config::Config) -> String {
    config
        .model_info
        .sources
        .external_source_notice()
        .unwrap_or_else(|| "No inert external model-info sources enabled.".to_owned())
}

fn check_config(path: &Path, local: bool) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    config.validate_account_credentials_near(Some(path))?;
    if config.database.backend == config::DatabaseBackend::Postgres
        && let Some(url_env) = config.database.url_env.as_deref()
    {
        let url_env = url_env.trim();
        match config::required_secret_from_env(Some(path), url_env) {
            Ok(value) if !value.trim().is_empty() => {
                #[cfg(feature = "postgres")]
                if let Err(error) = crate::db::validate_postgres_url(value.trim()) {
                    return Err(command_error(
                        EXIT_VALIDATION,
                        format!("database.url_env: environment variable {url_env} {error}"),
                    ));
                }
            }
            Ok(_) => {
                return Err(command_error(
                    EXIT_VALIDATION,
                    format!("database.url_env: environment variable {url_env} is empty"),
                ));
            }
            Err(config::SecretEnvironmentError::Missing) => {
                return Err(command_error(
                    EXIT_VALIDATION,
                    format!("database.url_env: environment variable {url_env} is not set"),
                ));
            }
            Err(config::SecretEnvironmentError::NotUnicode) => {
                return Err(command_error(
                    EXIT_VALIDATION,
                    format!(
                        "database.url_env: environment variable {url_env} is not valid Unicode"
                    ),
                ));
            }
        }
    }
    if local {
        let keys = config::local_metadata_violations(&config);
        if !keys.is_empty() {
            return Err(command_error(
                EXIT_VALIDATION,
                format!(
                    "local profile rejects outbound metadata or update sources: {}",
                    keys.join(", ")
                ),
            ));
        }
    }
    let digest = config::content_digest(path)?;
    let accounts = config.all_accounts();
    let total_accounts = accounts.len();
    let enabled_accounts = accounts
        .into_iter()
        .filter(|account| account.enabled)
        .count();
    // The enabled-account count is printed unconditionally so a `local`
    // operator can see what would qualify before switching profiles. It is a
    // count: no account name, key, or environment value is echoed. Upstream
    // terms compliance is the operator's responsibility.
    let capacity = config.capacity_near(Some(path))?;
    let listener_mode = listener_summary(
        &config.server.host,
        !config.security.trusted_proxies.is_empty(),
    );
    // The public-site line reports the resolved mode. The deployment profile
    // is the switch, so a closed profile reports no public surface even when
    // the section is fully configured.
    let public_site_mode = if config.deployment_profile().is_operator_public() {
        match crate::public_site::resolve(&config, config.deployment_profile()) {
            Ok(branding) if branding.logo.is_some() || branding.favicon.is_some() => {
                "enabled (operator assets applied)".to_owned()
            }
            Ok(branding) if !branding.diagnostics.is_empty() => {
                "enabled (operator assets not applied)".to_owned()
            }
            Ok(_) => "enabled (embedded defaults)".to_owned(),
            Err(_) => "enabled (asset directory unavailable)".to_owned(),
        }
    } else {
        "disabled".to_owned()
    };
    // Both lines describe resolution, not intent: a declared section that the
    // profile does not mount says so, so an operator is never told a surface
    // exists that the running process will not serve.
    let registration_mode = if !config.registration.enabled {
        "disabled".to_owned()
    } else if !config.deployment_profile().is_operator_public() {
        "declared, not mounted (the deployment profile is not operator-public)".to_owned()
    } else if config.registration.verification_required {
        "enabled (verification required)".to_owned()
    } else {
        "enabled (no verification)".to_owned()
    };
    // Endpoint, transport, and sender only. No credential is read to print it.
    let email_mode = match crate::email::EmailSettings::from_config_near(&config.email, Some(path))
    {
        Ok(Some(settings)) => format!("configured ({})", settings.describe()),
        Ok(None) => "not configured".to_owned(),
        Err(_) => "configured but unusable".to_owned(),
    };
    let billing_mode = billing_config_line(&config, Some(path));
    let accounting_mode = accounting_config_line(&config);
    let payments_mode = payments_config_line(&config);
    let model_info_sources = model_info_sources_check_line(&config);
    let retired_keys = retired_configuration_check_line(&config);
    let database_mode = match config.database.backend {
        config::DatabaseBackend::Sqlite => format!("sqlite ({})", config.database.path),
        config::DatabaseBackend::Postgres => {
            let url_env = config.database.url_env.as_deref().unwrap_or("unset");
            format!(
                "postgres (url_env: {url_env}, pool_max_connections: {}); SQLite-only settings are inert",
                config.database.pool_max_connections
            )
        }
    };
    println!(
        "Configuration loaded successfully from {}\n  Deployment profile: {}\n  Cluster mode: {}\n  Capacity posture: {} ({})\n  Listener: {listener_mode}\n  Enabled accounts: {enabled_accounts} of {total_accounts}\n  Public site: {public_site_mode}\n  Model-info sources: {model_info_sources}\n  Registration: {registration_mode}\n  Email: {email_mode}\n  Billing: {billing_mode}\n  Accounting: {accounting_mode}\n  Payments: {payments_mode}\n  Server: {}:{}\n  Accounts: {}\n  Database: {database_mode}\n  Retired keys: {retired_keys}\n  Content digest: {}",
        path.display(),
        config.deployment_profile().as_str(),
        config.resolved_cluster_mode().as_str(),
        capacity.posture.as_str(),
        capacity.declaration.as_str(),
        config.server.host,
        config.server.port,
        config.all_accounts().len(),
        digest
    );
    if let Some(line) = declared_capacity_scenario_line(&config, &capacity) {
        println!("  {line}");
    }
    if local {
        println!("Outbound metadata and update sources are off.");
    }
    Ok(())
}

/// The plan definition an operator wrote on the command line.
fn plan_definition(
    args: &crate::cli::UserPlanCreateArgs,
) -> Result<crate::commercial_plan::PlanDefinition, BootstrapError> {
    let mut limits = Vec::new();
    for spec in &args.limits {
        limits.push(
            crate::commercial_plan::parse_limit_spec(spec)
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?,
        );
    }
    Ok(crate::commercial_plan::PlanDefinition {
        id: args.plan_id.clone(),
        name: args.name.clone(),
        description: args.description.clone(),
        policy_profile_id: args.policy_profile_id.clone(),
        price_microdollars: args.price_microdollars,
        grant_microdollars: args.grant_microdollars,
        grant_multiplier_bps: args.grant_multiplier_bps,
        interval: args.interval.clone(),
        limits,
    })
}

/// The local user id behind a username.
async fn plan_user(
    database: &crate::db::Database,
    username: &str,
) -> Result<String, BootstrapError> {
    let users = crate::identity::list_users(database)
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    users
        .iter()
        .find(|user| user.username.eq_ignore_ascii_case(username))
        .map(|user| user.id.clone())
        .ok_or_else(|| command_error(EXIT_VALIDATION, "user was not found"))
}

fn mutation_error(error: config_mutation::MutationError, code: u8) -> BootstrapError {
    if matches!(error, config_mutation::MutationError::Interrupted) {
        return BootstrapError::Interrupted;
    }
    command_error(code, error.to_string())
}

fn render_apply(outcome: ApplyOutcome) {
    match outcome {
        ApplyOutcome::ServerNotRunning => println!("Server is not running."),
        ApplyOutcome::RehashApplied => println!("Configuration applied live."),
        ApplyOutcome::RehashNoop => println!("Configuration unchanged."),
        ApplyOutcome::RestartRequired(paths) => {
            println!("Restart required for: {}", paths.join(", "));
        }
        ApplyOutcome::ControlUnavailable => println!(
            "Server is healthy but the control socket is unavailable.\n  Check socket permissions, or restart manually with `eggpool restart`."
        ),
        ApplyOutcome::RehashFailed(message) => {
            println!("Configuration was written; live apply failed: {message}")
        }
        ApplyOutcome::Restarted => println!("Server restarted."),
    }
}

async fn connect(path: &Path, args: crate::cli::ConnectArgs) -> Result<(), BootstrapError> {
    if let Some(crate::cli::ConnectCommand::List) = args.command {
        let templates = config_mutation::load_provider_templates(args.providers.as_deref())
            .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
        let config = config::Config::from_toml(path).ok();
        println!("Available providers:");
        for (id, template) in templates {
            let marker = if template.recommended { "*" } else { " " };
            let priority = config
                .as_ref()
                .and_then(|value| value.providers.get(&id))
                .map_or_else(
                    || {
                        if matches!(template.status.as_str(), "verified" | "experimental") {
                            " (priority 0)".to_owned()
                        } else {
                            String::new()
                        }
                    },
                    |provider| format!(" (priority {})", provider.routing_priority),
                );
            let notes = if template.notes.is_empty() {
                String::new()
            } else {
                format!(" — {}", template.notes)
            };
            println!(
                "  {marker} {id}: {} ({}) [{}]{priority}{notes}",
                template.display, template.url, template.status
            );
        }
        return Ok(());
    }
    let mutation = config_mutation::connect_with_transition(path, args.providers.as_deref())
        .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    if mutation.value.is_some() {
        let outcome = config_mutation::apply_after_mutation(
            path,
            ApplyMode::LiveOrReport,
            &mutation.transition,
        )
        .await
        .map_err(|error| mutation_error(error, EXIT_CONTROL_UNAVAILABLE))?;
        render_apply(outcome);
    }
    Ok(())
}

async fn logout(path: &Path, target: Option<&str>) -> Result<(), BootstrapError> {
    let mutation = config_mutation::logout_with_transition(path, target)
        .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    let account = mutation.value.clone();
    let Some(account) = account else {
        if let Some(target) = target {
            println!("No configured provider or API key found for {target:?}.");
        } else {
            println!("No configured accounts found.");
        }
        return Ok(());
    };
    println!(
        "Removed {}/{} from {}.",
        account.provider_id,
        account.name,
        path.display()
    );
    let outcome =
        config_mutation::apply_after_mutation(path, ApplyMode::LiveOrReport, &mutation.transition)
            .await
            .map_err(|error| mutation_error(error, EXIT_CONTROL_UNAVAILABLE))?;
    render_apply(outcome);
    Ok(())
}

fn edit(path: &Path) -> Result<(), BootstrapError> {
    if !path.exists() {
        config_mutation::init_config(path, false)
            .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    }
    let editor = std::env::var_os("EDITOR")
        .or_else(|| std::env::var_os("VISUAL"))
        .or_else(|| {
            ["hx", "vim", "vi", "nano"]
                .iter()
                .find_map(|name| which(name).map(Into::into))
        })
        .ok_or_else(|| {
            command_error(
                EXIT_VALIDATION,
                "No editor found. Set $EDITOR or install vim/helix.",
            )
        })?;
    let status = OsCommand::new(&editor)
        .arg(path)
        .status()
        .map_err(|error| {
            command_error(
                EXIT_VALIDATION,
                format!("editor could not be started: {error}"),
            )
        })?;
    if !status.success() {
        return Err(command_error(EXIT_VALIDATION, "editor process failed"));
    }
    Ok(())
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
}

async fn getkey(path: &Path) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    if identity_is_initialized(&config, path).await? {
        return Err(command_error(
            EXIT_VALIDATION,
            "the shared server key is retired after administrator initialization; issue a personal credential with `eggpool users token USER`",
        ));
    }
    let key = config_mutation::read_server_key(path)
        .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    let Some(key) = key else {
        return Err(command_error(
            EXIT_VALIDATION,
            "No API key configured. Run `eggpool newkey` to generate one.",
        ));
    };
    print!("{key}");
    std::io::stdout()
        .flush()
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    Ok(())
}

async fn newkey(path: &Path, show_old: bool, show_secrets: bool) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    if identity_is_initialized(&config, path).await? {
        return Err(command_error(
            EXIT_VALIDATION,
            "the shared server key is retired after administrator initialization; use `eggpool users token USER` for managed access",
        ));
    }
    let old = config_mutation::read_server_key(path)
        .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    let key =
        config_mutation::generate_key().map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    let mutation = config_mutation::write_server_key_with_transition(path, &key)
        .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    let written = mutation.value;
    if let Some(old) = old {
        if show_old && show_secrets {
            println!("Old key (expired): {old}");
        } else {
            println!(
                "Old key (expired, redacted): {}",
                config_mutation::redact_key(&old)
            );
        }
    }
    // Secrets are redacted by default: stdout is captured by logs/journal.
    // Pass --show-secrets only on an operator console to see the new key.
    if show_secrets {
        println!("New key (use this): {key}");
    } else {
        println!(
            "New key (redacted): {}. Re-run with --show-secrets on a secure console to view it once.",
            config_mutation::redact_key(&key)
        );
    }
    if !written {
        eprintln!(
            "Warning: [server] api_key_env owns the server key; rotate that environment variable instead."
        );
    }
    let outcome = config_mutation::apply_after_mutation(
        path,
        ApplyMode::RestartIfRunning,
        &mutation.transition,
    )
    .await
    .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    render_apply(outcome);
    Ok(())
}

fn init_config(target: Option<&Path>, resolved: &Path, force: bool) -> Result<(), BootstrapError> {
    let target = target.unwrap_or_else(|| Path::new("config.toml"));
    config_mutation::init_config(target, force)
        .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    let _ = resolved;
    println!("Config written to {}", target.display());
    Ok(())
}

async fn set_config(path: &Path, key: &str, value: &str) -> Result<(), BootstrapError> {
    let mutation = config_mutation::set_server_value_with_transition(path, key, value)
        .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    // Never echo the value: stdout is captured by logs/journal and the value
    // may be a secret.
    println!("Set {key} in {}.", path.display());
    let outcome = config_mutation::apply_after_mutation(
        path,
        ApplyMode::RestartIfRunning,
        &mutation.transition,
    )
    .await
    .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    render_apply(outcome);
    Ok(())
}

async fn dashboard_public(path: &Path, setting: Option<bool>) -> Result<(), BootstrapError> {
    let current = config_mutation::read_dashboard_public(path)
        .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    let new_value = setting.unwrap_or(!current);
    let mutation = config_mutation::set_dashboard_public_with_transition(path, Some(new_value))
        .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    if new_value {
        println!("Dashboard is now public (no API key required).");
    } else {
        println!("Dashboard now requires API key authentication.");
    }
    let outcome = config_mutation::apply_after_mutation(
        path,
        ApplyMode::RestartIfRunning,
        &mutation.transition,
    )
    .await
    .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    render_apply(outcome);
    Ok(())
}

async fn onboard(path: &Path, args: crate::cli::OnboardArgs) -> Result<(), BootstrapError> {
    println!("\n=== EggPool Onboarding ===\n");
    if !path.exists() {
        config_mutation::init_config(path, false)
            .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
        println!("  Created configuration at {}", path.display());
    }
    let preflight_config = config::Config::from_toml(path).map_err(BootstrapError::from)?;
    let (bootstrap_admin, access_state) = if sqlite_database_path_absent(&preflight_config) {
        (true, None)
    } else {
        let database = open_operational_database(&preflight_config, path, true).await?;
        let access_state = crate::identity::access_state(&database)
            .await
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        let users = crate::identity::list_users(&database)
            .await
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        database
            .close()
            .await
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        (
            access_state == "fresh_uninitialized" && users.is_empty(),
            Some(access_state),
        )
    };
    let key_action = apply_onboarding_server_key(path, access_state.as_deref(), bootstrap_admin)?;
    let admin_password = if bootstrap_admin {
        println!("Create the local administrator for this new installation.");
        Some(read_user_password(
            args.password_stdin,
            true,
            "Administrator password",
            "--password-stdin",
        )?)
    } else {
        None
    };
    // Newly initialized configs already carry the canonical `0.0.0.0` LAN
    // bind default; existing configs keep their explicit operator host.
    // Onboarding never rewrites the bind address.
    let mut connected = 0_u32;
    loop {
        let mutation = config_mutation::connect_with_transition(path, args.providers.as_deref())
            .map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
        if mutation.value.is_some() {
            connected += 1;
            let outcome = config_mutation::apply_after_mutation(
                path,
                ApplyMode::LiveOrReport,
                &mutation.transition,
            )
            .await
            .map_err(|error| mutation_error(error, EXIT_CONTROL_UNAVAILABLE))?;
            render_apply(outcome);
        }
        let Some(answer) = config_mutation::read_line_prompt("Add another provider? (y/n): ")
            .map_err(|error| mutation_error(error, EXIT_VALIDATION))?
        else {
            break;
        };
        if !matches!(answer.to_ascii_lowercase().as_str(), "y" | "yes") {
            break;
        }
    }
    let setup_config = config::Config::from_toml(path).map_err(BootstrapError::from)?;
    setup_config
        .validate_account_credentials_near(Some(path))
        .map_err(BootstrapError::from)?;
    if bootstrap_admin {
        let password = admin_password.ok_or_else(|| {
            command_error(EXIT_VALIDATION, "administrator password was not collected")
        })?;
        let database = open_operational_database(&setup_config, path, false).await?;
        let (user, credential) =
            crate::identity::bootstrap_admin(&database, &args.admin_username, &password)
                .await
                .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        database
            .close()
            .await
            .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
        println!("Administrator {} created.", user.username);
        print_one_time_secret(&credential.token, args.show_secret);
        let listen = format!("{}:{}", setup_config.server.host, setup_config.server.port);
        println!(
            "{}",
            onboarding_credential_guidance(
                key_action == OnboardingKeyAction::LeftExisting,
                &listen,
            )
        );
    }
    println!("\nConnected {connected} provider(s).\n");
    let paths = RuntimePaths::resolve();
    if paths.pid_file.exists()
        && process::read_pid(&paths.pid_file)
            .ok()
            .flatten()
            .is_some_and(process::process_exists)
    {
        println!(
            "Server is already running. Use `eggpool restart` to apply configuration changes."
        );
        return Ok(());
    }
    serve(
        path,
        &ServeArgs {
            verbose: false,
            log_file: None,
            quiet: false,
            as_root: false,
        },
    )
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OnboardingKeyAction {
    Generated,
    LeftExisting,
    Skipped,
}

/// A missing server key is written only when this run leaves the database
/// `legacy_unmigrated`. A run that bootstraps the administrator does not
/// write a key that bootstrap is about to retire.
fn should_generate_legacy_server_key(
    access_state: Option<&str>,
    will_bootstrap_admin: bool,
) -> bool {
    !will_bootstrap_admin && access_state == Some("legacy_unmigrated")
}

fn apply_onboarding_server_key(
    path: &Path,
    access_state: Option<&str>,
    will_bootstrap_admin: bool,
) -> Result<OnboardingKeyAction, BootstrapError> {
    let present = config_mutation::read_server_key(path)
        .map_err(|error| mutation_error(error, EXIT_VALIDATION))?
        .is_some();
    if present {
        return Ok(if will_bootstrap_admin {
            OnboardingKeyAction::LeftExisting
        } else {
            OnboardingKeyAction::Skipped
        });
    }
    if !should_generate_legacy_server_key(access_state, will_bootstrap_admin) {
        return Ok(OnboardingKeyAction::Skipped);
    }
    let key =
        config_mutation::generate_key().map_err(|error| mutation_error(error, EXIT_VALIDATION))?;
    if config_mutation::write_server_key(path, &key)
        .map_err(|error| mutation_error(error, EXIT_VALIDATION))?
    {
        println!("  Generated server API key");
    }
    Ok(OnboardingKeyAction::Generated)
}

fn onboarding_credential_guidance(existing_server_key: bool, listen: &str) -> String {
    let mut lines = vec![
        "Inference uses the personal API credential shown above. Export it as EGGPOOL_API_KEY."
            .to_owned(),
        format!("Browser sign-in is /login on {listen}."),
    ];
    if existing_server_key {
        lines.insert(
            1,
            "An existing server key remains in the configuration and is not the inference credential."
                .to_owned(),
        );
    }
    lines.join("\n")
}

async fn serve(path: &Path, args: &ServeArgs) -> Result<(), BootstrapError> {
    validate_root(args.as_root)?;
    let config = config::Config::from_toml(path)?;
    config.validate_account_credentials_near(Some(path))?;
    warn_without_accounts(&config);
    // This notice is emitted by the foreground invocation before it detaches,
    // so it reaches an operator on the ordinary, non-verbose serve path.
    warn_inherited_capacity_posture_near(&config, Some(path));
    warn_retired_configuration_keys(&config);
    warn_inert_sqlite_database_settings(&config);
    if args.verbose {
        if let Ok(capacity) = config.capacity_near(Some(path))
            && let Some(line) = declared_capacity_scenario_line(&config, &capacity)
        {
            println!("  {line}");
        }
        let digest = config::content_digest(path)?;
        // Detached startup launches this same foreground server path with
        // `--verbose`, so the warning is written once to the server log.
        warn_public_listener_posture(&config);
        warn_inert_external_model_info_sources(&config);
        crate::server::run_with_digest(config, digest, Some(path.to_path_buf()))
            .await
            .map_err(server_error)
    } else {
        lifecycle::ensure_start_safe_with_listener(&config)
            .await
            .map_err(lifecycle_error)?;
        let child = lifecycle::spawn_detached(path, args.log_file.as_deref(), args.quiet)
            .map_err(lifecycle_error)?;
        let paths = RuntimePaths::resolve();
        let log = if args.quiet && args.log_file.is_none() {
            "/dev/null".to_owned()
        } else {
            args.log_file.as_deref().map_or_else(
                || paths.log_file.display().to_string(),
                |path| path.display().to_string(),
            )
        };
        println!(
            "Server spawned (PID {}).\n  Log: {}\n  PID file: {}",
            child.id(),
            log,
            paths.pid_file.display()
        );
        Ok(())
    }
}

fn server_error(error: crate::server::ServerError) -> BootstrapError {
    BootstrapError::Server {
        detail: error.to_string(),
    }
}

fn validate_root(as_root: bool) -> Result<(), BootstrapError> {
    #[cfg(unix)]
    if nix::unistd::geteuid().is_root() && !as_root {
        return Err(command_error(
            EXIT_VALIDATION,
            "refusing to run as root for personal deployment; pass --as-root for an intentional system install",
        ));
    }
    Ok(())
}

fn warn_without_accounts(config: &config::Config) {
    if config.all_accounts().is_empty() {
        eprintln!(
            "Warning: No provider accounts configured.\n  Use `eggpool connect` to add a provider, then restart."
        );
    }
}

async fn stop(path: &Path, timeout_seconds: f64) -> Result<(), BootstrapError> {
    let timeout = lifecycle_timeout(timeout_seconds)?;
    match lifecycle::stop(path, timeout, |pid| {
        println!("Stopping server (PID {pid})...")
    })
    .await
    .map_err(lifecycle_error)?
    {
        lifecycle::StopOutcome::NoPid => println!("Server is not running (no PID file found)."),
        lifecycle::StopOutcome::StalePid => println!("Server is not running (stale PID file)."),
        lifecycle::StopOutcome::Stopped { .. } => println!("Server stopped."),
    }
    Ok(())
}

async fn restart(path: &Path, timeout_seconds: f64) -> Result<(), BootstrapError> {
    let timeout = lifecycle_timeout(timeout_seconds)?;
    let config = config::Config::from_toml(path)?;
    config.validate_account_credentials_near(Some(path))?;
    let outcome = lifecycle::restart(path, &config, timeout, true, |pid| {
        println!("Stopping server (PID {pid})...");
    })
    .await
    .map_err(lifecycle_error)?;
    match outcome {
        lifecycle::RestartOutcome::Started { pid }
        | lifecycle::RestartOutcome::Restarted { pid } => {
            println!("Server started (PID {pid}).");
        }
        lifecycle::RestartOutcome::AlreadyStopped => {}
    }
    Ok(())
}

async fn restart_server_inner(
    path: &Path,
    timeout: Duration,
    announce: bool,
    start_if_missing: bool,
) -> Result<bool, BootstrapError> {
    let config = config::Config::from_toml(path)?;
    config.validate_account_credentials_near(Some(path))?;
    let outcome = lifecycle::restart(path, &config, timeout, start_if_missing, move |pid| {
        if announce {
            println!("Stopping server (PID {pid})...");
        }
    })
    .await
    .map_err(lifecycle_error)?;
    if announce {
        match outcome {
            lifecycle::RestartOutcome::Started { pid }
            | lifecycle::RestartOutcome::Restarted { pid } => {
                println!("Server started (PID {pid}).")
            }
            lifecycle::RestartOutcome::AlreadyStopped => {}
        }
    }
    Ok(!matches!(
        outcome,
        lifecycle::RestartOutcome::AlreadyStopped
    ))
}

fn lifecycle_timeout(seconds: f64) -> Result<Duration, BootstrapError> {
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err(command_error(
            EXIT_VALIDATION,
            "timeout must be finite and greater than zero",
        ));
    }
    Duration::try_from_secs_f64(seconds).map_err(|_| {
        command_error(
            EXIT_VALIDATION,
            "timeout is outside the representable duration range",
        )
    })
}

/// Convert a floating-point seconds value into whole seconds.
///
/// A non-finite value and a value outside the representable range are
/// rejected instead of being coerced: a `NaN` must not read as a zero delay
/// and an infinite value must not saturate to the `u64` maximum.
fn whole_seconds(seconds: f64) -> Option<u64> {
    if !seconds.is_finite() || seconds < 0.0 || seconds >= u64::MAX as f64 {
        return None;
    }
    Some(seconds as u64)
}

async fn rehash(path: &Path, json_output: bool) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    config.validate_account_credentials_near(Some(path))?;
    let digest = config::content_digest(path)?;
    let response = process_control_client()
        .reload(Some(digest))
        .await
        .map_err(|error| render_control_error(error, json_output))?;
    let code = reload_exit_code(&response);
    if json_output {
        let value = json!({"ok": response.ok, "stage": response.stage, "exit_code": code, "generation": response.generation, "changed_sections": response.changed_sections, "warnings": response.warnings, "restart_required": response.restart_required, "retirement_pending": response.retirement_pending, "message": response.message});
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned())
        );
    } else if response.ok {
        println!("\n{}", response.message);
        if !response.changed_sections.is_empty() {
            println!(
                "  Changed sections: {}",
                response.changed_sections.join(", ")
            );
        }
        if let Some(generation) = response.generation {
            println!("  Generation: {generation}");
        }
        if response.retirement_pending {
            println!(
                "  Old generation is draining; active requests will complete on their original configuration."
            );
        }
    } else {
        eprintln!("\n{}", response.message);
        if !response.restart_required.is_empty() {
            eprintln!("  Restart-required changes:");
            for field in &response.restart_required {
                eprintln!("    - {field}");
            }
        }
    }
    if code == 0 {
        Ok(())
    } else {
        Err(command_error(code, response.message))
    }
}

fn process_control_client() -> crate::operations::control::ControlClient {
    crate::operations::control::ControlClient::new(RuntimePaths::resolve().control_socket)
}

fn render_control_error(
    error: crate::operations::control::ControlClientError,
    json_output: bool,
) -> BootstrapError {
    let detail = error.to_string();
    if json_output {
        let stage = if matches!(
            error,
            crate::operations::control::ControlClientError::Timeout
        ) {
            "timeout"
        } else {
            "error"
        };
        println!("{}", serde_json::to_string_pretty(&json!({"ok": false, "stage": stage, "exit_code": EXIT_CONTROL_UNAVAILABLE, "generation": null, "changed_sections": [], "warnings": [], "restart_required": [], "retirement_pending": false, "message": detail})).unwrap_or_else(|_| "{}".to_owned()));
    } else {
        eprintln!("\nControl socket unavailable: {detail}");
        eprintln!("Use `eggpool restart` for a disruptive configuration reload.");
    }
    command_error(EXIT_CONTROL_UNAVAILABLE, detail)
}

fn reload_exit_code(response: &crate::operations::control::ControlResponse) -> u8 {
    if response.ok {
        return 0;
    }
    if !response.restart_required.is_empty() {
        return EXIT_RESTART_REQUIRED;
    }
    if response
        .message
        .to_ascii_lowercase()
        .contains("digest mismatch")
    {
        return EXIT_DIGEST_MISMATCH;
    }
    match response.stage.as_str() {
        "reload_in_progress" => EXIT_RELOAD_BUSY,
        "preparation" | "reconciliation" | "commit" | "activation" => EXIT_PREPARATION_FAILED,
        // Aborted/compensation failures surface as stage "error"; map them to
        // preparation-failed instead of generic validation error.
        "error" => EXIT_PREPARATION_FAILED,
        "retirement" => EXIT_RELOAD_BUSY,
        _ => EXIT_VALIDATION,
    }
}

fn croncheck() {
    let paths = RuntimePaths::resolve();
    let healthy = process::read_pid(&paths.pid_file)
        .ok()
        .flatten()
        .is_some_and(process::process_exists);
    std::process::exit(if healthy { 0 } else { 1 });
}

async fn ensure_running(path: &Path) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    lifecycle::ensure_running(path, &config)
        .await
        .map(|_| ())
        .map_err(lifecycle_error)
}

async fn update(path: &Path, args: crate::cli::UpdateArgs) -> Result<(), BootstrapError> {
    if args.from_source {
        return Err(command_error(
            EXIT_VALIDATION,
            "--from-source is not supported by the Rust updater; install a reviewed Rust release artifact",
        ));
    }
    let target = ReleaseTarget::parse(args.requested_version.as_deref()).map_err(update_error)?;
    let service = UpdateService::new().map_err(update_error)?;
    let exposed_executable = crate::operations::deploy::resolve_rust_binary()
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let executable = fs::canonicalize(&exposed_executable).map_err(|_| {
        command_error(
            EXIT_VALIDATION,
            "current executable path is unsupported or not writable",
        )
    })?;
    let production_config =
        PathBuf::from(crate::operations::deploy::PRODUCTION_CONFIG_DIR).join("config.toml");
    let provenance = if path == production_config {
        InstallProvenance::detect_with(
            &ProvenanceEnvironment {
                cwd: env::current_dir().ok(),
                home: Some(PathBuf::from(
                    crate::operations::deploy::PRODUCTION_DATA_DIR,
                )),
                path: [
                    PathBuf::from("/usr/local/bin"),
                    PathBuf::from("/usr/bin"),
                    PathBuf::from("/bin"),
                ]
                .into_iter()
                .collect(),
            },
            &exposed_executable,
        )
    } else {
        InstallProvenance::detect(&exposed_executable)
    };
    let current = provenance
        .package_metadata()
        .map(|metadata| ReleaseTarget::parse(Some(&metadata.version)))
        .transpose()
        .map_err(update_error)?
        .and_then(|target| match target {
            ReleaseTarget::Exact(version) => Some(version),
            ReleaseTarget::Latest => None,
        })
        .unwrap_or(service.current_version().map_err(update_error)?);
    let transition = PackageTransitionService::new(service.clone()).map_err(update_error)?;

    if provenance.manager_kind().is_some()
        || matches!(
            provenance,
            InstallProvenance::Ambiguous { .. }
                | InstallProvenance::SourceCheckout { .. }
                | InstallProvenance::StandaloneRust { .. }
        )
    {
        let standalone = matches!(provenance, InstallProvenance::StandaloneRust { .. });
        let selection = if standalone && matches!(target, ReleaseTarget::Latest) {
            None
        } else {
            Some(transition.resolve_target(&target).map_err(update_error)?)
        };
        let target_version = match selection.as_ref() {
            Some(selection) => selection.version.as_str().to_owned(),
            None => service
                .resolve(&target)
                .await
                .map_err(update_error)?
                .version
                .as_str()
                .to_owned(),
        };
        println!("Current version: {}", current.as_str());
        if matches!(target, ReleaseTarget::Exact(_)) {
            println!("Requested version: {target_version}");
        } else {
            println!("Latest version:  {target_version}");
        }
        let target_version_parsed = ReleaseVersion::parse(&target_version).map_err(update_error)?;
        let no_change = target_version_parsed.equivalent(&current)
            || (matches!(target, ReleaseTarget::Latest)
                && !target_version_parsed.is_newer_than(&current));
        if no_change {
            if matches!(target, ReleaseTarget::Exact(_)) {
                println!("Requested version is already installed.");
            } else {
                println!("Already up to date.");
            }
            return Ok(());
        }
        if args.check {
            println!(
                "{}",
                if matches!(target, ReleaseTarget::Exact(_)) {
                    "Exact version is available."
                } else {
                    "An update is available."
                }
            );
            return Ok(());
        }
        if matches!(provenance, InstallProvenance::SourceCheckout { .. }) {
            return Err(update_error(UpdateError::SourceCheckout));
        }
        config::Config::from_toml(path)?;
        let transition_path = provenance.exposed_executable().unwrap_or(&executable);
        let guard = TransitionGuard::acquire(transition_path).map_err(update_error)?;
        let paths = RuntimePaths::resolve();
        let systemd = systemd_service_state(path).await;
        let was_running = systemd.as_ref().is_some_and(|state| state.active)
            || server_is_running(path, &paths).await;
        if was_running {
            if let Some(state) = systemd.as_ref().copied().filter(|state| state.active) {
                stop_systemd_service(state).await?;
            } else {
                stop(path, 10.0).await?;
            }
        }
        println!(
            "Updating from {} to {}...",
            current.as_str(),
            target_version
        );
        let restart_systemd = systemd.as_ref().copied().filter(|state| state.active);
        let restart = || async {
            if let Some(state) = restart_systemd {
                start_systemd_service(state, path).await
            } else {
                restart_server_inner(path, Duration::from_secs(10), false, true)
                    .await
                    .map(|_| ())
                    .map_err(|_| UpdateError::RestartFailed)
            }
        };
        let context = TransitionContext {
            python_version: Some((3, 11)),
            db_config_compatible: selection
                .as_ref()
                .is_none_or(|selection| selection.rollback_compatible),
            config_path: Some(path.to_owned()),
            manager_environment: (path == production_config).then(|| {
                vec![
                    (
                        "HOME".to_owned(),
                        crate::operations::deploy::PRODUCTION_DATA_DIR.to_owned(),
                    ),
                    ("PATH".to_owned(), "/usr/local/bin:/usr/bin:/bin".to_owned()),
                    (
                        "PIPX_HOME".to_owned(),
                        crate::operations::deploy::PRODUCTION_PACKAGE_HOME.to_owned(),
                    ),
                    ("PIPX_BIN_DIR".to_owned(), "/usr/local/bin".to_owned()),
                ]
            }),
        };
        let result = transition
            .transition(
                TransitionRequest {
                    provenance: &provenance,
                    target: &target,
                    current: &current,
                    executable: &executable,
                    context,
                    was_running,
                    guard: Some(guard),
                },
                Some(restart),
            )
            .await;
        return match result {
            Ok(report) => {
                println!("Installed version: {}", report.target_version);
                if report.restarted {
                    println!("Server restarted.");
                } else {
                    println!("Server is not running.");
                }
                Ok(())
            }
            Err(error) => {
                if was_running {
                    let _ = restart().await;
                }
                Err(update_error(error))
            }
        };
    }
    Err(update_error(UpdateError::ManagerMetadataMalformed))
}

fn install_provenance(shell: bool) -> Result<(), BootstrapError> {
    let executable = crate::operations::deploy::resolve_rust_binary()
        .map_err(|error| command_error(EXIT_VALIDATION, error.to_string()))?;
    let provenance = InstallProvenance::detect(&executable);
    if shell {
        println!("{}", provenance.shell_report());
    } else {
        println!("Install provenance: {}", provenance_kind(&provenance));
        if let Some(metadata) = provenance.package_metadata() {
            println!("Version: {}", metadata.version);
        }
    }
    Ok(())
}

fn provenance_kind(provenance: &InstallProvenance) -> &'static str {
    match provenance {
        InstallProvenance::UvTool { .. } => "uv-tool",
        InstallProvenance::Pipx { .. } => "pipx",
        InstallProvenance::PipEnvironment { .. } => "pip",
        InstallProvenance::StandaloneRust { .. } => "standalone-rust",
        InstallProvenance::SourceCheckout { .. } => "source-checkout",
        InstallProvenance::Ambiguous { .. } => "ambiguous",
    }
}

#[derive(Debug, Clone, Copy)]
struct SystemdServiceState {
    system_scope: bool,
    active: bool,
    enabled: bool,
    stopped: bool,
}

impl SystemdServiceState {
    fn argv(self, action: &str) -> Vec<String> {
        let mut args = Vec::with_capacity(3);
        if !self.system_scope {
            args.push("--user".to_owned());
        }
        args.push(action.to_owned());
        args.push(crate::operations::deploy::SERVICE_NAME.to_owned());
        args
    }
}

async fn systemd_service_state(path: &Path) -> Option<SystemdServiceState> {
    let system_scope = path
        == Path::new(
            &PathBuf::from(crate::operations::deploy::PRODUCTION_CONFIG_DIR).join("config.toml"),
        );
    systemd_service_state_for_scope(system_scope).await
}

async fn systemd_service_state_for_scope(system_scope: bool) -> Option<SystemdServiceState> {
    let mut command = TokioCommand::new("systemctl");
    if !system_scope {
        command.arg("--user");
    }
    let output = timeout(
        Duration::from_secs(3),
        command
            .args(["show", crate::operations::deploy::SERVICE_NAME])
            .args([
                "-p",
                "LoadState",
                "-p",
                "ActiveState",
                "-p",
                "UnitFileState",
                "-p",
                "MainPID",
            ])
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let mut load_state = "";
    let mut active_state = "";
    let mut unit_file_state = "";
    let mut main_pid = 0_u32;
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        if let Some(value) = line.strip_prefix("LoadState=") {
            load_state = value;
        } else if let Some(value) = line.strip_prefix("ActiveState=") {
            active_state = value;
        } else if let Some(value) = line.strip_prefix("UnitFileState=") {
            unit_file_state = value;
        } else if let Some(value) = line.strip_prefix("MainPID=") {
            // Corrupt PIDs must not read as 0: `stopped` is `inactive/failed &&
            // main_pid == 0`, so 0 claims stopped. Use a sentinel that keeps
            // unknown PIDs out of the stopped state (fail-closed).
            main_pid = value.parse().unwrap_or(u32::MAX);
        }
    }
    if load_state != "loaded" {
        return None;
    }
    Some(SystemdServiceState {
        system_scope,
        active: matches!(active_state, "active" | "activating"),
        enabled: matches!(unit_file_state, "enabled" | "enabled-runtime"),
        stopped: matches!(active_state, "inactive" | "failed") && main_pid == 0,
    })
}

async fn systemctl_action(state: SystemdServiceState, action: &str) -> Result<(), UpdateError> {
    let output = timeout(
        Duration::from_secs(10),
        TokioCommand::new("systemctl")
            .args(state.argv(action))
            .output(),
    )
    .await
    .map_err(|_| UpdateError::RestartFailed)?
    .map_err(|_| UpdateError::RestartFailed)?;
    if output.status.success() {
        Ok(())
    } else {
        Err(UpdateError::RestartFailed)
    }
}

async fn stop_systemd_service(state: SystemdServiceState) -> Result<(), BootstrapError> {
    let _ = state.enabled;
    systemctl_action(state, "stop")
        .await
        .map_err(update_error)?;
    let deadline = process::checked_deadline(Duration::from_secs(10)).map_err(|_| {
        command_error(
            EXIT_VALIDATION,
            "systemd service stop deadline is not representable; package mutation was not attempted",
        )
    })?;
    while Instant::now() < deadline {
        if !systemd_service_state_for_scope(state.system_scope)
            .await
            .is_some_and(|current| current.stopped)
        {
            return Ok(());
        }
        sleep(Duration::from_millis(100)).await;
    }
    Err(command_error(
        EXIT_VALIDATION,
        "systemd service did not stop within 10s; package mutation was not attempted",
    ))
}

async fn start_systemd_service(state: SystemdServiceState, path: &Path) -> Result<(), UpdateError> {
    systemctl_action(state, "start").await?;
    let config = config::Config::from_toml(path).map_err(|_| UpdateError::RestartFailed)?;
    let deadline = process::checked_deadline(Duration::from_secs(15))
        .map_err(|_| UpdateError::RestartFailed)?;
    while Instant::now() < deadline {
        let health = process::probe_health(&config.server.host, config.server.port).await;
        let ready = process::probe_readiness(&config.server.host, config.server.port).await;
        if health == process::HealthProbe::Healthy && ready == process::HealthProbe::Healthy {
            return Ok(());
        }
        sleep(Duration::from_millis(100)).await;
    }
    Err(UpdateError::RestartFailed)
}

async fn server_is_running(path: &Path, paths: &RuntimePaths) -> bool {
    lifecycle::server_is_running(path, paths).await
}

fn update_error(error: UpdateError) -> BootstrapError {
    command_error(EXIT_VALIDATION, format!("update failed: {error}"))
}

async fn runtime_status(path: &Path, json_output: bool) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    let value = fetch_runtime_status(&config)
        .await
        .map_err(|error| command_error(EXIT_VALIDATION, error))?;
    if json_output {
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned())
        );
    } else {
        print_runtime_status(&value);
    }
    Ok(())
}

async fn fetch_runtime_status(config: &config::Config) -> Result<Value, String> {
    let _ = config;
    fetch_local_control_status(true).await
}

async fn fetch_status_snapshot(config: &config::Config) -> Result<Value, String> {
    let _ = config;
    fetch_local_control_status(false).await
}

async fn fetch_local_control_status(runtime: bool) -> Result<Value, String> {
    let paths = RuntimePaths::resolve();
    let response = crate::operations::control::ControlClient::new(&paths.control_socket)
        .read_status(runtime)
        .await
        .map_err(|error| match error {
            crate::operations::control::ControlClientError::Connection(
                std::io::ErrorKind::PermissionDenied,
            ) => "local operator does not own the control socket".to_owned(),
            crate::operations::control::ControlClientError::Connection(_) => {
                match process::read_pid(&paths.pid_file).ok().flatten() {
                    Some(pid) if !process::process_exists(pid) => {
                        format!("control socket is absent and the PID file is stale (PID {pid})")
                    }
                    Some(_) => "daemon process exists but its control socket is unavailable".into(),
                    None => "daemon control socket is absent; the server is not running".into(),
                }
            }
            crate::operations::control::ControlClientError::Timeout => {
                "local control socket timed out".to_owned()
            }
            crate::operations::control::ControlClientError::Protocol(_) => {
                "local control response was malformed or oversized".to_owned()
            }
            other => other.to_string(),
        })?;
    if !response.ok {
        return Err(format!(
            "local status readback failed: {}",
            response.message
        ));
    }
    response
        .payload
        .ok_or_else(|| "local status response did not include a payload".to_owned())
}

async fn status(path: &Path, json_output: bool) -> Result<(), BootstrapError> {
    let config = config::Config::from_toml(path)?;
    match fetch_status_snapshot(&config).await {
        Ok(value) => {
            let snapshot = sanitize_status_value(&value);
            if json_output {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&snapshot).unwrap_or_else(|_| "{}".to_owned())
                );
            } else {
                print_status_human(&snapshot, &config, Some(path));
            }
            let proxy_status = snapshot
                .get("proxy")
                .and_then(|proxy| proxy.get("status"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unready");
            if proxy_status == "unready" {
                return Err(command_error(
                    EXIT_VALIDATION,
                    "proxy is reachable but not ready",
                ));
            }
            Ok(())
        }
        Err(fetch_error) => {
            // Server unreachable: fall back to static local configuration.
            // Provider rows are honestly unknown; only the enabled state is
            // known without live health evidence.
            if is_auth_or_malformed_status_error(&fetch_error) {
                return Err(command_error(EXIT_VALIDATION, fetch_error));
            }
            let snapshot = offline_status_snapshot(&config);
            if json_output {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&snapshot).unwrap_or_else(|_| "{}".to_owned())
                );
            } else {
                print_offline_status_human(&snapshot, &config, Some(path));
            }
            Err(command_error(EXIT_CONTROL_UNAVAILABLE, fetch_error))
        }
    }
}

fn is_auth_or_malformed_status_error(detail: &str) -> bool {
    detail.contains("authentication failed")
        || detail.contains("malformed")
        || detail.contains("too large")
        || detail.contains("invalid control response")
        || detail.contains("control response was malformed")
        || detail.contains("does not own the control socket")
}

fn sanitize_status_value(value: &Value) -> Value {
    // The server snapshot is already secret-free by construction; this
    // projection is the CLI's second line of defense. It removes
    // secret-shaped material a payload may still carry without touching the
    // published status fields.
    crate::operations::status::redact_status_projection(value)
}

fn offline_status_snapshot(config: &config::Config) -> Value {
    use crate::operations::status as status_service;
    let providers: Vec<status_service::OfflineProviderFacts> = config
        .providers
        .iter()
        .map(
            |(provider_id, provider)| status_service::OfflineProviderFacts {
                provider_id: provider_id.clone(),
                total_accounts: provider.accounts.len(),
                enabled_accounts: provider
                    .accounts
                    .iter()
                    .filter(|account| account.enabled)
                    .count(),
            },
        )
        .collect();
    // The fallback is the server's own typed projection, so the offline
    // shape cannot drift from the published schema.
    let snapshot =
        status_service::offline_snapshot(&providers, &local_base_url(config), PACKAGE_VERSION);
    let value = serde_json::to_value(&snapshot).unwrap_or(Value::Null);
    sanitize_status_value(&value)
}

fn local_base_url(config: &config::Config) -> String {
    let host = match config.server.host.as_str() {
        "0.0.0.0" => "127.0.0.1",
        "::" => "::1",
        value => value,
    };
    format!(
        "http://{}:{}",
        config::http_authority_host(host),
        config.server.port
    )
}

fn display_base_url(raw: &str, config: &config::Config) -> String {
    if raw.is_empty() {
        return local_base_url(config);
    }
    // Resolve wildcard binds to loopback for local operator display without
    // mutating the machine-readable snapshot.
    raw.replace("0.0.0.0", "127.0.0.1").replace("[::]", "[::1]")
}

fn print_status_human(snapshot: &Value, config: &config::Config, config_path: Option<&Path>) {
    let proxy = snapshot.get("proxy").unwrap_or(&Value::Null);
    let runtime = snapshot.get("runtime").unwrap_or(&Value::Null);
    let version = proxy
        .get("version")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(PACKAGE_VERSION);
    let proxy_status = proxy
        .get("status")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("unready");
    let base_url = display_base_url(
        proxy
            .get("base_url")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(""),
        config,
    );
    let uptime = proxy
        .get("uptime_seconds")
        .and_then(serde_json::Value::as_f64)
        .and_then(format_compact_duration)
        .unwrap_or_else(|| "-".to_owned());
    let models = proxy
        .get("model_count")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let routable = proxy
        .get("routable_accounts")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let enabled = proxy
        .get("enabled_accounts")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    println!(
        "EggPool {version}  {proxy_status}  {base_url}  uptime={uptime}  models={models}  accounts={routable}/{enabled}"
    );
    let billing = snapshot.get("billing").unwrap_or(&Value::Null);
    let configured = billing
        .get("configured")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| config.billing.is_deliverable_near(config_path));
    let count = |name| {
        billing
            .get(name)
            .and_then(Value::as_i64)
            .map_or_else(|| "unknown".to_owned(), |value| value.to_string())
    };
    println!(
        "Billing: {} pending={} failed={}",
        if configured {
            "configured"
        } else {
            "not configured"
        },
        count("pending"),
        count("failed"),
    );
    if let Some(providers) = snapshot.get("providers").and_then(Value::as_array) {
        for provider in providers {
            let id = provider
                .get("provider_id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("?");
            let status = provider
                .get("status")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown");
            let provider_routable = provider
                .get("routable_accounts")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            let provider_enabled = provider
                .get("enabled_accounts")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            let model_text = provider
                .get("model_count")
                .and_then(serde_json::Value::as_u64)
                .map_or("?".to_owned(), |count| count.to_string());
            let probe_text = provider
                .get("last_probe_latency_ms")
                .and_then(serde_json::Value::as_u64)
                .map_or("-".to_owned(), |latency| format!("{latency}ms"));
            let age_text = provider
                .get("last_probe_age_seconds")
                .and_then(serde_json::Value::as_u64)
                .map_or("never".to_owned(), format_compact_age);
            let reason = provider
                .get("reason_code")
                .and_then(serde_json::Value::as_str)
                .map_or(String::new(), |reason| format!("  reason={reason}"));
            println!(
                "{id}  {status}  accounts={provider_routable}/{provider_enabled}  models={model_text}  probe={probe_text}  age={age_text}{reason}"
            );
        }
    }
    let generation = runtime
        .get("generation")
        .and_then(serde_json::Value::as_u64)
        .map_or("-".to_owned(), |id| id.to_string());
    let reload = runtime
        .get("reload")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("unknown");
    let tasks = runtime
        .get("tasks")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("unknown");
    let db = runtime
        .get("db")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("unknown");
    let retiring = runtime
        .get("retiring")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    println!(
        "Runtime: generation={generation} reload={reload} tasks={tasks} db={db} retiring={retiring}"
    );
}

fn print_offline_status_human(
    snapshot: &Value,
    config: &config::Config,
    config_path: Option<&Path>,
) {
    let proxy = snapshot.get("proxy").unwrap_or(&Value::Null);
    let version = proxy
        .get("version")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(PACKAGE_VERSION);
    let base_url = display_base_url(
        proxy
            .get("base_url")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(""),
        config,
    );
    println!("EggPool {version}  unavailable  {base_url}");
    println!(
        "Billing: {} pending=unknown failed=unknown",
        if config.billing.is_deliverable_near(config_path) {
            "configured"
        } else {
            "not configured"
        },
    );
    if let Some(providers) = snapshot.get("providers").and_then(Value::as_array) {
        for provider in providers {
            let id = provider
                .get("provider_id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("?");
            let status = provider
                .get("status")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown");
            let enabled = provider
                .get("enabled_accounts")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            if status == "disabled" {
                println!("{id}  disabled  accounts=0/{enabled}");
            } else {
                println!("{id}  unknown  accounts=?/{enabled}");
            }
        }
    }
}

fn format_compact_duration(seconds: f64) -> Option<String> {
    let total = whole_seconds(seconds)?;
    if total >= 3600 {
        Some(format!("{}h{}m", total / 3600, (total % 3600) / 60))
    } else if total >= 60 {
        Some(format!("{}m{}s", total / 60, total % 60))
    } else {
        Some(format!("{total}s"))
    }
}

fn format_compact_age(seconds: u64) -> String {
    if seconds >= 3600 {
        format!("{}h{}m", seconds / 3600, (seconds % 3600) / 60)
    } else if seconds >= 60 {
        format!("{}m", seconds / 60)
    } else {
        format!("{seconds}s")
    }
}

fn print_runtime_status(value: &Value) {
    let server = value.get("server").unwrap_or(&Value::Null);
    let memory = value.get("memory").unwrap_or(&Value::Null);
    let processes = value.get("processes").unwrap_or(&Value::Null);
    let db = value.get("db").unwrap_or(&Value::Null);
    let routing = value.get("routing_runtime").unwrap_or(&Value::Null);
    println!("=== EggPool Runtime Status ===\n");
    println!("  PID:            {}", display_value(server.get("pid")));
    println!(
        "  Uptime:         {}",
        format_duration(server.get("uptime_seconds"))
    );
    println!(
        "  Server Threads: {}",
        display_value(server.get("configured_server_threads"))
    );
    println!(
        "  Rust:           {}",
        display_value(server.get("rust_version"))
    );
    println!(
        "  RSS:            {}",
        format_bytes(memory.get("rss_bytes"))
    );
    println!(
        "  VMS:            {}",
        format_bytes(memory.get("vms_bytes"))
    );
    println!(
        "  Open FDs:       {}",
        display_value(memory.get("open_fd_count"))
    );
    println!(
        "  Threads:        {}",
        display_value(memory.get("thread_count"))
    );
    println!(
        "\n  EggPool Processes: {} (expected: {})",
        display_value(processes.get("eggpool_process_count")),
        display_value(processes.get("expected_worker_process_count"))
    );
    println!("\n  Background Tasks:");
    match value.get("background_tasks").and_then(Value::as_array) {
        Some(tasks) if !tasks.is_empty() => {
            for task in tasks {
                println!("    {}", display_value(task.get("name")));
            }
        }
        _ => println!("    (none)"),
    }
    println!("\n  DB Path:        {}", display_value(db.get("path")));
    println!(
        "  DB Size:        {}",
        format_bytes(db.get("file_size_bytes"))
    );
    println!(
        "  WAL Size:       {}",
        format_bytes(db.get("wal_size_bytes"))
    );
    println!(
        "\n  Pending Requests:   {}",
        display_value(routing.get("pending_count"))
    );
    println!(
        "  Active Reservations: {}",
        display_value(routing.get("active_reservations_count"))
    );
    println!(
        "  Reserved (μ$):      {}",
        display_value(routing.get("reserved_microdollars"))
    );
    let outbound = value.get("outbound_client").unwrap_or(&Value::Null);
    let provider_pool = value.get("provider_client_pool").unwrap_or(&Value::Null);
    println!("\n  Network:");
    println!(
        "    Outbound builds:   {}",
        display_value(outbound.get("build_count"))
    );
    println!(
        "    Outbound requests: {}",
        display_value(outbound.get("request_count"))
    );
    println!(
        "    Outbound errors:   {}",
        display_value(outbound.get("error_count"))
    );
    println!(
        "    Provider clients:  {}",
        display_value(provider_pool.get("build_count"))
    );
    if let Some(errors) = value.get("probe_errors").and_then(Value::as_array)
        && !errors.is_empty()
    {
        println!("\n  Probe Errors:");
        for error in errors {
            println!("    - {}", display_value(Some(error)));
        }
    }
}

fn display_value(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Number(value)) => value.to_string(),
        Some(Value::Bool(value)) => value.to_string(),
        Some(Value::Null) | None => "N/A".to_owned(),
        Some(value) => value.to_string(),
    }
}

fn format_duration(value: Option<&Value>) -> String {
    let Some(seconds) = value.and_then(Value::as_f64) else {
        return "N/A".to_owned();
    };
    let Some(total) = whole_seconds(seconds) else {
        return "N/A".to_owned();
    };
    if total >= 3600 {
        format!("{}h {}m", total / 3600, (total % 3600) / 60)
    } else if total >= 60 {
        format!("{}m {}s", total / 60, total % 60)
    } else {
        format!("{total}s")
    }
}

fn format_bytes(value: Option<&Value>) -> String {
    let Some(bytes) = value.and_then(Value::as_u64) else {
        return "N/A".to_owned();
    };
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::{
        EXIT_VALIDATION, OnboardingKeyAction, PUBLIC_LISTENER_WARNING, apply_onboarding_server_key,
        format_compact_duration, format_duration, inherited_capacity_notice_near,
        lifecycle_timeout, listener_bind_scope, listener_summary, local_base_url, mutation_error,
        onboarding_credential_guidance, retired_configuration_check_line,
        retired_configuration_notice, should_generate_legacy_server_key,
        should_warn_public_listener, whole_seconds,
    };
    use crate::{
        deployment::{CapacityPosture, DeploymentProfile, capacity_inherit_value},
        operations::config_mutation::{self, MutationError},
    };
    use serde_json::json;
    use std::fs;

    #[test]
    fn modelinfo_mutation_presentation_is_secret_free_and_stable() {
        assert_eq!(
            super::modelinfo_benchmark_set_result("model-a"),
            json!({"ok":true,"action":"benchmark.set","model_id":"model-a"})
        );
        assert_eq!(
            super::modelinfo_benchmark_clear_result("model-a", 2),
            json!({"ok":true,"action":"benchmark.clear","model_id":"model-a","removed":2})
        );
        assert_eq!(
            super::modelinfo_fact_set_result("model-a", &["family", "license"]),
            json!({"ok":true,"action":"fact.set","model_id":"model-a","fields":["family","license"]})
        );
        assert_eq!(
            super::modelinfo_benchmarks_hidden_result("model-a", true),
            json!({"ok":true,"action":"hide-benchmarks","model_id":"model-a","hidden":true})
        );
        let human = super::modelinfo_mutation_human(
            "fact-set",
            &json!({"model_id":"model-a","fields":["operator_note"],"note":"secret-sentinel"}),
        );
        assert_eq!(human, "Operator-supplied model facts updated for model-a.");
        assert!(!human.contains("secret-sentinel"));
        assert_eq!(
            super::modelinfo_mutation_human(
                "hide-benchmarks",
                &json!({"model_id":"model-a","hidden":false}),
            ),
            "Benchmark sources are visible for model model-a."
        );
    }

    #[test]
    fn check_config_model_info_line_names_only_enabled_inert_sources() {
        let mut config = crate::config::Config::default();
        let enabled = super::model_info_sources_check_line(&config);
        assert!(enabled.contains("openrouter"));
        assert!(enabled.contains("no fetcher"));
        config.model_info.sources.openrouter.api_key = Some("secret-sentinel".to_owned());
        assert!(!super::model_info_sources_check_line(&config).contains("secret-sentinel"));
        config.model_info.sources.openrouter.enabled = false;
        assert_eq!(
            super::model_info_sources_check_line(&config),
            "No inert external model-info sources enabled."
        );
    }

    #[test]
    fn local_base_url_brackets_ipv6_hosts_and_maps_wildcards() {
        let mut config = crate::config::Config::default();
        config.server.port = 11300;
        for (host, expected) in [
            ("0.0.0.0", "http://127.0.0.1:11300"),
            ("::", "http://[::1]:11300"),
            ("[::]", "http://[::]:11300"),
            ("::1", "http://[::1]:11300"),
            ("[::1]", "http://[::1]:11300"),
        ] {
            config.server.host = host.to_owned();
            assert_eq!(local_base_url(&config), expected, "host={host}");
        }
    }

    #[test]
    fn listener_posture_classifies_bind_scopes_and_warning_eligibility() {
        let hosts = [
            ("127.0.0.1", "loopback", true),
            ("127.255.255.255", "loopback", true),
            ("::1", "loopback", true),
            ("::ffff:127.0.0.5", "loopback", true),
            ("0.0.0.0", "wildcard", false),
            ("::", "wildcard", false),
            ("[::]", "wildcard", false),
            ("192.0.2.25", "specific host", false),
        ];
        let profiles = [
            DeploymentProfile::Local,
            DeploymentProfile::PublicInvited,
            DeploymentProfile::PublicPaid,
        ];
        let no_proxies: &[String] = &[];
        let proxies = vec!["203.0.113.7".to_owned()];

        for (host, expected_scope, loopback) in hosts {
            assert_eq!(listener_bind_scope(host), expected_scope, "{host}");
            for profile in profiles {
                assert_eq!(
                    should_warn_public_listener(profile, host, no_proxies),
                    profile.is_operator_public() && !loopback,
                    "profile={}, host={host}",
                    profile.as_str()
                );
                assert!(
                    !should_warn_public_listener(profile, host, &proxies),
                    "a declared proxy suppresses the warning: profile={}, host={host}",
                    profile.as_str()
                );
            }
        }
        assert_eq!(
            listener_summary("0.0.0.0", true),
            "wildcard bind; trusted proxy: declared"
        );
        assert!(!listener_summary("0.0.0.0", true).contains("203.0.113.7"));
        assert_eq!(
            PUBLIC_LISTENER_WARNING,
            "Warning: inference credentials traverse this operator-public listener in clear text; terminate TLS in front of the instance and declare the proxy peer in [security].trusted_proxies."
        );
    }

    #[test]
    fn inherited_capacity_notice_is_limited_to_operator_public_profiles() {
        let mut config = crate::config::Config::default();
        assert_eq!(inherited_capacity_notice_near(&config, None), None);

        for profile in [
            DeploymentProfile::PublicInvited,
            DeploymentProfile::PublicPaid,
        ] {
            config.deployment.profile = profile.as_str().to_owned();
            let notice = inherited_capacity_notice_near(&config, None)
                .expect("inherited public posture warns");
            assert!(notice.contains(crate::deployment::capacity_config_key()));
            assert!(!notice.contains("account"));
            assert!(!notice.contains("http"));

            config.deployment.capacity = CapacityPosture::Local.as_str().to_owned();
            assert_eq!(inherited_capacity_notice_near(&config, None), None);
            config.deployment.capacity = capacity_inherit_value().to_owned();
        }
    }

    #[test]
    fn declared_capacity_scenario_line_is_limited_to_explicit_public_posture() {
        let mut config = crate::config::Config::default();
        config.admission_fairness.global_requests_per_minute = Some(1_200);
        let declared_public = crate::deployment::ResolvedCapacity {
            posture: CapacityPosture::Public,
            declaration: crate::deployment::CapacityDeclaration::Declared,
        };
        assert_eq!(
            super::declared_capacity_scenario_line(&config, &declared_public),
            Some(
                "Declared-public scenario (not a measurement): effective global admission rate = 1200 requests/minute; scenario duration assumption = 1 second (illustrative); scenario concurrency = 20 requests."
                    .to_owned()
            )
        );

        for capacity in [
            crate::deployment::ResolvedCapacity {
                posture: CapacityPosture::Local,
                declaration: crate::deployment::CapacityDeclaration::Declared,
            },
            crate::deployment::ResolvedCapacity {
                posture: CapacityPosture::Local,
                declaration: crate::deployment::CapacityDeclaration::Inherited,
            },
            crate::deployment::ResolvedCapacity {
                posture: CapacityPosture::Public,
                declaration: crate::deployment::CapacityDeclaration::Inherited,
            },
        ] {
            assert_eq!(
                super::declared_capacity_scenario_line(&config, &capacity),
                None
            );
        }

        config.deployment.profile = DeploymentProfile::PublicInvited.as_str().to_owned();
        config.deployment.capacity = capacity_inherit_value().to_owned();
        let inherited_public = config
            .capacity()
            .expect("inherited public posture resolves");
        assert_eq!(
            super::declared_capacity_scenario_line(&config, &inherited_public),
            None
        );
        assert_eq!(
            inherited_capacity_notice_near(&config, None).as_deref(),
            Some(
                "Warning: this operator-public instance inherits its capacity posture; set [deployment].capacity explicitly to declare it."
            )
        );
    }

    #[test]
    fn the_retired_configuration_notice_names_the_key_and_the_release() {
        let mut config = crate::config::Config::default();
        assert_eq!(retired_configuration_notice(&config), None);

        config.database.retired_worker_threads = Some(7);
        let notice = retired_configuration_notice(&config).expect("the retired key is reported");
        assert!(notice.contains(crate::config::RETIRED_WORKER_THREADS_KEY));
        assert!(notice.contains(crate::config::RETIRED_WORKER_THREADS_LAST_ACCEPTED_RELEASE));
        assert!(!notice.contains('7'));
    }

    #[test]
    fn the_retired_attestation_notice_names_only_the_key_and_the_release() {
        let mut config = crate::config::Config::default();
        assert_eq!(retired_configuration_notice(&config), None);

        let mut provider = crate::config::ProviderConfig {
            id: "provider-a".into(),
            ..Default::default()
        };
        for name in ["account-a", "account-b"] {
            provider.accounts.push(crate::config::AccountConfig {
                name: name.into(),
                retired_redistribution_approved: Some(true),
                ..Default::default()
            });
        }
        config.providers.insert("provider-a".into(), provider);
        let notice = retired_configuration_notice(&config).expect("the retired key is reported");
        assert!(notice.contains(crate::config::RETIRED_REDISTRIBUTION_APPROVED_KEY));
        assert!(
            notice.contains(crate::config::RETIRED_REDISTRIBUTION_APPROVED_LAST_ACCEPTED_RELEASE)
        );
        assert!(!notice.contains("true"));
        assert!(!notice.contains("account-a"));
        // One bounded notice for the file, however many accounts carry it.
        assert_eq!(notice.lines().count(), 1, "{notice}");
        let line = retired_configuration_check_line(&config);
        assert!(line.contains(crate::config::RETIRED_REDISTRIBUTION_APPROVED_KEY));
        assert!(
            line.contains(crate::config::RETIRED_REDISTRIBUTION_APPROVED_LAST_ACCEPTED_RELEASE)
        );
        assert!(!line.contains("true"));
    }

    #[test]
    fn the_retired_model_info_notices_name_each_key_and_the_release() {
        let mut config = crate::config::Config::default();
        config.model_info.retired_refresh_interval_s = Some(12345);
        config.model_info.retired_include_in_models_endpoint = Some(false);
        config.model_info.retired_store_raw_observations = Some(true);
        let notice = retired_configuration_notice(&config).expect("retired keys are reported");
        assert_eq!(notice.lines().count(), 3, "{notice}");
        for key in [
            crate::config::RETIRED_MODEL_INFO_REFRESH_INTERVAL_KEY,
            crate::config::RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_KEY,
            crate::config::RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_KEY,
        ] {
            assert_eq!(notice.matches(key).count(), 1, "{notice}");
        }
        for release in [
            crate::config::RETIRED_MODEL_INFO_REFRESH_INTERVAL_LAST_ACCEPTED_RELEASE,
            crate::config::RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_LAST_ACCEPTED_RELEASE,
            crate::config::RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_LAST_ACCEPTED_RELEASE,
        ] {
            assert!(notice.contains(release), "{notice}");
        }
        assert!(!notice.contains("12345"), "{notice}");
        assert!(!notice.contains("true"), "{notice}");
        assert!(!notice.contains("false"), "{notice}");
        let line = retired_configuration_check_line(&config);
        assert_eq!(line.lines().count(), 1, "{line}");
        for key in [
            crate::config::RETIRED_MODEL_INFO_REFRESH_INTERVAL_KEY,
            crate::config::RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_KEY,
            crate::config::RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_KEY,
        ] {
            assert_eq!(line.matches(key).count(), 1, "{line}");
        }
        assert!(!line.contains("12345"), "{line}");
        assert!(!line.contains("true"), "{line}");
        assert!(!line.contains("false"), "{line}");
    }

    #[test]
    fn the_retired_configuration_check_line_reports_a_clean_file() {
        let config = crate::config::Config::default();
        assert_eq!(retired_configuration_check_line(&config), "none");

        let mut carrying = crate::config::Config::default();
        carrying.database.retired_worker_threads = Some(7);
        let line = retired_configuration_check_line(&carrying);
        assert!(line.contains(crate::config::RETIRED_WORKER_THREADS_KEY));
        assert!(line.contains(crate::config::RETIRED_WORKER_THREADS_LAST_ACCEPTED_RELEASE));
        assert!(!line.contains('7'));
    }
    #[test]
    fn interruption_bypasses_validation_exit_code() {
        let error = mutation_error(MutationError::Interrupted, EXIT_VALIDATION);
        assert_eq!(error.exit_code(), 130);
        assert_eq!(error.to_string(), "Interrupted.");
        assert!(!error.to_string().contains("configuration file"));
    }

    #[test]
    fn ordinary_mutation_errors_keep_caller_exit_code() {
        let error = mutation_error(MutationError::Invalid("bad value".into()), EXIT_VALIDATION);
        assert_eq!(error.exit_code(), EXIT_VALIDATION);
    }

    #[test]
    fn onboarding_writes_a_server_key_only_for_a_legacy_database() {
        assert!(should_generate_legacy_server_key(
            Some("legacy_unmigrated"),
            false
        ));
        assert!(!should_generate_legacy_server_key(
            Some("admin_initialized"),
            false
        ));
        assert!(!should_generate_legacy_server_key(Some("managed"), false));
        assert!(!should_generate_legacy_server_key(
            Some("fresh_uninitialized"),
            true
        ));
        assert!(!should_generate_legacy_server_key(None, true));
    }

    #[test]
    fn fresh_onboarding_does_not_write_a_server_key_before_bootstrap() {
        let directory = tempfile::tempdir().expect("temporary config directory");
        let path = directory.path().join("config.toml");
        config_mutation::init_config(&path, false).expect("config initializes");
        let before = fs::read(&path).expect("config reads");
        let action = apply_onboarding_server_key(&path, None, true).expect("key decision");
        assert_eq!(action, OnboardingKeyAction::Skipped);
        assert_eq!(fs::read(&path).expect("config rereads"), before);
        assert!(
            config_mutation::read_server_key(&path)
                .expect("key reads")
                .is_none()
        );
    }

    #[test]
    fn initialized_onboarding_does_not_write_a_server_key() {
        let directory = tempfile::tempdir().expect("temporary config directory");
        let path = directory.path().join("config.toml");
        config_mutation::init_config(&path, false).expect("config initializes");
        let before = fs::read(&path).expect("config reads");
        let action =
            apply_onboarding_server_key(&path, Some("managed"), false).expect("key decision");
        assert_eq!(action, OnboardingKeyAction::Skipped);
        assert_eq!(fs::read(&path).expect("config rereads"), before);
    }

    #[test]
    fn bootstrap_leaves_an_existing_server_key_unchanged() {
        let directory = tempfile::tempdir().expect("temporary config directory");
        let path = directory.path().join("config.toml");
        config_mutation::init_config(&path, false).expect("config initializes");
        assert!(
            config_mutation::write_server_key(&path, "existing-server-key")
                .expect("existing key writes")
        );
        let before = fs::read(&path).expect("config reads");
        let action = apply_onboarding_server_key(&path, None, true).expect("key decision");
        assert_eq!(action, OnboardingKeyAction::LeftExisting);
        assert_eq!(fs::read(&path).expect("config rereads"), before);
        let guidance = onboarding_credential_guidance(true, "127.0.0.1:11300");
        assert!(guidance.contains("/login"));
        assert!(guidance.contains("is not the inference credential"));
        for line in guidance.lines() {
            if line.contains("EGGPOOL_API_KEY") {
                assert!(
                    !line.to_ascii_lowercase().contains("server"),
                    "guidance must not export the server key: {line}"
                );
            }
        }
    }

    #[test]
    fn legacy_onboarding_still_writes_a_missing_server_key() {
        let directory = tempfile::tempdir().expect("temporary config directory");
        let path = directory.path().join("config.toml");
        config_mutation::init_config(&path, false).expect("config initializes");
        let action = apply_onboarding_server_key(&path, Some("legacy_unmigrated"), false)
            .expect("key decision");
        assert_eq!(action, OnboardingKeyAction::Generated);
        assert!(
            config_mutation::read_server_key(&path)
                .expect("key reads")
                .is_some()
        );
    }

    #[test]
    fn non_finite_seconds_are_rejected_instead_of_reading_as_a_delay() {
        assert_eq!(whole_seconds(f64::NAN), None);
        assert_eq!(whole_seconds(f64::INFINITY), None);
        assert_eq!(whole_seconds(f64::NEG_INFINITY), None);
        assert_eq!(whole_seconds(-1.0), None);
        assert_eq!(whole_seconds(u64::MAX as f64), None);
        assert_eq!(whole_seconds(0.0), Some(0));
        assert_eq!(whole_seconds(12.9), Some(12));
    }

    #[test]
    fn a_non_finite_duration_is_not_rendered_as_a_zero_delay() {
        assert_eq!(format_compact_duration(f64::NAN), None);
        assert_eq!(format_compact_duration(f64::INFINITY), None);
        assert_eq!(format_compact_duration(12.5), Some("12s".to_owned()));
        assert_eq!(format_duration(None), "N/A");
        assert_eq!(format_duration(Some(&json!(12.5))), "12s");
    }

    #[test]
    fn a_non_finite_or_out_of_range_timeout_is_rejected_through_the_validation_path() {
        for seconds in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, 0.0, -1.0] {
            let error = lifecycle_timeout(seconds).expect_err("rejected timeout");
            assert_eq!(error.exit_code(), EXIT_VALIDATION);
        }
        assert!(lifecycle_timeout(30.0).is_ok());
    }

    #[test]
    fn sqlite_state_prechecks_ignore_the_inert_postgres_database_path() {
        let directory = tempfile::tempdir().expect("temporary stateless config directory");
        let missing = directory.path().join("missing.sqlite3");
        let existing = directory.path().join("existing.sqlite3");
        fs::write(&existing, b"").expect("existing SQLite fixture writes");
        let mut config = crate::config::Config::default();
        config.database.path = missing.display().to_string();

        assert!(
            super::sqlite_database_file_absent(&config),
            "a missing SQLite file is absent"
        );
        assert!(
            super::sqlite_database_path_absent(&config),
            "a missing SQLite path is absent"
        );

        config.database.backend = crate::config::DatabaseBackend::Postgres;
        config.database.url_env = Some("EGGPOOL_TEST_STATE_PRECHECK_URL".to_owned());
        assert!(
            !super::sqlite_database_file_absent(&config),
            "PostgreSQL must not treat the inert SQLite path as a missing database"
        );
        assert!(
            !super::sqlite_database_path_absent(&config),
            "PostgreSQL must not treat the inert SQLite path as a missing database"
        );

        config.database.path = existing.display().to_string();
        config.database.backend = crate::config::DatabaseBackend::Sqlite;
        assert!(!super::sqlite_database_file_absent(&config));
        assert!(!super::sqlite_database_path_absent(&config));
    }

    #[cfg(feature = "postgres")]
    #[test]
    fn check_config_resolves_the_postgres_url_from_the_adjacent_env_file() {
        let directory = tempfile::tempdir().expect("temporary config directory");
        let config_path = directory.path().join("config.toml");
        let env_name = format!(
            "EGGPOOL_TEST_CHECK_CONFIG_POSTGRES_URL_{}",
            std::process::id()
        );
        let mut config = crate::config::Config::default();
        config.database.backend = crate::config::DatabaseBackend::Postgres;
        config.database.url_env = Some(env_name.clone());
        fs::write(
            &config_path,
            toml::to_string(&config).expect("PostgreSQL config serializes"),
        )
        .expect("config fixture writes");
        fs::write(
            directory.path().join(".env"),
            format!(
                "{env_name}=postgresql://user-marker:password-marker@host-marker.invalid/eggpool?sslmode=require\n"
            ),
        )
        .expect("env fixture writes");

        super::check_config(&config_path, false)
            .expect("check-config resolves database.url_env from the adjacent env file");
    }

    #[cfg(feature = "postgres")]
    #[tokio::test(flavor = "current_thread")]
    async fn postgres_sqlite_maintenance_commands_refuse_before_local_path_access() {
        fn assert_refusal(
            error: &crate::BootstrapError,
            command: &str,
            sqlite_path: &std::path::Path,
        ) {
            assert_eq!(error.exit_code(), EXIT_VALIDATION);
            let message = error.to_string();
            assert!(message.contains(command), "{message}");
            assert!(message.contains("SQLite-only"), "{message}");
            assert!(
                !message.contains(&sqlite_path.display().to_string()),
                "{message}"
            );
        }

        let directory = tempfile::tempdir().expect("temporary maintenance config directory");
        let config_path = directory.path().join("config.toml");
        let sqlite_path = directory.path().join("not-created/sqlite.sqlite3");
        let mut config = crate::config::Config::default();
        config.database.backend = crate::config::DatabaseBackend::Postgres;
        config.database.url_env = Some("EGGPOOL_TEST_MAINTENANCE_URL".to_owned());
        config.database.path = sqlite_path.display().to_string();
        fs::write(
            &config_path,
            toml::to_string(&config).expect("PostgreSQL config serializes"),
        )
        .expect("config fixture writes");

        let error = super::vacuum(&config_path)
            .await
            .expect_err("vacuum is PostgreSQL-incompatible");
        assert_refusal(&error, "vacuum", &sqlite_path);

        let error = super::backup(&config_path, Some(directory.path().join("backup-output")))
            .await
            .expect_err("backup is PostgreSQL-incompatible");
        assert_refusal(&error, "backup", &sqlite_path);

        let error = super::recover(&config_path, Some(directory.path().join("missing.zip")))
            .await
            .expect_err("recover is PostgreSQL-incompatible");
        assert_refusal(&error, "recover", &sqlite_path);

        let error = super::deploy_backup_cron(
            &config_path,
            crate::cli::DeployBackupCronArgs {
                install: false,
                uninstall: false,
                production: false,
                user: None,
            },
        )
        .expect_err("backup-cron is PostgreSQL-incompatible");
        assert_refusal(&error, "deploy backup-cron", &sqlite_path);
        assert!(
            !sqlite_path.parent().expect("SQLite parent path").exists(),
            "refusals must not create or inspect the SQLite path"
        );
    }
}
