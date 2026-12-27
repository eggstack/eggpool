use std::{sync::Arc, time::Duration};

use eggpool::{
    Config,
    db::{Database, DatabaseConfig, MigrationRunner},
    identity,
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager},
    server::{ServerRuntime, ShutdownReason},
    web_session,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

async fn database() -> (tempfile::TempDir, Database) {
    let directory = tempfile::tempdir().expect("temporary identity directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("schema migrates");
    (directory, database)
}

async fn reopen_database(directory: &tempfile::TempDir) -> Database {
    Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database reopens after server shutdown")
}

async fn create_admin(database: &Database) -> (String, String) {
    identity::mark_fresh_uninitialized(database).await.unwrap();
    let (user, credential) =
        identity::bootstrap_admin(database, "admin", "M002 strong test passphrase")
            .await
            .expect("administrator bootstraps");
    (user.id, credential.token)
}

#[tokio::test]
async fn session_and_csrf_values_are_digest_only_and_revocable() {
    let (_directory, database) = database().await;
    let (user_id, _) = create_admin(&database).await;
    let issued = web_session::issue(&database, &user_id).await.unwrap();
    let principal = web_session::authenticate(&database, &issued.session_token)
        .await
        .unwrap()
        .expect("session authenticates");
    assert_eq!(principal.user_id, user_id);
    assert!(web_session::verify_csrf(&principal, &issued.csrf_token));
    assert!(!web_session::verify_csrf(&principal, "forged-token"));

    let stored = database
        .call(|connection| {
            connection.query_row("SELECT digest, csrf_digest FROM web_sessions", [], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
        })
        .await
        .unwrap();
    assert_ne!(stored.0, issued.session_token);
    assert_ne!(stored.1, issued.csrf_token);

    web_session::revoke(&database, &issued.session_token)
        .await
        .unwrap();
    assert!(
        web_session::authenticate(&database, &issued.session_token)
            .await
            .unwrap()
            .is_none()
    );
    database.close().await.unwrap();
}

#[tokio::test]
async fn a_stale_session_refreshes_only_after_a_valid_read() {
    let (_directory, database) = database().await;
    let (user_id, _) = create_admin(&database).await;
    let issued = web_session::issue(&database, &user_id).await.unwrap();
    database
        .call(|connection| {
            connection.execute(
                "UPDATE web_sessions SET last_used_at = datetime('now', '-16 minutes')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("the session is made stale but remains within its idle window");
    let before_timestamp = database
        .call(|connection| {
            connection.query_row("SELECT last_used_at FROM web_sessions", [], |row| {
                row.get::<_, String>(0)
            })
        })
        .await
        .expect("the stale timestamp is readable");
    let before = database.read_counts();

    let principal = web_session::authenticate(&database, &issued.session_token)
        .await
        .unwrap()
        .expect("a stale but otherwise valid session authenticates");

    let after = database.read_counts();
    let after_timestamp = database
        .call(|connection| {
            connection.query_row("SELECT last_used_at FROM web_sessions", [], |row| {
                row.get::<_, String>(0)
            })
        })
        .await
        .expect("the refreshed timestamp is readable");
    assert_eq!(principal.user_id, user_id);
    assert_eq!(after.session_reads - before.session_reads, 1);
    assert_ne!(
        after_timestamp, before_timestamp,
        "the due refresh advances last_used_at"
    );
    database.close().await.unwrap();
}

#[tokio::test]
async fn concurrent_stale_authentications_apply_one_effective_refresh() {
    let (_directory, database) = database().await;
    let (user_id, _) = create_admin(&database).await;
    let issued = web_session::issue(&database, &user_id).await.unwrap();
    database
        .call(|connection| {
            connection.execute(
                "UPDATE web_sessions SET last_used_at = datetime('now', '-16 minutes')",
                [],
            )?;
            connection.execute_batch(
                "CREATE TABLE session_refresh_audit (updates INTEGER NOT NULL);
                 INSERT INTO session_refresh_audit VALUES (0);
                 CREATE TRIGGER count_session_refresh
                 AFTER UPDATE OF last_used_at ON web_sessions
                 WHEN OLD.last_used_at <> NEW.last_used_at
                 BEGIN
                   UPDATE session_refresh_audit SET updates = updates + 1;
                 END;",
            )?;
            Ok(())
        })
        .await
        .expect("the stale session and update observer are installed");

    let (first, second) = tokio::join!(
        web_session::authenticate(&database, &issued.session_token),
        web_session::authenticate(&database, &issued.session_token),
    );
    assert!(first.unwrap().is_some());
    assert!(second.unwrap().is_some());
    let updates = database
        .call(|connection| {
            connection.query_row("SELECT updates FROM session_refresh_audit", [], |row| {
                row.get::<_, i64>(0)
            })
        })
        .await
        .expect("effective refresh count is read");
    assert_eq!(updates, 1, "the conditional refresh updates the row once");
    database.close().await.unwrap();
}

#[tokio::test]
async fn a_failed_due_refresh_fails_session_authentication_closed() {
    let (_directory, database) = database().await;
    let (user_id, _) = create_admin(&database).await;
    let issued = web_session::issue(&database, &user_id).await.unwrap();
    database
        .call(|connection| {
            connection.execute(
                "UPDATE web_sessions SET last_used_at = datetime('now', '-16 minutes')",
                [],
            )?;
            connection.execute_batch(
                "CREATE TRIGGER refuse_session_refresh
                 BEFORE UPDATE OF last_used_at ON web_sessions
                 WHEN OLD.last_used_at < datetime('now', '-15 minutes')
                 BEGIN
                   SELECT RAISE(ABORT, 'forced refresh failure');
                 END;",
            )?;
            Ok(())
        })
        .await
        .expect("the stale session and failing trigger are installed");

    let result = web_session::authenticate(&database, &issued.session_token).await;
    assert!(
        matches!(result, Err(web_session::WebSessionError::Database(_))),
        "a refresh write failure remains a database authentication error: {result:?}"
    );
    database.close().await.unwrap();
}

#[tokio::test]
async fn a_twelve_hour_idle_session_is_rejected_without_refresh() {
    let (_directory, database) = database().await;
    let (user_id, _) = create_admin(&database).await;
    let issued = web_session::issue(&database, &user_id).await.unwrap();
    database
        .call(|connection| {
            connection.execute(
                "UPDATE web_sessions SET last_used_at = datetime('now', '-13 hours')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("the session is beyond its sliding idle window");
    let before = database.read_counts();

    assert!(
        web_session::authenticate(&database, &issued.session_token)
            .await
            .unwrap()
            .is_none()
    );
    let after = database.read_counts();
    assert_eq!(after.session_reads - before.session_reads, 1);
    database.close().await.unwrap();
}

#[tokio::test]
async fn password_reset_revokes_browser_sessions() {
    let (_directory, database) = database().await;
    let (user_id, _) = create_admin(&database).await;
    let issued = web_session::issue(&database, &user_id).await.unwrap();
    identity::reset_password(&database, "admin", "M002 replacement password 456")
        .await
        .expect("password reset succeeds");
    assert!(
        web_session::authenticate(&database, &issued.session_token)
            .await
            .unwrap()
            .is_none()
    );
    database.close().await.unwrap();
}

#[tokio::test]
async fn revoked_admin_session_cannot_commit_privileged_identity_or_budget_writes() {
    let (_directory, database) = database().await;
    let (admin_id, _) = create_admin(&database).await;
    identity::enable_managed(&database, &admin_id)
        .await
        .unwrap();
    let issued = web_session::issue(&database, &admin_id).await.unwrap();
    let principal = web_session::authenticate(&database, &issued.session_token)
        .await
        .unwrap()
        .expect("admin session is initially active");
    let member = identity::create_member(
        &database,
        &admin_id,
        "fenced-member",
        "M015 fenced member temporary password",
    )
    .await
    .unwrap();
    let credential =
        identity::issue_personal_api_token(&database, &admin_id, &member.id, "fenced member token")
            .await
            .unwrap();
    web_session::revoke(&database, &issued.session_token)
        .await
        .unwrap();

    assert!(
        identity::create_member_from_browser(
            &database,
            &principal,
            "must-not-exist",
            "M015 stale session temporary password",
        )
        .await
        .is_err()
    );
    assert!(
        identity::create_member_with_profile_from_browser(
            &database,
            &principal,
            "must-not-exist-with-profile",
            "M015 stale session temporary password",
            "default",
        )
        .await
        .is_err()
    );
    assert!(
        identity::set_user_enabled_from_browser(&database, &principal, &member.id, false,)
            .await
            .is_err()
    );
    assert!(
        identity::admin_reset_password_from_browser(
            &database,
            &principal,
            &member.id,
            "M015 stale session replacement password",
        )
        .await
        .is_err()
    );
    assert!(
        identity::issue_personal_api_token_from_browser(
            &database,
            &principal,
            &member.id,
            "must-not-be-issued",
        )
        .await
        .is_err()
    );
    assert!(
        identity::revoke_user_api_tokens_from_browser(&database, &principal, &member.id,)
            .await
            .is_err()
    );
    assert!(
        identity::revoke_user_credential_from_browser(
            &database,
            &principal,
            &member.id,
            "missing-credential",
        )
        .await
        .is_err()
    );
    assert!(
        identity::reset_password_from_browser(
            &database,
            &principal,
            "M015 stale session password replacement",
        )
        .await
        .is_err()
    );

    let limits = eggpool::user_budget::BudgetLimits {
        requests: Some(1),
        tokens: None,
        microdollars: None,
        concurrent: None,
        enforcement: eggpool::user_budget::BudgetEnforcement::Estimated,
    };
    let user_budgets = eggpool::user_budget::UserBudgetService::new(database.clone())
        .with_browser_admin_session(&principal);
    assert!(
        user_budgets
            .set_rule(
                &admin_id,
                &member.id,
                None,
                eggpool::user_budget::BudgetWindow::Day,
                limits,
            )
            .await
            .is_err()
    );
    let instance_budgets = eggpool::instance_budget::InstanceBudgetService::new(database.clone())
        .with_browser_admin_session(&principal);
    assert!(
        instance_budgets
            .set_rule(
                &admin_id,
                None,
                eggpool::user_budget::BudgetWindow::Day,
                limits,
            )
            .await
            .is_err()
    );

    let users = identity::list_users(&database).await.unwrap();
    assert!(!users.iter().any(|user| {
        matches!(
            user.username.as_str(),
            "must-not-exist" | "must-not-exist-with-profile"
        )
    }));
    assert_eq!(
        users
            .iter()
            .find(|user| user.id == member.id)
            .expect("member remains present")
            .state,
        "active"
    );
    assert!(
        identity::verify_api_token_principal(&database, &credential.token)
            .await
            .unwrap()
            .is_some(),
        "stale admin requests do not revoke member credentials"
    );
    assert!(user_budgets.rules(&member.id).await.unwrap().is_empty());
    assert!(instance_budgets.rules().await.unwrap().is_empty());
    database.close().await.unwrap();
}

#[tokio::test]
async fn expired_sessions_and_disabled_users_are_rejected() {
    let (_directory, database) = database().await;
    let (user_id, _) = create_admin(&database).await;
    let expired = web_session::issue(&database, &user_id).await.unwrap();
    database
        .call(|connection| {
            connection.execute(
                "UPDATE web_sessions SET expires_at = datetime('now', '-1 second')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    assert!(
        web_session::authenticate(&database, &expired.session_token)
            .await
            .unwrap()
            .is_none()
    );

    let active = web_session::issue(&database, &user_id).await.unwrap();
    database
        .call(move |connection| {
            connection.execute(
                "UPDATE users SET state = 'disabled' WHERE id = ?1",
                [&user_id],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    assert!(
        web_session::authenticate(&database, &active.session_token)
            .await
            .unwrap()
            .is_none()
    );
    database.close().await.unwrap();
}

#[test]
fn login_throttle_is_bounded_by_username_across_peers() {
    let username = format!("login-test-{}", std::process::id());
    let peer = Some("192.0.2.19".parse().unwrap());
    let other_peer = Some("198.51.100.19".parse().unwrap());
    assert!(web_session::login_allowed(&username, peer));
    for _ in 0..10 {
        web_session::record_login_failure(&username, peer);
    }
    assert!(!web_session::login_allowed(&username, peer));
    assert!(!web_session::login_allowed(&format!(" {username} "), peer));
    // The account's budget is the account's, not the pair's: a different
    // source address does not buy a fresh budget for the same username.
    assert!(!web_session::login_allowed(&username, other_peer));
}

#[test]
fn personal_token_failures_are_bounded_per_peer_before_database_lookup() {
    let peer = Some("203.0.113.71".parse().unwrap());
    let other_peer = Some("203.0.113.72".parse().unwrap());
    for _ in 0..30 {
        assert!(web_session::personal_token_attempt_allowed(peer));
        web_session::record_personal_token_failure(peer);
    }
    assert!(!web_session::personal_token_attempt_allowed(peer));
    assert!(web_session::personal_token_attempt_allowed(other_peer));
}

async fn http_request(address: std::net::SocketAddr, raw: &str) -> String {
    let target = raw.split_whitespace().nth(1).unwrap_or("unknown");
    let mut stream = TcpStream::connect(address).await.expect("connect");
    stream
        .write_all(raw.as_bytes())
        .await
        .expect("write request");
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut response))
        .await
        .unwrap_or_else(|_| panic!("request to {target} did not finish"))
        .expect("read response");
    String::from_utf8_lossy(&response).into_owned()
}

async fn bearer_request(
    address: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: &str,
    token: &str,
) -> String {
    let body_headers = if body.is_empty() {
        String::new()
    } else {
        format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        )
    };
    http_request(
        address,
        &format!(
            "{method} {path} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\n{body_headers}Connection: close\r\n\r\n{body}"
        ),
    )
    .await
}

fn assert_html_security_headers(response: &str) {
    let headers = response
        .split_once("\r\n\r\n")
        .expect("HTTP response includes headers and body")
        .0
        .to_ascii_lowercase();
    for expected in [
        "x-content-type-options: nosniff",
        "referrer-policy: same-origin",
        "x-frame-options: deny",
        "content-security-policy: frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
    ] {
        assert!(headers.contains(expected), "missing {expected}: {response}");
    }
}

async fn set_agent_scopes(database: &Database, token: &str, scopes: &'static str) {
    let principal = identity::verify_api_token_principal(database, token)
        .await
        .expect("issued token verifies")
        .expect("issued token is active");
    let credential_id = principal
        .credential_id
        .expect("agent token has a credential id");
    database
        .call(move |connection| {
            connection.execute(
                "UPDATE user_credentials SET scopes = ?1 WHERE id = ?2 AND revoked_at IS NULL",
                (scopes, credential_id),
            )?;
            Ok(())
        })
        .await
        .expect("test fixture narrows token scopes");
}

fn cookie(response: &str, name: &str) -> String {
    response
        .lines()
        .find_map(|line| {
            let (header, value) = line.split_once(':')?;
            if !header.eq_ignore_ascii_case("set-cookie") {
                return None;
            }
            value
                .trim()
                .split(';')
                .next()?
                .strip_prefix(&format!("{name}="))
                .map(str::to_owned)
        })
        .expect("cookie is set")
}

#[tokio::test]
async fn legacy_public_dashboard_stays_available_without_a_sign_in_redirect() {
    let (_directory, database) = database().await;
    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = Some("legacy-server-key-0123456789".into());
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "legacy-dashboard-test".to_owned(),
        1,
    )
    .await
    .expect("initial generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("listener");
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let dashboard = http_request(
        address,
        &format!("GET / HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert!(dashboard.starts_with("HTTP/1.1 200"), "{dashboard}");
    assert!(dashboard.contains("Overview"), "{dashboard}");
    assert!(
        !dashboard.to_ascii_lowercase().contains("location: /login"),
        "{dashboard}"
    );

    let legacy_models = bearer_request(
        address,
        "GET",
        "/v1/models",
        "",
        "legacy-server-key-0123456789",
    )
    .await;
    assert!(
        legacy_models.starts_with("HTTP/1.1 200"),
        "legacy shared-key access is outside the agent-scope gate: {legacy_models}"
    );
    let invalid_legacy_key = bearer_request(
        address,
        "GET",
        "/api/status",
        "",
        "invalid-legacy-shared-key-0123456789",
    )
    .await;
    assert!(
        invalid_legacy_key.starts_with("HTTP/1.1 401"),
        "invalid legacy shared key is refused: {invalid_legacy_key}"
    );
    let legacy_admin_audit = bearer_request(
        address,
        "GET",
        "/admin/audit",
        "",
        "legacy-server-key-0123456789",
    )
    .await;
    assert!(
        legacy_admin_audit.starts_with("HTTP/1.1 401"),
        "legacy mode still requires a browser session for admin paths: {legacy_admin_audit}"
    );

    handle.request_shutdown(ShutdownReason::Requested);
    let shutdown = task.await.unwrap().unwrap();
    assert!(
        shutdown.database_closed,
        "server closes its process database"
    );
    let reopened = reopen_database(&_directory).await;
    let legacy_session_refusals: i64 = reopened
        .call(|connection| {
            connection.query_row(
                "SELECT COALESCE(SUM(event_count), 0) FROM security_events \
                 WHERE event_code = 'session_rejected' AND principal_kind = 'browser_session'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("legacy session refusal audit is durable");
    assert!(
        legacy_session_refusals >= 1,
        "legacy browser-session refusal was recorded"
    );
    let legacy_key_refusals: i64 = reopened
        .call(|connection| {
            connection.query_row(
                "SELECT COALESCE(SUM(event_count), 0) FROM security_events \
                 WHERE event_code = 'legacy_shared_key_rejected' \
                   AND outcome = 'refused' \
                   AND principal_kind = 'legacy_shared_key' \
                   AND user_id IS NULL",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("legacy key refusal audit is durable");
    assert_eq!(
        legacy_key_refusals, 1,
        "invalid legacy shared-key refusal was recorded without a user identifier"
    );
    reopened.close().await.unwrap();
}

#[tokio::test]
async fn agent_scope_enforcement_is_token_only_and_preserves_all_mapped_paths() {
    let (_directory, database) = database().await;
    let (admin_id, full_scope_token) = create_admin(&database).await;
    identity::enable_managed(&database, &admin_id)
        .await
        .unwrap();
    let inference_token =
        identity::issue_personal_api_token(&database, &admin_id, &admin_id, "inference-only")
            .await
            .expect("issue inference-only fixture");
    let discovery_token =
        identity::issue_personal_api_token(&database, &admin_id, &admin_id, "discovery-only")
            .await
            .expect("issue discovery-only fixture");
    set_agent_scopes(&database, &inference_token.token, "inference").await;
    set_agent_scopes(&database, &discovery_token.token, "discovery").await;

    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "scope-enforcement-test".to_owned(),
        1,
    )
    .await
    .expect("initial generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("listener");
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let inference_paths = [
        ("POST", "/v1/chat/completions", "not-json"),
        ("POST", "/v1/messages", "not-json"),
        ("POST", "/v1/responses", "not-json"),
        ("POST", "/v1/responses/compact", "not-json"),
        ("POST", "/v1/embeddings", "not-json"),
        ("GET", "/api/user-budget", ""),
    ];
    for token in [&full_scope_token, &inference_token.token] {
        for (method, path, body) in inference_paths {
            let response = bearer_request(address, method, path, body, token).await;
            assert!(
                !response.starts_with("HTTP/1.1 403"),
                "inference scope must permit {path}: {response}"
            );
        }
    }

    let full_models = bearer_request(address, "GET", "/v1/models", "", &full_scope_token).await;
    assert!(full_models.starts_with("HTTP/1.1 200"), "{full_models}");
    let full_profile = bearer_request(
        address,
        "GET",
        "/api/integrations/v1/profile",
        "",
        &full_scope_token,
    )
    .await;
    assert!(
        !full_profile.starts_with("HTTP/1.1 403"),
        "full scope retains integration-profile access: {full_profile}"
    );

    let inference_models =
        bearer_request(address, "GET", "/v1/models", "", &inference_token.token).await;
    assert_scope_denial(&inference_models, "discovery", &inference_token.token);
    let inference_profile = bearer_request(
        address,
        "GET",
        "/api/integrations/v1/profile",
        "",
        &inference_token.token,
    )
    .await;
    assert_scope_denial(&inference_profile, "integrations", &inference_token.token);

    let unknown = bearer_request(
        address,
        "GET",
        "/v1/not-a-route",
        "",
        &discovery_token.token,
    )
    .await;
    assert!(
        unknown.starts_with("HTTP/1.1 404"),
        "unknown route stays 404: {unknown}"
    );
    let requests_before_denial: i64 = database
        .call(|connection| {
            connection.query_row("SELECT COUNT(*) FROM requests", [], |row| row.get(0))
        })
        .await
        .expect("request count before scope denial");
    let peer = Some("127.0.0.1".parse().expect("loopback IP"));
    let throttle_was_allowed = web_session::personal_token_attempt_allowed(peer);
    let discovery_inference = bearer_request(
        address,
        "POST",
        "/v1/chat/completions",
        "not-json",
        &discovery_token.token,
    )
    .await;
    assert_scope_denial(&discovery_inference, "inference", &discovery_token.token);
    let requests_after_denial: i64 = database
        .call(|connection| {
            connection.query_row("SELECT COUNT(*) FROM requests", [], |row| row.get(0))
        })
        .await
        .expect("request count after scope denial");
    assert_eq!(requests_after_denial, requests_before_denial);
    assert_eq!(
        web_session::personal_token_attempt_allowed(peer),
        throttle_was_allowed,
        "scope denial does not consume token-throttle budget"
    );
    assert!(
        identity::verify_api_token_principal(&database, &discovery_token.token)
            .await
            .expect("token remains verifiable")
            .is_some(),
        "scope denial does not revoke the token"
    );
    let discovery_models =
        bearer_request(address, "GET", "/v1/models", "", &discovery_token.token).await;
    assert!(
        discovery_models.starts_with("HTTP/1.1 200"),
        "{discovery_models}"
    );

    handle.request_shutdown(ShutdownReason::Requested);
    let shutdown = task.await.unwrap().unwrap();
    assert!(
        shutdown.database_closed,
        "server closes its process database"
    );
    let reopened = reopen_database(&_directory).await;
    let scope_events: i64 = reopened
        .call(|connection| {
            connection.query_row(
                "SELECT COALESCE(SUM(event_count), 0) FROM security_events WHERE event_code = 'scope_denied'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("scope-denial event is durable");
    assert!(
        scope_events >= 3,
        "scope denials were recorded: {scope_events}"
    );
    reopened.close().await.unwrap();
}

fn assert_scope_denial(response: &str, denied_scope: &str, token: &str) {
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    let body = response
        .split_once("\r\n\r\n")
        .expect("HTTP response includes a body")
        .1;
    assert!(body.contains("required_scope_missing"), "{body}");
    assert!(
        !body.contains(denied_scope),
        "scope names are not echoed: {body}"
    );
    assert!(!body.contains(token), "token values are not echoed: {body}");
}

#[tokio::test]
async fn managed_browser_login_account_csrf_and_logout_work_over_loopback() {
    let (_directory, database) = database().await;
    let (user_id, agent_token) = create_admin(&database).await;
    identity::enable_managed(&database, &user_id).await.unwrap();

    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    let candidate =
        RuntimeGenerationFactory::prepare(&process, config.clone(), "session-test".to_owned(), 1)
            .await
            .expect("initial generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("listener");
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });
    let origin = format!("http://{address}");

    let public_dashboard = http_request(
        address,
        &format!("GET / HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert!(
        public_dashboard.starts_with("HTTP/1.1 303"),
        "{public_dashboard}"
    );
    assert!(
        public_dashboard
            .to_ascii_lowercase()
            .contains("location: /login"),
        "{public_dashboard}"
    );
    assert!(
        public_dashboard
            .to_ascii_lowercase()
            .contains("cache-control: no-store"),
        "{public_dashboard}"
    );
    assert!(
        !public_dashboard.contains("name=\"password\""),
        "{public_dashboard}"
    );
    let usage_handoff = http_request(
        address,
        &format!("GET /usage HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert!(usage_handoff.starts_with("HTTP/1.1 303"), "{usage_handoff}");
    assert!(
        usage_handoff
            .to_ascii_lowercase()
            .contains("location: /login"),
        "{usage_handoff}"
    );
    let models = http_request(
        address,
        &format!("GET /v1/models HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert!(models.starts_with("HTTP/1.1 401"), "{models}");
    assert!(models.contains("\"detail\""), "{models}");
    let budget = http_request(
        address,
        &format!("GET /api/user-budget HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert!(budget.starts_with("HTTP/1.1 401"), "{budget}");
    assert!(budget.contains("\"detail\""), "{budget}");
    let posted = http_request(
        address,
        &format!(
            "POST /account HTTP/1.1\r\nHost: {address}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ),
    )
    .await;
    assert!(posted.starts_with("HTTP/1.1 401"), "{posted}");
    assert!(!posted.starts_with("HTTP/1.1 303"), "{posted}");
    let agent_to_account = http_request(address, &format!(
        "GET /account HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {agent_token}\r\nConnection: close\r\n\r\n"
    )).await;
    assert!(
        agent_to_account.starts_with("HTTP/1.1 401"),
        "{agent_to_account}"
    );
    let agent_to_admin_api = http_request(address, &format!(
        "GET /api/status HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {agent_token}\r\nConnection: close\r\n\r\n"
    )).await;
    assert!(
        agent_to_admin_api.starts_with("HTTP/1.1 401"),
        "{agent_to_admin_api}"
    );

    let login_page = http_request(
        address,
        &format!("GET /login HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert!(login_page.starts_with("HTTP/1.1 200"), "{login_page}");
    assert_html_security_headers(&login_page);
    assert!(login_page.contains("name=\"password\""), "{login_page}");

    let bad_origin_form = "username=admin&password=not-used";
    let bad_origin_login = http_request(address, &format!(
        "POST /login HTTP/1.1\r\nHost: {address}\r\nOrigin: https://cross-origin.invalid\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{bad_origin_form}", bad_origin_form.len()
    )).await;
    assert!(
        bad_origin_login.starts_with("HTTP/1.1 403"),
        "{bad_origin_login}"
    );

    let failed_form = "username=admin&password=deliberately+incorrect+password";
    let failed_login = http_request(address, &format!(
        "POST /login HTTP/1.1\r\nHost: {address}\r\nOrigin: {origin}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{failed_form}", failed_form.len()
    )).await;
    assert!(failed_login.starts_with("HTTP/1.1 401"), "{failed_login}");

    for _ in 0..10 {
        web_session::record_login_failure(
            "security-event-throttle",
            Some("127.0.0.1".parse().unwrap()),
        );
    }
    let throttle_form = "username=security-event-throttle&password=not-checked";
    let throttled_login = http_request(address, &format!(
        "POST /login HTTP/1.1\r\nHost: {address}\r\nOrigin: {origin}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{throttle_form}", throttle_form.len()
    )).await;
    assert!(
        throttled_login.starts_with("HTTP/1.1 429"),
        "{throttled_login}"
    );

    let form = "username=admin&password=M002+strong+test+passphrase";
    let login = http_request(address, &format!(
        "POST /login HTTP/1.1\r\nHost: {address}\r\nOrigin: {origin}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{form}", form.len()
    )).await;
    assert!(login.starts_with("HTTP/1.1 303"), "{login}");
    assert!(login.to_ascii_lowercase().contains("httponly"), "{login}");
    assert!(
        login.to_ascii_lowercase().contains("samesite=lax"),
        "{login}"
    );
    let session = cookie(&login, "eggpool_session");
    let csrf = cookie(&login, "eggpool_csrf");
    let cookie_header = format!("eggpool_session={session}; eggpool_csrf={csrf}");

    let account = http_request(address, &format!("GET /account HTTP/1.1\r\nHost: {address}\r\nCookie: {cookie_header}\r\nConnection: close\r\n\r\n")).await;
    assert!(account.starts_with("HTTP/1.1 200"), "{account}");
    assert_html_security_headers(&account);
    assert!(
        account
            .to_ascii_lowercase()
            .contains("cache-control: no-store"),
        "authenticated account pages are not cacheable: {account}"
    );
    assert!(account.contains("Change password"), "{account}");

    // A forced first-login password change is available without JavaScript
    // and invalidates the browser session when completed.
    database
        .call(|connection| {
            connection.execute(
                "UPDATE users SET must_change_password = 1 WHERE username = 'admin'",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let forced = http_request(address, &format!("GET / HTTP/1.1\r\nHost: {address}\r\nCookie: {cookie_header}\r\nConnection: close\r\n\r\n")).await;
    assert!(forced.starts_with("HTTP/1.1 303"), "{forced}");
    assert!(forced.contains("/account?password=required"), "{forced}");
    let forced_account = http_request(address, &format!("GET /account HTTP/1.1\r\nHost: {address}\r\nCookie: {cookie_header}\r\nConnection: close\r\n\r\n")).await;
    assert!(
        forced_account.contains("Change your password to continue."),
        "{forced_account}"
    );

    let new_password = "M002 new test password 789";
    let change_body = format!(
        "current_password=M002+strong+test+passphrase&new_password=M002+new+test+password+789&csrf={csrf}"
    );
    let changed = http_request(address, &format!(
        "POST /account/password HTTP/1.1\r\nHost: {address}\r\nOrigin: {origin}\r\nCookie: {cookie_header}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{change_body}", change_body.len()
    )).await;
    assert!(changed.starts_with("HTTP/1.1 303"), "{changed}");
    assert!(
        web_session::authenticate(&database, &session)
            .await
            .unwrap()
            .is_none(),
        "password change revokes current session"
    );
    let relogin_form = format!("username=admin&password={}", new_password.replace(' ', "+"));
    let relogin = http_request(address, &format!(
        "POST /login HTTP/1.1\r\nHost: {address}\r\nOrigin: {origin}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{relogin_form}", relogin_form.len()
    )).await;
    assert!(relogin.starts_with("HTTP/1.1 303"), "{relogin}");

    let session = cookie(&relogin, "eggpool_session");
    let csrf = cookie(&relogin, "eggpool_csrf");
    let cookie_header = format!("eggpool_session={session}; eggpool_csrf={csrf}");

    let missing_body = "csrf=";
    let missing_csrf = http_request(address, &format!(
        "POST /logout HTTP/1.1\r\nHost: {address}\r\nOrigin: {origin}\r\nCookie: {cookie_header}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{missing_body}", missing_body.len()
    )).await;
    assert!(missing_csrf.starts_with("HTTP/1.1 403"), "{missing_csrf}");

    let logout_body = format!("csrf={csrf}");
    let logout = http_request(address, &format!(
        "POST /logout HTTP/1.1\r\nHost: {address}\r\nOrigin: {origin}\r\nCookie: {cookie_header}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{logout_body}", logout_body.len()
    )).await;
    assert!(logout.starts_with("HTTP/1.1 303"), "{logout}");

    let stale = http_request(address, &format!("GET /account HTTP/1.1\r\nHost: {address}\r\nCookie: {cookie_header}\r\nConnection: close\r\n\r\n")).await;
    assert!(stale.starts_with("HTTP/1.1 401"), "{stale}");

    let expected_codes = [
        "sign_in_succeeded",
        "sign_in_failed",
        "sign_in_throttled",
        "csrf_rejected",
        "origin_rejected",
        "session_rejected",
        "agent_token_rejected",
    ];
    let events = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let rows: Vec<(String, String, String, Option<String>, i64)> = database
                .call(|connection| {
                    let mut statement = connection.prepare(
                        "SELECT event_code, outcome, principal_kind, user_id, event_count FROM security_events",
                    )?;
                    statement
                        .query_map([], |row| {
                            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?))
                        })?
                        .collect::<Result<Vec<_>, _>>()
                })
                .await
                .expect("security events are readable");
            if expected_codes
                .iter()
                .all(|code| rows.iter().any(|row| row.0 == *code))
            {
                break rows;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("process-owned writer drains the event queue");
    for code in expected_codes {
        assert!(
            events.iter().any(|row| row.0 == code),
            "missing {code}: {events:?}"
        );
    }
    assert!(events.iter().any(|row| {
        row.0 == "sign_in_failed" && row.1 == "refused" && row.2 == "anonymous" && row.4 == 1
    }));
    assert!(events.iter().any(|row| {
        row.0 == "sign_in_throttled" && row.1 == "throttled" && row.2 == "anonymous"
    }));
    assert!(events.iter().any(|row| {
        row.0 == "sign_in_succeeded" && row.1 == "success" && row.2 == "browser_session"
    }));
    let event_columns: Vec<String> = database
        .call(|connection| {
            let mut statement = connection.prepare("PRAGMA table_info(security_events)")?;
            statement
                .query_map([], |row| row.get(1))?
                .collect::<Result<Vec<_>, _>>()
        })
        .await
        .unwrap();
    assert_eq!(
        event_columns,
        vec![
            "id",
            "window_start",
            "event_code",
            "outcome",
            "principal_kind",
            "user_id",
            "event_count"
        ]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>()
    );
    let serialized_events = format!("{events:?}");
    for secret in [
        "M002 strong test passphrase",
        "deliberately incorrect password",
        "not-checked",
        &agent_token,
        &session,
    ] {
        assert!(!serialized_events.contains(secret));
    }

    handle.request_shutdown(ShutdownReason::Requested);
    task.await.unwrap().unwrap();
    let persisted_path = _directory.path().join("eggpool.sqlite3");
    database.close().await.unwrap();

    let reopened = Database::open(DatabaseConfig {
        path: persisted_path.to_string_lossy().into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database reopens after server shutdown");
    MigrationRunner::new(&reopened)
        .run()
        .await
        .expect("existing event schema survives restart");
    let persisted_events: i64 = reopened
        .call(|connection| {
            connection.query_row("SELECT COUNT(*) FROM security_events", [], |row| row.get(0))
        })
        .await
        .expect("security events survive reopen");
    assert!(persisted_events > 0, "shutdown flush persists audit rows");
    reopened.close().await.unwrap();
}

#[tokio::test]
async fn trusted_reverse_proxy_can_complete_secure_browser_login() {
    let (_directory, database) = database().await;
    let (user_id, _) = create_admin(&database).await;
    identity::enable_managed(&database, &user_id).await.unwrap();

    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    config.security.trusted_proxies = vec!["127.0.0.1".to_owned()];
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "proxy-session-test".to_owned(),
        1,
    )
    .await
    .expect("initial generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("listener");
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });
    let origin = format!("https://{address}");
    let form = "username=admin&password=M002+strong+test+passphrase";
    let login = http_request(address, &format!(
        "POST /login HTTP/1.1\r\nHost: {address}\r\nOrigin: {origin}\r\nX-Forwarded-Proto: https\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{form}", form.len()
    )).await;

    assert!(login.starts_with("HTTP/1.1 303"), "{login}");
    assert!(
        login.to_ascii_lowercase().contains("eggpool_session=")
            && login.to_ascii_lowercase().contains("; secure"),
        "trusted proxy login must issue a Secure session cookie: {login}"
    );
    handle.request_shutdown(ShutdownReason::Requested);
    task.await.unwrap().unwrap();
    database.close().await.unwrap();
}

#[tokio::test]
async fn browser_sessions_can_read_scoped_user_budget_api() {
    let (_directory, database) = database().await;
    let (admin_id, _) = create_admin(&database).await;
    identity::enable_managed(&database, &admin_id)
        .await
        .unwrap();
    identity::reset_password(&database, "admin", "M015 budget api admin password")
        .await
        .unwrap();
    let member = identity::create_member(
        &database,
        &admin_id,
        "budget-api-member",
        "M015 budget api member temporary password",
    )
    .await
    .unwrap();
    let other_member = identity::create_member(
        &database,
        &admin_id,
        "budget-api-other",
        "M015 budget api other temporary password",
    )
    .await
    .unwrap();
    identity::reset_password(
        &database,
        "budget-api-member",
        "M015 budget api member password",
    )
    .await
    .unwrap();
    identity::reset_password(
        &database,
        "budget-api-other",
        "M015 budget api other password",
    )
    .await
    .unwrap();

    let limits = eggpool::user_budget::BudgetLimits {
        requests: Some(5),
        tokens: None,
        microdollars: None,
        concurrent: None,
        enforcement: eggpool::user_budget::BudgetEnforcement::Estimated,
    };
    let budgets = eggpool::user_budget::UserBudgetService::new(database.clone());
    budgets
        .set_rule(
            &admin_id,
            &member.id,
            None,
            eggpool::user_budget::BudgetWindow::Day,
            limits,
        )
        .await
        .unwrap();
    let other_limits = eggpool::user_budget::BudgetLimits {
        requests: Some(10),
        ..limits
    };
    budgets
        .set_rule(
            &admin_id,
            &other_member.id,
            None,
            eggpool::user_budget::BudgetWindow::Day,
            other_limits,
        )
        .await
        .unwrap();
    eggpool::instance_budget::InstanceBudgetService::new(database.clone())
        .set_rule(
            &admin_id,
            None,
            eggpool::user_budget::BudgetWindow::Day,
            limits,
        )
        .await
        .unwrap();

    let member_session = web_session::issue(&database, &member.id).await.unwrap();
    let admin_session = web_session::issue(&database, &admin_id).await.unwrap();
    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = Some("configured-shared-key-for-budget-api-test".into());
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "browser-budget-api-test".to_owned(),
        1,
    )
    .await
    .expect("initial generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let member_response = http_request(
        address,
        &format!(
            "GET /api/user-budget HTTP/1.1\r\nHost: {address}\r\nCookie: eggpool_session={}\r\nConnection: close\r\n\r\n",
            member_session.session_token
        ),
    )
    .await;
    assert!(
        member_response.starts_with("HTTP/1.1 200"),
        "{member_response}"
    );
    assert!(
        member_response
            .to_ascii_lowercase()
            .contains("cache-control: no-store"),
        "browser budget response must not be cached: {member_response}"
    );
    assert!(
        member_response.contains("\"max_requests\":5"),
        "{member_response}"
    );
    assert!(
        member_response.contains("instance_rules")
            && !member_response.contains("instance_usage")
            && !member_response.contains("\"max_requests\":10"),
        "members see the shared ceiling configuration and not another user's rules or instance usage: {member_response}"
    );

    let denied = http_request(
        address,
        &format!(
            "GET /api/user-budget?user_id={} HTTP/1.1\r\nHost: {address}\r\nCookie: eggpool_session={}\r\nConnection: close\r\n\r\n",
            other_member.id, member_session.session_token
        ),
    )
    .await;
    assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");

    let admin_response = http_request(
        address,
        &format!(
            "GET /api/user-budget?user_id={} HTTP/1.1\r\nHost: {address}\r\nCookie: eggpool_session={}\r\nConnection: close\r\n\r\n",
            member.id, admin_session.session_token
        ),
    )
    .await;
    assert!(
        admin_response.starts_with("HTTP/1.1 200"),
        "{admin_response}"
    );
    assert!(
        admin_response.contains("instance_rules") && admin_response.contains("instance_usage"),
        "{admin_response}"
    );
    assert!(
        admin_response.contains("\"max_requests\":5"),
        "{admin_response}"
    );

    handle.request_shutdown(ShutdownReason::Requested);
    task.await.unwrap().unwrap();
    database.close().await.unwrap();
}

#[tokio::test]
async fn token_guess_throttle_runs_before_access_state_and_database_lookup() {
    let (_directory, database) = database().await;
    let (admin_id, _) = create_admin(&database).await;
    identity::enable_managed(&database, &admin_id)
        .await
        .unwrap();

    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = Some("legacy-shared-key-for-test-only".into());
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    let candidate =
        RuntimeGenerationFactory::prepare(&process, config.clone(), "token-test".to_owned(), 1)
            .await
            .expect("initial generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("listener");
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let before_missing = database.stats().calls;
    let missing = http_request(
        address,
        &format!("GET /v1/models HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert!(missing.starts_with("HTTP/1.1 401"), "{missing}");
    assert_eq!(
        database.stats().calls,
        before_missing,
        "missing credentials are rejected before the access-state read when the shared key is configured"
    );
    let stale_shared_key = http_request(address, &format!(
        "GET /v1/models HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer legacy-shared-key-for-test-only\r\nConnection: close\r\n\r\n"
    )).await;
    assert!(
        stale_shared_key.starts_with("HTTP/1.1 401"),
        "{stale_shared_key}"
    );

    for index in 0..30_u64 {
        let token = format!("epk1_{index:016x}_{:064x}", index + 1);
        let response = http_request(address, &format!(
            "GET /v1/models HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
        )).await;
        assert!(response.starts_with("HTTP/1.1 401"), "{response}");
    }
    let before_blocked = database.stats().calls;
    let blocked_token = format!("epk1_{:016x}_{:064x}", 31_u64, 32_u64);
    let blocked = http_request(address, &format!(
        "GET /v1/models HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {blocked_token}\r\nConnection: close\r\n\r\n"
    )).await;
    assert!(blocked.starts_with("HTTP/1.1 401"), "{blocked}");
    assert_eq!(
        database.stats().calls,
        before_blocked,
        "the exhausted peer bucket rejects before any SQLite operation"
    );

    handle.request_shutdown(ShutdownReason::Requested);
    task.await.unwrap().unwrap();
    database.close().await.unwrap();
}

#[tokio::test]
async fn agent_token_scopes_gate_only_the_documented_agent_surfaces() {
    let (_directory, database) = database().await;
    let (admin_id, _) = create_admin(&database).await;
    identity::enable_managed(&database, &admin_id)
        .await
        .unwrap();
    let all_scopes =
        identity::issue_personal_api_token(&database, &admin_id, &admin_id, "scope matrix full")
            .await
            .unwrap();
    let narrowed = identity::issue_personal_api_token(
        &database,
        &admin_id,
        &admin_id,
        "scope matrix narrowed",
    )
    .await
    .unwrap();

    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "agent-scope-test".to_owned(),
        1,
    )
    .await
    .expect("initial generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("process tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let all_scope_surfaces = [
        ("POST", "/v1/chat/completions", "{}"),
        ("POST", "/v1/messages", "{}"),
        ("POST", "/v1/responses", "{}"),
        ("POST", "/v1/responses/compact", "{}"),
        ("POST", "/v1/embeddings", "{}"),
        ("GET", "/v1/models", ""),
        ("GET", "/api/user-budget", ""),
        ("GET", "/api/integrations/v1/profile", ""),
    ];
    for (method, path, body) in all_scope_surfaces {
        let response = bearer_request(address, method, path, body, &all_scopes.token).await;
        assert!(
            !response.contains("required_scope_missing"),
            "full-scope token retains access to {path}: {response}"
        );
    }

    set_agent_scopes(&database, &narrowed.token, "inference").await;
    let budget = bearer_request(address, "GET", "/api/user-budget", "", &narrowed.token).await;
    assert!(budget.starts_with("HTTP/1.1 200"), "{budget}");
    let inference = bearer_request(
        address,
        "POST",
        "/v1/chat/completions",
        "{}",
        &narrowed.token,
    )
    .await;
    assert!(!inference.contains("required_scope_missing"), "{inference}");
    for path in ["/v1/models", "/api/integrations/v1/profile"] {
        let denied = bearer_request(address, "GET", path, "", &narrowed.token).await;
        assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
        assert!(
            denied.contains("required_scope_missing"),
            "scope denial has a typed code: {denied}"
        );
        for scope in ["inference", "discovery", "integrations"] {
            assert!(
                !denied.contains(scope),
                "response must not echo scopes: {denied}"
            );
        }
    }
    assert!(
        identity::verify_api_token_principal(&database, &narrowed.token)
            .await
            .unwrap()
            .is_some(),
        "scope denials neither revoke the token nor consume token-failure state"
    );

    set_agent_scopes(&database, &narrowed.token, "discovery").await;
    let models = bearer_request(address, "GET", "/v1/models", "", &narrowed.token).await;
    assert!(models.starts_with("HTTP/1.1 200"), "{models}");
    let denied_inference = bearer_request(
        address,
        "POST",
        "/v1/chat/completions",
        "{}",
        &narrowed.token,
    )
    .await;
    assert!(
        denied_inference.starts_with("HTTP/1.1 403"),
        "{denied_inference}"
    );
    assert!(
        denied_inference.contains("required_scope_missing"),
        "{denied_inference}"
    );

    set_agent_scopes(&database, &narrowed.token, "integrations").await;
    let profile = bearer_request(
        address,
        "GET",
        "/api/integrations/v1/profile",
        "",
        &narrowed.token,
    )
    .await;
    assert!(!profile.contains("required_scope_missing"), "{profile}");
    let unknown = bearer_request(address, "GET", "/v1/not-a-route", "", &narrowed.token).await;
    assert!(unknown.starts_with("HTTP/1.1 404"), "{unknown}");
    assert!(!unknown.contains("required_scope_missing"), "{unknown}");

    let session = web_session::issue(&database, &admin_id).await.unwrap();
    let browser_budget = http_request(
        address,
        &format!(
            "GET /api/user-budget HTTP/1.1\r\nHost: {address}\r\nCookie: eggpool_session={}\r\nConnection: close\r\n\r\n",
            session.session_token
        ),
    )
    .await;
    assert!(
        browser_budget.starts_with("HTTP/1.1 200"),
        "browser-session budget access remains unchanged: {browser_budget}"
    );

    handle.request_shutdown(ShutdownReason::Requested);
    task.await.unwrap().unwrap();
    database.close().await.unwrap();
}

#[test]
fn local_login_throttle_clear_scopes_to_one_account_and_keeps_ip_budgets() {
    let suffix = std::process::id();
    let account = format!("m036-clear-a-{suffix}");
    let other = format!("m036-clear-b-{suffix}");
    let peer_a = Some("192.0.2.61".parse().unwrap());
    let peer_b = Some("192.0.2.62".parse().unwrap());
    for _ in 0..10 {
        web_session::record_login_failure(&account, peer_a);
    }
    assert!(!web_session::login_allowed(&account, peer_a));
    web_session::clear_login_failures(&account);
    assert!(
        web_session::login_allowed(&account, peer_a),
        "clearing the account removes only that account budget"
    );
    for _ in 0..10 {
        web_session::record_login_failure(&account, peer_a);
    }
    for _ in 0..10 {
        web_session::record_login_failure(&other, peer_b);
    }
    web_session::clear_login_failures(&other);
    assert!(
        web_session::login_allowed(&other, peer_b),
        "clearing another account restores that account"
    );
    assert!(
        !web_session::login_allowed(&account, peer_a),
        "clearing a different account never restores this account"
    );
    let token_peer = Some("192.0.2.63".parse().unwrap());
    for _ in 0..30 {
        web_session::record_personal_token_failure(token_peer);
    }
    assert!(!web_session::personal_token_attempt_allowed(token_peer));
    web_session::clear_login_failures(&account);
    assert!(
        !web_session::personal_token_attempt_allowed(token_peer),
        "clearing a login account never clears a personal-token peer budget"
    );
}
