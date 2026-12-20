//! Focused PostgreSQL configuration and reload-contract regressions.

use eggpool::{Config, config::DatabaseBackend, config_reload_policy};

type DatabaseConfigCase = (&'static str, fn(&mut Config));

#[test]
fn database_backend_url_env_and_pool_leaves_are_restart_required_and_in_schema() {
    let base = Config::default();
    let cases: [DatabaseConfigCase; 3] = [
        ("database.backend", |config| {
            config.database.backend = DatabaseBackend::Postgres;
        }),
        ("database.url_env", |config| {
            config.database.url_env = Some("PG_CONNECTION_URL".to_owned());
        }),
        ("database.pool_max_connections", |config| {
            config.database.pool_max_connections = 16;
        }),
    ];

    for (path, change) in cases {
        let mut candidate = base.clone();
        change(&mut candidate);
        let transition = config_reload_policy::classify_transition(&base, &candidate)
            .expect("database setting transition classifies");
        assert_eq!(
            transition.restart_required_paths(),
            vec![path.to_owned()],
            "{path} must require a restart"
        );

        let schema = config_reload_policy::schema_paths().expect("config schema paths resolve");
        assert!(
            schema.iter().any(|schema_path| schema_path == path),
            "{path} must be covered by the reload schema"
        );
    }
}

#[cfg(feature = "postgres")]
mod check_config_tests {
    use std::{
        path::Path,
        process::{Command, Output},
        sync::atomic::{AtomicUsize, Ordering},
    };

    use eggpool::{Config, config::DatabaseBackend};
    use tempfile::tempdir;

    static NEXT_ENV: AtomicUsize = AtomicUsize::new(1);

    fn check_config(path: &Path, url_env: &str, value: Option<&str>) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_eggpool"));
        command.arg("--config").arg(path).arg("check-config");
        if let Some(value) = value {
            command.env(url_env, value);
        } else {
            command.env_remove(url_env);
        }
        command.output().expect("check-config subprocess runs")
    }

    #[test]
    fn check_config_reports_postgres_settings_and_redacts_unset_empty_and_invalid_values() {
        let env_name = format!(
            "EGGPOOL_TEST_CHECK_CONFIG_{}_{}",
            std::process::id(),
            NEXT_ENV.fetch_add(1, Ordering::Relaxed)
        );
        let directory = tempdir().expect("temporary check-config directory");
        let path = directory.path().join("config.toml");
        let mut config = Config::default();
        config.database.backend = DatabaseBackend::Postgres;
        config.database.url_env = Some(env_name.clone());
        config.database.pool_max_connections = 12;
        config.database.path = "sqlite-path-sentinel".to_owned();
        config.database.busy_timeout_ms = 0;
        config.database.wal = false;
        config.database.synchronous = "FULL".to_owned();
        config.database.journal_size_limit = Some(4096);
        std::fs::write(
            &path,
            toml::to_string(&config).expect("PostgreSQL config serializes"),
        )
        .expect("config fixture writes");

        let secret_url = "postgresql://check_config_user:secret-url-sentinel@db.invalid/eggpool";
        let valid = check_config(&path, &env_name, Some(secret_url));
        assert!(
            valid.status.success(),
            "check-config failed: {}",
            String::from_utf8_lossy(&valid.stderr)
        );
        let valid_stdout = String::from_utf8_lossy(&valid.stdout);
        let valid_stderr = String::from_utf8_lossy(&valid.stderr);
        assert!(
            valid_stdout.contains(&format!("url_env: {env_name}")),
            "{valid_stdout}"
        );
        assert!(
            valid_stdout.contains("pool_max_connections: 12"),
            "{valid_stdout}"
        );
        assert!(
            valid_stdout.contains("SQLite-only settings are inert"),
            "{valid_stdout}"
        );
        for output in [&valid_stdout, &valid_stderr] {
            assert!(!output.contains("secret-url-sentinel"), "{output}");
            assert!(!output.contains("sqlite-path-sentinel"), "{output}");
        }

        for (value, expected) in [
            (None, "is not set"),
            (Some(""), "is empty"),
            (
                Some("secret-invalid-url-sentinel"),
                "does not contain a valid PostgreSQL connection URL",
            ),
        ] {
            let output = check_config(&path, &env_name, value);
            assert!(!output.status.success(), "invalid env value must fail");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(expected), "{stderr}");
            assert!(stderr.contains(&env_name), "{stderr}");
            assert!(!stderr.contains("secret-invalid-url-sentinel"), "{stderr}");
            assert!(!stderr.contains("secret-url-sentinel"), "{stderr}");
        }
    }
}
