use std::{ffi::OsString, path::PathBuf};

use clap::{ArgAction, CommandFactory, Parser, Subcommand, error::ErrorKind};

use crate::version::PACKAGE_VERSION;

/// The complete EggPool command parser.
#[derive(Debug, Parser)]
#[command(name = "eggpool", version = PACKAGE_VERSION, about = "EggPool - self-hosted router that combines authorized LLM provider accounts.", disable_help_subcommand = true)]
pub struct Cli {
    /// Path to the TOML configuration file.
    #[arg(
        long,
        global = true,
        value_name = "PATH",
        help = "Path to the TOML configuration file. Falls back to $EGGPOOL_CONFIG, then ~/.config/eggpool/config.toml, then ./config.toml."
    )]
    pub config: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    Serve(ServeArgs),
    Connect(ConnectArgs),
    Logout {
        target: Option<String>,
    },
    #[command(name = "check-config")]
    CheckConfig(CheckConfigArgs),
    Edit,
    Getkey,
    Newkey(NewkeyArgs),
    #[command(subcommand)]
    Configsetup(ConfigsetupCommand),
    #[command(name = "configremote")]
    Configremote(ConfigremoteArgs),
    Deploy(DeployArgs),
    #[command(subcommand)]
    Accounts(AccountsCommand),
    #[command(subcommand)]
    Dashboard(DashboardCommand),
    #[command(subcommand)]
    Db(DbCommand),
    #[command(subcommand)]
    Models(ModelsCommand),
    #[command(subcommand)]
    Modelinfo(ModelInfoCommand),
    #[command(subcommand)]
    Stats(StatsCommand),
    #[command(subcommand)]
    Users(UsersCommand),
    /// Export content-free gateway administration and inference facts.
    #[command(subcommand)]
    Audit(AuditCommand),
    /// Export durable billing settlement facts as bounded JSON Lines.
    #[command(subcommand)]
    Settlements(SettlementsCommand),
    /// Export the current operator tariff listing as bounded JSON Lines.
    #[command(subcommand)]
    Tariff(TariffCommand),
    Onboard(OnboardArgs),
    Croncheck,
    EnsureRunning,
    Migrate,
    Stop(TimeoutArgs),
    Restart(TimeoutArgs),
    #[command(name = "init-config")]
    InitConfig {
        target: Option<PathBuf>,
        #[arg(long)]
        force: bool,
    },
    Help,
    Recover {
        source: Option<PathBuf>,
    },
    Uninstall(UninstallArgs),
    Update(UpdateArgs),
    #[command(name = "install-provenance", hide = true)]
    InstallProvenance {
        /// Emit bounded tab-separated fields for installer automation.
        #[arg(long)]
        shell: bool,
    },
    Set {
        key: String,
        value: String,
    },
    Rehash {
        #[arg(long)]
        json: bool,
    },
    RuntimeStatus {
        #[arg(long)]
        json: bool,
    },
    Status {
        #[arg(long)]
        json: bool,
    },
    Backup {
        #[arg(long, value_name = "DIR")]
        output_dir: Option<PathBuf>,
    },
    Version,
}

#[derive(Debug, clap::Args)]
pub struct CheckConfigArgs {
    /// Fail when an external model-info source, pricing catalog, or update
    /// checker is enabled. Does not rewrite the file or block operator
    /// providers.
    #[arg(long)]
    pub local: bool,
}

#[derive(Debug, Subcommand)]
pub enum AuditCommand {
    /// Write content-free administration and inference rows to stdout.
    Export(AuditExportArgs),
}

#[derive(Debug, clap::Args)]
pub struct AuditExportArgs {
    /// Newest rows to include in each section. The maximum is 2000.
    #[arg(long, default_value_t = 500)]
    pub limit: u32,
    /// Active administrator that authorizes the local export.
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, Subcommand)]
pub enum SettlementsCommand {
    Export(SettlementsExportArgs),
}

#[derive(Debug, clap::Args)]
pub struct SettlementsExportArgs {
    /// Inclusive lower timestamp (ISO date or time).
    #[arg(long)]
    pub since: Option<String>,
    /// Inclusive upper timestamp (ISO date or time).
    #[arg(long)]
    pub until: Option<String>,
    /// Maximum rows to export (clamped to 1..=2000).
    #[arg(long, default_value_t = 500)]
    pub limit: u32,
    /// Output path, or `-` for stdout.
    #[arg(long, default_value = "-", value_name = "PATH|->")]
    pub out: String,
}

#[derive(Debug, Subcommand)]
pub enum TariffCommand {
    /// Write the priced, free, and unpriced tariff states to stdout.
    Export(TariffExportArgs),
}

#[derive(Debug, clap::Args)]
pub struct TariffExportArgs {
    /// Output path, or `-` for stdout.
    #[arg(long, default_value = "-", value_name = "PATH|->")]
    pub out: String,
}

#[derive(Debug, clap::Args)]
pub struct ServeArgs {
    #[arg(long)]
    pub verbose: bool,
    #[arg(long, value_name = "PATH")]
    pub log_file: Option<PathBuf>,
    #[arg(long)]
    pub quiet: bool,
    #[arg(long)]
    pub as_root: bool,
}
#[derive(Debug, clap::Args)]
pub struct ConnectArgs {
    #[arg(long, value_name = "PATH")]
    pub providers: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Option<ConnectCommand>,
}
#[derive(Debug, Subcommand)]
pub enum ConnectCommand {
    List,
}
#[derive(Debug, clap::Args)]
pub struct NewkeyArgs {
    #[arg(long = "show-old")]
    pub show_old: bool,
    /// Print the new key in plaintext. By default only a redacted form is
    /// shown because stdout is captured by logs/systemd/journal.
    #[arg(long = "show-secrets")]
    pub show_secrets: bool,
}
#[derive(Debug, clap::Args)]
pub struct OnboardArgs {
    #[arg(long, value_name = "PATH")]
    pub providers: Option<PathBuf>,
    #[arg(long, default_value = "admin")]
    pub admin_username: String,
    #[arg(long)]
    pub password_stdin: bool,
    #[arg(long)]
    pub show_secret: bool,
}

#[derive(Debug, Subcommand)]
pub enum UsersCommand {
    /// Create the first administrator and personal inference credential.
    Bootstrap(UserPasswordArgs),
    /// Create a member with a temporary password and optional initial profile.
    Add(UserAddArgs),
    /// Disable a user, revoking sessions and personal credentials.
    Disable(UserLifecycleArgs),
    /// Reactivate a disabled user; issue a new personal token separately.
    Enable(UserLifecycleArgs),
    /// Show one local user's non-secret status.
    Show(UserNameArgs),
    /// Show local account names and status without secrets.
    List,
    /// Reset a user's password and revoke their API credentials.
    ResetPassword(UserPasswordArgs),
    /// Issue a new personal API credential. Plaintext is shown once.
    Token(UserTokenArgs),
    /// Revoke every API credential owned by one user.
    Revoke(UserNameArgs),
    /// Retire legacy access after public dashboard access is disabled.
    EnableManaged(UserActorArgs),
    /// Create and assign model-policy profiles.
    #[command(subcommand)]
    Policy(UsersPolicyCommand),
    /// Set or remove durable per-user budget rules.
    #[command(subcommand)]
    Budget(UsersBudgetCommand),
    /// Manage durable commercial plans and assign them to users.
    #[command(subcommand)]
    Plan(UsersPlanCommand),
    /// Set or remove instance-wide budget ceilings intersected with every
    /// per-user rule. Requires an active administrator.
    #[command(subcommand)]
    GlobalBudget(UsersGlobalBudgetCommand),
    /// Show, select, or clear the default profile for newly created members.
    #[command(subcommand)]
    Defaults(UsersDefaultsCommand),
    /// Grant or attach a personal bundled-provider upstream account.
    #[command(subcommand)]
    Upstream(UsersUpstreamCommand),
}

#[derive(Debug, Subcommand)]
pub enum UsersUpstreamCommand {
    /// Set whether members may add a personal upstream account.
    Default(UpstreamDefaultArgs),
    /// Allow, deny, or inherit personal-upstream self-service for one user.
    Grant(UpstreamGrantArgs),
    /// Attach a bundled-provider account that only one user can spend.
    Add(UpstreamAddArgs),
    /// List personal upstream bindings. Secrets are not shown.
    List(UpstreamListArgs),
    /// Withdraw one user's personal upstream account.
    Remove(UpstreamRemoveArgs),
}

#[derive(Debug, clap::Args)]
pub struct UpstreamDefaultArgs {
    #[arg(value_parser = ["allow", "deny"])]
    pub effect: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct UpstreamGrantArgs {
    pub username: String,
    #[arg(value_parser = ["allow", "deny", "inherit"])]
    pub effect: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct UpstreamAddArgs {
    pub username: String,
    #[arg(long)]
    pub provider: String,
    #[arg(long)]
    pub name: String,
    /// Read the upstream secret from stdin. The secret is never an argument.
    #[arg(long)]
    pub secret_stdin: bool,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct UpstreamListArgs {
    pub username: Option<String>,
}

#[derive(Debug, clap::Args)]
pub struct UpstreamRemoveArgs {
    pub username: String,
    #[arg(long)]
    pub provider: String,
    #[arg(long)]
    pub name: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, Subcommand)]
pub enum UsersDefaultsCommand {
    /// Show the default member profile, if one is selected.
    Show,
    /// Apply a profile to members created from now on.
    Set(UserDefaultProfileSetArgs),
    /// Leave future members without a profile (deny by default).
    Clear(UserActorArgs),
}

#[derive(Debug, clap::Args)]
pub struct UserDefaultProfileSetArgs {
    pub profile_id: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, Subcommand)]
pub enum UsersBudgetCommand {
    Set(UserBudgetSetArgs),
    Remove(UserBudgetRemoveArgs),
}

#[derive(Debug, Subcommand)]
pub enum UsersPlanCommand {
    /// Create a plan with its per-window limits.
    Create(UserPlanCreateArgs),
    /// Replace a plan's metadata and limits.
    Update(UserPlanCreateArgs),
    /// List every plan.
    List,
    /// Show one plan and its limits.
    Show(UserPlanShowArgs),
    /// Assign a plan to a user.
    Assign(UserPlanAssignArgs),
    /// Clear a user's plan.
    Unassign(UserPlanUnassignArgs),
    /// Delete a plan that is not assigned.
    Remove(UserPlanRemoveArgs),
}

#[derive(Debug, clap::Args)]
pub struct UserPlanCreateArgs {
    pub plan_id: String,
    #[arg(long)]
    pub name: String,
    #[arg(long, default_value = "")]
    pub description: String,
    /// The model-policy profile the plan grants. Omit for a plan that grants
    /// no profile change.
    #[arg(long)]
    pub policy_profile_id: Option<String>,
    /// Display metadata only. Nothing charges anybody.
    #[arg(long, default_value_t = 0)]
    pub price_microdollars: i64,
    /// Frozen allowance the plan grants when a period opens, in microdollars.
    /// Zero leaves it to --grant-multiplier-bps.
    #[arg(long, default_value_t = 0)]
    pub grant_microdollars: i64,
    /// Allowance multiplier in basis points over the plan price, applied when
    /// --grant-microdollars is zero. For example, 15000 is 150%.
    #[arg(long)]
    pub grant_multiplier_bps: Option<i64>,
    /// Display metadata only.
    #[arg(
        long,
        default_value = "none",
        value_parser = crate::commercial_plan::parse_interval
    )]
    pub interval: String,
    /// One limit, as comma-separated key=value pairs. Repeat the flag for
    /// several limits, for example window=day,max_requests=100.
    #[arg(long = "limit", value_name = "KEY=VALUE,...")]
    pub limits: Vec<String>,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct UserPlanShowArgs {
    pub plan_id: String,
}

#[derive(Debug, clap::Args)]
pub struct UserPlanRemoveArgs {
    pub plan_id: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct UserPlanAssignArgs {
    pub username: String,
    #[arg(long)]
    pub plan_id: String,
    /// The assignment version the operator last read. The assignment fails
    /// closed when the stored version no longer matches.
    #[arg(long)]
    pub expected_version: Option<i64>,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct UserPlanUnassignArgs {
    pub username: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, Subcommand)]
pub enum UsersGlobalBudgetCommand {
    Set(UserGlobalBudgetSetArgs),
    Remove(UserGlobalBudgetRemoveArgs),
}

#[derive(Debug, clap::Args)]
pub struct UserGlobalBudgetSetArgs {
    #[arg(long)]
    pub model_id: Option<String>,
    #[arg(long, value_parser = ["day", "five_hour", "week", "month"])]
    pub window: String,
    #[arg(long)]
    pub max_requests: Option<i64>,
    #[arg(long)]
    pub max_tokens: Option<i64>,
    #[arg(long)]
    pub max_microdollars: Option<i64>,
    #[arg(long)]
    pub max_concurrent: Option<i64>,
    /// `estimated` keeps estimator projections (default, explicit); `hard`
    /// requires a provable worst-case bound and fails closed when the request
    /// or price cannot be bounded.
    #[arg(long, default_value = "estimated", value_parser = ["hard", "estimated"])]
    pub enforcement: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct UserGlobalBudgetRemoveArgs {
    #[arg(long)]
    pub model_id: Option<String>,
    #[arg(long, value_parser = ["day", "five_hour", "week", "month"])]
    pub window: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct UserBudgetSetArgs {
    pub username: String,
    #[arg(long)]
    pub model_id: Option<String>,
    #[arg(long, value_parser = ["day", "five_hour", "week", "month"])]
    pub window: String,
    #[arg(long)]
    pub max_requests: Option<i64>,
    #[arg(long)]
    pub max_tokens: Option<i64>,
    #[arg(long)]
    pub max_microdollars: Option<i64>,
    #[arg(long)]
    pub max_concurrent: Option<i64>,
    /// `estimated` keeps estimator projections (default, explicit); `hard`
    /// requires a provable worst-case bound and fails closed when the request
    /// or price cannot be bounded. Existing rules stay estimated until an
    /// admin explicitly promotes them.
    #[arg(long, default_value = "estimated", value_parser = ["hard", "estimated"])]
    pub enforcement: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct UserBudgetRemoveArgs {
    pub username: String,
    #[arg(long)]
    pub model_id: Option<String>,
    #[arg(long, value_parser = ["day", "five_hour", "week", "month"])]
    pub window: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, Subcommand)]
pub enum UsersPolicyCommand {
    /// Create a named profile with an allow-all or default-deny base.
    Create(PolicyProfileCreateArgs),
    /// Add or replace one exact canonical or model/provider rule.
    Rule(PolicyProfileRuleArgs),
    /// Assign a profile to one local user.
    Assign(PolicyProfileAssignArgs),
    /// Set a permitted client recommendation, or clear it when omitted.
    Prefer(PolicyProfilePreferArgs),
}

#[derive(Debug, clap::Args)]
pub struct PolicyProfileCreateArgs {
    pub id: String,
    pub name: String,
    #[arg(value_parser = ["allow", "deny"])]
    pub default_effect: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct PolicyProfileRuleArgs {
    pub profile_id: String,
    pub model_id: String,
    #[arg(value_parser = ["allow", "deny"])]
    pub effect: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct PolicyProfileAssignArgs {
    pub username: String,
    pub profile_id: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct PolicyProfilePreferArgs {
    pub profile_id: String,
    pub model_id: Option<String>,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct UserPasswordArgs {
    #[arg(default_value = "admin")]
    pub username: String,
    /// Read one password line from stdin instead of prompting on a TTY.
    #[arg(long)]
    pub password_stdin: bool,
    /// Allow one-time token output when stdout is not a TTY.
    #[arg(long)]
    pub show_secret: bool,
}

#[derive(Debug, clap::Args)]
pub struct UserAddArgs {
    pub username: String,
    /// Read the temporary password from stdin instead of prompting on a TTY.
    #[arg(long)]
    pub password_stdin: bool,
    /// Assign an existing model-policy profile in the same transaction.
    #[arg(long)]
    pub profile_id: Option<String>,
    /// Create with no profile even when an instance default exists.
    #[arg(long, conflicts_with = "profile_id")]
    pub no_profile: bool,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct UserLifecycleArgs {
    pub username: String,
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct UserActorArgs {
    #[arg(long, default_value = "admin")]
    pub actor: String,
}

#[derive(Debug, clap::Args)]
pub struct UserTokenArgs {
    pub username: String,
    #[arg(long, default_value = "personal client")]
    pub label: String,
    /// Allow one-time token output when stdout is not a TTY.
    #[arg(long)]
    pub show_secret: bool,
}

#[derive(Debug, clap::Args)]
pub struct UserNameArgs {
    pub username: String,
}
#[derive(Debug, clap::Args)]
pub struct TimeoutArgs {
    #[arg(long, default_value_t = 10.0)]
    pub timeout: f64,
}
#[derive(Debug, clap::Args)]
pub struct UninstallArgs {
    #[arg(long)]
    pub yes: bool,
    #[arg(long = "keep-data")]
    pub keep_data: bool,
    #[arg(long = "keep-config")]
    pub keep_config: bool,
    #[arg(long = "keep-path")]
    pub keep_path: bool,
    #[arg(long = "deploy-artifacts")]
    pub deploy_artifacts: bool,
}
#[derive(Debug, clap::Args)]
pub struct UpdateArgs {
    pub requested_version: Option<String>,
    #[arg(long)]
    pub check: bool,
    #[arg(long = "from-source")]
    pub from_source: bool,
}

#[derive(Debug, Subcommand)]
pub enum AccountsCommand {
    List,
    Status,
    Explain(AccountsExplainArgs),
}
#[derive(Debug, clap::Args)]
pub struct AccountsExplainArgs {
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub protocol: Option<String>,
    #[arg(long)]
    pub scores: bool,
    #[arg(long)]
    pub gates: bool,
}
#[derive(Debug, Subcommand)]
pub enum DashboardCommand {
    Public(DashboardPublicArgs),
}
#[derive(Debug, clap::Args)]
pub struct DashboardPublicArgs {
    #[arg(long, conflicts_with = "off")]
    pub on: bool,
    #[arg(long, conflicts_with = "on")]
    pub off: bool,
}
#[derive(Debug, Subcommand)]
pub enum DbCommand {
    Vacuum,
}
#[derive(Debug, Subcommand)]
pub enum ModelsCommand {
    Refresh,
    /// Read the declared public model offering and its published set.
    Offering {
        #[arg(long)]
        json: bool,
    },
}

/// Inspect or change the model information record and its published facts.
#[derive(Debug, Subcommand)]
pub enum ModelInfoCommand {
    /// List bounded read-only alias rows for one model, optionally filtered to one source.
    Aliases {
        model_id: String,
        /// Restrict the list to aliases from this source.
        #[arg(long)]
        source: Option<String>,
    },
    /// List bounded read-only canonical model-info rows.
    List {
        /// Filter by effective status: fresh, partial, sparse_new, stale, conflicting, or unmatched.
        #[arg(long)]
        status: Option<String>,
    },
    /// Refresh the provider catalog, then materialize bounded model-info rows from it and seed
    /// configured aliases.
    ///
    /// Without flags this runs the explicit full bounded sweep over catalog rows and configured
    /// aliases, independent of automatic gates, TTLs, and max_models_per_cycle.
    Refresh {
        /// Refresh only the provider catalog and skip canonical and alias work; reported canonical
        /// and alias counts are zero.
        #[arg(long = "provider-catalog-only")]
        provider_catalog_only: bool,
    },
    /// Backfill limits over a bounded scan of legacy canonical detail rows.
    Repair {
        /// Maximum rows to scan (default 200).
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Show one canonical model-info row.
    Show { model_id: String },
    /// Set or clear attributed third-party benchmark observations.
    Benchmark(ModelInfoBenchmarkArgs),
    /// Set operator-supplied facts for an existing catalog model.
    Fact(ModelInfoFactArgs),
    /// Hide or republish every benchmark source for one model.
    ///
    /// Requires --hidden <true|false>. The setting covers every benchmark source for the model,
    /// stored rows are kept, and the write is audited.
    HideBenchmarks {
        model_id: String,
        /// Required: true hides every benchmark source for the model; false republishes them.
        #[arg(long, action = ArgAction::Set)]
        hidden: bool,
        #[arg(long)]
        json: bool,
    },
}

/// Set or clear attributed third-party benchmark observations for one model.
#[derive(Debug, clap::Args)]
pub struct ModelInfoBenchmarkArgs {
    #[command(subcommand)]
    pub command: ModelInfoBenchmarkCommand,
}

/// Manage benchmark observation rows for one model.
#[derive(Debug, Subcommand)]
pub enum ModelInfoBenchmarkCommand {
    /// Set one attributed benchmark row; requires --name, --score, --source, and --observed-at.
    ///
    /// At most 32 benchmark rows are retained per model. The row is validated with the public
    /// reader's own rules, so a written row is publishable, and the write is audited.
    Set {
        model_id: String,
        /// Benchmark name (at most 128 characters).
        #[arg(long)]
        name: String,
        /// Numeric benchmark score.
        #[arg(long)]
        score: f64,
        /// Attributed benchmark source (at most 128 characters).
        #[arg(long)]
        source: String,
        /// Observation timestamp recorded with the row.
        #[arg(long = "observed-at")]
        observed_at: String,
        #[arg(long)]
        json: bool,
    },
    /// Clear benchmark rows: pair --name with --source to clear one row, or omit both to clear all
    /// rows.
    ///
    /// Providing only one of --name or --source is refused with a typed selector error; the write
    /// is audited.
    Clear {
        model_id: String,
        /// Benchmark name; pair with --source to clear exactly one row.
        #[arg(long)]
        name: Option<String>,
        /// Benchmark source; pair with --name to clear exactly one row.
        #[arg(long)]
        source: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

/// Inspect or set operator-supplied model facts.
#[derive(Debug, clap::Args)]
pub struct ModelInfoFactArgs {
    #[command(subcommand)]
    pub command: ModelInfoFactCommand,
}

/// Manage operator-supplied facts for an existing catalog model.
#[derive(Debug, Subcommand)]
pub enum ModelInfoFactCommand {
    /// Set operator-supplied facts for an existing catalog model.
    ///
    /// At least one field is required, the model must already exist in the catalog, omitted
    /// fields leave existing values unchanged, a supplied blank value is refused, and every write
    /// is audited.
    Set {
        model_id: String,
        /// Model family.
        #[arg(long)]
        family: Option<String>,
        /// License identifier.
        #[arg(long)]
        license: Option<String>,
        /// Operator display name for the model.
        #[arg(long = "display-name")]
        display_name: Option<String>,
        /// Operator note.
        #[arg(long = "operator-note")]
        operator_note: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum StatsCommand {
    ExplainDashboard(StatsExplainDashboardArgs),
    RecomputeCosts(StatsRecomputeCostsArgs),
    RepairCosts(StatsRepairCostsArgs),
    Transcoding(StatsTranscodingArgs),
}
#[derive(Debug, clap::Args)]
pub struct StatsExplainDashboardArgs {
    #[arg(long)]
    pub period: Option<String>,
    #[arg(long)]
    pub bucket: Option<String>,
    #[arg(long = "group-by")]
    pub group_by: Option<String>,
    #[arg(long)]
    pub json: bool,
}
#[derive(Debug, clap::Args)]
pub struct StatsRecomputeCostsArgs {
    #[arg(long, action = ArgAction::SetTrue, conflicts_with = "apply")]
    pub dry_run: bool,
    #[arg(long, action = ArgAction::SetTrue, conflicts_with = "dry_run")]
    pub apply: bool,
    #[arg(long)]
    pub limit: Option<u32>,
}
#[derive(Debug, clap::Args)]
pub struct StatsRepairCostsArgs {
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub since: Option<String>,
    #[arg(long, action = ArgAction::SetTrue, conflicts_with = "apply")]
    pub dry_run: bool,
    #[arg(long, action = ArgAction::SetTrue, conflicts_with = "dry_run")]
    pub apply: bool,
    #[arg(long)]
    pub limit: Option<u32>,
}
#[derive(Debug, clap::Args)]
pub struct StatsTranscodingArgs {
    #[arg(long)]
    pub period: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, clap::Args)]
pub struct DeployArgs {
    #[command(subcommand)]
    pub command: Option<DeployCommand>,
}
#[derive(Debug, Subcommand)]
pub enum DeployCommand {
    All(DeployAllArgs),
    BackupCron(DeployBackupCronArgs),
    Cron(DeployCronArgs),
    Logrotate(DeployLogrotateArgs),
    Systemd(DeploySystemdArgs),
}
#[derive(Debug, clap::Args)]
pub struct DeployAllArgs {
    #[arg(long)]
    pub install: bool,
}
#[derive(Debug, clap::Args)]
pub struct DeployBackupCronArgs {
    #[arg(long)]
    pub install: bool,
    #[arg(long)]
    pub uninstall: bool,
    #[arg(long)]
    pub production: bool,
    #[arg(long)]
    pub user: Option<String>,
}
#[derive(Debug, clap::Args)]
pub struct DeployCronArgs {
    #[arg(long)]
    pub install: bool,
    #[arg(long)]
    pub uninstall: bool,
    #[arg(long)]
    pub interval: Option<u64>,
    #[arg(long)]
    pub user: Option<String>,
}
#[derive(Debug, clap::Args)]
pub struct DeployLogrotateArgs {
    #[arg(long)]
    pub install: bool,
}
#[derive(Debug, clap::Args)]
pub struct DeploySystemdArgs {
    #[arg(long)]
    pub install: bool,
    #[arg(long)]
    pub production: bool,
    #[arg(long)]
    pub as_root: bool,
}

#[derive(Debug, clap::Args)]
pub struct ConfigremoteArgs {
    /// Remote client target (`codex` or `opencode`).
    pub target: String,
    /// Override the advertised URL for this profile only.
    #[arg(long = "base-url")]
    pub base_url: Option<String>,
    /// Output shape: `command` (human), `token`, or `json`.
    #[arg(long, default_value = "command")]
    pub format: String,
    /// Bootstrap shell rendering: `auto`, `posix`, `powershell`, or `all`.
    /// `auto`/`all` print both the POSIX and PowerShell invocations; the
    /// commands are pinned to this EggPool release and verify SHA-256
    /// against the release SHA256SUMS before executing anything.
    #[arg(long, default_value = "auto")]
    pub shell: String,
    /// Print token/profile only without bootstrap guidance.
    #[arg(long = "no-bootstrap")]
    pub no_bootstrap: bool,
}

#[derive(Debug, Subcommand)]
pub enum ConfigsetupCommand {
    Opencode(ConfigsetupLifecycleArgs),
    ClaudeCode,
    Aider(ConfigsetupArgs),
    Codex(ConfigsetupLifecycleArgs),
    QwenCode(ConfigsetupArgs),
    Kilo(ConfigsetupArgs),
    Continue(ConfigsetupArgs),
    Cline(ConfigsetupArgs),
    RooCode(ConfigsetupArgs),
    Goose(ConfigsetupArgs),
    Openhands(ConfigsetupArgs),
}
#[derive(Debug, clap::Args)]
pub struct ConfigsetupArgs {
    #[arg(long = "print-secret")]
    pub print_secret: bool,
    #[arg(long = "no-clipboard")]
    pub no_clipboard: bool,
    #[arg(long)]
    pub force: bool,
    #[arg(long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub write: bool,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long = "base-url")]
    pub base_url: Option<String>,
    #[arg(long)]
    pub host: Option<String>,
}

#[derive(Debug, clap::Args)]
pub struct ConfigsetupLifecycleArgs {
    #[arg(long = "print-secret")]
    pub print_secret: bool,
    #[arg(long = "no-clipboard")]
    pub no_clipboard: bool,
    #[arg(long)]
    pub force: bool,
    #[arg(long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub write: bool,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long = "base-url")]
    pub base_url: Option<String>,
    #[arg(long)]
    pub host: Option<String>,
    #[arg(long, conflicts_with_all = ["sync", "check", "remove"])]
    pub apply: bool,
    #[arg(long, conflicts_with_all = ["apply", "check", "remove"])]
    pub sync: bool,
    #[arg(long, conflicts_with_all = ["apply", "sync", "remove"])]
    pub check: bool,
    #[arg(long, conflicts_with_all = ["apply", "sync", "check"])]
    pub remove: bool,
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}

pub fn parse<I, T>(args: I) -> Result<Cli, clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    Cli::try_parse_from(args)
}
pub(crate) fn is_display_probe(error: &clap::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
    )
}
pub fn help_text() -> String {
    Cli::command().render_help().to_string()
}
impl Cli {
    pub fn resolved_config_path(&self) -> PathBuf {
        crate::config::resolve_config_path(self.config.as_deref())
    }
}
impl Command {
    pub fn unavailable_name(&self) -> &'static str {
        match self {
            Self::CheckConfig(_) | Self::Version | Self::Help => "",
            Self::Serve(_) => "serve",
            Self::Connect(_) => "connect",
            Self::Logout { .. } => "logout",
            Self::Edit => "edit",
            Self::Getkey => "getkey",
            Self::Newkey(_) => "newkey",
            Self::Configsetup(_) => "configsetup",
            Self::Configremote(_) => "configremote",
            Self::Deploy(_) => "deploy",
            Self::Accounts(_) => "accounts",
            Self::Dashboard(_) => "dashboard",
            Self::Db(_) => "db",
            Self::Models(_) => "models",
            Self::Modelinfo(_) => "modelinfo",
            Self::Stats(_) => "stats",
            Self::Users(_) => "users",
            Self::Audit(_) => "audit",
            Self::Settlements(_) => "settlements",
            Self::Tariff(_) => "tariff",
            Self::Onboard(_) => "onboard",
            Self::Croncheck => "croncheck",
            Self::EnsureRunning => "ensure-running",
            Self::Migrate => "migrate",
            Self::Stop(_) => "stop",
            Self::Restart(_) => "restart",
            Self::InitConfig { .. } => "init-config",
            Self::Recover { .. } => "recover",
            Self::Uninstall(_) => "uninstall",
            Self::Update(_) => "update",
            Self::InstallProvenance { .. } => "install-provenance",
            Self::Set { .. } => "set",
            Self::Rehash { .. } => "rehash",
            Self::RuntimeStatus { .. } => "runtime-status",
            Self::Status { .. } => "status",
            Self::Backup { .. } => "backup",
        }
    }
}
