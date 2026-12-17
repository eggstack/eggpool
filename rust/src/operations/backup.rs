//! Safe, local database backup and recovery for O006.
//!
//! The archive format is intentionally small and boring: a stored ZIP with a
//! TOML `META` member, the reviewed config and optional env file, and a
//! consistent SQLite snapshot.  All archive input is validated before any
//! target path is touched.

use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::{
    Config, ConfigError,
    db::{Database, DatabaseError, MigrationRunner},
};

pub const BACKUP_FORMAT_VERSION: u32 = 1;
pub const CONFIG_BASENAME: &str = "config.toml";
pub const ENV_BASENAME: &str = ".env";
pub const DB_BASENAME: &str = "usage.sqlite3";
pub const META_BASENAME: &str = "META";
const MAX_ARCHIVE_MEMBERS: usize = 6;
const MAX_CONFIG_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ENV_BYTES: u64 = 8 * 1024 * 1024;
const MAX_DATABASE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = MAX_DATABASE_BYTES + MAX_CONFIG_BYTES + MAX_ENV_BYTES + 1_048_576;
const BACKUP_TIMEOUT: Duration = Duration::from_secs(60);
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("backup source is unavailable: {0}")]
    Source(String),
    #[error("backup filesystem operation failed")]
    Io(#[source] io::Error),
    #[error("database operation failed: {0}")]
    Database(#[from] DatabaseError),
    #[error("configuration validation failed: {0}")]
    Config(#[from] ConfigError),
    #[error("backup archive operation failed")]
    Archive(#[source] zip::result::ZipError),
    #[error("backup archive is invalid: {0}")]
    InvalidArchive(String),
    #[error("backup exceeded its time budget")]
    Timeout,
    #[error("restore failed and the original state was retained")]
    RestoreRollback,
}

impl From<io::Error> for BackupError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<zip::result::ZipError> for BackupError {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Archive(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupPaths {
    pub config: PathBuf,
    pub database: PathBuf,
    pub env: Option<PathBuf>,
    pub output_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupResult {
    pub archive: PathBuf,
    pub members: Vec<String>,
    pub size_bytes: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreResult {
    pub config: PathBuf,
    pub database: PathBuf,
    pub env: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct BackupService {
    pub paths: BackupPaths,
    pub include_env: bool,
    pub install_method: String,
}

impl BackupService {
    pub fn from_config(config_path: &Path, config: &Config) -> Self {
        let config_file = absolute(config_path);
        let database = Config::runtime_path(&config.database.path);
        let env = config_file.parent().map(|parent| parent.join(ENV_BASENAME));
        let output_dir = config
            .backup
            .directory
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(default_backup_dir);
        Self {
            paths: BackupPaths {
                config: config_file,
                database,
                env,
                output_dir,
            },
            include_env: config.backup.include_env,
            install_method: "rust".to_owned(),
        }
    }

    pub fn with_output_dir(mut self, output_dir: PathBuf) -> Self {
        self.paths.output_dir = output_dir;
        self
    }

    /// Capture SQLite's online snapshot and publish a complete archive.
    /// The 60-second create budget covers preflight, snapshot validation, and
    /// archive assembly; backup_to retains its own existing 60-second bound.
    pub async fn create(&self, database: &Database) -> Result<BackupResult, BackupError> {
        let started = Instant::now();
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut cancellation = CancellationGuard::new(Arc::clone(&cancelled));
        let service = self.clone();
        let database = database.clone();
        let task_cancelled = Arc::clone(&cancelled);
        let task = tokio::spawn(async move {
            service
                .create_inner(&database, task_cancelled, started)
                .await
        });

        match tokio::time::timeout(BACKUP_TIMEOUT, task).await {
            Ok(Ok(result)) => {
                cancellation.disarm();
                result
            }
            Ok(Err(_)) => {
                cancellation.cancel();
                Err(blocking_task_error())
            }
            Err(_) => {
                cancellation.cancel();
                Err(BackupError::Timeout)
            }
        }
    }

    async fn create_inner(
        &self,
        database: &Database,
        cancelled: Arc<AtomicBool>,
        started: Instant,
    ) -> Result<BackupResult, BackupError> {
        let paths = self.paths.clone();
        let include_env = self.include_env;
        let prepare_cancelled = Arc::clone(&cancelled);
        let staging = tokio::task::spawn_blocking(move || {
            check_cancelled(&prepare_cancelled)?;
            validate_source_file(&paths.config, MAX_CONFIG_BYTES, CONFIG_BASENAME)?;
            validate_source_file(&paths.database, MAX_DATABASE_BYTES, DB_BASENAME)?;
            if include_env
                && let Some(env) = &paths.env
                && env.exists()
            {
                validate_source_file(env, MAX_ENV_BYTES, ENV_BASENAME)?;
            }
            ensure_private_directory(&paths.output_dir)?;
            let staging = private_staging_dir(&paths.output_dir, "backup")?;
            let mut cleanup = BlockingStagingCleanup::new(staging.clone());
            check_cancelled(&prepare_cancelled)?;
            cleanup.disarm();
            Ok::<_, BackupError>(staging)
        })
        .await
        .map_err(|_| blocking_task_error())??;
        let mut staging_cleanup = AsyncStagingCleanup::new(staging.clone());
        let staged_db = staging.join(DB_BASENAME);
        if is_cancelled(&cancelled) {
            staging_cleanup.cleanup().await;
            return Err(BackupError::Timeout);
        }

        match tokio::time::timeout(BACKUP_TIMEOUT, database.backup_to(staged_db.clone())).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                staging_cleanup.cleanup().await;
                return Err(error.into());
            }
            Err(_) => {
                staging_cleanup.cleanup().await;
                return Err(BackupError::Timeout);
            }
        }
        if is_cancelled(&cancelled) {
            staging_cleanup.cleanup().await;
            return Err(BackupError::Timeout);
        }
        if let Err(error) = validate_sqlite_snapshot(&staged_db).await {
            staging_cleanup.cleanup().await;
            return Err(error);
        }
        if is_cancelled(&cancelled) {
            staging_cleanup.cleanup().await;
            return Err(BackupError::Timeout);
        }

        let Some(staging) = staging_cleanup.take() else {
            return Err(BackupError::Source(
                "backup staging directory is unavailable".to_owned(),
            ));
        };
        let staged_db = staging.join(DB_BASENAME);
        let paths = self.paths.clone();
        let include_env = self.include_env;
        let install_method = self.install_method.clone();
        let archive_cancelled = Arc::clone(&cancelled);
        let archive = tokio::task::spawn_blocking(move || {
            let cleanup = BlockingStagingCleanup::new(staging);
            let result = (|| {
                check_cancelled(&archive_cancelled)?;
                let config_bytes = stable_read(&paths.config, MAX_CONFIG_BYTES, CONFIG_BASENAME)?;
                let env_bytes = if include_env {
                    paths
                        .env
                        .as_ref()
                        .and_then(|path| {
                            path.exists()
                                .then(|| stable_read(path, MAX_ENV_BYTES, ENV_BASENAME))
                        })
                        .transpose()?
                } else {
                    None
                };
                check_cancelled(&archive_cancelled)?;
                let mut members = vec![CONFIG_BASENAME.to_owned(), DB_BASENAME.to_owned()];
                if env_bytes.is_some() {
                    members.push(ENV_BASENAME.to_owned());
                }
                let created = SystemTime::now();
                let metadata = metadata_text(&paths, &members, &install_method, created);
                let archive = write_archive(
                    &paths.output_dir,
                    &metadata,
                    &config_bytes,
                    env_bytes.as_deref(),
                    &staged_db,
                    created,
                    &archive_cancelled,
                )?;
                Ok::<_, BackupError>((archive, members))
            })();
            drop(cleanup);
            #[cfg(test)]
            notify_archive_cleanup_complete();
            let (archive, members) = result?;
            let size_bytes = fs::metadata(&archive)?.len();
            Ok::<_, BackupError>((archive, members, size_bytes))
        })
        .await
        .map_err(|_| blocking_task_error())??;

        let (archive, members, size_bytes) = archive;
        Ok(BackupResult {
            archive,
            members,
            size_bytes,
            duration_ms: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
        })
    }

    /// Retention is deliberately best-effort, and is called only after a
    /// successful publication.
    pub fn prune(&self, retain_count: u64) -> Result<Vec<PathBuf>, BackupError> {
        let entries = list_backups(&self.paths.output_dir)?;
        if entries.len() <= retain_count as usize {
            return Ok(Vec::new());
        }
        // `list_backups` already orders newest-first by mtime; keep that
        // order instead of re-sorting by name (which mis-orders `-10`/`-2`).
        let mut removed = Vec::new();
        for path in entries.into_iter().skip(retain_count as usize) {
            if fs::remove_file(&path).is_ok() {
                removed.push(path);
            }
        }
        Ok(removed)
    }

    /// Run retention pruning on a blocking worker for asynchronous callers.
    pub async fn prune_async(&self, retain_count: u64) -> Result<Vec<PathBuf>, BackupError> {
        let service = self.clone();
        tokio::task::spawn_blocking(move || service.prune(retain_count))
            .await
            .map_err(|_| blocking_task_error())?
    }

    pub fn recover(&self, archive: &Path) -> Result<RestoreResult, BackupError> {
        let prepared = Self::validated_archive(archive, Some(&self.paths))?;
        atomic_restore(prepared)
    }

    /// Validate every archive member, manifest, target, config, and database
    /// before a caller decides whether it is safe to stop a running server.
    pub fn validate_archive(archive: &Path) -> Result<(), BackupError> {
        let _ = Self::validated_archive(archive, None)?;
        Ok(())
    }

    fn validated_archive(
        archive: &Path,
        live: Option<&BackupPaths>,
    ) -> Result<PreparedRestore, BackupError> {
        let prepared = prepare_restore(archive)?;
        validate_restore_targets(&prepared.targets)?;
        // Allowlist: META-nominated absolute targets must match the live
        // resolved paths. An attacker-controlled archive must not redirect
        // restores to /etc, ~/.ssh, or other absolute locations.
        if let Some(live) = live {
            Self::validate_restore_targets_against_live(&prepared.targets, live)?;
        }
        validate_staged_config(&prepared.config_bytes, &prepared.targets.config)?;
        validate_staged_database(&prepared.database_bytes, &prepared.targets.database)?;
        Ok(prepared)
    }

    /// Require archive targets to equal the live service paths. Fail closed
    /// when live paths are unknown (empty fallback during corrupt-config
    /// recovery) instead of skipping the allowlist.
    fn validate_restore_targets_against_live(
        targets: &RestoreTargets,
        live: &BackupPaths,
    ) -> Result<(), BackupError> {
        // Empty live paths mean the current config could not be parsed;
        // fail closed rather than allowing arbitrary absolute writes.
        if live.config.as_os_str().is_empty() || live.database.as_os_str().is_empty() {
            return Err(BackupError::InvalidArchive(
                "live configuration paths are unknown; restore refused".to_owned(),
            ));
        }
        if targets.config != live.config || targets.database != live.database {
            return Err(BackupError::InvalidArchive(
                "restore targets do not match the live configuration paths".to_owned(),
            ));
        }
        match (&targets.env, &live.env) {
            (None, _) => Ok(()),
            (Some(target), Some(live_env)) if target == live_env => Ok(()),
            _ => Err(BackupError::InvalidArchive(
                "restore env target does not match the live configuration path".to_owned(),
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RestoreTargets {
    config: PathBuf,
    database: PathBuf,
    env: Option<PathBuf>,
}

struct PreparedRestore {
    targets: RestoreTargets,
    config_bytes: Vec<u8>,
    database_bytes: Vec<u8>,
    env_bytes: Option<Vec<u8>>,
}

pub fn default_backup_dir() -> PathBuf {
    if let Some(root) = std::env::var_os("XDG_BACKUP_HOME") {
        return PathBuf::from(root).join("eggpool");
    }
    let production = Path::new("/var/lib/eggpool");
    if production.is_dir() {
        return production.join("backups");
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("backups/eggpool")
}

pub fn backup_filename_at(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = seconds / 86_400;
    let day_seconds = seconds % 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    format!(
        "eggpool-backup-{year:04}{month:02}{day:02}-{:02}{:02}{:02}.zip",
        day_seconds / 3600,
        (day_seconds / 60) % 60,
        day_seconds % 60
    )
}

pub fn list_backups(directory: &Path) -> Result<Vec<PathBuf>, BackupError> {
    if !directory.exists() {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_file() && is_backup_name(&path) {
            paths.push(path);
        }
    }
    // Newest first by modification time (fallback to name): lexicographic
    // name order mis-sorts collision suffixes (`-10` < `-2`) and clock skew.
    paths.sort_by(|a, b| {
        let mtime = |path: &Path| {
            std::fs::metadata(path)
                .and_then(|metadata| metadata.modified())
                .ok()
        };
        mtime(b)
            .cmp(&mtime(a))
            .then_with(|| b.file_name().cmp(&a.file_name()))
    });
    Ok(paths)
}

struct CancellationGuard {
    cancelled: Arc<AtomicBool>,
    armed: bool,
}

impl CancellationGuard {
    fn new(cancelled: Arc<AtomicBool>) -> Self {
        Self {
            cancelled,
            armed: true,
        }
    }

    fn cancel(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.armed = false;
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for CancellationGuard {
    fn drop(&mut self) {
        if self.armed {
            self.cancelled.store(true, Ordering::Release);
        }
    }
}

struct BlockingStagingCleanup(Option<PathBuf>);

struct TemporaryFileCleanup(PathBuf);

impl Drop for TemporaryFileCleanup {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl BlockingStagingCleanup {
    fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }

    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for BlockingStagingCleanup {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_dir_all(path);
        }
    }
}

struct AsyncStagingCleanup(Option<PathBuf>);

impl AsyncStagingCleanup {
    fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }

    fn take(&mut self) -> Option<PathBuf> {
        self.0.take()
    }

    async fn cleanup(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = tokio::task::spawn_blocking(move || fs::remove_dir_all(path)).await;
        }
    }
}

impl Drop for AsyncStagingCleanup {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            drop(tokio::task::spawn_blocking(move || {
                let _ = fs::remove_dir_all(path);
            }));
        }
    }
}

fn is_cancelled(cancelled: &AtomicBool) -> bool {
    cancelled.load(Ordering::Acquire)
}

fn check_cancelled(cancelled: &AtomicBool) -> Result<(), BackupError> {
    if is_cancelled(cancelled) {
        Err(BackupError::Timeout)
    } else {
        Ok(())
    }
}

fn blocking_task_error() -> BackupError {
    BackupError::Io(io::Error::other("backup blocking task failed"))
}

#[cfg(test)]
struct ArchiveTestHook {
    entered: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<(PathBuf, PathBuf)>>>,
    release: std::sync::Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    finished: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

#[cfg(test)]
static ARCHIVE_TEST_HOOK: std::sync::Mutex<Option<Arc<ArchiveTestHook>>> =
    std::sync::Mutex::new(None);

#[cfg(test)]
fn pause_archive_copy(database: &Path, temp: &Path) {
    let hook = ARCHIVE_TEST_HOOK
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    if let Some(hook) = hook {
        if let Some(staging) = database.parent()
            && let Some(entered) = hook
                .entered
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .take()
        {
            let _ = entered.send((staging.to_owned(), temp.to_owned()));
        }
        if let Some(release) = hook
            .release
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        {
            let _ = release.blocking_recv();
        }
    }
}

#[cfg(test)]
fn notify_archive_cleanup_complete() {
    let hook = ARCHIVE_TEST_HOOK
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    if let Some(hook) = hook
        && let Some(finished) = hook
            .finished
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
    {
        let _ = finished.send(());
    }
}

const ARCHIVE_COPY_BUFFER_BYTES: usize = 256 * 1024;

fn copy_cancelable<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    cancelled: &AtomicBool,
) -> Result<(), BackupError> {
    let mut buffer = [0_u8; ARCHIVE_COPY_BUFFER_BYTES];
    loop {
        check_cancelled(cancelled)?;
        let bytes_read = match reader.read(&mut buffer) {
            Ok(bytes_read) => bytes_read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        };
        if bytes_read == 0 {
            return Ok(());
        }
        writer.write_all(&buffer[..bytes_read])?;
    }
}

fn write_archive(
    directory: &Path,
    metadata: &str,
    config: &[u8],
    env: Option<&[u8]>,
    database: &Path,
    created: SystemTime,
    cancelled: &AtomicBool,
) -> Result<PathBuf, BackupError> {
    let stamp = backup_filename_at(created);
    for suffix in 0..10_000_u32 {
        check_cancelled(cancelled)?;
        let name = if suffix == 0 {
            stamp.clone()
        } else {
            stamp.replace(".zip", &format!("-{suffix}.zip"))
        };
        let final_path = directory.join(name);
        let temp = directory.join(format!(
            ".eggpool-backup-{}-{}.tmp",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _temp_cleanup = TemporaryFileCleanup(temp.clone());
        let result: Result<PathBuf, BackupError> = (|| {
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)?;
            set_private_file(&temp)?;
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .unix_permissions(0o600);
            writer.start_file(META_BASENAME, options)?;
            writer.write_all(metadata.as_bytes())?;
            writer.start_file(CONFIG_BASENAME, options)?;
            writer.write_all(config)?;
            if let Some(env) = env {
                writer.start_file(ENV_BASENAME, options)?;
                writer.write_all(env)?;
            }
            writer.start_file(DB_BASENAME, options)?;
            let mut db = File::open(database)?;
            #[cfg(test)]
            pause_archive_copy(database, &temp);
            copy_cancelable(&mut db, &mut writer, cancelled)?;
            check_cancelled(cancelled)?;
            let file = writer.finish()?;
            check_cancelled(cancelled)?;
            file.sync_all()?;
            check_cancelled(cancelled)?;
            match fs::hard_link(&temp, &final_path) {
                Ok(()) => {
                    // If cancellation races after this hard link, the archive
                    // is already complete and valid; never remove the publish.
                    fs::remove_file(&temp)?;
                    Ok(final_path)
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    let _ = fs::remove_file(&temp);
                    Err(BackupError::Io(error))
                }
                Err(error) => Err(BackupError::Io(error)),
            }
        })();
        let _ = fs::remove_file(&temp);
        match result {
            Ok(path) => return Ok(path),
            Err(BackupError::Io(error)) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(BackupError::Source(
        "too many backup name collisions".to_owned(),
    ))
}

fn prepare_restore(archive_path: &Path) -> Result<PreparedRestore, BackupError> {
    reject_duplicate_archive_members(archive_path)?;
    let file = File::open(archive_path)?;
    let mut archive = zip::ZipArchive::new(file).map_err(BackupError::Archive)?;
    if archive.is_empty() || archive.len() > MAX_ARCHIVE_MEMBERS {
        return Err(BackupError::InvalidArchive(
            "invalid member count".to_owned(),
        ));
    }
    let mut names = BTreeSet::new();
    let mut metadata = None;
    let mut config = None;
    let mut database = None;
    let mut env = None;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(BackupError::Archive)?;
        if entry.is_dir() || entry.encrypted() {
            return Err(BackupError::InvalidArchive(
                "directories and encrypted members are not allowed".to_owned(),
            ));
        }
        let name = entry.name().map_err(BackupError::Archive)?.into_owned();
        if !matches!(
            name.as_str(),
            META_BASENAME | CONFIG_BASENAME | ENV_BASENAME | DB_BASENAME
        ) || !names.insert(name.clone())
        {
            return Err(BackupError::InvalidArchive(
                "unexpected or duplicate member".to_owned(),
            ));
        }
        if entry.unix_mode().is_some_and(|mode| {
            let file_type = mode & 0o170000;
            // Python's stdlib zipfile leaves the Unix file-type bits unset
            // for ordinary members.  Treat that as a regular file for the
            // cross-implementation archive contract, while still rejecting
            // an explicitly encoded directory/device/FIFO/socket type.
            file_type != 0 && file_type != 0o100000
        }) {
            return Err(BackupError::InvalidArchive(
                "special-file member is not allowed".to_owned(),
            ));
        }
        let cap = match name.as_str() {
            META_BASENAME => 64 * 1024,
            CONFIG_BASENAME => MAX_CONFIG_BYTES,
            ENV_BASENAME => MAX_ENV_BYTES,
            DB_BASENAME => MAX_DATABASE_BYTES,
            _ => 0,
        };
        if entry.size() > cap {
            return Err(BackupError::InvalidArchive(
                "member exceeds size limit".to_owned(),
            ));
        }
        let mut bytes = Vec::with_capacity(entry.size().min(1024 * 1024) as usize);
        entry.read_to_end(&mut bytes).map_err(BackupError::Io)?;
        match name.as_str() {
            META_BASENAME => metadata = Some(bytes),
            CONFIG_BASENAME => config = Some(bytes),
            ENV_BASENAME => env = Some(bytes),
            DB_BASENAME => database = Some(bytes),
            _ => {
                return Err(BackupError::InvalidArchive("unknown member".to_owned()));
            }
        }
    }
    let metadata =
        metadata.ok_or_else(|| BackupError::InvalidArchive("META is required".to_owned()))?;
    let value: toml::Value = std::str::from_utf8(&metadata)
        .map_err(|error| BackupError::InvalidArchive(format!("META is not UTF-8: {error}")))?
        .parse()
        .map_err(|error| BackupError::InvalidArchive(format!("META is not valid TOML: {error}")))?;
    if value
        .get("format_version")
        .and_then(toml::Value::as_integer)
        != Some(BACKUP_FORMAT_VERSION as i64)
    {
        return Err(BackupError::InvalidArchive(
            "unsupported format version".to_owned(),
        ));
    }
    let members = value
        .get("members")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| BackupError::InvalidArchive("META members are missing".to_owned()))?;
    let declared = members
        .iter()
        .map(|v| v.as_str().unwrap_or(""))
        .collect::<BTreeSet<_>>();
    let actual = names
        .iter()
        .map(String::as_str)
        .filter(|name| *name != META_BASENAME)
        .collect::<BTreeSet<_>>();
    if declared != actual {
        return Err(BackupError::InvalidArchive(
            "META member list does not match archive".to_owned(),
        ));
    }
    let config_bytes =
        config.ok_or_else(|| BackupError::InvalidArchive("config.toml is required".to_owned()))?;
    let database_bytes = database
        .ok_or_else(|| BackupError::InvalidArchive("usage.sqlite3 is required".to_owned()))?;
    let target = |key: &str| -> Result<PathBuf, BackupError> {
        let raw = value
            .get(key)
            .and_then(toml::Value::as_str)
            .ok_or_else(|| BackupError::InvalidArchive(format!("META {key} is missing")))?;
        safe_absolute_target(raw)
    };
    let config_target = target("config_path")?;
    let db_target = target("db_path")?;
    let env_target = if env.is_some() {
        Some(target("env_path")?)
    } else {
        None
    };
    Ok(PreparedRestore {
        targets: RestoreTargets {
            config: config_target,
            database: db_target,
            env: env_target,
        },
        config_bytes,
        database_bytes,
        env_bytes: env,
    })
}

/// Reject duplicate central-directory names before `zip` builds its
/// name-indexed archive view.  `zip 2.4` intentionally deduplicates names in
/// that view, which would otherwise make the application-level duplicate
/// member contract unobservable.  Only the bounded central directory is
/// scanned; payload validation remains owned by `ZipArchive` below.
///
/// The scan is memory-bounded: the EOCD record is located within the trailing
/// window (22-byte record plus up to 64 KiB of ZIP comment per the format),
/// and only the central-directory window is read. Payload bytes are never
/// loaded.
const EOCD_SEARCH_WINDOW: u64 = 65_536 + 22;

fn reject_duplicate_archive_members(archive_path: &Path) -> Result<(), BackupError> {
    let size = fs::metadata(archive_path)?.len();
    if size > MAX_ARCHIVE_BYTES {
        return Err(BackupError::InvalidArchive(
            "archive exceeds the total size limit".to_owned(),
        ));
    }
    let mut file = File::open(archive_path)?;
    let window = size.min(EOCD_SEARCH_WINDOW);
    file.seek(SeekFrom::End(-(window as i64)))?;
    let mut tail = vec![0u8; window as usize];
    file.read_exact(&mut tail)?;
    let Some(relative) = tail.windows(4).rposition(|window| window == b"PK\x05\x06") else {
        return Ok(());
    };
    if relative + 22 > tail.len() {
        return Ok(());
    }
    let eocd_absolute = size - window + relative as u64;
    let Ok(central_size_bytes): Result<[u8; 4], _> = tail[relative + 12..relative + 16].try_into()
    else {
        return Ok(());
    };
    let Ok(central_offset_bytes): Result<[u8; 4], _> =
        tail[relative + 16..relative + 20].try_into()
    else {
        return Ok(());
    };
    let central_size = u32::from_le_bytes(central_size_bytes) as u64;
    let central_offset = u32::from_le_bytes(central_offset_bytes) as u64;
    if central_size == u64::from(u32::MAX) || central_offset == u64::from(u32::MAX) {
        return Ok(());
    }
    let central_end = central_offset
        .checked_add(central_size)
        .ok_or_else(|| BackupError::InvalidArchive("invalid central directory".to_owned()))?;
    if central_offset > size || central_end > size || central_end > eocd_absolute {
        return Ok(());
    }
    let central_offset = usize::try_from(central_offset).map_err(|error| {
        BackupError::InvalidArchive(format!("invalid central directory: {error}"))
    })?;
    let central_len = usize::try_from(central_size).map_err(|error| {
        BackupError::InvalidArchive(format!("invalid central directory: {error}"))
    })?;
    central_offset
        .checked_add(central_len)
        .ok_or_else(|| BackupError::InvalidArchive("invalid central directory".to_owned()))?;
    file.seek(SeekFrom::Start(central_offset as u64))?;
    let mut central = vec![0u8; central_len];
    file.read_exact(&mut central)?;
    let mut names = BTreeSet::<Vec<u8>>::new();
    let mut cursor = 0usize;
    while cursor < central_len {
        if cursor + 46 > central_len || &central[cursor..cursor + 4] != b"PK\x01\x02" {
            return Ok(());
        }
        let Ok(name_len_bytes): Result<[u8; 2], _> = central[cursor + 28..cursor + 30].try_into()
        else {
            return Ok(());
        };
        let Ok(extra_len_bytes): Result<[u8; 2], _> = central[cursor + 30..cursor + 32].try_into()
        else {
            return Ok(());
        };
        let Ok(comment_len_bytes): Result<[u8; 2], _> =
            central[cursor + 32..cursor + 34].try_into()
        else {
            return Ok(());
        };
        let name_len = u16::from_le_bytes(name_len_bytes) as usize;
        let extra_len = u16::from_le_bytes(extra_len_bytes) as usize;
        let comment_len = u16::from_le_bytes(comment_len_bytes) as usize;
        let name_start = cursor + 46;
        let record_len = 46usize
            .checked_add(name_len)
            .and_then(|length| length.checked_add(extra_len))
            .and_then(|length| length.checked_add(comment_len))
            .ok_or_else(|| BackupError::InvalidArchive("invalid central directory".to_owned()))?;
        if cursor + record_len > central_len {
            return Ok(());
        }
        if !names.insert(central[name_start..name_start + name_len].to_vec()) {
            return Err(BackupError::InvalidArchive(
                "unexpected or duplicate member".to_owned(),
            ));
        }
        cursor += record_len;
    }
    Ok(())
}

fn validate_staged_config(bytes: &[u8], path: &Path) -> Result<(), BackupError> {
    Config::from_toml_bytes(path, bytes)?;
    Ok(())
}

fn validate_staged_database(bytes: &[u8], path: &Path) -> Result<(), BackupError> {
    let directory = tempfile_path(path, "validate")?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&directory)?;
    set_private_file(&directory)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    let result = futures_lite_block_on_validate(&directory);
    let _ = fs::remove_file(&directory);
    result
}

fn futures_lite_block_on_validate(path: &Path) -> Result<(), BackupError> {
    // Recovery runs on the Tokio CLI runtime. This helper is replaced by the
    // synchronous SQLite integrity check below so validation never touches a
    // final target or opens the live database.
    let conn = tokio_rusqlite::rusqlite::Connection::open(path).map_err(|error| {
        BackupError::InvalidArchive(format!("database could not be opened: {error}"))
    })?;
    let status: String = conn
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(|error| {
            BackupError::InvalidArchive(format!("database integrity check failed: {error}"))
        })?;
    if !status.eq_ignore_ascii_case("ok") {
        return Err(BackupError::InvalidArchive(
            "database integrity check failed".to_owned(),
        ));
    }
    let has_ledger: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '_migrations')",
            [],
            |row| row.get(0),
        )
        .map_err(|error| {
            BackupError::InvalidArchive(format!("migration ledger is missing: {error}"))
        })?;
    if !has_ledger {
        return Err(BackupError::InvalidArchive(
            "migration ledger is missing".to_owned(),
        ));
    }
    let mut statement = conn
        .prepare("SELECT version, name FROM _migrations ORDER BY version")
        .map_err(|error| {
            BackupError::InvalidArchive(format!("migration ledger is unreadable: {error}"))
        })?;
    let applied = statement
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|error| {
            BackupError::InvalidArchive(format!("migration ledger is unreadable: {error}"))
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| {
            BackupError::InvalidArchive(format!("migration ledger is unreadable: {error}"))
        })?;
    for (version, name) in applied {
        let Some(migration) = MigrationRunner::migrations()
            .iter()
            .find(|migration| migration.version as i64 == version)
        else {
            return Err(BackupError::InvalidArchive(
                "database contains an unknown migration".to_owned(),
            ));
        };
        if name != migration.name && name != migration.name.trim_end_matches(".sql") {
            return Err(BackupError::InvalidArchive(
                "database migration ledger is incompatible".to_owned(),
            ));
        }
    }
    Ok(())
}

fn atomic_restore(prepared: PreparedRestore) -> Result<RestoreResult, BackupError> {
    let targets = &prepared.targets;
    // Validate staged bytes BEFORE touching any live target. `validated_archive`
    // already validated, but `atomic_restore` must stay safe on its own.
    validate_staged_config(&prepared.config_bytes, &targets.config)?;
    validate_staged_database(&prepared.database_bytes, &targets.database)?;
    let root = targets
        .database
        .parent()
        .ok_or_else(|| BackupError::InvalidArchive("database target has no parent".to_owned()))?;
    fs::create_dir_all(root)?;
    set_private_dir(root)?;
    let safety = private_staging_dir(root, "restore")?;
    let files = [
        Some(&targets.config),
        targets.env.as_ref(),
        Some(&targets.database),
    ];
    let mut originals = Vec::new();
    for (index, target) in files.into_iter().flatten().enumerate() {
        if target.exists() {
            let saved = safety.join(index.to_string());
            fs::copy(target, &saved)?;
            originals.push((target.clone(), Some(saved)));
        } else {
            originals.push((target.clone(), None));
        }
    }
    let result = (|| {
        write_atomic(&targets.config, &prepared.config_bytes, 0o600)?;
        if let (Some(target), Some(bytes)) = (&targets.env, &prepared.env_bytes) {
            write_atomic(target, bytes, 0o600)?;
        }
        write_atomic(&targets.database, &prepared.database_bytes, 0o600)?;
        Ok(())
    })();
    if result.is_err() {
        // Rollback by atomic rename (temp in target parent + rename), not
        // non-atomic `fs::copy`, to avoid torn state on failure.
        let rollback = originals.iter().try_for_each(|(target, saved)| {
            match saved {
                Some(saved) => {
                    let bytes = fs::read(saved)?;
                    write_atomic(target, &bytes, 0o600)?;
                    set_private_file(target)?;
                }
                None => {
                    let _ = fs::remove_file(target);
                }
            }
            Ok::<_, BackupError>(())
        });
        if rollback.is_err() {
            return Err(BackupError::RestoreRollback);
        }
        let _ = fs::remove_dir_all(&safety);
        let Err(error) = result else {
            // Checked `is_err` above; an `Ok` here would mean the guard was
            // removed. The restore already succeeded, so there is no error to
            // return — surface the rollback-path bug without panicking.
            debug_assert!(false, "restore result was checked as an error");
            return Err(BackupError::RestoreRollback);
        };
        return Err(error);
    }
    fs::remove_dir_all(&safety)?;
    Ok(RestoreResult {
        config: targets.config.clone(),
        database: targets.database.clone(),
        env: targets.env.clone(),
    })
}

async fn validate_sqlite_snapshot(path: &Path) -> Result<(), BackupError> {
    let connection = Database::open(crate::db::DatabaseConfig {
        path: path.display().to_string(),
        read_only: true,
        ..Default::default()
    })
    .await?;
    let result = connection.quick_check().await.map_err(BackupError::from);
    let close = connection.close().await;
    result.and(close.map_err(BackupError::from))
}

fn validate_restore_targets(targets: &RestoreTargets) -> Result<(), BackupError> {
    let mut unique = BTreeSet::new();
    for path in [&targets.config, &targets.database]
        .into_iter()
        .chain(targets.env.as_ref())
    {
        if !unique.insert(path) {
            return Err(BackupError::InvalidArchive(
                "restore targets must be distinct".to_owned(),
            ));
        }
        if path.file_name().is_none() || path.parent().is_none() {
            return Err(BackupError::InvalidArchive(
                "invalid restore target".to_owned(),
            ));
        }
        if path.parent().is_some_and(|parent| {
            parent
                .components()
                .any(|c| matches!(c, Component::ParentDir))
        }) {
            return Err(BackupError::InvalidArchive(
                "restore target contains parent traversal".to_owned(),
            ));
        }
        reject_symlink_ancestors(path)?;
    }
    Ok(())
}

fn safe_absolute_target(raw: &str) -> Result<PathBuf, BackupError> {
    let path = PathBuf::from(raw);
    if !path.is_absolute()
        || raw.contains('\0')
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err(BackupError::InvalidArchive(
            "META contains an unsafe target path".to_owned(),
        ));
    }
    Ok(path)
}

fn stable_read(path: &Path, max: u64, member: &str) -> Result<Vec<u8>, BackupError> {
    reject_symlink_ancestors(path)?;
    let before = fs::symlink_metadata(path)?;
    if !before.is_file() || before.len() > max {
        return Err(BackupError::Source(format!(
            "{member} is unavailable or too large"
        )));
    }
    // O_NOFOLLOW open so a symlink swap between the metadata check and open
    // cannot redirect the read. Falls back to a symlink re-check on platforms
    // without `custom_flags`.
    let file = open_nofollow(path)?;
    // Verify the opened file is the same inode as the pre-check (Unix) and
    // that the path did not change under us (before consuming `file` for read).
    verify_opened_same_file(path, &file, &before)?;
    let mut bytes = Vec::with_capacity(before.len().min(max) as usize);
    file.take(max + 1).read_to_end(&mut bytes)?;
    let after = fs::symlink_metadata(path)?;
    if before.len() != after.len() || before.modified().ok() != after.modified().ok() {
        return Err(BackupError::Source(format!(
            "{member} changed during backup"
        )));
    }
    if (bytes.len() as u64) > max {
        return Err(BackupError::Source(format!(
            "{member} is unavailable or too large"
        )));
    }
    Ok(bytes)
}

#[cfg(unix)]
fn open_nofollow(path: &Path) -> Result<File, BackupError> {
    use std::os::unix::fs::OpenOptionsExt;
    // `O_NOFOLLOW` is 0o400000 on Linux/macOS; use libc value via custom_flags
    // without a new dependency (0x20000 on macOS is also covered by attempting
    // open and re-validating symlink below on failure).
    const O_NOFOLLOW: i32 = 0o400000;
    let result = OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW)
        .open(path);
    match result {
        Ok(file) => Ok(file),
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
            // Platform did not honor the flag: fall back to open + symlink check.
            let file = File::open(path)?;
            if fs::symlink_metadata(path)?.file_type().is_symlink() {
                return Err(BackupError::Source(
                    "symlink path is not allowed".to_owned(),
                ));
            }
            Ok(file)
        }
        Err(error) => Err(error.into()),
    }
}

#[cfg(not(unix))]
fn open_nofollow(path: &Path) -> Result<File, BackupError> {
    let file = File::open(path)?;
    if fs::symlink_metadata(path)?.file_type().is_symlink() {
        return Err(BackupError::Source(
            "symlink path is not allowed".to_owned(),
        ));
    }
    Ok(file)
}

#[cfg(unix)]
fn verify_opened_same_file(
    path: &Path,
    file: &File,
    before: &fs::Metadata,
) -> Result<(), BackupError> {
    use std::os::unix::fs::MetadataExt;
    let opened = file.metadata().map_err(BackupError::from)?;
    // Same device+inode as the pre-check; otherwise a swap raced us.
    if opened.dev() != before.dev()
        || opened.ino() != before.ino()
        || opened.file_type().is_symlink()
    {
        return Err(BackupError::Source(
            "source changed during backup".to_owned(),
        ));
    }
    // Path itself must still not be a symlink.
    if fs::symlink_metadata(path)?.file_type().is_symlink() {
        return Err(BackupError::Source(
            "symlink path is not allowed".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
fn verify_opened_same_file(
    _path: &Path,
    _file: &File,
    _before: &fs::Metadata,
) -> Result<(), BackupError> {
    Ok(())
}

fn validate_source_file(path: &Path, max: u64, member: &str) -> Result<(), BackupError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| BackupError::Source(format!("{member} is unavailable: {error}")))?;
    if !metadata.is_file() || metadata.len() > max {
        return Err(BackupError::Source(format!(
            "{member} is unavailable or too large"
        )));
    }
    reject_symlink_ancestors(path)
}

fn reject_symlink_ancestors(path: &Path) -> Result<(), BackupError> {
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component.as_os_str());
        if fs::symlink_metadata(&current).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            // macOS exposes /tmp and /var through /private aliases. They are
            // OS path aliases, not archive-controlled links; reviewed
            // source/target files themselves are still rejected when they
            // are symlinks.
            if current == Path::new("/tmp") || current == Path::new("/var") {
                continue;
            }
            return Err(BackupError::Source(
                "symlink path is not allowed".to_owned(),
            ));
        }
    }
    Ok(())
}

fn ensure_private_directory(path: &Path) -> Result<(), BackupError> {
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(BackupError::Source(
                "backup directory is not a private directory".to_owned(),
            ));
        }
    } else {
        fs::create_dir_all(path)?;
    }
    reject_symlink_ancestors(path)?;
    set_private_dir(path)
}

fn metadata_text(
    paths: &BackupPaths,
    members: &[String],
    install_method: &str,
    created: SystemTime,
) -> String {
    let env_line = if members.iter().any(|member| member == ENV_BASENAME) {
        paths
            .env
            .as_ref()
            .map(|path| format!("env_path = {:?}\n", path.display().to_string()))
            .unwrap_or_default()
    } else {
        String::new()
    };
    format!(
        "format_version = {BACKUP_FORMAT_VERSION}\ncreated_at = {:?}\ninstall_method = {:?}\nconfig_path = {:?}\ndb_path = {:?}\n{}members = [{}]\n",
        iso_timestamp(created),
        install_method,
        paths.config.display().to_string(),
        paths.database.display().to_string(),
        env_line,
        members
            .iter()
            .map(|m| format!("{m:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn private_staging_dir(parent: &Path, kind: &str) -> Result<PathBuf, BackupError> {
    for _ in 0..32 {
        let path = parent.join(format!(
            ".eggpool-{kind}-staging-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        match fs::create_dir(&path) {
            Ok(()) => {
                if let Err(error) = set_private_dir(&path) {
                    let _ = fs::remove_dir_all(&path);
                    return Err(error);
                }
                return Ok(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(BackupError::Source(
        "could not allocate private staging directory".to_owned(),
    ))
}

fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<(), BackupError> {
    let parent = path
        .parent()
        .ok_or_else(|| BackupError::Source("target has no parent".to_owned()))?;
    fs::create_dir_all(parent)?;
    let temp = parent.join(format!(
        ".eggpool-restore-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        set_private_file(&temp)?;
        // The mode is part of the published content, so it is applied to the
        // temporary file: a failure here must not leave the new bytes already
        // committed at `path`.
        set_mode(&temp, mode)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        // Fsync the parent directory so the rename itself survives a crash.
        fsync_parent_dir(parent)
    })();
    let _ = fs::remove_file(&temp);
    result
}

fn fsync_parent_dir(parent: &Path) -> Result<(), BackupError> {
    let directory = File::open(parent)?;
    directory.sync_all()?;
    Ok(())
}

fn tempfile_path(path: &Path, kind: &str) -> Result<PathBuf, BackupError> {
    let parent = path
        .parent()
        .ok_or_else(|| BackupError::Source("temporary file has no parent".to_owned()))?;
    fs::create_dir_all(parent)?;
    Ok(parent.join(format!(
        ".eggpool-{kind}-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    )))
}

fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}
fn is_backup_name(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
        let Some(rest) = n.strip_prefix("eggpool-backup-") else {
            return false;
        };
        rest.ends_with(".zip")
            && rest.len() >= 19
            && rest.get(..15).is_some_and(|prefix| {
                prefix
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte == b'-')
            })
    })
}
fn set_private_dir(path: &Path) -> Result<(), BackupError> {
    set_mode(path, 0o700)
}
fn set_private_file(path: &Path) -> Result<(), BackupError> {
    set_mode(path, 0o600)
}
fn set_mode(path: &Path, mode: u32) -> Result<(), BackupError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}
fn iso_timestamp(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = seconds / 86_400;
    let rem = seconds % 86_400;
    let (y, m, d) = civil_from_days(days as i64);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00",
        rem / 3600,
        (rem / 60) % 60,
        rem % 60
    )
}
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::oneshot;

    async fn backup_fixture() -> (tempfile::TempDir, BackupService, Database) {
        let directory = tempfile::tempdir().expect("temporary backup fixture");
        let config = directory.path().join("config.toml");
        let database_path = directory.path().join("usage.sqlite3");
        let output_dir = directory.path().join("backups");
        fs::write(&config, b"[server]\nhost = \"localhost\"\n").expect("config fixture");
        let database = Database::open(crate::db::DatabaseConfig {
            path: database_path.display().to_string(),
            ..Default::default()
        })
        .await
        .expect("fixture database opens");
        let service = BackupService {
            paths: BackupPaths {
                config,
                database: database_path,
                env: None,
                output_dir,
            },
            include_env: false,
            install_method: "rust".to_owned(),
        };
        (directory, service, database)
    }

    fn install_archive_hook() -> (
        oneshot::Receiver<(PathBuf, PathBuf)>,
        oneshot::Sender<()>,
        oneshot::Receiver<()>,
    ) {
        let (entered_tx, entered_rx) = oneshot::channel();
        let (release_tx, release_rx) = oneshot::channel();
        let (finished_tx, finished_rx) = oneshot::channel();
        let hook = Arc::new(ArchiveTestHook {
            entered: std::sync::Mutex::new(Some(entered_tx)),
            release: std::sync::Mutex::new(Some(release_rx)),
            finished: std::sync::Mutex::new(Some(finished_tx)),
        });
        *ARCHIVE_TEST_HOOK
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(hook);
        (entered_rx, release_tx, finished_rx)
    }

    fn clear_archive_hook() {
        *ARCHIVE_TEST_HOOK
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = None;
    }

    #[test]
    fn backup_names_match_generated_stamps_and_reject_non_boundary_names() {
        let genuine = backup_filename_at(UNIX_EPOCH + Duration::from_secs(1_786_771_200));
        assert!(genuine.starts_with("eggpool-backup-"));
        assert!(genuine.ends_with(".zip"));
        assert!(is_backup_name(Path::new(&genuine)));
        // A multi-byte name straddling the 15-byte prefix boundary must be
        // rejected, not panic on str slicing.
        assert!(!is_backup_name(Path::new(
            "eggpool-backup-12345678901234é.zip"
        )));
        assert!(!is_backup_name(Path::new("eggpool-backup-short.zip")));
        assert!(!is_backup_name(Path::new("other-20260812-000000.zip")));
    }

    #[test]
    fn backup_timeout_message_covers_archive_work() {
        assert_eq!(
            BackupError::Timeout.to_string(),
            "backup exceeded its time budget"
        );
    }

    #[test]
    fn archive_collision_uses_the_next_suffix_without_overwriting() {
        let directory = tempfile::tempdir().expect("temporary archive directory");
        let output = directory.path().join("backups");
        fs::create_dir(&output).expect("backup output directory");
        let staged_database = directory.path().join("staged.sqlite3");
        fs::write(&staged_database, b"snapshot bytes").expect("snapshot fixture");
        let cancelled = AtomicBool::new(false);
        let created = UNIX_EPOCH + Duration::from_secs(1_786_771_200);

        let first = write_archive(
            &output,
            "format_version = 1\n",
            b"config",
            None,
            &staged_database,
            created,
            &cancelled,
        )
        .expect("first archive");
        let second = write_archive(
            &output,
            "format_version = 1\n",
            b"config",
            None,
            &staged_database,
            created,
            &cancelled,
        )
        .expect("collision archive");

        let first_name = first.file_name().and_then(|name| name.to_str());
        let second_name = second.file_name().and_then(|name| name.to_str());
        let expected_first = backup_filename_at(created);
        let expected_second = expected_first.replace(".zip", "-1.zip");
        assert_eq!(first_name, Some(expected_first.as_str()));
        assert_eq!(second_name, Some(expected_second.as_str()));
        assert!(first.exists());
        assert!(second.exists());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn archive_worker_does_not_block_the_current_thread_runtime() {
        let (_directory, service, database) = backup_fixture().await;
        let (entered, release, _finished) = install_archive_hook();
        let output_dir = service.paths.output_dir.clone();
        let create_service = service.clone();
        let create_database = database.clone();
        let creation = tokio::spawn(async move { create_service.create(&create_database).await });
        let parked = tokio::time::timeout(Duration::from_secs(10), entered)
            .await
            .expect("archive worker reached its test boundary")
            .expect("archive worker sent its boundary");

        let (progress_tx, progress_rx) = oneshot::channel();
        tokio::spawn(async move {
            let _ = progress_tx.send(());
        });
        let progress = tokio::time::timeout(Duration::from_secs(2), progress_rx).await;
        let _ = release.send(());
        let result = tokio::time::timeout(Duration::from_secs(10), creation)
            .await
            .expect("backup completes after archive worker is released")
            .expect("backup task joins");
        clear_archive_hook();

        assert!(
            progress.is_ok(),
            "a peer async task runs while archive work is parked"
        );
        let result = result.expect("backup is complete");
        assert!(result.archive.exists());
        assert!(!parked.0.exists());
        assert!(!parked.1.exists());
        assert_eq!(list_backups(&output_dir).expect("list backups").len(), 1);
        database.close().await.expect("fixture database closes");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn dropping_create_cancels_archive_and_cleans_temp_and_staging() {
        let (_directory, service, database) = backup_fixture().await;
        let output_dir = service.paths.output_dir.clone();
        let (entered, release, finished) = install_archive_hook();
        let create_service = service.clone();
        let create_database = database.clone();
        let creation = tokio::spawn(async move { create_service.create(&create_database).await });
        let (staging, temp) = tokio::time::timeout(Duration::from_secs(10), entered)
            .await
            .expect("archive worker reached its test boundary")
            .expect("archive worker sent its boundary");
        let temp_was_created = temp.exists();

        creation.abort();
        let _ = creation.await;
        let _ = release.send(());
        tokio::time::timeout(Duration::from_secs(10), finished)
            .await
            .expect("archive worker cleans up after observing cancellation")
            .expect("archive cleanup notification arrives");
        clear_archive_hook();

        assert!(temp_was_created);
        assert!(!temp.exists(), "temporary archive is removed");
        assert!(!staging.exists(), "staging directory is removed");
        assert!(list_backups(&output_dir).expect("list backups").is_empty());
        database.close().await.expect("fixture database closes");
    }
}
