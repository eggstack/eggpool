//! Canonical, read-only runtime path resolution for local operations.
//!
//! Resolution is intentionally side-effect free.  Callers that are about to
//! bind a control socket, write lifecycle state, or open a runtime data file
//! must use the explicit `ensure_*` helpers, which create and validate
//! private directories.

use std::{
    env,
    ffi::OsString,
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
};

#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};

const CONTROL_SOCKET_NAME: &str = "eggpool.sock";
const PID_FILE_NAME: &str = "eggpool.pid";
const LOG_FILE_NAME: &str = "eggpool.log";
const MAX_UNIX_SOCKET_PATH_BYTES: usize = 103;
const PRODUCTION_CONFIG_PATH: &str = "/etc/eggpool/config.toml";
const PRODUCTION_DATA_PATH: &str = "/var/lib/eggpool";
const PRODUCTION_STATE_PATH: &str = "/var/lib/eggpool/.local/state/eggpool";
const PRODUCTION_RUNTIME_PATH: &str = "/var/lib/eggpool/runtime";
const PRODUCTION_LOG_PATH: &str = "/var/log/eggpool/eggpool.log";

/// A snapshot of the environment values used by path resolution.
///
/// Keeping this as a value makes precedence tests deterministic without
/// mutating the process environment (which is unsafe while tests run in
/// parallel).
#[derive(Debug, Clone, Default)]
pub struct PathEnvironment {
    pub home: Option<PathBuf>,
    pub cwd: Option<PathBuf>,
    pub eggpool_config: Option<String>,
    pub eggpool_env: Option<String>,
    pub eggpool_runtime_dir: Option<PathBuf>,
    pub eggpool_pid_file: Option<PathBuf>,
    pub eggpool_log_file: Option<PathBuf>,
    pub xdg_config_home: Option<PathBuf>,
    pub xdg_data_home: Option<PathBuf>,
    pub xdg_state_home: Option<PathBuf>,
    pub xdg_runtime_dir: Option<PathBuf>,
    pub uid: u32,
}

impl PathEnvironment {
    pub fn current() -> Self {
        Self {
            home: env::var_os("HOME").map(PathBuf::from),
            cwd: env::current_dir().ok(),
            eggpool_config: select_eggpool_config(
                command_line_config(),
                env::var("EGGPOOL_CONFIG").ok(),
            ),
            eggpool_env: env::var("EGGPOOL_ENV").ok(),
            eggpool_runtime_dir: env::var_os("EGGPOOL_RUNTIME_DIR").map(PathBuf::from),
            eggpool_pid_file: env::var_os("EGGPOOL_PID_FILE").map(PathBuf::from),
            eggpool_log_file: env::var_os("EGGPOOL_LOG_FILE").map(PathBuf::from),
            xdg_config_home: env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
            xdg_data_home: env::var_os("XDG_DATA_HOME").map(PathBuf::from),
            xdg_state_home: env::var_os("XDG_STATE_HOME").map(PathBuf::from),
            xdg_runtime_dir: env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
            uid: current_uid(),
        }
    }

    fn home(&self) -> PathBuf {
        self.home.clone().unwrap_or_else(|| PathBuf::from("."))
    }

    fn cwd(&self) -> PathBuf {
        self.cwd.clone().unwrap_or_else(|| PathBuf::from("."))
    }
}

/// All local paths used by O002 and later lifecycle commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimePaths {
    pub config_path: PathBuf,
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub state_dir: PathBuf,
    pub env_path: Option<PathBuf>,
    pub runtime_dir: PathBuf,
    pub pid_file: PathBuf,
    pub log_file: PathBuf,
    pub control_socket: PathBuf,
}

impl RuntimePaths {
    /// Resolve paths using the current process environment without creating
    /// files or directories.
    pub fn resolve() -> Self {
        Self::resolve_with(&PathEnvironment::current())
    }

    /// Prepare the state directory and resolve again so the runtime directory
    /// can follow the private XDG state location instead of falling back to a
    /// shared temporary path on a first start.
    pub fn prepare() -> Result<Self, PathError> {
        let initial = Self::resolve();
        initial.ensure_state_dir()?;
        Ok(Self::resolve())
    }

    pub fn resolve_with(environment: &PathEnvironment) -> Self {
        let home = environment.home();
        let cwd = environment.cwd();
        let config_dir = environment
            .xdg_config_home
            .clone()
            .unwrap_or_else(|| home.join(".config"))
            .join("eggpool");
        let config_path = environment
            .eggpool_config
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(|value| expand(value, &cwd, &home))
            .or_else(|| {
                let candidate = config_dir.join("config.toml");
                candidate.exists().then_some(absolute(candidate, &cwd))
            })
            .unwrap_or_else(|| absolute(cwd.join("config.toml"), &cwd));
        let production = config_path == Path::new(PRODUCTION_CONFIG_PATH);
        let data_dir = environment
            .xdg_data_home
            .clone()
            .unwrap_or_else(|| home.join(".local/share"))
            .join("eggpool");
        let state_dir = environment
            .xdg_state_home
            .clone()
            .unwrap_or_else(|| home.join(".local/state"))
            .join("eggpool");
        let (config_dir, data_dir, state_dir) = if production {
            (
                PathBuf::from("/etc/eggpool"),
                PathBuf::from(PRODUCTION_DATA_PATH),
                PathBuf::from(PRODUCTION_STATE_PATH),
            )
        } else {
            (config_dir, data_dir, state_dir)
        };
        let runtime_dir = resolve_runtime_dir(environment, &state_dir, &home);
        let pid_file = if production && environment.eggpool_pid_file.is_none() {
            state_dir.join(PID_FILE_NAME)
        } else {
            environment.eggpool_pid_file.clone().unwrap_or_else(|| {
                environment
                    .xdg_runtime_dir
                    .clone()
                    .map(|path| path.join(PID_FILE_NAME))
                    .or_else(|| state_dir.exists().then(|| state_dir.join(PID_FILE_NAME)))
                    .unwrap_or_else(|| uid_tmp(environment.uid, "pid"))
            })
        };
        let log_file = if production && environment.eggpool_log_file.is_none() {
            PathBuf::from(PRODUCTION_LOG_PATH)
        } else {
            environment.eggpool_log_file.clone().unwrap_or_else(|| {
                if state_dir.exists() {
                    state_dir.join(LOG_FILE_NAME)
                } else {
                    uid_tmp(environment.uid, "log")
                }
            })
        };
        let env_path = environment
            .eggpool_env
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(|value| expand(value, &cwd, &home))
            .or_else(|| {
                let alongside = config_path.parent()?.join(".env");
                alongside.exists().then_some(absolute(alongside, &cwd))
            });
        let runtime_dir = if production && environment.eggpool_runtime_dir.is_none() {
            PathBuf::from(PRODUCTION_RUNTIME_PATH)
        } else {
            runtime_dir
        };
        let control_socket = runtime_dir.join(CONTROL_SOCKET_NAME);
        Self {
            config_path,
            config_dir,
            data_dir,
            state_dir,
            env_path,
            runtime_dir,
            pid_file,
            log_file,
            control_socket,
        }
    }

    /// Create and validate the private state directory used by lifecycle
    /// files.
    pub fn ensure_state_dir(&self) -> Result<(), PathError> {
        ensure_private_dir(&self.state_dir)
    }

    /// Create and validate the private runtime directory used by the socket.
    pub fn ensure_runtime_dir(&self) -> Result<(), PathError> {
        ensure_private_dir(&self.runtime_dir)
    }
}

/// Ensure the parent directory of a runtime data file (for example the
/// SQLite database) exists, creating it when missing.  Existing directories
/// are never modified: installers own ownership and mode, first-run only
/// needs existence so the database file itself can be created.
pub fn ensure_parent_dir(path: &Path) -> Result<(), PathError> {
    let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    else {
        return Ok(());
    };
    if parent.is_dir() {
        return Ok(());
    }
    if parent.exists() {
        return Err(PathError::DataDir(io::Error::new(
            io::ErrorKind::NotADirectory,
            format!("database parent is not a directory: {}", parent.display()),
        )));
    }
    fs::create_dir_all(parent).map_err(PathError::DataDir)
}

fn command_line_config() -> Option<String> {
    command_line_config_from(env::args_os().skip(1))
}

/// Read the global `--config` value from the process argument list without
/// clap. Both the separated and `--config=PATH` forms are accepted, matching
/// the CLI parser; `--` ends option parsing.
fn command_line_config_from(arguments: impl IntoIterator<Item = OsString>) -> Option<String> {
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        let Some(text) = argument.to_str() else {
            continue;
        };
        if text == "--" {
            break;
        }
        if text == "--config" {
            return arguments
                .next()
                .map(|value| value.to_string_lossy().into_owned());
        }
        if let Some(value) = text.strip_prefix("--config=") {
            return Some(value.to_owned());
        }
    }
    None
}

fn select_eggpool_config(
    command_line: Option<String>,
    environment: Option<String>,
) -> Option<String> {
    command_line
        .filter(|value| !value.is_empty())
        .or_else(|| environment.filter(|value| !value.trim().is_empty()))
}

#[derive(Debug, thiserror::Error)]
pub enum PathError {
    #[error("private runtime path is unsupported on this platform")]
    UnsupportedPlatform,
    #[error("private runtime path is not a directory")]
    NotDirectory,
    #[error("private runtime path has unsafe ownership or permissions")]
    UnsafeDirectory,
    #[error("private runtime path could not be prepared")]
    Io(#[source] io::Error),
    #[error("runtime data directory could not be prepared")]
    DataDir(#[source] io::Error),
}

fn resolve_runtime_dir(environment: &PathEnvironment, state_dir: &Path, home: &Path) -> PathBuf {
    if let Some(path) = &environment.eggpool_runtime_dir {
        return path.clone();
    }
    if let Some(path) = &environment.xdg_runtime_dir
        && is_private_directory(path)
    {
        return path.join("eggpool");
    }
    if is_private_directory(state_dir) {
        let candidate = state_dir.join("runtime");
        if candidate
            .join(CONTROL_SOCKET_NAME)
            .as_os_str()
            .as_encoded_bytes()
            .len()
            <= MAX_UNIX_SOCKET_PATH_BYTES
        {
            return candidate;
        }
    }
    let _ = home; // Keeps the resolution inputs explicit for future deploy-user rules.
    uid_tmp(environment.uid, "runtime")
}

fn uid_tmp(uid: u32, suffix: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/eggpool-{uid}.{suffix}"))
}

fn expand(value: &str, cwd: &Path, home: &Path) -> PathBuf {
    if let Some(tail) = value.strip_prefix("~/") {
        return home.join(tail);
    }
    let path = PathBuf::from(value);
    if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    }
}

fn absolute(path: PathBuf, cwd: &Path) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    }
}

#[cfg(unix)]
fn current_uid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

#[cfg(not(unix))]
fn current_uid() -> u32 {
    0
}

#[cfg(unix)]
fn is_private_directory(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    metadata.is_dir() && metadata.uid() == current_uid() && metadata.mode() & 0o077 == 0
}

#[cfg(not(unix))]
fn is_private_directory(_path: &Path) -> bool {
    false
}

#[cfg(unix)]
fn ensure_private_dir(path: &Path) -> Result<(), PathError> {
    if path.exists() {
        let metadata = fs::symlink_metadata(path).map_err(PathError::Io)?;
        if !metadata.is_dir() || metadata.uid() != current_uid() {
            return Err(PathError::UnsafeDirectory);
        }
        let mut permissions = metadata.permissions();
        permissions.set_mode(0o700);
        fs::set_permissions(path, permissions).map_err(PathError::Io)?;
        return Ok(());
    }
    fs::create_dir_all(path).map_err(PathError::Io)?;
    let mut permissions = fs::metadata(path).map_err(PathError::Io)?.permissions();
    permissions.set_mode(0o700);
    fs::set_permissions(path, permissions).map_err(PathError::Io)?;
    if is_private_directory(path) {
        Ok(())
    } else {
        Err(PathError::UnsafeDirectory)
    }
}

#[cfg(not(unix))]
fn ensure_private_dir(_path: &Path) -> Result<(), PathError> {
    Err(PathError::UnsupportedPlatform)
}

/// Create a private 0600 file without replacing an existing path.
pub(crate) fn create_private_file(path: &Path) -> Result<fs::File, PathError> {
    #[cfg(unix)]
    {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(PathError::Io)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Err(PathError::UnsupportedPlatform)
    }
}

pub(crate) fn ensure_private_directory(path: &Path) -> Result<(), PathError> {
    ensure_private_dir(path)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;

    fn args(arguments: &[&str]) -> Vec<OsString> {
        arguments
            .iter()
            .map(|value| OsString::from(*value))
            .collect()
    }

    #[test]
    fn command_line_config_accepts_separated_and_equals_forms() {
        assert_eq!(
            command_line_config_from(args(&["--config", "/etc/eggpool/config.toml"])),
            Some("/etc/eggpool/config.toml".to_owned())
        );
        assert_eq!(
            command_line_config_from(args(&["--config=/etc/eggpool/config.toml"])),
            Some("/etc/eggpool/config.toml".to_owned())
        );
        assert_eq!(
            command_line_config_from(args(&["serve", "--config=/tmp/a=b.toml"])),
            Some("/tmp/a=b.toml".to_owned())
        );
        assert_eq!(command_line_config_from(args(&["--config"])), None);
        assert_eq!(
            command_line_config_from(args(&["--", "--config", "/ignored"])),
            None
        );
        assert_eq!(
            command_line_config_from(args(&["--config="])),
            Some(String::new())
        );
    }

    #[test]
    fn command_line_config_precedes_environment_and_selects_production_paths() {
        assert_eq!(
            select_eggpool_config(
                Some("/cli/config.toml".to_owned()),
                Some("/env/config.toml".to_owned())
            ),
            Some("/cli/config.toml".to_owned())
        );
        assert_eq!(
            select_eggpool_config(Some(String::new()), Some("/env/config.toml".to_owned())),
            Some("/env/config.toml".to_owned())
        );
        assert_eq!(select_eggpool_config(None, Some("   ".to_owned())), None);

        let cli = command_line_config_from(args(&["--config=/etc/eggpool/config.toml"]));
        let environment = PathEnvironment {
            home: Some("/root".into()),
            eggpool_config: select_eggpool_config(cli, Some("/home/user/config.toml".to_owned())),
            uid: 0,
            ..PathEnvironment::default()
        };
        let paths = RuntimePaths::resolve_with(&environment);
        assert_eq!(paths.config_path, PathBuf::from("/etc/eggpool/config.toml"));
        assert_eq!(paths.data_dir, PathBuf::from("/var/lib/eggpool"));
        assert_eq!(
            paths.state_dir,
            PathBuf::from("/var/lib/eggpool/.local/state/eggpool")
        );
        assert_eq!(paths.runtime_dir, PathBuf::from("/var/lib/eggpool/runtime"));
        assert_eq!(
            paths.pid_file,
            PathBuf::from("/var/lib/eggpool/.local/state/eggpool/eggpool.pid")
        );
        assert_eq!(
            paths.log_file,
            PathBuf::from("/var/log/eggpool/eggpool.log")
        );
    }

    #[test]
    fn ensure_parent_dir_creates_missing_nested_parents() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let target = directory
            .path()
            .join("nested")
            .join("deep")
            .join("eggpool.db");
        assert!(!target.parent().expect("parent").exists());
        ensure_parent_dir(&target).expect("parent directories are created");
        assert!(target.parent().expect("parent").is_dir());
    }

    #[test]
    fn ensure_parent_dir_is_idempotent_for_existing_directories() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let target = directory.path().join("eggpool.db");
        ensure_parent_dir(&target).expect("existing parent is accepted");
        ensure_parent_dir(&target).expect("second call is accepted");
        assert!(directory.path().is_dir());
    }

    #[test]
    fn ensure_parent_dir_accepts_bare_filenames() {
        ensure_parent_dir(Path::new("eggpool.db")).expect("empty parent is a no-op");
    }

    #[test]
    fn ensure_parent_dir_rejects_file_blocking_parent() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let blocker = directory.path().join("blocker");
        fs::write(&blocker, b"not a directory").expect("blocker file is written");
        let target = blocker.join("eggpool.db");
        assert!(
            matches!(ensure_parent_dir(&target), Err(PathError::DataDir(_))),
            "a file in place of the parent directory must surface a data-dir error"
        );
    }
}
