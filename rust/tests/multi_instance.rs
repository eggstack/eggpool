#![cfg(feature = "postgres")]

//! M007 multi-instance integration matrix.
//!
//! These tests use real EggPool processes, one isolated PostgreSQL schema per
//! case, and a loopback OpenAI-compatible provider. Synchronization is through
//! readiness logs, database rows, and provider arrivals, never guessed sleeps.

use std::{
    env, fs,
    future::Future,
    net::{SocketAddr, TcpListener as StdTcpListener},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use eggpool::{
    config::DatabaseBackend,
    db::{Database, DatabaseConfig, sql},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, copy_bidirectional},
    net::{TcpListener, TcpStream, UnixListener, UnixStream},
    process::{Child, Command},
    sync::{Semaphore, watch},
    task::{JoinHandle, JoinSet},
    time::{sleep, timeout},
};

const POSTGRES_URL_ENV: &str = "EGGPOOL_TEST_POSTGRES_URL";
const SERVER_KEY: &str = "multi-node-server-key-test-only";
const ADMIN_PASSWORD: &str = "multi-node-admin-password-0001";
const MEMBER_PASSWORD: &str = "multi-node-member-password-0001";
const MEMBER_NEW_PASSWORD: &str = "multi-node-member-password-0002";
const WAIT_INTERVAL: Duration = Duration::from_millis(25);
const NODE_READY_TIMEOUT: Duration = Duration::from_secs(30);
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);
static SCHEMA_COUNTER: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Default)]
struct ConfigOptions {
    per_principal_rate: Option<u32>,
    global_rate: Option<u32>,
    max_request_body_bytes: Option<u64>,
    hard_quota: bool,
    declared_public: bool,
    catalog_refresh_interval_s: Option<u64>,
}

struct Cluster {
    admin: Database,
    schema: String,
    url_env: String,
    scoped_url: String,
    base_url: String,
    directory: tempfile::TempDir,
    provider: ProviderFixture,
    nodes: Vec<Node>,
    config_options: ConfigOptions,
    schema_created: bool,
}

impl Cluster {
    async fn new(test_name: &str, config_options: ConfigOptions) -> Option<Self> {
        let base_url = env::var(POSTGRES_URL_ENV)
            .ok()
            .filter(|url| !url.trim().is_empty())
            .unwrap_or_else(|| {
                panic!("{test_name}: {POSTGRES_URL_ENV} must be set and non-empty to run the PostgreSQL multi-instance test")
            });
        let admin = Database::open(DatabaseConfig {
            backend: DatabaseBackend::Postgres,
            url_env: Some(POSTGRES_URL_ENV.into()),
            pool_max_connections: 4,
            ..DatabaseConfig::default()
        })
        .await
        .expect("PostgreSQL admin connection opens");
        let sequence = SCHEMA_COUNTER.fetch_add(1, Ordering::Relaxed);
        let schema = format!("eggpool_multi_{}_{}", std::process::id(), sequence);
        let create_schema = schema.clone();
        admin
            .sql_call(move |connection| {
                connection.execute_batch(&format!("CREATE SCHEMA {create_schema}"))
            })
            .await
            .expect("disposable PostgreSQL schema is created");
        let url_env = format!(
            "EGGPOOL_TEST_POSTGRES_URL_{}_{}",
            std::process::id(),
            sequence
        );
        let scoped_url = postgres_schema_url(&base_url, &schema);
        let directory = tempfile::tempdir().expect("temporary multi-instance directory");
        let provider = ProviderFixture::start().await;
        Some(Self {
            admin,
            schema,
            url_env,
            scoped_url,
            base_url,
            directory,
            provider,
            nodes: Vec::new(),
            config_options,
            schema_created: true,
        })
    }

    fn prepare_nodes(&mut self, count: usize) {
        assert!(self.nodes.is_empty(), "node configuration is prepared once");
        for index in 0..count {
            let port = free_port();
            let config_path = self
                .directory
                .path()
                .join("config")
                .join(format!("node-{index}.toml"));
            let runtime_dir = self
                .directory
                .path()
                .join("runtime")
                .join(format!("node-{index}"));
            fs::create_dir_all(config_path.parent().expect("config parent exists"))
                .expect("config directory is created");
            fs::create_dir_all(&runtime_dir).expect("node runtime directory is created");
            let config = node_config(
                port,
                self.provider.address,
                &self.url_env,
                self.config_options,
            );
            fs::write(&config_path, config).expect("node config is written");
            self.nodes.push(Node::new(port, config_path, runtime_dir));
        }
    }

    fn node_addr(&self, index: usize) -> SocketAddr {
        self.nodes[index].address
    }

    async fn start_node(&mut self, index: usize) -> String {
        self.start_node_with_url(index, self.scoped_url.clone())
            .await
    }

    async fn start_node_with_url(&mut self, index: usize, scoped_url: String) -> String {
        let node = &mut self.nodes[index];
        check_config(&node.config_path, &self.url_env, &scoped_url).await;
        let node_id = node.start(&self.url_env, &scoped_url).await;
        let query = format!(
            "SELECT COUNT(*) FROM {}.coordination_leases
             WHERE lease_kind = 'node' AND lease_key = ?1 AND holder_id = ?1
               AND expires_at > EXTRACT(EPOCH FROM clock_timestamp())",
            self.schema
        );
        let database = self.admin.clone();
        let lease_id = node_id.clone();
        wait_for(NODE_READY_TIMEOUT, "node lease becomes live", move || {
            let database = database.clone();
            let query = query.clone();
            let lease_id = lease_id.clone();
            async move {
                let result = database
                    .sql_call(move |connection| {
                        connection
                            .query_row(&query, sql::params![lease_id], |row| row.get::<_, i64>(0))
                    })
                    .await
                    .ok()?;
                (result == 1).then_some(())
            }
        })
        .await;
        node.node_id = Some(node_id.clone());
        node_id
    }

    async fn start_nodes(&mut self) -> Vec<String> {
        let mut ids = Vec::with_capacity(self.nodes.len());
        for index in 0..self.nodes.len() {
            ids.push(self.start_node(index).await);
        }
        ids
    }

    async fn run_cli(&self, node_index: usize, args: &[&str], stdin_text: Option<&str>) -> String {
        let config_path = self.nodes[node_index].config_path.clone();
        let url_env = self.url_env.clone();
        let scoped_url = self.scoped_url.clone();
        let mut command = Command::new(env!("CARGO_BIN_EXE_eggpool"));
        command
            .arg("--config")
            .arg(config_path)
            .args(args)
            .env(url_env, scoped_url)
            .env_remove("EGGPOOL_ENV")
            .stdin(if stdin_text.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command.spawn().expect("EggPool CLI subprocess starts");
        if let Some(input) = stdin_text {
            let mut stdin = child.stdin.take().expect("CLI stdin is piped");
            stdin
                .write_all(format!("{input}\n").as_bytes())
                .await
                .expect("CLI password is passed through stdin");
        }
        let output = timeout(Duration::from_secs(30), child.wait_with_output())
            .await
            .expect("CLI subprocess completes within its bound")
            .expect("CLI subprocess output is collected");
        assert!(output.status.success(), "EggPool CLI command succeeds");
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    async fn bootstrap_admin(&self, node_index: usize) -> String {
        let output = self
            .run_cli(
                node_index,
                &[
                    "users",
                    "bootstrap",
                    "admin",
                    "--password-stdin",
                    "--show-secret",
                ],
                Some(ADMIN_PASSWORD),
            )
            .await;
        assert!(
            output
                .lines()
                .next()
                .is_some_and(|line| line == "Administrator admin created."),
            "CLI reports administrator bootstrap"
        );
        cli_token(&output)
    }

    async fn count_text(&self, query: String, value: String) -> i64 {
        self.admin
            .sql_call(move |connection| {
                connection.query_row(&query, sql::params![value], |row| row.get::<_, i64>(0))
            })
            .await
            .expect("PostgreSQL text count query succeeds")
    }

    async fn account_id(&self, account_name: &str) -> i64 {
        let query = format!("SELECT id FROM {}.accounts WHERE name = ?1", self.schema);
        let account_name = account_name.to_owned();
        self.admin
            .sql_call(move |connection| {
                connection.query_row(&query, sql::params![account_name], |row| {
                    row.get::<_, i64>(0)
                })
            })
            .await
            .expect("provider account id is present")
    }

    async fn seed_completed_requests(&self, account_id: i64, count: usize) {
        let query = format!(
            "INSERT INTO {}.requests (account_id, model_id, status, provider_id, started_at)
             SELECT ?1, 'model-a', 'completed', 'provider-a', public.datetime('now')
             FROM generate_series(1, {count})",
            self.schema
        );
        self.admin
            .sql_call(move |connection| connection.execute(&query, sql::params![account_id]))
            .await
            .expect("completed request quota rows are seeded");
    }

    async fn active_quota_permits(&self, node_id: &str) -> i64 {
        let query = format!(
            "SELECT COUNT(*) FROM {}.coordination_capacity_permits p
             JOIN {}.coordination_leases l ON l.lease_kind = 'node' AND l.lease_key = p.node_id
             WHERE p.cap_kind = 'quota_reservation' AND p.node_id = ?1
               AND l.expires_at > EXTRACT(EPOCH FROM clock_timestamp())
               AND p.expires_at > EXTRACT(EPOCH FROM clock_timestamp())",
            self.schema, self.schema
        );
        self.count_text(query, node_id.to_owned()).await
    }

    async fn lease(&self, kind: &str, key: &str) -> Lease {
        let query = format!(
            "SELECT COALESCE(MAX(holder_id), ''), COALESCE(MAX(fencing_epoch), 0),
                    COALESCE(MAX(expires_at), 0.0)
             FROM {}.coordination_leases WHERE lease_kind = ?1 AND lease_key = ?2",
            self.schema
        );
        let kind = kind.to_owned();
        let key = key.to_owned();
        self.admin
            .sql_call(move |connection| {
                connection.query_row(&query, sql::params![kind, key], |row| {
                    Ok(Lease {
                        holder_id: row.get(0)?,
                        fencing_epoch: row.get(1)?,
                        expires_at: row.get(2)?,
                    })
                })
            })
            .await
            .expect("coordination lease query succeeds")
    }

    async fn seed_account_capacity_policy(
        &self,
        account_name: &str,
        max_concurrent: i64,
        queue_depth: i64,
        wait_budget_ms: i64,
    ) {
        let schema = self.schema.clone();
        let account_name = account_name.to_owned();
        self.admin
            .sql_call(move |connection| {
                connection.execute_batch(&format!("SET search_path TO {schema}, public"))?;
                connection.execute(
                    "INSERT INTO capacity_policy (key_kind, account_name, max_concurrent, queue_depth, wait_budget_ms, enabled, updated_by)
                     VALUES ('account', ?1, ?2, ?3, ?4, TRUE, 'multi-instance-test')",
                    sql::params![account_name, max_concurrent, queue_depth, wait_budget_ms],
                )?;
                connection.execute_batch("RESET search_path")
            })
            .await
            .expect("account capacity policy is seeded");
    }

    async fn active_capacity_permits(&self, cap_key: &str) -> i64 {
        let query = format!(
            "SELECT COUNT(*) FROM {}.coordination_capacity_permits p
             JOIN {}.coordination_leases l
               ON l.lease_kind = 'node' AND l.lease_key = p.node_id
              AND l.fencing_epoch = p.node_epoch
             WHERE p.cap_kind = 'account' AND p.cap_key = ?1
               AND p.expires_at > EXTRACT(EPOCH FROM clock_timestamp())
               AND l.expires_at > EXTRACT(EPOCH FROM clock_timestamp())",
            self.schema, self.schema
        );
        self.count_text(query, cap_key.to_owned()).await
    }

    async fn capacity_permit_rows(&self, cap_key: &str) -> i64 {
        let query = format!(
            "SELECT COUNT(*) FROM {}.coordination_capacity_permits
             WHERE cap_kind = 'account' AND cap_key = ?1",
            self.schema
        );
        self.count_text(query, cap_key.to_owned()).await
    }

    async fn capacity_permit_expiry(&self, cap_key: &str, node_id: &str) -> f64 {
        let query = format!(
            "SELECT COALESCE(MAX(expires_at), 0.0)
             FROM {}.coordination_capacity_permits
             WHERE cap_kind = 'account' AND cap_key = ?1 AND node_id = ?2",
            self.schema
        );
        let cap_key = cap_key.to_owned();
        let node_id = node_id.to_owned();
        self.admin
            .sql_call(move |connection| {
                connection.query_row(&query, sql::params![cap_key, node_id], |row| row.get(0))
            })
            .await
            .expect("capacity permit expiry query succeeds")
    }

    async fn wait_for_capacity_permits(&self, cap_key: &str, expected: i64) {
        let query = format!(
            "SELECT COUNT(*) FROM {}.coordination_capacity_permits p
             JOIN {}.coordination_leases l
               ON l.lease_kind = 'node' AND l.lease_key = p.node_id
              AND l.fencing_epoch = p.node_epoch
             WHERE p.cap_kind = 'account' AND p.cap_key = ?1
               AND p.expires_at > EXTRACT(EPOCH FROM clock_timestamp())
               AND l.expires_at > EXTRACT(EPOCH FROM clock_timestamp())",
            self.schema, self.schema
        );
        let admin = self.admin.clone();
        let cap_key = cap_key.to_owned();
        wait_for(
            Duration::from_secs(30),
            "active shared capacity permits reach the expected count",
            move || {
                let admin = admin.clone();
                let query = query.clone();
                let cap_key = cap_key.clone();
                async move {
                    let count = admin
                        .sql_call(move |connection| {
                            connection.query_row(&query, sql::params![cap_key], |row| {
                                row.get::<_, i64>(0)
                            })
                        })
                        .await
                        .ok()?;
                    (count == expected).then_some(())
                }
            },
        )
        .await;
    }

    async fn wait_for_capacity_rows(&self, cap_key: &str, expected: i64) {
        let query = format!(
            "SELECT COUNT(*) FROM {}.coordination_capacity_permits
             WHERE cap_kind = 'account' AND cap_key = ?1",
            self.schema
        );
        let admin = self.admin.clone();
        let cap_key = cap_key.to_owned();
        wait_for(
            Duration::from_secs(90), // covers the 60-second maintenance prune interval
            "shared capacity permit rows reach the expected count",
            move || {
                let admin = admin.clone();
                let query = query.clone();
                let cap_key = cap_key.clone();
                async move {
                    let count = admin
                        .sql_call(move |connection| {
                            connection.query_row(&query, sql::params![cap_key], |row| {
                                row.get::<_, i64>(0)
                            })
                        })
                        .await
                        .ok()?;
                    (count == expected).then_some(())
                }
            },
        )
        .await;
    }

    async fn wait_for_capacity_expiry_after(
        &self,
        cap_key: &str,
        node_id: &str,
        threshold: f64,
    ) -> f64 {
        let query = format!(
            "SELECT COALESCE(MAX(expires_at), 0.0)
             FROM {}.coordination_capacity_permits
             WHERE cap_kind = 'account' AND cap_key = ?1 AND node_id = ?2",
            self.schema
        );
        let admin = self.admin.clone();
        let cap_key = cap_key.to_owned();
        let node_id = node_id.to_owned();
        wait_for(
            Duration::from_secs(30),
            "shared capacity permit expiry advances on renewal",
            move || {
                let admin = admin.clone();
                let query = query.clone();
                let cap_key = cap_key.clone();
                let node_id = node_id.clone();
                async move {
                    let expiry: f64 = admin
                        .sql_call(move |connection| {
                            connection
                                .query_row(&query, sql::params![cap_key, node_id], |row| row.get(0))
                        })
                        .await
                        .ok()?;
                    (expiry > threshold).then_some(expiry)
                }
            },
        )
        .await
    }

    async fn shutdown(&mut self) {
        for node in &mut self.nodes {
            node.stop().await;
        }
        self.provider.stop().await;
        if self.schema_created {
            let schema = self.schema.clone();
            self.admin
                .sql_call(move |connection| {
                    connection.execute_batch(&format!("DROP SCHEMA {schema} CASCADE"))
                })
                .await
                .expect("disposable PostgreSQL schema is dropped after nodes stop");
            self.schema_created = false;
        }
        self.admin
            .close()
            .await
            .expect("PostgreSQL admin pool closes");
    }
}

impl Drop for Cluster {
    fn drop(&mut self) {
        for node in &mut self.nodes {
            node.kill_on_drop();
        }
        self.provider.kill_on_drop();
    }
}

#[derive(Clone)]
struct Lease {
    holder_id: String,
    fencing_epoch: i64,
    expires_at: f64,
}

struct Node {
    address: SocketAddr,
    config_path: PathBuf,
    runtime_dir: PathBuf,
    pid_file: PathBuf,
    child: Option<Child>,
    lines: Arc<Mutex<Vec<String>>>,
    readers: Vec<JoinHandle<()>>,
    node_id: Option<String>,
}

impl Node {
    fn new(port: u16, config_path: PathBuf, runtime_dir: PathBuf) -> Self {
        let pid_file = runtime_dir.join("eggpool.pid");
        Self {
            address: SocketAddr::from(([127, 0, 0, 1], port)),
            config_path,
            runtime_dir,
            pid_file,
            child: None,
            lines: Arc::new(Mutex::new(Vec::new())),
            readers: Vec::new(),
            node_id: None,
        }
    }

    async fn start(&mut self, url_env: &str, scoped_url: &str) -> String {
        assert!(self.child.is_none(), "node is not already running");
        let first_line = self.lines.lock().expect("node log lock is available").len();
        let mut command = Command::new(env!("CARGO_BIN_EXE_eggpool"));
        command
            .arg("--config")
            .arg(&self.config_path)
            .args(["serve", "--verbose"])
            .current_dir(self.runtime_dir.parent().unwrap_or_else(|| Path::new(".")))
            .env("EGGPOOL_RUNTIME_DIR", &self.runtime_dir)
            .env("EGGPOOL_PID_FILE", &self.pid_file)
            .env(url_env, scoped_url)
            .env_remove("EGGPOOL_ENV")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command.spawn().expect("EggPool node subprocess starts");
        let stdout = child.stdout.take().expect("node stdout is piped");
        let stderr = child.stderr.take().expect("node stderr is piped");
        self.spawn_log_reader(stdout);
        self.spawn_log_reader(stderr);
        self.child = Some(child);
        let startup = timeout(NODE_READY_TIMEOUT, async {
            loop {
                let found = {
                    let lines = self.lines.lock().expect("node log lock is available");
                    lines
                        .iter()
                        .skip(first_line)
                        .find(|line| line.contains("shared cluster coordination started"))
                        .and_then(|line| parse_node_id(line))
                };
                if let Some(node_id) = found {
                    return Some(node_id);
                }
                if self
                    .child
                    .as_mut()
                    .is_some_and(|child| child.try_wait().ok().flatten().is_some())
                {
                    return None;
                }
                sleep(WAIT_INTERVAL).await;
            }
        })
        .await;
        let node_id = match startup {
            Ok(Some(node_id)) => node_id,
            _ => {
                let log_tail = self
                    .log_snapshot()
                    .into_iter()
                    .rev()
                    .take(40)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n")
                    .replace(scoped_url, "[redacted-db-url]")
                    .replace(SERVER_KEY, "[redacted-api-key]");
                panic!(
                    "node did not emit shared cluster readiness before its deadline; redacted startup log tail:\n{log_tail}"
                );
            }
        };
        let address = self.address;
        wait_for(
            NODE_READY_TIMEOUT,
            "node health endpoint becomes ready",
            move || async move {
                let response = request(address, HttpRequest::get("/v1/healthz"))
                    .await
                    .ok()?;
                (response.status == 200).then_some(())
            },
        )
        .await;
        node_id
    }

    fn spawn_log_reader<R>(&mut self, stream: R)
    where
        R: tokio::io::AsyncRead + Unpin + Send + 'static,
    {
        let lines = Arc::clone(&self.lines);
        self.readers.push(tokio::spawn(async move {
            let mut reader = BufReader::new(stream).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if let Ok(mut lines) = lines.lock() {
                    lines.push(line);
                }
            }
        }));
    }

    fn log_snapshot(&self) -> Vec<String> {
        self.lines
            .lock()
            .expect("node log lock is available")
            .clone()
    }

    async fn kill(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill().await;
            let _ = timeout(Duration::from_secs(5), child.wait()).await;
        }
    }

    async fn stop(&mut self) {
        self.kill().await;
        for reader in self.readers.drain(..) {
            reader.abort();
        }
    }

    fn kill_on_drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.start_kill();
        }
        for reader in self.readers.drain(..) {
            reader.abort();
        }
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.kill_on_drop();
    }
}

async fn check_config(config_path: &Path, url_env: &str, scoped_url: &str) {
    let output = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(config_path)
        .arg("check-config")
        .env(url_env, scoped_url)
        .env_remove("EGGPOOL_ENV")
        .output()
        .await
        .expect("check-config subprocess starts");
    assert!(output.status.success(), "node config passes check-config");
}

fn parse_node_id(line: &str) -> Option<String> {
    line.find("shared cluster coordination started")?;
    let field = line.find("node_id")?;
    let remainder = &line[field + "node_id".len()..];
    let equals = remainder.find('=')?;
    let value = remainder[equals + 1..].trim_start();
    let node_id = if let Some(quoted) = value.strip_prefix('"') {
        quoted.split('"').next()?
    } else {
        value
            .split(|character: char| {
                character.is_whitespace() || character == ',' || character == '}'
            })
            .next()?
    };
    node_id.starts_with("node-").then(|| node_id.to_owned())
}

fn node_config(port: u16, provider: SocketAddr, url_env: &str, options: ConfigOptions) -> String {
    let body_limit = options
        .max_request_body_bytes
        .map(|limit| format!("max_request_body_bytes = {limit}\n"))
        .unwrap_or_default();
    let refresh_interval = options
        .catalog_refresh_interval_s
        .map(|interval| format!("refresh_interval_s = {interval}\n"))
        .unwrap_or_default();
    let capacity = if options.declared_public {
        "capacity = \"public\"\n"
    } else {
        ""
    };
    let local_quota = if options.hard_quota {
        "\n[routing]\nlocal_quota_mode = \"hard_cap\"\n"
    } else {
        ""
    };
    let mut config = format!(
        "[deployment]\nprofile = \"public-invited\"\n{capacity}\n[cluster]\nmode = \"multi\"\n\n[database]\nbackend = \"postgres\"\nurl_env = {url_env:?}\npool_max_connections = 8\n\n[server]\nhost = \"127.0.0.1\"\nport = {port}\napi_key = {SERVER_KEY:?}\n{body_limit}\n[registration]\nenabled = true\nverification_required = false\ninvitations_enabled = false\nbase_url = \"http://127.0.0.1:{port}\"\n\n[models]\nstartup_refresh = false\n{refresh_interval}\n[metrics]\ncleanup_interval_s = 1\n\n[providers.provider-a]\nid = \"provider-a\"\nbase_url = \"http://{provider}/v1\"\nprotocols = [\"openai\"]\nmax_connections = 64\npool_timeout_s = 10.0\n\n[providers.provider-a.auth]\nmode = \"none\"\n\n[[providers.provider-a.accounts]]\nname = \"account-a\"\nenabled = true\nweight = 1.0\n\n[[providers.provider-a.static_models]]\nid = \"model-a\"\nprotocol = \"openai\"\nmax_context_tokens = 4096\nmax_input_tokens = 4096\nmax_output_tokens = 64\n\n[[providers.provider-a.static_models]]\nid = \"hold-model\"\nprotocol = \"openai\"\nmax_context_tokens = 4096\nmax_input_tokens = 4096\nmax_output_tokens = 64\n"
    );
    if let (Some(per_principal), Some(global)) = (options.per_principal_rate, options.global_rate) {
        config.push_str(&format!(
            "\n[admission_fairness]\nrequests_per_minute_per_principal = {per_principal}\nglobal_requests_per_minute = {global}\n"
        ));
    } else if let Some(per_principal) = options.per_principal_rate {
        config.push_str(&format!(
            "\n[admission_fairness]\nrequests_per_minute_per_principal = {per_principal}\n"
        ));
    }
    config.push_str(local_quota);
    config
}

fn free_port() -> u16 {
    let listener = StdTcpListener::bind(("127.0.0.1", 0)).expect("free loopback port binds");
    listener
        .local_addr()
        .expect("free port is available")
        .port()
}

fn postgres_schema_url(base_url: &str, schema: &str) -> String {
    let separator = if base_url.contains('?') { '&' } else { '?' };
    format!("{base_url}{separator}options=-csearch_path%3D{schema}%2Cpublic")
}

async fn wait_for<T, F, Fut>(duration: Duration, failure: &str, mut check: F) -> T
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Option<T>>,
{
    timeout(duration, async {
        loop {
            if let Some(value) = check().await {
                return value;
            }
            sleep(WAIT_INTERVAL).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{failure}"))
}

fn unexpected_database_files(paths: &[&Path], include_db: bool) -> Vec<PathBuf> {
    fn visit(path: &Path, include_db: bool, found: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(path) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                visit(&path, include_db, found);
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy().to_ascii_lowercase();
            if name.contains(".sqlite")
                || name.ends_with("-wal")
                || name.ends_with("-shm")
                || (include_db && name.ends_with(".db"))
            {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    for path in paths {
        visit(path, include_db, &mut found);
    }
    found
}

fn node_local_database_files(cluster: &Cluster, include_db: bool) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for node in &cluster.nodes {
        paths.push(node.runtime_dir.as_path());
        if let Some(parent) = node.config_path.parent() {
            paths.push(parent);
        }
    }
    unexpected_database_files(&paths, include_db)
}

#[derive(Clone, Copy)]
struct HttpRequest<'a> {
    method: &'a str,
    path: &'a str,
    body: &'a [u8],
    content_type: Option<&'a str>,
    bearer: Option<&'a str>,
    cookie: Option<&'a str>,
    origin: Option<&'a str>,
    referer: Option<&'a str>,
    timeout: Option<Duration>,
}

impl<'a> HttpRequest<'a> {
    fn get(path: &'a str) -> Self {
        Self {
            method: "GET",
            path,
            body: &[],
            content_type: None,
            bearer: None,
            cookie: None,
            origin: None,
            referer: None,
            timeout: None,
        }
    }

    fn json(path: &'a str, body: &'a [u8]) -> Self {
        Self {
            method: "POST",
            path,
            body,
            content_type: Some("application/json"),
            bearer: None,
            cookie: None,
            origin: None,
            referer: None,
            timeout: None,
        }
    }

    fn form(path: &'a str, body: &'a [u8]) -> Self {
        Self {
            method: "POST",
            path,
            body,
            content_type: Some("application/x-www-form-urlencoded"),
            bearer: None,
            cookie: None,
            origin: None,
            referer: None,
            timeout: None,
        }
    }
}

struct HttpResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpResponse {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn set_cookie(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .filter(|(header, _)| header.eq_ignore_ascii_case("set-cookie"))
            .find_map(|(_, value)| {
                let pair = value.split(';').next()?.trim();
                let (key, value) = pair.split_once('=')?;
                (key == name && !value.is_empty()).then(|| value.to_owned())
            })
    }

    fn decoded_body(&self) -> Vec<u8> {
        if !self
            .header("transfer-encoding")
            .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"))
        {
            return self.body.clone();
        }
        let mut decoded = Vec::new();
        let mut cursor = 0;
        loop {
            let Some(end) = self.body[cursor..]
                .windows(2)
                .position(|window| window == b"\r\n")
            else {
                return decoded;
            };
            let Ok(size_line) = std::str::from_utf8(&self.body[cursor..cursor + end]) else {
                return decoded;
            };
            let Ok(size) = usize::from_str_radix(size_line.split(';').next().unwrap_or(""), 16)
            else {
                return decoded;
            };
            cursor += end + 2;
            if size == 0 || cursor + size > self.body.len() {
                return decoded;
            }
            decoded.extend_from_slice(&self.body[cursor..cursor + size]);
            cursor += size;
            if self.body.get(cursor..cursor + 2) != Some(b"\r\n") {
                return decoded;
            }
            cursor += 2;
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.decoded_body()).into_owned()
    }
}

async fn request(address: SocketAddr, request: HttpRequest<'_>) -> Result<HttpResponse, ()> {
    let limit = request.timeout.unwrap_or_else(|| {
        if request.body.len() > 1024 * 1024 {
            Duration::from_secs(60)
        } else {
            HTTP_TIMEOUT
        }
    });
    timeout(limit, async {
        let mut stream = TcpStream::connect(address).await.map_err(|_| ())?;
        let mut head = format!(
            "{} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
            request.method, request.path, address
        );
        if !request.body.is_empty() || request.method == "POST" {
            head.push_str(&format!("Content-Length: {}\r\n", request.body.len()));
        }
        if let Some(content_type) = request.content_type {
            head.push_str(&format!("Content-Type: {content_type}\r\n"));
        }
        if let Some(token) = request.bearer {
            head.push_str(&format!("Authorization: Bearer {token}\r\n"));
        }
        if let Some(cookie) = request.cookie {
            head.push_str(&format!("Cookie: {cookie}\r\n"));
        }
        if let Some(origin) = request.origin {
            head.push_str(&format!("Origin: {origin}\r\n"));
        }
        if let Some(referer) = request.referer {
            head.push_str(&format!("Referer: {referer}\r\n"));
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes()).await.map_err(|_| ())?;
        // A server may answer early (for example a 429 body-budget refusal)
        // while the request body is still being written; the failed write
        // does not discard the response, so still read and parse it.
        let _ = stream.write_all(request.body).await;
        // The peer may answer early and reset while request bytes are
        // still in flight; the bytes already read still hold the response.
        let mut bytes = Vec::new();
        let _ = stream.read_to_end(&mut bytes).await;
        parse_http_response(bytes)
    })
    .await
    .map_err(|_| ())?
}

fn parse_http_response(bytes: Vec<u8>) -> Result<HttpResponse, ()> {
    let separator = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or(())?;
    let head = String::from_utf8_lossy(&bytes[..separator]);
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or(())?;
    let headers = lines
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.trim().to_owned(), value.trim().to_owned()))
        })
        .collect();
    Ok(HttpResponse {
        status,
        headers,
        body: bytes[separator + 4..].to_vec(),
    })
}

fn chat_body(model: &str, stream: bool) -> String {
    json!({
        "model": model,
        "messages": [{"role": "user", "content": "hello"}],
        "stream": stream
    })
    .to_string()
}

fn make_inference_request<'a>(body: &'a [u8], bearer: Option<&'a str>) -> HttpRequest<'a> {
    HttpRequest {
        bearer,
        ..HttpRequest::json("/v1/chat/completions", body)
    }
}

fn assert_request_ids(response: &HttpResponse) {
    let member = response
        .header("x-eggpool-request-id")
        .expect("member request id is present");
    let compatibility = response
        .header("x-proxy-request-id")
        .expect("compatibility request id is present");
    assert!(!member.is_empty(), "request id is non-empty");
    assert!(member.len() <= 128, "request id stays within its bound");
    assert_eq!(member, compatibility, "request id aliases are equal");
}

fn cli_token(output: &str) -> String {
    let marker = "Save this personal API credential; it is shown once:";
    let token = output
        .split_once(marker)
        .and_then(|(_, suffix)| suffix.lines().find(|line| !line.trim().is_empty()))
        .expect("CLI prints a one-time personal credential");
    assert!(
        token.starts_with("epk1_"),
        "CLI credential has the expected prefix"
    );
    token.to_owned()
}

fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => {
                encoded.push(char::from(byte));
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn form(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn hidden_csrf(body: &str) -> String {
    body.split("<input")
        .filter(|input| input.contains("name=\"csrf\"") || input.contains("name='csrf'"))
        .find_map(|input| html_attribute(input, "value"))
        .expect("page includes a hidden CSRF value")
}

fn html_attribute(input: &str, name: &str) -> Option<String> {
    let double = format!("{name}=\"");
    let single = format!("{name}='");
    if let Some(value) = input.split_once(&double).map(|(_, rest)| rest) {
        return value.split('"').next().map(str::to_owned);
    }
    input
        .split_once(&single)
        .and_then(|(_, rest)| rest.split('\'').next())
        .map(str::to_owned)
}

fn both_session_cookies(response: &HttpResponse) -> (String, String) {
    (
        response
            .set_cookie("eggpool_session")
            .expect("login sets a browser session cookie"),
        response
            .set_cookie("eggpool_csrf")
            .expect("login sets a CSRF cookie"),
    )
}

fn cookie_pair(session: &str, csrf: &str) -> String {
    format!("eggpool_session={session}; eggpool_csrf={csrf}")
}

fn same_origin(address: SocketAddr) -> String {
    format!("http://{address}")
}

async fn provider_arrivals(provider: &ProviderFixture, count: usize) {
    let arrivals = Arc::clone(&provider.arrivals);
    wait_for(
        Duration::from_secs(30),
        "provider receives expected requests",
        move || {
            let arrivals = Arc::clone(&arrivals);
            async move { (arrivals.load(Ordering::SeqCst) >= count).then_some(()) }
        },
    )
    .await;
}

#[derive(Debug, Clone, Copy)]
struct StatusCapacity {
    active: i64,
    max_observed: i64,
    queued: i64,
    overflow_count: i64,
}

async fn status_capacity(address: SocketAddr, key_kind: &str, key: &str) -> Option<StatusCapacity> {
    let response = request(
        address,
        HttpRequest {
            bearer: Some(SERVER_KEY),
            ..HttpRequest::get("/api/status")
        },
    )
    .await
    .ok()?;
    if response.status != 200 {
        return None;
    }
    let snapshot: Value = serde_json::from_slice(&response.decoded_body()).ok()?;
    let entry = snapshot.get("capacity")?.as_array()?.iter().find(|entry| {
        entry.get("key_kind").and_then(Value::as_str) == Some(key_kind)
            && entry.get("key").and_then(Value::as_str) == Some(key)
    })?;
    Some(StatusCapacity {
        active: entry.get("active")?.as_i64()?,
        max_observed: entry.get("max_observed")?.as_i64()?,
        queued: entry.get("queued")?.as_i64()?,
        overflow_count: entry.get("overflow_count")?.as_i64()?,
    })
}

#[derive(Clone)]
struct CatalogHold {
    arrivals: Arc<AtomicUsize>,
    hold_first: Arc<AtomicBool>,
    hold_second: Arc<AtomicBool>,
    first_gate: Arc<Semaphore>,
    second_gate: Arc<Semaphore>,
}

struct ProviderFixture {
    address: SocketAddr,
    arrivals: Arc<AtomicUsize>,
    hold_enabled: Arc<AtomicBool>,
    hold_gate: Arc<Semaphore>,
    stream_hold_enabled: Arc<AtomicBool>,
    stream_gate: Arc<Semaphore>,
    catalog: CatalogHold,
    task: Option<JoinHandle<()>>,
}

impl ProviderFixture {
    async fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("loopback provider binds");
        let address = listener
            .local_addr()
            .expect("provider address is available");
        let arrivals = Arc::new(AtomicUsize::new(0));
        let hold_enabled = Arc::new(AtomicBool::new(false));
        let hold_gate = Arc::new(Semaphore::new(0));
        let stream_hold_enabled = Arc::new(AtomicBool::new(false));
        let stream_gate = Arc::new(Semaphore::new(0));
        let catalog = CatalogHold {
            arrivals: Arc::new(AtomicUsize::new(0)),
            hold_first: Arc::new(AtomicBool::new(false)),
            hold_second: Arc::new(AtomicBool::new(false)),
            first_gate: Arc::new(Semaphore::new(0)),
            second_gate: Arc::new(Semaphore::new(0)),
        };
        let task_arrivals = Arc::clone(&arrivals);
        let task_hold = Arc::clone(&hold_enabled);
        let task_gate = Arc::clone(&hold_gate);
        let task_stream_hold = Arc::clone(&stream_hold_enabled);
        let task_stream_gate = Arc::clone(&stream_gate);
        let task_catalog = catalog.clone();
        let task = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { break; };
                        let arrivals = Arc::clone(&task_arrivals);
                        let hold = Arc::clone(&task_hold);
                        let gate = Arc::clone(&task_gate);
                        let stream_hold = Arc::clone(&task_stream_hold);
                        let stream_gate = Arc::clone(&task_stream_gate);
                        let catalog = task_catalog.clone();
                        connections.spawn(async move {
                            serve_provider_connection(
                                stream,
                                arrivals,
                                hold,
                                gate,
                                stream_hold,
                                stream_gate,
                                catalog,
                            )
                            .await;
                        });
                    }
                    joined = connections.join_next(), if !connections.is_empty() => {
                        let _ = joined;
                    }
                }
            }
        });
        Self {
            address,
            arrivals,
            hold_enabled,
            hold_gate,
            stream_hold_enabled,
            stream_gate,
            catalog,
            task: Some(task),
        }
    }

    fn arrivals(&self) -> usize {
        self.arrivals.load(Ordering::SeqCst)
    }

    fn hold(&self) {
        self.hold_enabled.store(true, Ordering::SeqCst);
    }

    fn catalog_arrivals(&self) -> usize {
        self.catalog.arrivals.load(Ordering::SeqCst)
    }

    fn hold_first_catalog(&self) {
        self.catalog.hold_first.store(true, Ordering::SeqCst);
    }

    fn hold_second_catalog(&self) {
        self.catalog.hold_second.store(true, Ordering::SeqCst);
    }

    fn release_first_catalog(&self) {
        self.catalog.first_gate.add_permits(1);
    }

    fn release_second_catalog(&self) {
        self.catalog.second_gate.add_permits(1);
    }

    fn release_held(&self) {
        self.hold_enabled.store(false, Ordering::SeqCst);
        self.hold_gate.add_permits(64);
    }

    fn hold_stream_body(&self) {
        self.stream_hold_enabled.store(true, Ordering::SeqCst);
    }

    fn release_stream_body(&self) {
        self.stream_hold_enabled.store(false, Ordering::SeqCst);
        self.stream_gate.add_permits(1);
    }

    async fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
            let _ = task.await;
        }
    }

    fn kill_on_drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl Drop for ProviderFixture {
    fn drop(&mut self) {
        self.kill_on_drop();
    }
}

async fn serve_provider_connection(
    mut stream: TcpStream,
    arrivals: Arc<AtomicUsize>,
    hold_enabled: Arc<AtomicBool>,
    hold_gate: Arc<Semaphore>,
    stream_hold_enabled: Arc<AtomicBool>,
    stream_gate: Arc<Semaphore>,
    catalog: CatalogHold,
) {
    let Some((path, body)) = read_provider_request(&mut stream).await else {
        return;
    };
    if path.ends_with("/models") {
        let request_number = catalog.arrivals.fetch_add(1, Ordering::SeqCst) + 1;
        if request_number == 1 && catalog.hold_first.load(Ordering::SeqCst) {
            let Ok(permit) = catalog.first_gate.acquire().await else {
                return;
            };
            permit.forget();
        } else if request_number == 2 && catalog.hold_second.load(Ordering::SeqCst) {
            let Ok(permit) = catalog.second_gate.acquire().await else {
                return;
            };
            permit.forget();
        }
        let model_id = if request_number == 1 {
            "stale-model"
        } else {
            "current-model"
        };
        let response = json!({
            "object": "list",
            "data": [{"id": model_id, "object": "model", "protocol": "openai"}]
        })
        .to_string();
        let head = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            response.len()
        );
        if stream.write_all(head.as_bytes()).await.is_ok() {
            let _ = stream.write_all(response.as_bytes()).await;
        }
        return;
    }
    let Ok(value) = serde_json::from_slice::<Value>(&body) else {
        return;
    };
    arrivals.fetch_add(1, Ordering::SeqCst);
    let model = value
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("model-a");
    if model == "hold-model" && hold_enabled.load(Ordering::SeqCst) {
        let Ok(permit) = hold_gate.acquire().await else {
            return;
        };
        permit.forget();
    }
    if value.get("stream").and_then(Value::as_bool) == Some(true) {
        let events: [&[u8]; 4] = [
            b"data: {\"choices\":[{\"delta\":{\"content\":\"shared-\"}}]}\n\n",
            b"data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\n",
            b"data: {\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":4,\"total_tokens\":14}}\n\n",
            b"data: [DONE]\n\n",
        ];
        let head = b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n";
        if stream.write_all(head).await.is_err() {
            return;
        }
        for (index, event) in events.iter().enumerate() {
            let prefix = format!("{:X}\r\n", event.len());
            if stream.write_all(prefix.as_bytes()).await.is_err()
                || stream.write_all(event).await.is_err()
                || stream.write_all(b"\r\n").await.is_err()
            {
                return;
            }
            if index == 0 && stream_hold_enabled.load(Ordering::SeqCst) {
                let Ok(permit) = stream_gate.acquire().await else {
                    return;
                };
                permit.forget();
            }
        }
        let _ = stream.write_all(b"0\r\n\r\n").await;
    } else {
        let response = json!({
            "id": "chatcmpl-shared",
            "object": "chat.completion",
            "model": model,
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "shared-ok"},
                "finish_reason": "stop"
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 2, "total_tokens": 12}
        })
        .to_string();
        let head = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            response.len()
        );
        if stream.write_all(head.as_bytes()).await.is_ok() {
            let _ = stream.write_all(response.as_bytes()).await;
        }
    }
}

async fn read_provider_request(stream: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    timeout(Duration::from_secs(60), async {
        let mut bytes = Vec::new();
        let header_end = loop {
            if let Some(position) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                break position;
            }
            let mut chunk = [0_u8; 16 * 1024];
            let read = stream.read(&mut chunk).await.ok()?;
            if read == 0 {
                return None;
            }
            bytes.extend_from_slice(&chunk[..read]);
        };
        let head = String::from_utf8_lossy(&bytes[..header_end]);
        let path = head.lines().next()?.split_whitespace().nth(1)?.to_owned();
        let content_length = head
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, value)| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let body_start = header_end + 4;
        while bytes.len() - body_start < content_length {
            let mut chunk = [0_u8; 16 * 1024];
            let read = stream.read(&mut chunk).await.ok()?;
            if read == 0 {
                return None;
            }
            bytes.extend_from_slice(&chunk[..read]);
        }
        Some((
            path,
            bytes[body_start..body_start + content_length].to_vec(),
        ))
    })
    .await
    .ok()?
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn two_nodes_serve_inference_and_sse_over_one_postgres_schema() {
    let Some(mut cluster) = Cluster::new(
        "two_nodes_serve_inference_and_sse_over_one_postgres_schema",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    let ids = cluster.start_nodes().await;
    assert_ne!(ids[0], ids[1], "nodes register distinct identities");

    let first_body = chat_body("model-a", false);
    let first = request(
        cluster.node_addr(0),
        make_inference_request(first_body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("first node inference responds");
    let node_logs = cluster.nodes[0]
        .log_snapshot()
        .into_iter()
        .rev()
        .take(30)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n")
        .replace(&cluster.scoped_url, "[redacted-db-url]")
        .replace(SERVER_KEY, "[redacted-api-key]");
    assert_eq!(
        first.status,
        200,
        "first node serves inference (provider arrivals: {}); response body: {}; redacted node log tail:\n{}",
        cluster.provider.arrivals(),
        first
            .text()
            .replace(&cluster.scoped_url, "[redacted-db-url]")
            .replace(SERVER_KEY, "[redacted-api-key]"),
        node_logs
    );
    assert!(
        first.text().contains("shared-ok"),
        "provider completion reaches first node"
    );
    assert_request_ids(&first);

    let second_body = chat_body("model-a", false);
    let second = request(
        cluster.node_addr(1),
        make_inference_request(second_body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("second node inference responds");
    assert_eq!(second.status, 200, "second node serves inference");
    assert!(
        second.text().contains("shared-ok"),
        "provider completion reaches second node"
    );
    assert_request_ids(&second);

    let stream_body = chat_body("model-a", true);
    let stream = request(
        cluster.node_addr(1),
        make_inference_request(stream_body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("streaming inference responds");
    assert_eq!(stream.status, 200, "second node serves SSE");
    let stream_text = stream.text();
    assert!(
        stream_text.contains("shared-"),
        "first SSE content chunk is present"
    );
    assert!(
        stream_text.contains("\"content\":\"ok\""),
        "second SSE content chunk is present"
    );
    assert!(
        stream_text.contains("data: [DONE]"),
        "SSE terminal event is preserved"
    );
    assert_request_ids(&stream);

    let query = format!(
        "SELECT COUNT(*) FROM {}.requests WHERE status = 'completed' AND request_kind = 'logical'",
        cluster.schema
    );
    let admin = cluster.admin.clone();
    wait_for(
        Duration::from_secs(30),
        "three logical requests complete",
        move || {
            let admin = admin.clone();
            let query = query.clone();
            async move {
                let count = admin
                    .sql_call(move |connection| {
                        connection.query_row(&query, sql::params![], |row| row.get::<_, i64>(0))
                    })
                    .await
                    .ok()?;
                (count >= 3).then_some(())
            }
        },
    )
    .await;
    let node_ids = ids.clone();
    for node_id in &node_ids {
        let query = format!(
            "SELECT COUNT(*) FROM {}.coordination_flush_events
             WHERE node_id = ?1 AND event_kind = 'security_events'
               AND event_key LIKE 'security_events-%'",
            cluster.schema
        );
        let admin = cluster.admin.clone();
        let node_id = node_id.clone();
        wait_for(
            Duration::from_secs(30),
            "node security events flush",
            move || {
                let admin = admin.clone();
                let query = query.clone();
                let node_id = node_id.clone();
                async move {
                    let count = admin
                        .sql_call(move |connection| {
                            connection.query_row(&query, sql::params![node_id], |row| {
                                row.get::<_, i64>(0)
                            })
                        })
                        .await
                        .ok()?;
                    (count > 0).then_some(())
                }
            },
        )
        .await;
    }
    for node in &cluster.nodes {
        let logs = node.log_snapshot().join("\n");
        assert!(
            !logs.contains(&cluster.scoped_url),
            "node logs redact scoped database URL"
        );
        assert!(
            !logs.contains(SERVER_KEY),
            "node logs do not expose the server key"
        );
    }
    assert!(
        node_local_database_files(&cluster, false).is_empty(),
        "multi-mode nodes create no SQLite files"
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn shared_admission_fairness_is_enforced_across_nodes() {
    let Some(mut cluster) = Cluster::new(
        "shared_admission_fairness_is_enforced_across_nodes",
        ConfigOptions {
            per_principal_rate: Some(1),
            ..ConfigOptions::default()
        },
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    cluster.start_nodes().await;
    let admin_token = cluster.bootstrap_admin(0).await;
    let schema = cluster.schema.clone();
    let policy_state_query = format!(
        "SELECT (SELECT revision FROM {schema}.policy_state WHERE singleton = 1),
                (SELECT revision FROM {schema}.routing_policy_state WHERE singleton = 1)"
    );
    let revisions = cluster
        .admin
        .sql_call(move |connection| {
            connection.query_row(&policy_state_query, sql::params![], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
            })
        })
        .await
        .expect("policy revision rows exist in the isolated PostgreSQL schema");
    assert_eq!(revisions, (1, 1));
    let body = chat_body("model-a", false);
    let first = request(
        cluster.node_addr(0),
        make_inference_request(body.as_bytes(), Some(&admin_token)),
    )
    .await
    .expect("admitted request responds");
    assert_eq!(first.status, 200, "first principal request is admitted");
    assert!(
        first.header("x-eggpool-admission-remaining").is_some(),
        "remaining budget is reported"
    );
    assert_eq!(
        first.header("x-eggpool-admission-window-seconds"),
        Some("60")
    );
    let second_body = chat_body("model-a", false);
    let second = request(
        cluster.node_addr(1),
        make_inference_request(second_body.as_bytes(), Some(&admin_token)),
    )
    .await
    .expect("rate-limited request responds");
    assert_eq!(second.status, 429, "second node shares the principal limit");
    assert!(
        second
            .text()
            .contains("\"code\":\"short_window_rate_limited\""),
        "rate limit has the expected code"
    );
    assert_eq!(
        second.header("x-eggpool-admission-scope"),
        Some("principal")
    );
    assert_eq!(
        cluster.provider.arrivals(),
        1,
        "only the admitted request reaches the provider"
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn shared_global_admission_fairness_is_enforced_across_nodes() {
    let Some(mut cluster) = Cluster::new(
        "shared_global_admission_fairness_is_enforced_across_nodes",
        ConfigOptions {
            per_principal_rate: Some(10),
            global_rate: Some(1),
            ..ConfigOptions::default()
        },
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    cluster.start_nodes().await;
    let admin_token = cluster.bootstrap_admin(0).await;
    cluster
        .run_cli(
            0,
            &[
                "users",
                "policy",
                "create",
                "member-global",
                "Member global",
                "allow",
            ],
            None,
        )
        .await;
    cluster
        .run_cli(
            0,
            &[
                "users",
                "add",
                "bob",
                "--password-stdin",
                "--profile-id",
                "member-global",
            ],
            Some(MEMBER_PASSWORD),
        )
        .await;
    let token_output = cluster
        .run_cli(
            0,
            &[
                "users",
                "token",
                "bob",
                "--label",
                "global",
                "--show-secret",
            ],
            None,
        )
        .await;
    let member_token = cli_token(&token_output);
    let body = chat_body("model-a", false);
    let first = request(
        cluster.node_addr(0),
        make_inference_request(body.as_bytes(), Some(&admin_token)),
    )
    .await
    .expect("admitted request responds");
    assert_eq!(first.status, 200, "principal request is admitted");
    let second_body = chat_body("model-a", false);
    let second = request(
        cluster.node_addr(1),
        make_inference_request(second_body.as_bytes(), Some(&member_token)),
    )
    .await
    .expect("globally limited request responds");
    assert_eq!(
        second.status,
        429,
        "second node shares the global limit: {}",
        second.text()
    );
    assert!(
        second
            .text()
            .contains("\"code\":\"short_window_rate_limited\""),
        "rate limit has the expected code"
    );
    assert_eq!(second.header("x-eggpool-admission-scope"), Some("global"));
    assert_eq!(
        cluster.provider.arrivals(),
        1,
        "only the admitted request reaches the provider"
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn shared_public_raw_body_budget_is_enforced_across_nodes() {
    let Some(mut cluster) = Cluster::new(
        "shared_public_raw_body_budget_is_enforced_across_nodes",
        ConfigOptions {
            max_request_body_bytes: Some(41_943_040),
            // The declared-public posture is what activates the code-owned
            // public raw-body budget; its prerequisites require a positive
            // admission rate, which this two-request test never approaches.
            declared_public: true,
            per_principal_rate: Some(600),
            ..ConfigOptions::default()
        },
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    cluster.start_nodes().await;
    cluster.provider.hold();
    let padding = "x".repeat(33 * 1024 * 1024);
    let body: Arc<str> = Arc::from(
        json!({
            "model": "hold-model",
            "messages": [{"role": "user", "content": "hold"}],
            "stream": false,
            "padding": padding
        })
        .to_string(),
    );
    assert!(
        body.len() > 32 * 1024 * 1024,
        "request exceeds the per-principal half budget"
    );
    assert!(
        body.len() < 40 * 1024 * 1024,
        "request remains below the declared body maximum"
    );
    let first_address = cluster.node_addr(0);
    let first_body = Arc::clone(&body);
    let mut first_task = tokio::spawn(async move {
        request(
            first_address,
            make_inference_request(first_body.as_bytes(), Some(SERVER_KEY)),
        )
        .await
    });
    tokio::select! {
        () = provider_arrivals(&cluster.provider, 1) => {}
        result = &mut first_task => {
            let detail = match result {
                Ok(Ok(response)) => format!("status={} body={}", response.status, response.text()),
                Ok(Err(())) => "request transport error".to_owned(),
                Err(error) => format!("join error: {error}"),
            };
            panic!("first raw-body request finished before provider arrival: {detail}");
        }
    }
    let second = request(
        cluster.node_addr(1),
        make_inference_request(body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("second body-budget response arrives");
    assert_eq!(
        second.status, 429,
        "shared body budget refuses the second node"
    );
    assert_eq!(
        second.header("x-eggpool-admission-scope"),
        Some("body_principal")
    );
    assert!(
        second.header("retry-after").is_some(),
        "body-budget response has retry-after"
    );
    assert!(
        second
            .text()
            .contains("Service busy: principal body budget exhausted"),
        "response identifies the principal budget"
    );
    assert_eq!(
        cluster.provider.arrivals(),
        1,
        "refused request never reaches the provider"
    );
    cluster.provider.release_held();
    let first = first_task
        .await
        .expect("first held request task joins")
        .expect("first held request responds");
    assert_eq!(first.status, 200, "held request completes after release");
    assert_eq!(
        cluster.provider.arrivals(),
        1,
        "only the held request reached the provider"
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn shared_hard_quota_reservation_refuses_other_node_and_reclaims() {
    let Some(mut cluster) = Cluster::new(
        "shared_hard_quota_reservation_refuses_other_node_and_reclaims",
        ConfigOptions {
            hard_quota: true,
            ..ConfigOptions::default()
        },
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    cluster.start_nodes().await;
    let account_id = cluster.account_id("account-a").await;
    cluster.seed_completed_requests(account_id, 2_499).await;
    cluster.provider.hold();
    let body = chat_body("hold-model", false);
    let first_address = cluster.node_addr(0);
    let first_task = tokio::spawn(async move {
        request(
            first_address,
            make_inference_request(body.as_bytes(), Some(SERVER_KEY)),
        )
        .await
    });
    provider_arrivals(&cluster.provider, 1).await;
    let first_node_id = cluster.nodes[0]
        .node_id
        .clone()
        .expect("first node id exists");
    let first_node_id_for_poll = first_node_id.clone();
    let admin = cluster.admin.clone();
    let query = format!(
        "SELECT COUNT(*) FROM {}.coordination_capacity_permits p
         JOIN {}.coordination_leases l ON l.lease_kind = 'node' AND l.lease_key = p.node_id
         WHERE p.cap_kind = 'quota_reservation' AND p.node_id = ?1
           AND p.expires_at > EXTRACT(EPOCH FROM clock_timestamp())
           AND l.expires_at > EXTRACT(EPOCH FROM clock_timestamp())",
        cluster.schema, cluster.schema
    );
    wait_for(
        Duration::from_secs(30),
        "held request owns a live quota permit",
        move || {
            let admin = admin.clone();
            let query = query.clone();
            let node_id = first_node_id_for_poll.clone();
            async move {
                let count = admin
                    .sql_call(move |connection| {
                        connection
                            .query_row(&query, sql::params![node_id], |row| row.get::<_, i64>(0))
                    })
                    .await
                    .ok()?;
                (count > 0).then_some(())
            }
        },
    )
    .await;
    let second_body = chat_body("model-a", false);
    let second = request(
        cluster.node_addr(1),
        make_inference_request(second_body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("quota refusal responds");
    assert_eq!(
        second.status, 503,
        "other node cannot exceed the shared hard quota"
    );
    assert!(
        second.text().contains("No eligible account was available"),
        "quota error is reported"
    );
    assert_eq!(
        cluster.provider.arrivals(),
        1,
        "refused request never reaches provider"
    );
    cluster.provider.release_held();
    let first = first_task
        .await
        .expect("held quota request task joins")
        .expect("held quota request responds");
    assert_eq!(first.status, 200, "reserved request completes");
    let completed_query = format!(
        "SELECT COUNT(*) FROM {}.requests WHERE account_id = ?1 AND status = 'completed'",
        cluster.schema
    );
    let admin = cluster.admin.clone();
    let expected_account_id = account_id;
    wait_for(
        Duration::from_secs(30),
        "quota completion count reaches 2500",
        move || {
            let admin = admin.clone();
            let query = completed_query.clone();
            async move {
                let count = admin
                    .sql_call(move |connection| {
                        connection.query_row(&query, sql::params![expected_account_id], |row| {
                            row.get::<_, i64>(0)
                        })
                    })
                    .await
                    .ok()?;
                (count == 2_500).then_some(())
            }
        },
    )
    .await;
    let permit_query = format!(
        "SELECT COUNT(*) FROM {}.coordination_capacity_permits p
         JOIN {}.coordination_leases l ON l.lease_kind = 'node' AND l.lease_key = p.node_id
         WHERE p.cap_kind = 'quota_reservation' AND p.node_id = ?1
           AND p.expires_at > EXTRACT(EPOCH FROM clock_timestamp())
           AND l.expires_at > EXTRACT(EPOCH FROM clock_timestamp())",
        cluster.schema, cluster.schema
    );
    assert_eq!(
        cluster.count_text(permit_query, first_node_id).await,
        0,
        "completed request releases its permit"
    );
    let final_body = chat_body("model-a", false);
    let final_response = request(
        cluster.node_addr(1),
        make_inference_request(final_body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("exhausted quota response arrives");
    assert_eq!(
        final_response.status, 503,
        "hard quota remains exhausted after permit release"
    );
    assert!(
        final_response
            .text()
            .contains("No eligible account was available"),
        "quota error is reported"
    );
    assert_eq!(
        cluster.provider.arrivals(),
        1,
        "exhausted request never reaches provider"
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn shared_capacity_permit_limits_upstream_submissions_across_nodes() {
    let Some(mut cluster) = Cluster::new(
        "shared_capacity_permit_limits_upstream_submissions_across_nodes",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    cluster.start_node(0).await;
    cluster
        .seed_account_capacity_policy("account-a", 1, 0, 0)
        .await;
    cluster.start_node(1).await;
    cluster.provider.hold();
    let held_body = chat_body("hold-model", false);
    let held_address = cluster.node_addr(0);
    let held_task = tokio::spawn(async move {
        request(
            held_address,
            make_inference_request(held_body.as_bytes(), Some(SERVER_KEY)),
        )
        .await
    });
    provider_arrivals(&cluster.provider, 1).await;
    cluster
        .wait_for_capacity_permits("account:account-a", 1)
        .await;
    assert_eq!(
        cluster.capacity_permit_rows("account:account-a").await,
        1,
        "held request owns a single shared capacity permit row"
    );
    let counters = status_capacity(cluster.node_addr(0), "account", "account:account-a")
        .await
        .expect("node 0 status reports the account capacity key");
    assert_eq!(counters.active, 1, "the held request owns one local permit");
    assert_eq!(
        counters.max_observed, 1,
        "the shared permit is not counted a second time in process metrics"
    );
    assert_eq!(counters.queued, 0);
    assert_eq!(counters.overflow_count, 0);

    let refused_body = chat_body("model-a", false);
    let refused = request(
        cluster.node_addr(1),
        make_inference_request(refused_body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("shared-cap refusal responds");
    assert_eq!(
        refused.status, 503,
        "the other node cannot exceed the shared capacity cap"
    );
    assert!(
        refused.text().contains("No eligible account was available"),
        "shared-cap refusal uses the existing no-eligible-account response"
    );
    assert_eq!(
        cluster.provider.arrivals(),
        1,
        "refused request never reaches the provider"
    );
    assert_eq!(
        cluster.active_capacity_permits("account:account-a").await,
        1,
        "refusal releases its local permit and leaves the holder's shared permit"
    );
    assert_eq!(
        cluster.capacity_permit_rows("account:account-a").await,
        1,
        "refusal inserts no shared permit row"
    );
    let refused_counters = status_capacity(cluster.node_addr(1), "account", "account:account-a")
        .await
        .expect("node 1 status reports the account capacity key");
    assert_eq!(
        refused_counters.active, 0,
        "shared-cap refusal releases the node's local capacity lease"
    );
    assert_eq!(refused_counters.queued, 0);

    cluster.provider.release_held();
    let held = held_task
        .await
        .expect("held capacity request task joins")
        .expect("held capacity request responds");
    assert_eq!(held.status, 200, "held request completes after release");
    assert!(held.text().contains("shared-ok"));
    cluster
        .wait_for_capacity_permits("account:account-a", 0)
        .await;
    cluster.wait_for_capacity_rows("account:account-a", 0).await;

    let admitted_body = chat_body("model-a", false);
    let admitted = request(
        cluster.node_addr(1),
        make_inference_request(admitted_body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("released capacity admits the other node");
    assert_eq!(admitted.status, 200, "capacity is admitted after release");
    assert!(admitted.text().contains("shared-ok"));
    assert_eq!(
        cluster.provider.arrivals(),
        2,
        "only the admitted request adds an upstream submission"
    );
    cluster
        .wait_for_capacity_permits("account:account-a", 0)
        .await;
    cluster.wait_for_capacity_rows("account:account-a", 0).await;
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn queued_capacity_request_holds_no_shared_permit_and_expires_without_submission() {
    let Some(mut cluster) = Cluster::new(
        "queued_capacity_request_holds_no_shared_permit_and_expires_without_submission",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(1);
    cluster.start_node(0).await;
    cluster
        .seed_account_capacity_policy("account-a", 2, 1, 2_000)
        .await;
    cluster.provider.hold();
    let held_body = chat_body("hold-model", false);
    let address = cluster.node_addr(0);
    let first_body = held_body.clone();
    let mut first_task = tokio::spawn(async move {
        request(
            address,
            make_inference_request(first_body.as_bytes(), Some(SERVER_KEY)),
        )
        .await
    });
    let second_body = held_body.clone();
    let mut second_task = tokio::spawn(async move {
        request(
            address,
            make_inference_request(second_body.as_bytes(), Some(SERVER_KEY)),
        )
        .await
    });
    {
        let arrivals = provider_arrivals(&cluster.provider, 2);
        tokio::pin!(arrivals);
        let early = tokio::select! {
            () = &mut arrivals => None,
            result = &mut first_task => Some(("first", result)),
            result = &mut second_task => Some(("second", result)),
        };
        if let Some((name, result)) = early {
            let detail = match result {
                Ok(Ok(response)) => format!("status={} body={}", response.status, response.text()),
                Ok(Err(())) => "transport error".to_owned(),
                Err(error) => format!("join error: {error}"),
            };
            let logs = cluster.nodes[0]
                .log_snapshot()
                .into_iter()
                .rev()
                .take(80)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n")
                .replace(&cluster.scoped_url, "[redacted-db-url]")
                .replace(SERVER_KEY, "[redacted-api-key]");
            panic!(
                "{name} request settled before two provider arrivals: {detail}; node log tail:\n{logs}"
            );
        }
    }
    cluster
        .wait_for_capacity_permits("account:account-a", 2)
        .await;
    let queued_body = chat_body("hold-model", false);
    let mut queued_task = tokio::spawn(async move {
        request(
            address,
            make_inference_request(queued_body.as_bytes(), Some(SERVER_KEY)),
        )
        .await
    });
    let mut last_counters = None;
    let queued = timeout(Duration::from_secs(30), async {
        loop {
            if let Some(counters) = status_capacity(address, "account", "account:account-a").await {
                if counters.queued == 1 {
                    return counters;
                }
                last_counters = Some(counters);
            }
            tokio::select! {
                () = sleep(WAIT_INTERVAL) => {}
                result = &mut queued_task => {
                    let detail = match result {
                        Ok(Ok(response)) => format!("status={} body={}", response.status, response.text()),
                        Ok(Err(())) => "transport error".to_owned(),
                        Err(error) => format!("join error: {error}"),
                    };
                    let logs = cluster.nodes[0]
                        .log_snapshot()
                        .into_iter()
                        .rev()
                        .take(80)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect::<Vec<_>>()
                        .join("\n")
                        .replace(&cluster.scoped_url, "[redacted-db-url]")
                        .replace(SERVER_KEY, "[redacted-api-key]");
                    panic!("the queued request settled before the queue was observed: {detail}; last status capacity: {last_counters:?}; node log tail:\n{logs}");
                }
            }
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!("the local capacity queue admits one waiter; last status capacity: {last_counters:?}")
    });
    assert_eq!(queued.active, 2, "the two admitted requests remain active");
    assert_eq!(
        queued.queued, 1,
        "the third request waits in the local queue"
    );
    assert_eq!(
        cluster.provider.arrivals(),
        2,
        "a locally queued request submits nothing upstream"
    );
    assert_eq!(
        cluster.active_capacity_permits("account:account-a").await,
        2,
        "a queued request holds no shared capacity permit"
    );
    assert_eq!(
        cluster.capacity_permit_rows("account:account-a").await,
        2,
        "a queued request creates no shared permit row"
    );

    let expired = timeout(Duration::from_secs(30), queued_task)
        .await
        .expect("the queued request settles within its bounded wait")
        .expect("the queued request task joins")
        .expect("the expired queue wait responds");
    assert_eq!(
        expired.status, 503,
        "an expired wait follows the existing capacity refusal"
    );
    assert!(
        expired.text().contains("No eligible account was available"),
        "the expired waiter reports no eligible account"
    );
    assert_eq!(
        cluster.provider.arrivals(),
        2,
        "the expired waiter never reaches the provider"
    );
    assert_eq!(
        cluster.active_capacity_permits("account:account-a").await,
        2,
        "the held requests still own their shared permits"
    );
    assert_eq!(cluster.capacity_permit_rows("account:account-a").await, 2);
    let after_expiry = status_capacity(address, "account", "account:account-a")
        .await
        .expect("status remains available");
    assert_eq!(after_expiry.queued, 0, "the expired waiter left the queue");
    assert_eq!(after_expiry.active, 2, "the held requests remain active");

    cluster.provider.release_held();
    for task in [first_task, second_task] {
        let response = task
            .await
            .expect("held capacity request task joins")
            .expect("held capacity request responds");
        assert_eq!(response.status, 200, "held request completes");
    }
    cluster
        .wait_for_capacity_permits("account:account-a", 0)
        .await;
    cluster.wait_for_capacity_rows("account:account-a", 0).await;
    assert_eq!(
        cluster.provider.arrivals(),
        2,
        "no expired waiter adds a late submission"
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn cancelled_stream_releases_its_shared_capacity_permit() {
    let Some(mut cluster) = Cluster::new(
        "cancelled_stream_releases_its_shared_capacity_permit",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(1);
    cluster.start_node(0).await;
    cluster
        .seed_account_capacity_policy("account-a", 1, 0, 0)
        .await;
    cluster.provider.hold_stream_body();
    let body = chat_body("model-a", true);
    let address = cluster.node_addr(0);
    let mut stream = TcpStream::connect(address)
        .await
        .expect("stream client connects");
    let head = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Type: application/json\r\nAuthorization: Bearer {SERVER_KEY}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .await
        .expect("stream request head writes");
    stream
        .write_all(body.as_bytes())
        .await
        .expect("stream request body writes");
    let response_head = timeout(Duration::from_secs(30), async {
        let mut bytes = Vec::new();
        loop {
            if let Some(position) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                return String::from_utf8_lossy(&bytes[..position]).into_owned();
            }
            let mut chunk = [0_u8; 1024];
            let read = stream.read(&mut chunk).await.expect("stream response read");
            assert!(read > 0, "server closes before response headers");
            bytes.extend_from_slice(&chunk[..read]);
        }
    })
    .await
    .expect("stream response headers arrive");
    assert!(
        response_head.starts_with("HTTP/1.1 200"),
        "streaming request is admitted: {response_head}"
    );
    provider_arrivals(&cluster.provider, 1).await;
    cluster
        .wait_for_capacity_permits("account:account-a", 1)
        .await;
    drop(stream);
    cluster
        .wait_for_capacity_permits("account:account-a", 0)
        .await;
    assert_eq!(
        cluster.provider.arrivals(),
        1,
        "cancelled stream makes a single upstream submission"
    );
    assert_eq!(
        cluster.capacity_permit_rows("account:account-a").await,
        0,
        "client disconnect releases the shared permit row while the provider stream is held"
    );
    cluster.provider.release_stream_body();
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn held_request_renews_its_shared_capacity_permit() {
    let Some(mut cluster) = Cluster::new(
        "held_request_renews_its_shared_capacity_permit",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(1);
    let node_id = cluster.start_node(0).await;
    cluster
        .seed_account_capacity_policy("account-a", 1, 0, 0)
        .await;
    cluster.provider.hold();
    let held_body = chat_body("hold-model", false);
    let held_address = cluster.node_addr(0);
    let held_task = tokio::spawn(async move {
        request(
            held_address,
            make_inference_request(held_body.as_bytes(), Some(SERVER_KEY)),
        )
        .await
    });
    provider_arrivals(&cluster.provider, 1).await;
    cluster
        .wait_for_capacity_permits("account:account-a", 1)
        .await;
    let initial_expiry = cluster
        .capacity_permit_expiry("account:account-a", &node_id)
        .await;
    assert!(
        initial_expiry > current_epoch_seconds(),
        "the shared permit starts with a database-time expiry"
    );
    let renewed_expiry = cluster
        .wait_for_capacity_expiry_after("account:account-a", &node_id, initial_expiry + 0.5)
        .await;
    assert!(
        renewed_expiry > initial_expiry + 0.5,
        "the held request's shared permit expiry advances"
    );
    assert_eq!(
        cluster.capacity_permit_rows("account:account-a").await,
        1,
        "renewal extends the existing permit without inserting another row"
    );
    assert_eq!(
        cluster.active_capacity_permits("account:account-a").await,
        1,
        "the renewed permit remains the holder's only active permit"
    );
    cluster.provider.release_held();
    let held = held_task
        .await
        .expect("held capacity request task joins")
        .expect("held capacity request responds");
    assert_eq!(held.status, 200);
    cluster
        .wait_for_capacity_permits("account:account-a", 0)
        .await;
    cluster.wait_for_capacity_rows("account:account-a", 0).await;
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn killed_node_stops_counting_after_lease_expiry_and_survivor_admits() {
    let Some(mut cluster) = Cluster::new(
        "killed_node_stops_counting_after_lease_expiry_and_survivor_admits",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    let holder_node_id = cluster.start_node(0).await;
    cluster
        .seed_account_capacity_policy("account-a", 1, 0, 0)
        .await;
    cluster.start_node(1).await;
    cluster.provider.hold();
    let held_body = chat_body("hold-model", false);
    let held_address = cluster.node_addr(0);
    let held_task = tokio::spawn(async move {
        request(
            held_address,
            make_inference_request(held_body.as_bytes(), Some(SERVER_KEY)),
        )
        .await
    });
    provider_arrivals(&cluster.provider, 1).await;
    cluster
        .wait_for_capacity_permits("account:account-a", 1)
        .await;

    cluster.nodes[0].kill().await;
    cluster.provider.release_held();
    let _ = timeout(Duration::from_secs(10), held_task).await;

    let refused_body = chat_body("model-a", false);
    let refused = request(
        cluster.node_addr(1),
        make_inference_request(refused_body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("refusal while the dead node's lease is live responds");
    assert_eq!(
        refused.status, 503,
        "the dead node's lease-backed permit still counts before its lease expires"
    );
    assert!(
        refused.text().contains("No eligible account was available"),
        "the pre-expiry refusal uses the existing capacity response"
    );
    assert_eq!(
        cluster.provider.arrivals(),
        1,
        "the pre-expiry refusal submits nothing upstream"
    );

    let lease_query = format!(
        "SELECT COUNT(*) FROM {}.coordination_leases
         WHERE lease_kind = 'node' AND lease_key = ?1
           AND expires_at <= EXTRACT(EPOCH FROM clock_timestamp())",
        cluster.schema
    );
    let admin = cluster.admin.clone();
    let dead_id = holder_node_id.clone();
    wait_for(
        Duration::from_secs(50),
        "killed node lease expires",
        move || {
            let admin = admin.clone();
            let query = lease_query.clone();
            let node_id = dead_id.clone();
            async move {
                let count = admin
                    .sql_call(move |connection| {
                        connection
                            .query_row(&query, sql::params![node_id], |row| row.get::<_, i64>(0))
                    })
                    .await
                    .ok()?;
                (count > 0).then_some(())
            }
        },
    )
    .await;
    assert_eq!(
        cluster.active_capacity_permits("account:account-a").await,
        0,
        "an expired node lease excludes its permit from active usage"
    );

    let admitted_body = chat_body("model-a", false);
    let admitted = request(
        cluster.node_addr(1),
        make_inference_request(admitted_body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("survivor admits after the dead node lease expires");
    assert_eq!(
        admitted.status, 200,
        "the survivor replaces the dead node's permit"
    );
    assert!(admitted.text().contains("shared-ok"));
    assert_eq!(
        cluster.provider.arrivals(),
        2,
        "the survivor submits exactly one upstream request"
    );
    cluster
        .wait_for_capacity_permits("account:account-a", 0)
        .await;
    cluster.wait_for_capacity_rows("account:account-a", 0).await;
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn shared_capacity_fails_closed_during_database_outage() {
    let Some(mut cluster) = Cluster::new(
        "shared_capacity_fails_closed_during_database_outage",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(1);
    let mut relay = PgRelay::start(&cluster.base_url).await;
    let relay_url = relay.node_url(&cluster.base_url, &cluster.schema);
    cluster.start_node_with_url(0, relay_url).await;
    cluster
        .seed_account_capacity_policy("account-a", 1, 0, 0)
        .await;
    let body = chat_body("model-a", false);
    let first = request(
        cluster.node_addr(0),
        make_inference_request(body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("pre-outage inference responds");
    assert_eq!(first.status, 200, "node serves before database outage");
    assert!(first.text().contains("shared-ok"));
    cluster
        .wait_for_capacity_permits("account:account-a", 0)
        .await;
    assert_eq!(cluster.capacity_permit_rows("account:account-a").await, 0);
    let initial_arrivals = cluster.provider.arrivals();

    relay.cut();
    let outage = request(
        cluster.node_addr(0),
        make_inference_request(body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("fail-closed outage response arrives");
    assert!(
        matches!(outage.status, 500 | 503),
        "shared capacity database outage maps to a server error"
    );
    let outage_text = outage.text();
    assert!(
        outage_text.contains("Authentication service unavailable.")
            || outage_text.contains("Coordination service unavailable")
            || outage_text.contains("Routing policy is unavailable"),
        "outage response uses an existing fail-closed message: {outage_text}"
    );
    assert!(
        !outage_text.contains("postgres://") && !outage_text.contains("tokio-postgres"),
        "outage response discloses no database detail"
    );
    assert_eq!(
        cluster.provider.arrivals(),
        initial_arrivals,
        "database outage submits nothing upstream"
    );
    assert!(
        node_local_database_files(&cluster, true).is_empty(),
        "multi-mode outage creates no local database fallback"
    );
    assert_eq!(
        cluster.active_capacity_permits("account:account-a").await,
        0,
        "no permit is held during the outage"
    );

    relay.restore();
    let address = cluster.node_addr(0);
    let recovered = wait_for(
        Duration::from_secs(15),
        "node recovers admission after PostgreSQL returns",
        move || {
            let body = chat_body("model-a", false);
            async move {
                let response = request(
                    address,
                    HttpRequest {
                        timeout: Some(Duration::from_secs(5)),
                        ..make_inference_request(body.as_bytes(), Some(SERVER_KEY))
                    },
                )
                .await
                .ok()?;
                (response.status == 200).then_some(response)
            }
        },
    )
    .await;
    assert!(recovered.text().contains("shared-ok"));
    assert_eq!(
        cluster.provider.arrivals(),
        initial_arrivals + 1,
        "only a successful post-recovery request is forwarded"
    );
    cluster
        .wait_for_capacity_permits("account:account-a", 0)
        .await;
    relay.stop().await;
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn shared_member_token_rate_is_enforced_across_nodes() {
    let Some(mut cluster) = Cluster::new(
        "shared_member_token_rate_is_enforced_across_nodes",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    cluster.start_nodes().await;
    cluster.bootstrap_admin(0).await;
    cluster
        .run_cli(
            0,
            &[
                "users",
                "policy",
                "create",
                "member-rate",
                "Member rate",
                "allow",
            ],
            None,
        )
        .await;
    let account_body = chat_body("hold-model", false);
    let request_body = json!({
        "model": "hold-model",
        "messages": [{"role": "user", "content": "budget"}],
        "stream": false,
        "max_tokens": 40
    })
    .to_string();
    let parsed_request: Value = serde_json::from_str(&request_body).expect("request body parses");
    let reservation_tokens =
        eggpool::request::limits::estimate_reservation_tokens(request_body.as_bytes());
    let context_tokens = eggpool::request::limits::estimate_context_input_tokens(
        request_body.as_bytes(),
        &parsed_request,
        0,
    );
    // Admission's input bound is the largest of the raw byte length and the
    // conservative token estimates (both floored at 1,000 tokens), and the
    // request's explicit output cap is 40, so this is the shared bucket's
    // worst-case charge for one request.
    let input_bound = (request_body.len() as u64)
        .max(reservation_tokens)
        .max(context_tokens);
    let proof = i64::try_from(input_bound).expect("input bound fits") + 40;
    // The bucket capacity is the profile ceiling and refills at that
    // ceiling per second. Setting it to exactly one request's worst-case
    // charge makes a second identical request wait the full one-second
    // refill window, the longest window the limiter's contract allows.
    let profile_limit = proof;
    let query = format!(
        "UPDATE {}.policy_profiles SET max_tokens_per_second = ?1 WHERE id = 'member-rate'",
        cluster.schema
    );
    // The update fires a trigger whose function references `policy_state`
    // unqualified, so the admin connection resolves it through the
    // session's search_path, not the schema-qualified table name.
    let search_path = format!("SET search_path TO {}, public", cluster.schema);
    cluster
        .admin
        .sql_call(move |connection| {
            connection.execute_batch(&search_path)?;
            connection.execute(&query, sql::params![profile_limit])
        })
        .await
        .expect("member policy rate is set");
    cluster
        .run_cli(
            0,
            &[
                "users",
                "add",
                "alice",
                "--password-stdin",
                "--profile-id",
                "member-rate",
            ],
            Some(MEMBER_PASSWORD),
        )
        .await;
    let token_output = cluster
        .run_cli(
            0,
            &[
                "users",
                "token",
                "alice",
                "--label",
                "rate",
                "--show-secret",
            ],
            None,
        )
        .await;
    let member_token = cli_token(&token_output);
    // A request declaring more output tokens than the whole ceiling can
    // never be admitted, even against a full bucket. Sending one to each
    // node warms the member's policy snapshot and database pools there, so
    // the second node's measured admission does not spend the one-second
    // refill window on cold reads.
    let oversized_body = json!({
        "model": "hold-model",
        "messages": [{"role": "user", "content": "budget"}],
        "stream": false,
        "max_tokens": 20_000
    })
    .to_string();
    for index in 0..2 {
        let warm = request(
            cluster.node_addr(index),
            make_inference_request(oversized_body.as_bytes(), Some(&member_token)),
        )
        .await
        .expect("oversized member request responds");
        assert_eq!(
            warm.status, 429,
            "a request over the whole ceiling is refused even on a full bucket"
        );
    }
    cluster.provider.hold();
    let first_address = cluster.node_addr(0);
    let first_token = member_token.clone();
    let first_body = request_body.clone();
    let first_task = tokio::spawn(async move {
        request(
            first_address,
            make_inference_request(first_body.as_bytes(), Some(&first_token)),
        )
        .await
    });
    provider_arrivals(&cluster.provider, 1).await;
    let second = request(
        cluster.node_addr(1),
        make_inference_request(request_body.as_bytes(), Some(&member_token)),
    )
    .await
    .expect("second user-budget response arrives");
    assert_eq!(
        second.status, 429,
        "second node shares the member token budget"
    );
    assert!(
        second.text().contains("User budget limit reached"),
        "member budget refusal is explicit"
    );
    assert!(
        second.text().contains("budget_exceeded"),
        "member token-rate refusal carries the budget_exceeded code"
    );
    cluster.provider.release_held();
    let first = first_task
        .await
        .expect("first member request task joins")
        .expect("first member request responds");
    assert_eq!(first.status, 200, "first member request completes");
    assert_eq!(
        cluster.provider.arrivals(),
        1,
        "only one member request reaches provider"
    );
    let _ = account_body;
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn shared_login_failure_throttle_refuses_other_node() {
    let Some(mut cluster) = Cluster::new(
        "shared_login_failure_throttle_refuses_other_node",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    cluster.start_nodes().await;
    cluster.bootstrap_admin(0).await;
    let address = cluster.node_addr(0);
    let origin = same_origin(address);
    let referer = format!("{origin}/login");
    for _ in 0..10 {
        let body = form(&[("username", "admin"), ("password", "incorrect-password")]);
        let response = request(
            address,
            HttpRequest {
                origin: Some(&origin),
                referer: Some(&referer),
                ..HttpRequest::form("/login", body.as_bytes())
            },
        )
        .await
        .expect("failed login response arrives");
        assert_eq!(
            response.status, 401,
            "first ten incorrect passwords are checked"
        );
        assert!(
            response.text().contains("Invalid username or password."),
            "failure is neutral"
        );
    }
    let address = cluster.node_addr(1);
    let origin = same_origin(address);
    let referer = format!("{origin}/login");
    let body = form(&[("username", "admin"), ("password", ADMIN_PASSWORD)]);
    let response = request(
        address,
        HttpRequest {
            origin: Some(&origin),
            referer: Some(&referer),
            ..HttpRequest::form("/login", body.as_bytes())
        },
    )
    .await
    .expect("cross-node throttled login responds");
    assert_eq!(
        response.status, 429,
        "shared account throttle refuses the correct password"
    );
    assert!(
        response.text().contains("Sign-in failed. Try again later."),
        "throttle response is neutral"
    );
    assert!(
        response.set_cookie("eggpool_session").is_none(),
        "throttled sign-in creates no session"
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn cross_node_browser_session_and_admin_csrf() {
    let Some(mut cluster) = Cluster::new(
        "cross_node_browser_session_and_admin_csrf",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    cluster.start_nodes().await;
    cluster.bootstrap_admin(0).await;
    let address_a = cluster.node_addr(0);
    let origin_a = same_origin(address_a);
    let login_body = form(&[("username", "admin"), ("password", ADMIN_PASSWORD)]);
    let login = request(
        address_a,
        HttpRequest {
            origin: Some(&origin_a),
            referer: Some(&format!("{origin_a}/login")),
            ..HttpRequest::form("/login", login_body.as_bytes())
        },
    )
    .await
    .expect("administrator login responds");
    assert_eq!(login.status, 303, "administrator signs in on node A");
    let (session, csrf) = both_session_cookies(&login);
    let cookies = cookie_pair(&session, &csrf);
    let address_b = cluster.node_addr(1);
    let account = request(
        address_b,
        HttpRequest {
            cookie: Some(&cookies),
            ..HttpRequest::get("/account")
        },
    )
    .await
    .expect("cross-node account page responds");
    assert_eq!(account.status, 200, "session authenticates on node B");
    let account_text = account.text();
    assert!(
        account_text.contains("Change password"),
        "account page contains member controls"
    );
    assert_eq!(
        hidden_csrf(&account_text),
        csrf,
        "hidden CSRF value matches the cookie"
    );

    let origin_b = same_origin(address_b);
    let token_body = form(&[("label", "cross-node"), ("csrf", &csrf)]);
    let created = request(
        address_b,
        HttpRequest {
            cookie: Some(&cookies),
            origin: Some(&origin_b),
            referer: Some(&format!("{origin_b}/account")),
            ..HttpRequest::form("/account/tokens", token_body.as_bytes())
        },
    )
    .await
    .expect("cross-node credential creation responds");
    assert_eq!(
        created.status, 200,
        "valid session and CSRF create a credential"
    );
    let created_text = created.text();
    assert!(
        created_text.contains("Save this credential now"),
        "one-time credential is shown"
    );
    assert!(
        created_text.contains("epk1_"),
        "issued credential has the expected format"
    );
    assert!(
        !created_text.contains(&session),
        "response does not echo the session token"
    );
    assert!(
        !created_text.contains(ADMIN_PASSWORD),
        "response does not echo the password"
    );

    let invalid_body = form(&[("label", "csrf-rejected"), ("csrf", "wrong")]);
    let rejected = request(
        address_b,
        HttpRequest {
            cookie: Some(&cookies),
            origin: Some(&origin_b),
            referer: Some(&format!("{origin_b}/account")),
            ..HttpRequest::form("/account/tokens", invalid_body.as_bytes())
        },
    )
    .await
    .expect("invalid CSRF response arrives");
    assert_eq!(rejected.status, 403, "invalid CSRF is refused");
    assert!(
        rejected.text().contains("Invalid request token."),
        "invalid CSRF has the stable response"
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn shared_registration_throttle_refuses_other_node() {
    let Some(mut cluster) = Cluster::new(
        "shared_registration_throttle_refuses_other_node",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    cluster.start_nodes().await;
    let address_a = cluster.node_addr(0);
    let page = request(address_a, HttpRequest::get("/site/register"))
        .await
        .expect("registration page responds");
    assert_eq!(page.status, 200, "registration page is public");
    let csrf = hidden_csrf(&page.text());
    let public_cookie = page
        .set_cookie("eggpool_public_csrf")
        .expect("registration page sets the double-submit cookie");
    let origin_a = same_origin(address_a);
    let referer_a = format!("{origin_a}/site/register");
    for index in 0..5 {
        let username = format!("reguser{index}");
        let email = format!("reg{index}@example.test");
        let body = form(&[
            ("username", &username),
            ("email", &email),
            ("password", "multi-node-registration-password-0001"),
            ("csrf", &csrf),
        ]);
        let response = request(
            address_a,
            HttpRequest {
                cookie: Some(&format!("eggpool_public_csrf={public_cookie}")),
                origin: Some(&origin_a),
                referer: Some(&referer_a),
                ..HttpRequest::form("/site/register", body.as_bytes())
            },
        )
        .await
        .expect("registration submit responds");
        assert_eq!(
            response.status, 303,
            "first five peer registrations are admitted"
        );
        assert_eq!(
            response.header("location"),
            Some("/login"),
            "successful registration redirects to sign-in"
        );
    }
    let address_b = cluster.node_addr(1);
    let page = request(address_b, HttpRequest::get("/site/register"))
        .await
        .expect("second node registration page responds");
    let csrf = hidden_csrf(&page.text());
    let public_cookie = page
        .set_cookie("eggpool_public_csrf")
        .expect("second node sets a fresh double-submit cookie");
    let origin_b = same_origin(address_b);
    let referer_b = format!("{origin_b}/site/register");
    let body = form(&[
        ("username", "reguser5"),
        ("email", "reg5@example.test"),
        ("password", "multi-node-registration-password-0001"),
        ("csrf", &csrf),
    ]);
    let rejected = request(
        address_b,
        HttpRequest {
            cookie: Some(&format!("eggpool_public_csrf={public_cookie}")),
            origin: Some(&origin_b),
            referer: Some(&referer_b),
            ..HttpRequest::form("/site/register", body.as_bytes())
        },
    )
    .await
    .expect("cross-node throttle response arrives");
    assert_eq!(
        rejected.status, 429,
        "sixth registration is refused across nodes"
    );
    assert_eq!(rejected.header("retry-after"), Some("900"));
    assert!(
        rejected
            .text()
            .contains("Too many attempts from this address."),
        "throttle message is stable"
    );
    assert_eq!(
        cluster
            .count_text(
                format!(
                    "SELECT COUNT(*) FROM {}.users WHERE username = ?1",
                    cluster.schema
                ),
                "reguser5".into(),
            )
            .await,
        0,
        "throttled user is not inserted"
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn db_outage_fails_closed_and_recovers_without_sqlite_fallback() {
    let Some(mut cluster) = Cluster::new(
        "db_outage_fails_closed_and_recovers_without_sqlite_fallback",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(1);
    let mut relay = PgRelay::start(&cluster.base_url).await;
    let relay_url = relay.node_url(&cluster.base_url, &cluster.schema);
    cluster.start_node_with_url(0, relay_url).await;
    let body = chat_body("model-a", false);
    let first = request(
        cluster.node_addr(0),
        make_inference_request(body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("pre-outage inference responds");
    assert_eq!(first.status, 200, "node serves before database outage");
    assert!(
        first.text().contains("shared-ok"),
        "provider response reaches caller"
    );
    let initial_arrivals = cluster.provider.arrivals();

    relay.cut();
    let body = chat_body("model-a", false);
    let outage = request(
        cluster.node_addr(0),
        make_inference_request(body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("fail-closed outage response arrives");
    assert!(
        matches!(outage.status, 500 | 503),
        "database outage maps to a server error"
    );
    let outage_text = outage.text();
    assert!(
        outage_text.contains("Authentication service unavailable.")
            || outage_text.contains("Coordination service unavailable"),
        "outage response uses the fixed fail-closed message"
    );
    assert!(
        !outage_text.contains("postgres://"),
        "response does not disclose the database URL"
    );
    assert!(
        !outage_text.contains("tokio-postgres"),
        "response does not disclose driver detail"
    );
    assert_eq!(
        cluster.provider.arrivals(),
        initial_arrivals,
        "database refusal is not forwarded to provider"
    );
    assert!(
        node_local_database_files(&cluster, true).is_empty(),
        "multi-mode outage creates no local database fallback"
    );

    relay.restore();
    let address = cluster.node_addr(0);
    let recovered = wait_for(
        Duration::from_secs(15),
        "node recovers inference after PostgreSQL returns",
        move || {
            let body = chat_body("model-a", false);
            async move {
                let response = request(
                    address,
                    HttpRequest {
                        timeout: Some(Duration::from_secs(5)),
                        ..make_inference_request(body.as_bytes(), Some(SERVER_KEY))
                    },
                )
                .await
                .ok()?;
                (response.status == 200).then_some(response)
            }
        },
    )
    .await;
    assert!(
        recovered.text().contains("shared-ok"),
        "recovered request reaches provider"
    );
    assert_eq!(
        cluster.provider.arrivals(),
        initial_arrivals + 1,
        "only a successful post-recovery request is forwarded"
    );
    relay.stop().await;
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn leader_lease_loss_during_callback_fences_the_stale_effect() {
    let Some(mut cluster) = Cluster::new(
        "leader_lease_loss_during_callback_fences_the_stale_effect",
        ConfigOptions {
            catalog_refresh_interval_s: Some(1),
            ..ConfigOptions::default()
        },
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    cluster.provider.hold_first_catalog();
    cluster.provider.hold_second_catalog();

    let node_a_id = cluster.start_node(0).await;
    let node_a_lease = wait_for(
        Duration::from_secs(30),
        "node A catalog callback reaches the held provider response under a live epoch",
        || async {
            let lease = cluster.lease("leader", "catalog_refresh").await;
            (cluster.provider.catalog_arrivals() >= 1
                && lease.holder_id == node_a_id
                && lease.expires_at > current_epoch_seconds())
            .then_some(lease)
        },
    )
    .await;
    assert!(
        node_a_lease.fencing_epoch > 0,
        "node A callback has a leader epoch"
    );
    let ttl_query = format!(
        "SELECT CAST(COUNT(*) AS BIGINT) FROM {}.coordination_leases
         WHERE lease_kind = 'leader' AND lease_key = 'catalog_refresh'
           AND holder_id = ?1 AND fencing_epoch = ?2
           AND expires_at - updated_at BETWEEN 59.0 AND 61.0",
        cluster.schema
    );
    let lease_holder = node_a_id.clone();
    let lease_epoch = node_a_lease.fencing_epoch;
    let ttl_rows = cluster
        .admin
        .sql_call(move |connection| {
            connection.query_row(&ttl_query, sql::params![lease_holder, lease_epoch], |row| {
                row.get::<_, i64>(0)
            })
        })
        .await
        .expect("production leader lease TTL is readable");
    assert_eq!(
        ttl_rows, 1,
        "the multi-instance leader lease uses the code-owned 60-second TTL"
    );

    let node_b_id = cluster.start_node(1).await;
    assert_ne!(
        node_a_id, node_b_id,
        "two processes register distinct identities"
    );
    let expire_query = format!(
        "UPDATE {}.coordination_leases
         SET expires_at = EXTRACT(EPOCH FROM clock_timestamp()) - 1
         WHERE lease_kind = 'leader' AND lease_key = 'catalog_refresh'
           AND holder_id = ?1 AND fencing_epoch = ?2",
        cluster.schema
    );
    let expired_holder = node_a_id.clone();
    let expired_epoch = node_a_lease.fencing_epoch;
    let changed = cluster
        .admin
        .sql_call(move |connection| {
            connection.execute(&expire_query, sql::params![expired_holder, expired_epoch])
        })
        .await
        .expect("node A catalog lease is expired using database time");
    assert_eq!(changed, 1, "the held callback's exact lease row is expired");

    let node_b_lease = wait_for(
        Duration::from_secs(30),
        "node B acquires a higher catalog epoch and reaches the provider",
        || async {
            let lease = cluster.lease("leader", "catalog_refresh").await;
            (lease.holder_id == node_b_id
                && lease.fencing_epoch > node_a_lease.fencing_epoch
                && lease.expires_at > current_epoch_seconds()
                && cluster.provider.catalog_arrivals() >= 2)
                .then_some(lease)
        },
    )
    .await;
    assert!(
        node_b_lease.fencing_epoch > node_a_lease.fencing_epoch,
        "node B owns the next fencing epoch"
    );

    // Node B is held inside its catalog callback with the higher epoch, so the
    // leader row is observable until the response is released below.
    cluster.provider.release_second_catalog();
    let fresh_model_query = format!(
        "SELECT COUNT(*) FROM {}.models WHERE model_id = ?1",
        cluster.schema
    );
    let database = cluster.admin.clone();
    let query = fresh_model_query.clone();
    wait_for(
        Duration::from_secs(30),
        "node B commits its model while node A is still held at provider I/O",
        move || {
            let database = database.clone();
            let query = query.clone();
            async move {
                let count = database
                    .sql_call(move |connection| {
                        connection.query_row(&query, sql::params!["current-model"], |row| {
                            row.get::<_, i64>(0)
                        })
                    })
                    .await
                    .ok()?;
                (count == 1).then_some(())
            }
        },
    )
    .await;
    assert_eq!(
        cluster
            .count_text(fresh_model_query.clone(), "stale-model".to_owned())
            .await,
        0,
        "the stale callback has not written before it leaves provider I/O"
    );
    assert_eq!(
        cluster
            .count_text(fresh_model_query.clone(), "current-model".to_owned())
            .await,
        1,
        "node B's fenced catalog effect commits exactly once while node A is held"
    );

    // The first catalog response belongs to node A. Resuming it exercises the
    // actual global callback's stale transactional write, not a post-callback
    // lease check or an artificial lease mutation inside the provider handler.
    cluster.provider.release_first_catalog();
    let node_a_address = cluster.node_addr(0);
    wait_for(
        Duration::from_secs(30),
        "node A callback finishes with the stale effect fenced out",
        move || async move {
            let mut status_request = HttpRequest::get("/api/stats/runtime");
            status_request.bearer = Some(SERVER_KEY);
            let response = request(node_a_address, status_request).await.ok()?;
            if response.status != 200 {
                return None;
            }
            let value = serde_json::from_slice::<Value>(&response.body).ok()?;
            let tasks = value.get("background_tasks")?.as_array()?;
            let task = tasks
                .iter()
                .find(|task| task.get("name").and_then(Value::as_str) == Some("catalog_refresh"))?;
            let finished = task.get("in_tick").and_then(Value::as_bool) == Some(false);
            let outcome = task.get("last_outcome").and_then(Value::as_str);
            let ticks = task
                .get("tick_count")
                .and_then(Value::as_u64)
                .unwrap_or_default();
            (finished && outcome == Some("error") && ticks > 0).then_some(())
        },
    )
    .await;
    assert_eq!(
        cluster
            .count_text(fresh_model_query.clone(), "stale-model".to_owned())
            .await,
        0,
        "node A's stale catalog row is absent after its callback completes"
    );
    assert_eq!(
        cluster
            .count_text(fresh_model_query, "current-model".to_owned())
            .await,
        1,
        "node B's durable model row remains singular after stale completion"
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn node_kill_expires_node_lease_reclaims_quota_and_fails_over_leader() {
    let Some(mut cluster) = Cluster::new(
        "node_kill_expires_node_lease_reclaims_quota_and_fails_over_leader",
        ConfigOptions {
            hard_quota: true,
            ..ConfigOptions::default()
        },
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    let ids = cluster.start_nodes().await;
    let leader = wait_for(
        Duration::from_secs(30),
        "retention cleanup leader is elected",
        || async {
            let lease = cluster.lease("leader", "retention_cleanup").await;
            let alive = ids.iter().any(|id| id == &lease.holder_id)
                && lease.expires_at > current_epoch_seconds();
            alive.then_some(lease)
        },
    )
    .await;
    let leader_index = ids
        .iter()
        .position(|id| id == &leader.holder_id)
        .expect("leader belongs to one running node");
    let survivor_index = 1 - leader_index;
    let survivor_id = ids[survivor_index].clone();
    let account_id = cluster.account_id("account-a").await;
    cluster.seed_completed_requests(account_id, 2_499).await;
    cluster.provider.hold();
    let hold_body = chat_body("hold-model", false);
    let leader_address = cluster.node_addr(leader_index);
    let hold_task = tokio::spawn(async move {
        request(
            leader_address,
            make_inference_request(hold_body.as_bytes(), Some(SERVER_KEY)),
        )
        .await
    });
    provider_arrivals(&cluster.provider, 1).await;
    let leader_id = ids[leader_index].clone();
    let admin = cluster.admin.clone();
    let permit_query = format!(
        "SELECT COUNT(*) FROM {}.coordination_capacity_permits p
         JOIN {}.coordination_leases l ON l.lease_kind = 'node' AND l.lease_key = p.node_id
         WHERE p.cap_kind = 'quota_reservation' AND p.node_id = ?1
           AND p.expires_at > EXTRACT(EPOCH FROM clock_timestamp())
           AND l.expires_at > EXTRACT(EPOCH FROM clock_timestamp())",
        cluster.schema, cluster.schema
    );
    let leader_id_for_poll = leader_id.clone();
    wait_for(
        Duration::from_secs(30),
        "leader request holds a live quota permit",
        move || {
            let admin = admin.clone();
            let query = permit_query.clone();
            let node_id = leader_id_for_poll.clone();
            async move {
                let count = admin
                    .sql_call(move |connection| {
                        connection
                            .query_row(&query, sql::params![node_id], |row| row.get::<_, i64>(0))
                    })
                    .await
                    .ok()?;
                (count > 0).then_some(())
            }
        },
    )
    .await;
    let killed_leader_epoch = cluster
        .lease("leader", "retention_cleanup")
        .await
        .fencing_epoch;
    cluster.nodes[leader_index].kill().await;
    cluster.provider.release_held();
    let _ = timeout(Duration::from_secs(10), hold_task).await;

    let node_query = format!(
        "SELECT COUNT(*) FROM {}.coordination_leases WHERE lease_kind = 'node'
         AND lease_key = ?1 AND expires_at <= EXTRACT(EPOCH FROM clock_timestamp())",
        cluster.schema
    );
    let admin = cluster.admin.clone();
    let dead_id = leader_id.clone();
    wait_for(
        Duration::from_secs(50),
        "killed node lease expires",
        move || {
            let admin = admin.clone();
            let query = node_query.clone();
            let node_id = dead_id.clone();
            async move {
                let count = admin
                    .sql_call(move |connection| {
                        connection
                            .query_row(&query, sql::params![node_id], |row| row.get::<_, i64>(0))
                    })
                    .await
                    .ok()?;
                (count > 0).then_some(())
            }
        },
    )
    .await;
    let dead_permit_count = cluster.active_quota_permits(&leader_id).await;
    assert_eq!(
        dead_permit_count, 0,
        "expired node no longer owns an active quota permit"
    );

    let current_leader = cluster.lease("leader", "retention_cleanup").await;
    let expected_epoch = if current_leader.fencing_epoch >= killed_leader_epoch {
        current_leader.fencing_epoch + 1
    } else {
        killed_leader_epoch + 1
    };
    let schema = cluster.schema.clone();
    cluster
        .admin
        .sql_call(move |connection| {
            connection.execute(
                &format!(
                    "UPDATE {schema}.coordination_leases
                     SET expires_at = EXTRACT(EPOCH FROM clock_timestamp()) - 1
                     WHERE lease_kind = 'leader' AND lease_key = 'retention_cleanup'"
                ),
                sql::params![],
            )
        })
        .await
        .expect("retention leader lease is expired for the failover assertion");
    let admin = cluster.admin.clone();
    let schema = cluster.schema.clone();
    let expected_survivor = survivor_id.clone();
    let new_leader = wait_for(
        Duration::from_secs(15),
        "survivor receives the next leader fencing epoch",
        move || {
            let admin = admin.clone();
            let schema = schema.clone();
            let expected_survivor = expected_survivor.clone();
            async move {
                let query = format!(
                    "SELECT COALESCE(MAX(holder_id), ''), COALESCE(MAX(fencing_epoch), 0),
                        COALESCE(MAX(expires_at), 0.0)
                 FROM {schema}.coordination_leases
                 WHERE lease_kind = 'leader' AND lease_key = 'retention_cleanup'"
                );
                let lease = admin
                    .sql_call(move |connection| {
                        connection.query_row(&query, sql::params![], |row| {
                            Ok(Lease {
                                holder_id: row.get(0)?,
                                fencing_epoch: row.get(1)?,
                                expires_at: row.get(2)?,
                            })
                        })
                    })
                    .await
                    .ok()?;
                (lease.holder_id == expected_survivor
                    && lease.fencing_epoch == expected_epoch
                    && lease.expires_at > current_epoch_seconds())
                .then_some(lease)
            }
        },
    )
    .await;
    assert_eq!(
        new_leader.holder_id, survivor_id,
        "survivor holds retention leadership"
    );

    let survivor_body = chat_body("model-a", false);
    let survivor_response = request(
        cluster.node_addr(survivor_index),
        make_inference_request(survivor_body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("survivor request responds");
    assert_eq!(
        survivor_response.status,
        200,
        "reclaimed quota permit allows the survivor: {}",
        survivor_response.text()
    );
    let admin = cluster.admin.clone();
    let schema = cluster.schema.clone();
    wait_for(Duration::from_secs(30), "survivor completion fills the shared quota", move || {
        let admin = admin.clone();
        let schema = schema.clone();
        async move {
            let query = format!(
                "SELECT COUNT(*) FROM {schema}.requests WHERE account_id = ?1 AND status = 'completed'"
            );
            let count = admin
                .sql_call(move |connection| {
                    connection.query_row(&query, sql::params![account_id], |row| row.get::<_, i64>(0))
                })
                .await
                .ok()?;
            (count == 2_500).then_some(())
        }
    })
    .await;
    let exhausted_body = chat_body("model-a", false);
    let exhausted = request(
        cluster.node_addr(survivor_index),
        make_inference_request(exhausted_body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("exhausted quota response arrives");
    assert_eq!(exhausted.status, 503, "completed quota is exhausted");
    assert!(
        exhausted
            .text()
            .contains("No eligible account was available"),
        "quota error is reported"
    );

    // The quota refusal above proves exhaustion. The killed leader's held
    // request is still pending here, so quota SQL ignores it. Startup
    // reconciliation on the restarted node terminalizes that orphan, adding one
    // non-pending row to the shared request count. Release two seeded fixture
    // rows so 2,497 seeded + 1 survivor + 1 reconciled = 2,499 remains under
    // the 2,500-request cap and the restarted-node liveness probe can pass.
    let schema = cluster.schema.clone();
    cluster
        .admin
        .sql_call(move |connection| {
            connection.execute(
                &format!(
                    "DELETE FROM {schema}.requests WHERE id IN (
                       SELECT id FROM {schema}.requests WHERE account_id = ?1
                       AND status = 'completed' ORDER BY id LIMIT 2)"
                ),
                sql::params![account_id],
            )
        })
        .await
        .expect("two seeded rows are released for the restart liveness probe");

    let old_node_id = leader_id.clone();
    let restarted_id = cluster.start_node(leader_index).await;
    assert_ne!(
        restarted_id, old_node_id,
        "restarted process registers a new node identity"
    );
    assert!(
        restarted_id.starts_with("node-"),
        "restarted node identity has the expected prefix"
    );
    let new_node_id = restarted_id.clone();
    let query = format!(
        "SELECT COUNT(*) FROM {}.coordination_leases
         WHERE lease_kind = 'node' AND lease_key = ?1 AND holder_id = ?1
           AND expires_at > EXTRACT(EPOCH FROM clock_timestamp())",
        cluster.schema
    );
    assert_eq!(
        cluster.count_text(query, new_node_id).await,
        1,
        "restarted node lease is live"
    );
    let restart_body = chat_body("model-a", false);
    let restarted_response = request(
        cluster.node_addr(leader_index),
        make_inference_request(restart_body.as_bytes(), Some(SERVER_KEY)),
    )
    .await
    .expect("restarted node serves inference");
    assert_eq!(
        restarted_response.status,
        200,
        "restarted node serves after quota fixture release: {}",
        restarted_response.text()
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn member_personal_upstream_self_service_refuses_in_multi_mode() {
    let Some(mut cluster) = Cluster::new(
        "member_personal_upstream_self_service_refuses_in_multi_mode",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(1);
    cluster.start_nodes().await;
    cluster.bootstrap_admin(0).await;
    cluster
        .run_cli(
            0,
            &[
                "users",
                "policy",
                "create",
                "member-allow",
                "Member allow",
                "allow",
            ],
            None,
        )
        .await;
    cluster
        .run_cli(
            0,
            &[
                "users",
                "add",
                "alice",
                "--password-stdin",
                "--profile-id",
                "member-allow",
            ],
            Some(MEMBER_PASSWORD),
        )
        .await;
    let address = cluster.node_addr(0);
    let origin = same_origin(address);
    let first_login_body = form(&[("username", "alice"), ("password", MEMBER_PASSWORD)]);
    let first_login = request(
        address,
        HttpRequest {
            origin: Some(&origin),
            referer: Some(&format!("{origin}/login")),
            ..HttpRequest::form("/login", first_login_body.as_bytes())
        },
    )
    .await
    .expect("temporary-password login responds");
    assert_eq!(
        first_login.status, 303,
        "member is prompted to change temporary password"
    );
    assert_eq!(
        first_login.header("location"),
        Some("/account?password=required")
    );
    let (session, csrf) = both_session_cookies(&first_login);
    let cookies = cookie_pair(&session, &csrf);
    let change_body = form(&[
        ("current_password", MEMBER_PASSWORD),
        ("new_password", MEMBER_NEW_PASSWORD),
        ("csrf", &csrf),
    ]);
    let changed = request(
        address,
        HttpRequest {
            cookie: Some(&cookies),
            origin: Some(&origin),
            referer: Some(&format!("{origin}/account")),
            ..HttpRequest::form("/account/password", change_body.as_bytes())
        },
    )
    .await
    .expect("temporary password change responds");
    assert_eq!(changed.status, 303, "member changes temporary password");
    let login_body = form(&[("username", "alice"), ("password", MEMBER_NEW_PASSWORD)]);
    let login = request(
        address,
        HttpRequest {
            origin: Some(&origin),
            referer: Some(&format!("{origin}/login")),
            ..HttpRequest::form("/login", login_body.as_bytes())
        },
    )
    .await
    .expect("member signs in with replacement password");
    assert_eq!(
        login.status, 303,
        "member session is issued after password change"
    );
    let (session, csrf) = both_session_cookies(&login);
    let cookies = cookie_pair(&session, &csrf);
    let node = &cluster.nodes[0];
    let config_before = fs::read(&node.config_path).expect("node config snapshot is readable");
    let env_path = node
        .config_path
        .parent()
        .expect("config parent exists")
        .join(".env");
    let env_before = fs::read(&env_path).ok();
    let write_body = form(&[
        ("provider", "openai"),
        ("name", "personal-test"),
        ("secret", "sk-test-not-a-real-key-0001"),
        ("csrf", &csrf),
    ]);
    let refused = request(
        address,
        HttpRequest {
            cookie: Some(&cookies),
            origin: Some(&origin),
            referer: Some(&format!("{origin}/my-account/upstreams")),
            ..HttpRequest::form("/my-account/upstreams", write_body.as_bytes())
        },
    )
    .await
    .expect("multi-mode upstream mutation response arrives");
    assert_eq!(refused.status, 409, "multi-mode member mutation is refused");
    assert!(
        refused.text().contains("Personal upstream mutation is unavailable in multi-instance mode; configuration is operator-owned."),
        "response identifies the operator-owned configuration boundary"
    );
    assert_eq!(
        fs::read(&node.config_path).expect("node config remains readable"),
        config_before
    );
    assert_eq!(
        fs::read(&env_path).ok(),
        env_before,
        "derived environment file does not change"
    );
    assert_eq!(
        cluster
            .count_text(
                format!(
                    "SELECT COUNT(*) FROM {}.personal_upstream_bindings WHERE account_name = ?1",
                    cluster.schema
                ),
                "personal-test".into(),
            )
            .await,
        0,
        "refused request creates no personal-upstream binding"
    );

    let remove_body = form(&[
        ("provider", "openai"),
        ("name", "operator-seeded"),
        ("csrf", &csrf),
    ]);
    let refused_remove = request(
        address,
        HttpRequest {
            cookie: Some(&cookies),
            origin: Some(&origin),
            referer: Some(&format!("{origin}/my-account/upstreams")),
            ..HttpRequest::form("/my-account/upstreams/remove", remove_body.as_bytes())
        },
    )
    .await
    .expect("multi-mode member removal response arrives");
    assert_eq!(
        refused_remove.status, 409,
        "multi-mode member removal is refused before binding lookup"
    );
    assert!(
        refused_remove.text().contains("Personal upstream mutation is unavailable in multi-instance mode; configuration is operator-owned."),
        "remove response identifies the operator-owned configuration boundary"
    );
    assert_eq!(
        fs::read(&node.config_path).expect("node config remains readable after refusal"),
        config_before
    );
    assert_eq!(
        fs::read(&env_path).ok(),
        env_before,
        "member removal refusal leaves the environment file unchanged"
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn multi_mode_operator_upstream_http_and_cli_mutations_remain_available() {
    let Some(mut cluster) = Cluster::new(
        "multi_mode_operator_upstream_http_and_cli_mutations_remain_available",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(1);
    cluster.start_nodes().await;
    cluster.bootstrap_admin(0).await;
    cluster
        .run_cli(
            0,
            &[
                "users",
                "policy",
                "create",
                "member-allow",
                "Member allow",
                "allow",
            ],
            None,
        )
        .await;
    cluster
        .run_cli(
            0,
            &[
                "users",
                "add",
                "alice",
                "--password-stdin",
                "--profile-id",
                "member-allow",
            ],
            Some(MEMBER_PASSWORD),
        )
        .await;

    let schema = cluster.schema.clone();
    let user_id = cluster
        .admin
        .sql_call(move |connection| {
            let query = format!("SELECT id FROM {schema}.users WHERE username = ?1");
            connection.query_row(&query, sql::params!["alice"], |row| row.get::<_, String>(0))
        })
        .await
        .expect("member id is readable for the administrator form");
    let address = cluster.node_addr(0);
    let origin = same_origin(address);
    let login_body = form(&[("username", "admin"), ("password", ADMIN_PASSWORD)]);
    let login = request(
        address,
        HttpRequest {
            origin: Some(&origin),
            referer: Some(&format!("{origin}/login")),
            ..HttpRequest::form("/login", login_body.as_bytes())
        },
    )
    .await
    .expect("administrator login responds");
    assert_eq!(login.status, 303, "administrator session is issued");
    let (session, csrf) = both_session_cookies(&login);
    let cookies = cookie_pair(&session, &csrf);
    let node = &cluster.nodes[0];
    let env_path = node
        .config_path
        .parent()
        .expect("config parent exists")
        .join(".env");

    let http_secret = "sk-multi-http-upstream-secret-0001";
    let http_add_body = form(&[
        ("user_id", &user_id),
        ("provider", "opencode-go"),
        ("name", "http-multi"),
        ("secret", http_secret),
        ("csrf", &csrf),
    ]);
    let http_added = request(
        address,
        HttpRequest {
            cookie: Some(&cookies),
            origin: Some(&origin),
            referer: Some(&format!("{origin}/users")),
            ..HttpRequest::form("/admin/users/upstream/add", http_add_body.as_bytes())
        },
    )
    .await
    .expect("multi-mode administrator add response arrives");
    assert_eq!(
        http_added.status,
        303,
        "administrator HTTP add succeeds: {}",
        http_added.text()
    );
    assert_eq!(
        cluster
            .count_text(
                format!(
                    "SELECT COUNT(*) FROM {}.personal_upstream_bindings WHERE account_name = ?1",
                    cluster.schema
                ),
                "http-multi".into(),
            )
            .await,
        1,
        "administrator HTTP add records the binding"
    );
    assert!(
        fs::read_to_string(&node.config_path)
            .expect("node config remains readable after admin add")
            .contains("http-multi"),
        "administrator HTTP add publishes the config entry"
    );
    assert!(
        fs::read_to_string(&env_path)
            .expect("operator environment file exists after admin add")
            .contains(http_secret),
        "administrator HTTP add publishes the secret to the operator env file"
    );

    let http_remove_body = form(&[
        ("user_id", &user_id),
        ("provider", "opencode-go"),
        ("name", "http-multi"),
        ("csrf", &csrf),
    ]);
    let http_removed = request(
        address,
        HttpRequest {
            cookie: Some(&cookies),
            origin: Some(&origin),
            referer: Some(&format!("{origin}/users")),
            ..HttpRequest::form("/admin/users/upstream/remove", http_remove_body.as_bytes())
        },
    )
    .await
    .expect("multi-mode administrator remove response arrives");
    assert_eq!(
        http_removed.status, 303,
        "administrator HTTP remove succeeds"
    );
    assert_eq!(
        cluster
            .count_text(
                format!(
                    "SELECT COUNT(*) FROM {}.personal_upstream_bindings WHERE account_name = ?1",
                    cluster.schema
                ),
                "http-multi".into(),
            )
            .await,
        0,
        "administrator HTTP remove withdraws the binding"
    );
    assert!(
        !fs::read_to_string(&node.config_path)
            .expect("node config remains readable after admin remove")
            .contains("http-multi"),
        "administrator HTTP remove withdraws the config entry"
    );
    assert!(
        !fs::read_to_string(&env_path)
            .unwrap_or_default()
            .contains(http_secret),
        "administrator HTTP remove withdraws the operator secret"
    );

    let cli_secret = "sk-multi-cli-upstream-secret-0001";
    let cli_added = cluster
        .run_cli(
            0,
            &[
                "users",
                "upstream",
                "add",
                "alice",
                "--provider",
                "opencode-go",
                "--name",
                "cli-multi",
                "--secret-stdin",
            ],
            Some(cli_secret),
        )
        .await;
    assert!(
        cli_added.contains(
            "Personal upstream account cli-multi on opencode-go is available only to alice."
        ),
        "multi-mode CLI add reports operator provisioning"
    );
    assert_eq!(
        cluster
            .count_text(
                format!(
                    "SELECT COUNT(*) FROM {}.personal_upstream_bindings WHERE account_name = ?1",
                    cluster.schema
                ),
                "cli-multi".into(),
            )
            .await,
        1,
        "multi-mode CLI add records the binding"
    );
    assert!(
        fs::read_to_string(&node.config_path)
            .expect("node config remains readable after CLI add")
            .contains("cli-multi"),
        "multi-mode CLI add publishes the config entry"
    );
    assert!(
        fs::read_to_string(&env_path)
            .expect("operator environment file exists after CLI add")
            .contains(cli_secret),
        "multi-mode CLI add publishes the operator secret"
    );

    let cli_removed = cluster
        .run_cli(
            0,
            &[
                "users",
                "upstream",
                "remove",
                "alice",
                "--provider",
                "opencode-go",
                "--name",
                "cli-multi",
            ],
            None,
        )
        .await;
    assert!(
        cli_removed
            .contains("Personal upstream account cli-multi on opencode-go was removed for alice."),
        "multi-mode CLI remove reports operator provisioning"
    );
    assert_eq!(
        cluster
            .count_text(
                format!(
                    "SELECT COUNT(*) FROM {}.personal_upstream_bindings WHERE account_name = ?1",
                    cluster.schema
                ),
                "cli-multi".into(),
            )
            .await,
        0,
        "multi-mode CLI remove withdraws the binding"
    );
    assert!(
        !fs::read_to_string(&node.config_path)
            .expect("node config remains readable after CLI remove")
            .contains("cli-multi"),
        "multi-mode CLI remove withdraws the config entry"
    );
    assert!(
        !fs::read_to_string(&env_path)
            .unwrap_or_default()
            .contains(cli_secret),
        "multi-mode CLI remove withdraws the operator secret"
    );
    cluster.shutdown().await;
}

fn current_epoch_seconds() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |duration| duration.as_secs_f64())
}

#[derive(Clone)]
enum PgTarget {
    Tcp(String, u16),
    Unix(PathBuf),
}

struct PgRelay {
    socket_dir: tempfile::TempDir,
    enabled: watch::Sender<bool>,
    task: Option<JoinHandle<()>>,
}

impl PgRelay {
    async fn start(base_url: &str) -> Self {
        let (target, _, _, _, _) = parse_postgres_url(base_url);
        let socket_dir = tempfile::Builder::new()
            .prefix(".eg-relay-")
            .tempdir()
            .expect("PostgreSQL relay socket directory is created");
        let listener = UnixListener::bind(socket_dir.path().join(".s.PGSQL.5432"))
            .expect("PostgreSQL relay binds a Unix socket");
        let (enabled, receiver) = watch::channel(true);
        let task_target = target.clone();
        let task = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { break; };
                        let target = task_target.clone();
                        let enabled = receiver.clone();
                        connections.spawn(async move {
                            relay_connection(stream, target, enabled).await;
                        });
                    }
                    joined = connections.join_next(), if !connections.is_empty() => {
                        let _ = joined;
                    }
                }
            }
        });
        Self {
            socket_dir,
            enabled,
            task: Some(task),
        }
    }

    fn cut(&self) {
        let _ = self.enabled.send(false);
    }

    fn restore(&self) {
        let _ = self.enabled.send(true);
    }

    fn node_url(&self, base_url: &str, schema: &str) -> String {
        let (_, userinfo, database, query, _) = parse_postgres_url(base_url);
        let mut params: Vec<String> = query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .filter(|pair| {
                let key = pair.split('=').next().unwrap_or("");
                !matches!(
                    percent_decode(key).as_str(),
                    "host" | "port" | "options" | "sslmode"
                )
            })
            .map(str::to_owned)
            .collect();
        params.push("sslmode=disable".to_owned());
        params.push(format!("options=-c%20search_path%3D{schema}%2Cpublic"));
        let credential = userinfo.map_or_else(String::new, |value| format!("{value}@"));
        let host = self.socket_dir.path().to_string_lossy().replace('/', "%2F");
        format!(
            "postgres://{credential}{host}/{database}?{}",
            params.join("&")
        )
    }

    async fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
            let _ = task.await;
        }
    }
}

impl Drop for PgRelay {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

async fn relay_connection<I>(mut incoming: I, target: PgTarget, mut enabled: watch::Receiver<bool>)
where
    I: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    loop {
        if !*enabled.borrow() {
            return;
        }
        let connected = tokio::select! {
            changed = enabled.changed() => {
                if changed.is_err() || !*enabled.borrow() { return; }
                continue;
            }
            result = connect_pg_target(&target) => result,
        };
        let Ok(mut outgoing) = connected else {
            return;
        };
        if !*enabled.borrow() {
            return;
        }
        tokio::select! {
            changed = enabled.changed() => {
                if changed.is_err() || !*enabled.borrow() { return; }
            }
            _ = copy_bidirectional(&mut incoming, &mut outgoing) => return,
        }
    }
}

async fn connect_pg_target(target: &PgTarget) -> Result<PgStream, ()> {
    match target {
        PgTarget::Tcp(host, port) => TcpStream::connect((host.as_str(), *port))
            .await
            .map(PgStream::Tcp)
            .map_err(|_| ()),
        PgTarget::Unix(path) => UnixStream::connect(path)
            .await
            .map(PgStream::Unix)
            .map_err(|_| ()),
    }
}

enum PgStream {
    Tcp(TcpStream),
    Unix(UnixStream),
}

impl tokio::io::AsyncRead for PgStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
        buffer: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            Self::Tcp(stream) => std::pin::Pin::new(stream).poll_read(context, buffer),
            Self::Unix(stream) => std::pin::Pin::new(stream).poll_read(context, buffer),
        }
    }
}

impl tokio::io::AsyncWrite for PgStream {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
        bytes: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match &mut *self {
            Self::Tcp(stream) => std::pin::Pin::new(stream).poll_write(context, bytes),
            Self::Unix(stream) => std::pin::Pin::new(stream).poll_write(context, bytes),
        }
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            Self::Tcp(stream) => std::pin::Pin::new(stream).poll_flush(context),
            Self::Unix(stream) => std::pin::Pin::new(stream).poll_flush(context),
        }
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            Self::Tcp(stream) => std::pin::Pin::new(stream).poll_shutdown(context),
            Self::Unix(stream) => std::pin::Pin::new(stream).poll_shutdown(context),
        }
    }
}

fn parse_postgres_url(url: &str) -> (PgTarget, Option<String>, String, String, u16) {
    let rest = url
        .split_once("://")
        .map(|(_, rest)| rest)
        .expect("PostgreSQL URL has a scheme");
    let (authority, suffix) = rest
        .split_once('/')
        .expect("PostgreSQL URL has a database path");
    let (userinfo, hostport) = authority
        .rsplit_once('@')
        .map_or((None, authority), |(userinfo, hostport)| {
            (Some(userinfo.to_owned()), hostport)
        });
    let (path, query) = suffix.split_once('?').unwrap_or((suffix, ""));
    let database = path.split('/').next().unwrap_or("").to_owned();
    let mut host_query = None;
    let mut port_query = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        match percent_decode(key).as_str() {
            "host" => host_query = Some(percent_decode(value)),
            "port" => port_query = percent_decode(value).parse::<u16>().ok(),
            _ => {}
        }
    }
    let (authority_host, authority_port) = split_host_port(hostport);
    let port = port_query.or(authority_port).unwrap_or(5432);
    let host = host_query.unwrap_or_else(|| percent_decode(authority_host));
    let target = if host.starts_with('/') {
        PgTarget::Unix(PathBuf::from(format!("{host}/.s.PGSQL.{port}")))
    } else {
        PgTarget::Tcp(host, port)
    };
    (target, userinfo, database, query.to_owned(), port)
}

fn split_host_port(hostport: &str) -> (&str, Option<u16>) {
    if let Some(after_bracket) = hostport.strip_prefix('[')
        && let Some((host, rest)) = after_bracket.split_once(']')
    {
        let port = rest
            .strip_prefix(':')
            .and_then(|value| value.parse::<u16>().ok());
        return (host, port);
    }
    hostport
        .rsplit_once(':')
        .and_then(|(host, port)| port.parse::<u16>().ok().map(|port| (host, Some(port))))
        .unwrap_or((hostport, None))
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[index + 1..index + 3])
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            decoded.push(byte);
            index += 3;
            continue;
        }
        decoded.push(if bytes[index] == b'+' {
            b' '
        } else {
            bytes[index]
        });
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn shared_login_throttle_scopes_account_and_ip_across_nodes() {
    let Some(mut cluster) = Cluster::new(
        "shared_login_throttle_scopes_account_and_ip_across_nodes",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    cluster.start_nodes().await;
    cluster.bootstrap_admin(0).await;
    let address_a = cluster.node_addr(0);
    let origin_a = same_origin(address_a);
    let page = request(address_a, HttpRequest::get("/site/register"))
        .await
        .expect("registration page responds");
    assert_eq!(page.status, 200, "registration page is public");
    let csrf = hidden_csrf(&page.text());
    let public_cookie = page
        .set_cookie("eggpool_public_csrf")
        .expect("registration page sets the double-submit cookie");
    let register_body = form(&[
        ("username", "seconduser"),
        ("email", "seconduser@example.test"),
        ("password", "multi-node-registration-password-0001"),
        ("csrf", &csrf),
    ]);
    let registered = request(
        address_a,
        HttpRequest {
            cookie: Some(&format!("eggpool_public_csrf={public_cookie}")),
            origin: Some(&origin_a),
            referer: Some(&format!("{origin_a}/site/register")),
            ..HttpRequest::form("/site/register", register_body.as_bytes())
        },
    )
    .await
    .expect("second member registration responds");
    assert_eq!(registered.status, 303, "second member registers");
    assert_eq!(registered.header("location"), Some("/login"));

    let admin_body = form(&[("username", "admin"), ("password", "incorrect-password")]);
    for _ in 0..10 {
        let response = request(
            address_a,
            HttpRequest {
                origin: Some(&origin_a),
                referer: Some(&format!("{origin_a}/login")),
                ..HttpRequest::form("/login", admin_body.as_bytes())
            },
        )
        .await
        .expect("admin failure response arrives");
        assert_eq!(
            response.status, 401,
            "first ten incorrect passwords are checked"
        );
        assert!(response.text().contains("Invalid username or password."));
    }
    let address_b = cluster.node_addr(1);
    let origin_b = same_origin(address_b);
    let referer_b = format!("{origin_b}/login");
    let admin_correct = form(&[("username", "admin"), ("password", ADMIN_PASSWORD)]);
    let throttled = request(
        address_b,
        HttpRequest {
            origin: Some(&origin_b),
            referer: Some(&referer_b),
            ..HttpRequest::form("/login", admin_correct.as_bytes())
        },
    )
    .await
    .expect("cross-node throttled admin login responds");
    assert_eq!(
        throttled.status, 429,
        "the admin account is throttled across nodes"
    );
    assert!(
        throttled
            .text()
            .contains("Sign-in failed. Try again later."),
        "throttle response is neutral"
    );
    assert!(
        throttled.set_cookie("eggpool_session").is_none(),
        "throttled sign-in creates no session"
    );

    let second_body = form(&[
        ("username", "seconduser"),
        ("password", "multi-node-registration-password-0001"),
    ]);
    let independent = request(
        address_b,
        HttpRequest {
            origin: Some(&origin_b),
            referer: Some(&referer_b),
            ..HttpRequest::form("/login", second_body.as_bytes())
        },
    )
    .await
    .expect("independent account login responds");
    assert_eq!(
        independent.status, 303,
        "another account is not blocked by the exhausted admin account budget"
    );
    assert!(
        independent.set_cookie("eggpool_session").is_some(),
        "independent account sign-in creates a session"
    );
    assert!(
        !independent
            .text()
            .contains("Sign-in failed. Try again later.")
    );

    for index in 0..20 {
        let username = format!("unknown-{index}");
        let body = form(&[
            ("username", username.as_str()),
            ("password", "incorrect-password"),
        ]);
        let response = request(
            address_a,
            HttpRequest {
                origin: Some(&origin_a),
                referer: Some(&format!("{origin_a}/login")),
                ..HttpRequest::form("/login", body.as_bytes())
            },
        )
        .await
        .expect("unknown-account failure response arrives");
        assert_eq!(
            response.status, 401,
            "unknown account failure {index} is checked"
        );
    }
    let ip_query = format!(
        "SELECT COALESCE(MAX(attempts), 0) FROM {}.coordination_throttles WHERE throttle_kind = 'login-ip' AND expires_at > EXTRACT(EPOCH FROM clock_timestamp())",
        cluster.schema
    );
    let ip_attempts: i64 = cluster
        .admin
        .sql_call(move |connection| {
            connection.query_row(&ip_query, sql::params![], |row| row.get(0))
        })
        .await
        .expect("shared ip throttle attempts query");
    assert_eq!(
        ip_attempts, 30,
        "cross-node login failures clamp exactly to the shared IP limit"
    );
    let account_query = format!(
        "SELECT COALESCE(MAX(attempts), 0) FROM {}.coordination_throttles WHERE throttle_kind = 'login-account' AND expires_at > EXTRACT(EPOCH FROM clock_timestamp())",
        cluster.schema
    );
    let account_attempts: i64 = cluster
        .admin
        .sql_call(move |connection| {
            connection.query_row(&account_query, sql::params![], |row| row.get(0))
        })
        .await
        .expect("shared account throttle attempts query");
    assert_eq!(
        account_attempts, 10,
        "cross-node login failures clamp exactly to the shared account limit"
    );
    let second_ip_blocked = request(
        address_b,
        HttpRequest {
            origin: Some(&origin_b),
            referer: Some(&referer_b),
            ..HttpRequest::form("/login", second_body.as_bytes())
        },
    )
    .await
    .expect("IP-throttled second account login responds");
    assert_eq!(
        second_ip_blocked.status, 429,
        "the exhausted shared IP budget refuses another valid account across nodes"
    );
    assert!(
        second_ip_blocked
            .text()
            .contains("Sign-in failed. Try again later."),
        "IP throttle response is neutral"
    );
    assert!(
        second_ip_blocked.set_cookie("eggpool_session").is_none(),
        "IP-throttled sign-in creates no session"
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn shared_personal_token_throttle_refuses_other_node() {
    let Some(mut cluster) = Cluster::new(
        "shared_personal_token_throttle_refuses_other_node",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    cluster.start_nodes().await;
    let admin_token = cluster.bootstrap_admin(0).await;
    let body = chat_body("model-a", false);
    let admitted = request(
        cluster.node_addr(0),
        make_inference_request(body.as_bytes(), Some(&admin_token)),
    )
    .await
    .expect("valid personal token inference responds");
    assert_eq!(
        admitted.status, 200,
        "valid personal token is admitted before its failure budget is spent"
    );
    assert!(admitted.text().contains("shared-ok"));
    let arrivals_before = cluster.provider.arrivals();
    for index in 0..30 {
        let invalid = format!("epk1_invalid-personal-token-{index:02}");
        let response = request(
            cluster.node_addr(0),
            make_inference_request(body.as_bytes(), Some(&invalid)),
        )
        .await
        .expect("invalid personal token request responds");
        assert_eq!(
            response.status, 401,
            "invalid personal token attempt {index} is refused"
        );
        assert!(
            response
                .text()
                .contains("Invalid or missing personal API credential"),
            "invalid personal token response is stable"
        );
    }
    let throttled = request(
        cluster.node_addr(1),
        make_inference_request(body.as_bytes(), Some(&admin_token)),
    )
    .await
    .expect("cross-node personal-token throttle response arrives");
    assert_eq!(
        throttled.status, 401,
        "the shared personal-token throttle refuses the valid credential on the other node"
    );
    assert!(
        throttled
            .text()
            .contains("Invalid or missing personal API credential"),
        "personal-token throttle response is stable"
    );
    assert_eq!(
        cluster.provider.arrivals(),
        arrivals_before,
        "throttled personal-token requests never reach the provider"
    );
    cluster.shutdown().await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test]
async fn shared_key_auth_skips_personal_token_throttle_without_a_live_node_lease() {
    let Some(mut cluster) = Cluster::new(
        "shared_key_auth_skips_personal_token_throttle_without_a_live_node_lease",
        ConfigOptions::default(),
    )
    .await
    else {
        return;
    };
    cluster.prepare_nodes(2);
    let ids = cluster.start_nodes().await;
    let dead_node = ids[0].clone();
    let query = format!(
        "UPDATE {}.coordination_leases
         SET holder_id = 'lease-unavailable-holder'
         WHERE lease_kind = 'node' AND lease_key = ?1",
        cluster.schema
    );
    let updated = cluster
        .admin
        .sql_call(move |connection| connection.execute(&query, sql::params![dead_node]))
        .await
        .expect("node lease holder is made foreign");
    assert_eq!(updated, 1, "the node lease row is invalidated");

    let shared = request(
        cluster.node_addr(0),
        HttpRequest {
            bearer: Some(SERVER_KEY),
            ..HttpRequest::get("/v1/models")
        },
    )
    .await
    .expect("shared-key model listing responds");
    assert_eq!(
        shared.status,
        200,
        "a shared-key request skips the personal-token throttle and keeps serving: {}",
        shared.text()
    );
    assert!(
        shared.text().contains("model-a"),
        "the shared-key request still reaches its handler"
    );

    let token = request(
        cluster.node_addr(0),
        HttpRequest {
            bearer: Some("epk1_invalid-personal-token"),
            ..HttpRequest::get("/v1/models")
        },
    )
    .await
    .expect("token-candidate request responds");
    assert_eq!(
        token.status, 503,
        "a token candidate still fails closed when the shared throttle cannot verify the lease"
    );
    cluster.shutdown().await;
}
