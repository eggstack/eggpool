//! Deployment Capacity M001: the capacity posture vocabulary, its fail-closed
//! public prerequisites, and the operator-visible rendering.
//!
//! The posture is a performance statement, never a permission. These tests
//! assert that a declared public posture is refused when the facts it depends
//! on are missing, that `inherit` and `local` change nothing, and that the
//! diagnostics name the configuration key that stands in the way.

use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use eggpool::config::Config;
use eggpool::deployment::{
    CapacityDeclaration, CapacityPosture, ResolvedCapacity, resolve_capacity,
};
use tempfile::tempdir;

/// Which admission rate the configuration declares.
///
/// The posture's own prerequisite asks for one declared admission rate, so
/// the configuration names either half or neither.
#[derive(Clone, Copy)]
enum Admission {
    None,
    Global,
    Principal,
}

/// How the fixture's enabled accounts reach the provider.
#[derive(Clone, Copy)]
enum FanIn {
    /// Every enabled account shares the provider's single direct pool.
    Direct(u32),
    /// Every enabled account resolves a proxied pool of its own.
    Proxied(u32),
}

/// A configuration body with one provider and the named capacity leaf.
///
/// The deployment profile stays `local`: the posture is an independent axis,
/// so the public prerequisites are exercised without dragging the
/// operator-public profile's own prerequisites into the fixture. `fan_in`
/// states how the enabled accounts reach the provider: either they share one
/// direct pool, or each one resolves a proxied pool of its own.
fn config_body(
    capacity: &str,
    accounts: usize,
    fan_in: FanIn,
    pool_timeout_s: f64,
    admission: Admission,
) -> String {
    let max_connections = match fan_in {
        FanIn::Direct(connections) | FanIn::Proxied(connections) => connections,
    };
    let mut body = String::new();
    body.push_str("[deployment]\nprofile = \"local\"\n");
    if !capacity.is_empty() {
        body.push_str(&format!("capacity = {capacity:?}\n"));
    }
    body.push_str("\n[server]\nhost = \"127.0.0.1\"\nport = 11300\n\n");
    body.push_str("[database]\npath = \"usage.sqlite3\"\n\n");
    body.push_str("[providers.provider-a]\nid = \"provider-a\"\n");
    body.push_str("base_url = \"https://provider-a.invalid/v1\"\n");
    body.push_str("protocols = [\"openai\"]\n");
    body.push_str(&format!(
        "max_connections = {max_connections}\npool_timeout_s = {pool_timeout_s}\n\n"
    ));
    for index in 0..accounts {
        body.push_str(&format!(
            "[[providers.provider-a.accounts]]\nname = \"account-{index}\"\nenabled = true\n"
        ));
        if matches!(fan_in, FanIn::Proxied(_)) {
            body.push_str("proxy_url = \"direct://\"\n");
        }
        body.push('\n');
    }
    body.push_str("[providers.provider-a.auth]\nmode = \"none\"\n");
    match admission {
        Admission::None => {}
        Admission::Global => {
            body.push_str("\n[admission_fairness]\nglobal_requests_per_minute = 1200\n");
        }
        Admission::Principal => {
            body.push_str("\n[admission_fairness]\nrequests_per_minute_per_principal = 120\n");
        }
    }
    body
}

fn write_config(directory: &Path, body: &str) -> std::path::PathBuf {
    let path = directory.join("config.toml");
    fs::write(&path, body).expect("config written");
    path
}

/// The combined stdout and stderr of `eggpool check-config`.
fn check_config(path: &Path) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(path)
        .arg("check-config")
        .output()
        .expect("check-config runs");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

#[test]
fn an_absent_capacity_leaf_inherits_the_local_posture() {
    let directory = tempdir().expect("temporary directory");
    let path = write_config(
        directory.path(),
        &config_body("", 1, FanIn::Direct(32), 30.0, Admission::None),
    );
    let (success, output) = check_config(&path);
    assert!(success, "check-config failed: {output}");
    assert!(
        output.contains("Capacity posture: local (inherited)"),
        "{output}"
    );
    assert!(
        !output.contains("Declared-public scenario"),
        "inherited capacity gets no scenario line: {output}"
    );
}

#[test]
fn a_declared_local_posture_is_reported_as_declared() {
    let directory = tempdir().expect("temporary directory");
    let path = write_config(
        directory.path(),
        &config_body("local", 1, FanIn::Direct(32), 30.0, Admission::None),
    );
    let (success, output) = check_config(&path);
    assert!(success, "check-config failed: {output}");
    assert!(
        output.contains("Capacity posture: local (declared)"),
        "{output}"
    );
    assert!(
        !output.contains("Declared-public scenario"),
        "local capacity gets no scenario line: {output}"
    );
}

#[test]
fn a_declared_public_posture_with_satisfied_prerequisites_is_reported_as_declared() {
    let directory = tempdir().expect("temporary directory");
    // One physical direct pool of 64 connections reaches the 64-connection
    // fan-in the public posture requires.
    let path = write_config(
        directory.path(),
        &config_body("public", 1, FanIn::Direct(64), 10.0, Admission::Global),
    );
    let (success, output) = check_config(&path);
    assert!(success, "check-config failed: {output}");
    assert!(
        output.contains("Capacity posture: public (declared)"),
        "{output}"
    );
    assert!(
        output.contains("Declared-public scenario (not a measurement): effective global admission rate = 1200 requests/minute; scenario duration assumption = 1 second (illustrative); scenario concurrency = 20 requests."),
        "{output}"
    );
}

#[test]
fn a_declared_public_posture_accepts_the_half_the_code_owned_default_supplies() {
    // The posture's own prerequisite asks for one declared admission rate,
    // not two. A configuration that names only the per-principal rate is
    // accepted, because the code-owned public default supplies the
    // instance-wide half, so the posture and the defaults are proved
    // together.
    let directory = tempdir().expect("temporary directory");
    let path = write_config(
        directory.path(),
        &config_body("public", 2, FanIn::Proxied(32), 10.0, Admission::Principal),
    );
    let (success, output) = check_config(&path);
    assert!(success, "check-config failed: {output}");
    assert!(
        output.contains("Capacity posture: public (declared)"),
        "{output}"
    );
}

#[test]
fn a_declared_public_posture_without_enough_fan_in_is_refused() {
    let directory = tempdir().expect("temporary directory");
    // Two enabled direct accounts share one 32-connection pool, which is the
    // fixture the previous account-multiplied arithmetic accepted.
    let path = write_config(
        directory.path(),
        &config_body("public", 2, FanIn::Direct(32), 10.0, Admission::Global),
    );
    let (success, output) = check_config(&path);
    assert!(!success, "a shared 32-connection pool must fail: {output}");
    assert!(
        output.contains("providers.<id>.max_connections"),
        "{output}"
    );
    assert!(output.contains("64"), "{output}");
    assert!(output.contains("physical"), "{output}");
    assert!(
        output.contains("capacity posture"),
        "the refusal names the posture: {output}"
    );
    assert!(
        !output.contains("deployment profile"),
        "the refusal must not send the operator to the profile: {output}"
    );
}

#[test]
fn a_declared_public_posture_with_a_slow_pool_wait_is_refused() {
    let directory = tempdir().expect("temporary directory");
    let path = write_config(
        directory.path(),
        &config_body("public", 2, FanIn::Direct(64), 30.0, Admission::Global),
    );
    let (success, output) = check_config(&path);
    assert!(!success, "a slow pool wait must fail: {output}");
    assert!(output.contains("providers.<id>.pool_timeout_s"), "{output}");
}

#[test]
fn a_declared_public_posture_without_an_admission_rate_is_refused() {
    let directory = tempdir().expect("temporary directory");
    let path = write_config(
        directory.path(),
        &config_body("public", 2, FanIn::Direct(64), 10.0, Admission::None),
    );
    let (success, output) = check_config(&path);
    assert!(!success, "a missing admission rate must fail: {output}");
    assert!(
        output.contains("[admission_fairness].requests_per_minute_per_principal"),
        "{output}"
    );
    assert!(
        output.contains("[admission_fairness].global_requests_per_minute"),
        "{output}"
    );
}

#[test]
fn an_unknown_capacity_value_lists_the_accepted_vocabulary() {
    let directory = tempdir().expect("temporary directory");
    let path = write_config(
        directory.path(),
        &config_body("datacenter", 1, FanIn::Direct(32), 30.0, Admission::None),
    );
    let (success, output) = check_config(&path);
    assert!(!success, "an unknown posture must fail: {output}");
    assert!(output.contains("inherit"), "{output}");
    assert!(output.contains("local"), "{output}");
    assert!(output.contains("public"), "{output}");
}

#[test]
fn an_inherited_posture_never_runs_the_public_prerequisites() {
    let mut config = Config::default();
    config.deployment.profile = "public-invited".to_owned();
    // The inherited marker derives the posture from the profile and never
    // reaches the public prerequisite set, so an operator-public instance
    // that never writes the leaf keeps starting exactly as it does today.
    assert_eq!(
        config.deployment.capacity,
        eggpool::deployment::capacity_inherit_value()
    );
    assert_eq!(
        resolve_capacity(&config).expect("inherit never fails"),
        ResolvedCapacity {
            posture: CapacityPosture::Public,
            declaration: CapacityDeclaration::Inherited,
        }
    );
}

/// The serving process prints the scenario line with the same two-space indent
/// check-config uses, which is what docs/deployment.md states.
///
/// The line is emitted by the foreground serve path under --verbose, so the
/// test reads the process's own streams instead of asserting the formatter in
/// isolation. The wait is bounded and the child is killed on every path.
#[test]
fn the_serving_process_prints_the_scenario_line_with_the_check_config_indent() {
    let directory = tempdir().expect("temporary directory");
    // Binding a free loopback port and releasing it keeps a concurrent test
    // from taking the same port between the probe and the server's bind.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("free port");
    let port = listener.local_addr().expect("bound address").port();
    drop(listener);
    // Two proxied accounts at 32 connections each reach the same physical
    // fan-in as one direct pool of 64.
    let body = config_body("public", 2, FanIn::Proxied(32), 10.0, Admission::Global)
        .replace("port = 11300", &format!("port = {port}"));
    let path = write_config(directory.path(), &body);

    let mut child = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&path)
        .args(["serve", "--verbose", "--as-root"])
        .current_dir(directory.path())
        .env("EGGPOOL_RUNTIME_DIR", directory.path())
        .env("EGGPOOL_PID_FILE", directory.path().join("eggpool.pid"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("serve starts");
    let stdout = child.stdout.take().expect("serve stdout is piped");
    let stderr = child.stderr.take().expect("serve stderr is piped");
    let (sender, receiver) = mpsc::channel();
    let stdout_sender = sender.clone();
    let stdout_reader = thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if stdout_sender.send(line).is_err() {
                break;
            }
        }
    });
    let stderr_reader = thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(30);
    let mut startup = None;
    while startup.is_none() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match receiver.recv_timeout(remaining) {
            Ok(line) if line.contains("Declared-public scenario") => startup = Some(line),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = stdout_reader.join();
    let _ = stderr_reader.join();

    let line = startup.expect("the serving process printed the scenario line");
    assert!(
        line.starts_with("  Declared-public scenario"),
        "the startup line carries the check-config indent: {line:?}"
    );
    assert!(
        line.contains("scenario concurrency = 20 requests."),
        "the startup line carries the same scenario facts: {line:?}"
    );
}

/// The serve path loads the configuration through the same owner
/// `check-config` uses, so its refusal is readable without starting a server.
fn serve_load_refusal(path: &Path) -> Option<String> {
    let content = fs::read(path).expect("config read");
    match Config::from_toml_bytes(path, content.as_slice()) {
        Ok(config) => config.capacity().err().map(|error| error.to_string()),
        Err(error) => Some(error.to_string()),
    }
}

#[test]
fn a_direct_only_shortfall_is_refused_by_check_config_and_by_serve() {
    let directory = tempdir().expect("temporary directory");
    // Two enabled direct accounts share one 32-connection pool, so the
    // physical fan-in is 32 rather than the 64 the old arithmetic claimed.
    let body = config_body("public", 2, FanIn::Direct(32), 10.0, Admission::Global);
    let path = write_config(directory.path(), &body);

    let (success, output) = check_config(&path);
    assert!(!success, "a shared 32-connection pool must fail: {output}");
    assert!(
        output.contains("providers.<id>.max_connections"),
        "{output}"
    );
    assert!(output.contains("physical"), "{output}");

    let refusal = serve_load_refusal(&path).expect("the serve path refuses the shortfall");
    assert!(
        refusal.contains("providers.<id>.max_connections"),
        "{refusal}"
    );

    let output = Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&path)
        .args(["serve", "--as-root"])
        .current_dir(directory.path())
        .env("EGGPOOL_RUNTIME_DIR", directory.path())
        .env("EGGPOOL_PID_FILE", directory.path().join("eggpool.pid"))
        .output()
        .expect("serve runs");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.status.success(), "serve must refuse: {combined}");
    assert!(
        combined.contains("providers.<id>.max_connections"),
        "{combined}"
    );
}

#[test]
fn a_proxied_pair_is_accepted_by_check_config_and_by_serve() {
    let directory = tempdir().expect("temporary directory");
    // Two enabled accounts, each resolving its own 32-connection pool: the
    // physical fan-in is 64 without any single pool reaching the
    // threshold. The scenario-line test above starts the serving process
    // with this same fixture.
    let body = config_body("public", 2, FanIn::Proxied(32), 10.0, Admission::Global);
    let path = write_config(directory.path(), &body);

    let (success, output) = check_config(&path);
    assert!(success, "check-config failed: {output}");
    assert!(
        output.contains("Capacity posture: public (declared)"),
        "{output}"
    );
    assert_eq!(serve_load_refusal(&path), None, "serve accepts the pair");
}

/// The capacity prerequisite is resolved inside configuration validation
/// before provider validation, so a shortfall is reported first. That
/// ordering must not hide the proxy reference's own configuration error: it
/// is reported by its existing owner as soon as the capacity prerequisite
/// holds.
#[test]
fn a_capacity_refusal_does_not_hide_the_owning_configuration_error() {
    let directory = tempdir().expect("temporary directory");
    let with_broken_proxy = |fan_in: FanIn| {
        config_body("public", 2, fan_in, 10.0, Admission::Global).replace(
            "[providers.provider-a.auth]",
            "[[providers.provider-a.accounts]]\nname = \"broken\"\nenabled = true\n\
             proxy = \"missing-pool\"\n\n[providers.provider-a.auth]",
        )
    };

    let path = write_config(directory.path(), &with_broken_proxy(FanIn::Direct(32)));
    let (success, output) = check_config(&path);
    assert!(!success, "the shortfall is refused: {output}");
    assert!(
        output.contains("providers.<id>.max_connections"),
        "the capacity refusal is reported first: {output}"
    );

    // Doubling the shared pool satisfies the prerequisite, so the owning
    // configuration error is reported instead.
    let path = write_config(directory.path(), &with_broken_proxy(FanIn::Direct(64)));
    let (success, output) = check_config(&path);
    assert!(!success, "the proxy reference is refused: {output}");
    assert!(
        output.contains("unknown proxy"),
        "the configuration error is not lost: {output}"
    );
}
