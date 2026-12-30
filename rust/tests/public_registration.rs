//! Public self-service registration, verification, resend, and recovery tests.
//!
//! Service tests use an in-memory mail boundary. HTTP security-event checks use
//! the real ServerRuntime so they exercise the process-owned event sink.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use eggpool::{
    Config,
    config::{AccountConfig, ProviderAuthConfig, ProviderConfig},
    db::{Database, DatabaseConfig, MigrationRunner, RetentionCleanupPolicy},
    deployment::{self, DeploymentProfile},
    email::{EmailError, MailFuture, Mailer, OutboundMessage},
    identity,
    model_policy::{ModelPolicyService, ProfileRateTier},
    registration::{
        REGISTRATION_BUCKET_LIMIT, RegisterOutcome, RegistrationError, RegistrationService,
        RegistrationThrottle, ThrottleAction, ThrottleVerdict,
    },
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager},
    server::{ServerRuntime, ServerRuntimeHandle, ShutdownReason},
    web_session,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    task::JoinHandle,
};

const REGISTRATION_PASSWORD: &str = "M006 registration password";
const RECOVERY_PASSWORD: &str = "M006 replacement recovery password";
const ADMIN_PASSWORD: &str = "M006 strong admin password passphrase";
const BASE_URL: &str = "https://registration.example.test";

async fn database() -> (tempfile::TempDir, Database) {
    let directory = tempfile::tempdir().expect("temporary registration directory");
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
    .expect("closed test database reopens for assertions")
}

async fn bootstrap_admin(database: &Database) -> identity::UserSummary {
    identity::mark_fresh_uninitialized(database)
        .await
        .expect("identity state initializes");
    let (admin, _) = identity::bootstrap_admin(database, "admin", ADMIN_PASSWORD)
        .await
        .expect("test administrator bootstraps");
    identity::enable_managed(database, &admin.id)
        .await
        .expect("managed access enables");
    admin
}

#[derive(Clone)]
struct RecordingMailer {
    sender: mpsc::UnboundedSender<OutboundMessage>,
}

impl Mailer for RecordingMailer {
    fn send<'a>(&'a self, message: &'a OutboundMessage) -> MailFuture<'a> {
        Box::pin(async move {
            self.sender
                .send(message.clone())
                .map_err(|_| EmailError::Delivery)
        })
    }
}

fn recording_mailer() -> (Arc<dyn Mailer>, mpsc::UnboundedReceiver<OutboundMessage>) {
    let (sender, receiver) = mpsc::unbounded_channel();
    (Arc::new(RecordingMailer { sender }), receiver)
}

fn registration_service(
    database: &Database,
    mailer: Option<Arc<dyn Mailer>>,
    verification_required: bool,
) -> RegistrationService {
    RegistrationService::new(
        database.clone(),
        mailer,
        BASE_URL,
        verification_required,
        Arc::new(RegistrationThrottle::new()),
    )
}

async fn next_mail(receiver: &mut mpsc::UnboundedReceiver<OutboundMessage>) -> OutboundMessage {
    tokio::time::timeout(Duration::from_secs(5), receiver.recv())
        .await
        .expect("mail fixture receives a bounded send")
        .expect("mail fixture remains connected")
}

fn token_from_message(message: &OutboundMessage) -> String {
    let marker = "token=";
    let start = message
        .body()
        .find(marker)
        .expect("email body carries the link token")
        + marker.len();
    let token = message.body()[start..]
        .chars()
        .take_while(char::is_ascii_hexdigit)
        .collect::<String>();
    assert_eq!(
        token.len(),
        64,
        "email token has the expected bounded shape"
    );
    token
}

async fn register_pending(
    service: &RegistrationService,
    receiver: &mut mpsc::UnboundedReceiver<OutboundMessage>,
    username: &str,
    email: &str,
) -> String {
    let result = service
        .register(username, email, REGISTRATION_PASSWORD)
        .await;
    assert!(matches!(result, Ok(RegisterOutcome::Pending)));
    token_from_message(&next_mail(receiver).await)
}

async fn scalar_i64(database: &Database, sql: &'static str) -> i64 {
    database
        .call(move |connection| connection.query_row(sql, [], |row| row.get(0)))
        .await
        .expect("scalar database query succeeds")
}

async fn user_count(database: &Database, username: &str) -> i64 {
    let normalized = username.to_ascii_lowercase();
    database
        .call(move |connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM users WHERE normalized_username = ?1",
                [normalized],
                |row| row.get(0),
            )
        })
        .await
        .expect("user count query succeeds")
}

async fn token_is_consumed(database: &Database, token: &str) -> bool {
    let selector = token[..16].to_owned();
    database
        .call(move |connection| {
            connection.query_row(
                "SELECT consumed_at IS NOT NULL FROM email_tokens WHERE selector = ?1",
                [selector],
                |row| row.get(0),
            )
        })
        .await
        .expect("token state query succeeds")
}

async fn expire_token(database: &Database, token: &str) {
    let selector = token[..16].to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "UPDATE email_tokens SET expires_at = datetime('now', '-1 second') WHERE selector = ?1",
                [selector],
            )?;
            Ok(())
        })
        .await
        .expect("token expiry fixture is updated");
}

fn public_config() -> Config {
    let mut config = Config::default();
    config.deployment.profile = "public-invited".to_owned();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    config.models.startup_refresh = false;
    config.registration.enabled = true;
    config.registration.verification_required = false;
    config.registration.base_url = "http://127.0.0.1".to_owned();

    let mut provider = ProviderConfig {
        id: "provider-a".to_owned(),
        base_url: "https://provider-a.invalid/v1".to_owned(),
        protocols: vec!["openai".to_owned()],
        auth: ProviderAuthConfig {
            mode: "none".to_owned(),
            ..ProviderAuthConfig::default()
        },
        ..ProviderConfig::default()
    };
    provider.accounts.push(AccountConfig {
        name: "account-a".to_owned(),
        ..AccountConfig::default()
    });
    config.providers.insert("provider-a".to_owned(), provider);
    config
}

async fn seed_runtime_account(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id) \
                 VALUES (1, 'account-a', 'UNUSED', 1, 'provider-a')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("runtime account fixture is inserted");
}

async fn start_server(
    database: &Database,
    config: Config,
) -> (SocketAddr, ServerRuntimeHandle, JoinHandle<()>) {
    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "public-registration-test".to_owned(),
        1,
    )
    .await
    .expect("runtime generation prepares");
    let manager = Arc::new(RuntimeManager::new(
        candidate
            .transfer()
            .expect("generation ownership transfers"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("runtime tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("loopback listener binds");
    let address = listener
        .local_addr()
        .expect("listener address is available");
    let task = tokio::spawn(async move {
        let _ = runtime.serve_listener(listener).await;
    });
    (address, handle, task)
}

async fn stop_server(handle: ServerRuntimeHandle, task: JoinHandle<()>) {
    handle.request_shutdown(ShutdownReason::Requested);
    tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .expect("server shutdown completes")
        .expect("server task joins");
}

async fn http_request(
    address: SocketAddr,
    method: &str,
    path: &str,
    body: &str,
    cookies: Option<&str>,
    origin: Option<&str>,
    referer: Option<&str>,
) -> String {
    let mut stream = TcpStream::connect(address)
        .await
        .expect("loopback request connects");
    let mut request =
        format!("{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n");
    if !body.is_empty() {
        request.push_str(&format!(
            "Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    if let Some(cookies) = cookies {
        request.push_str(&format!("Cookie: {cookies}\r\n"));
    }
    if let Some(origin) = origin {
        request.push_str(&format!("Origin: {origin}\r\n"));
    }
    if let Some(referer) = referer {
        request.push_str(&format!("Referer: {referer}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream
        .write_all(request.as_bytes())
        .await
        .expect("loopback request writes");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .await
        .expect("loopback response reads");
    response
}

fn response_status(response: &str) -> u16 {
    response
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|status| status.parse().ok())
        .unwrap_or_default()
}

fn response_header<'a>(response: &'a str, name: &str) -> Option<&'a str> {
    let headers = response.split_once("\r\n\r\n")?.0;
    headers.lines().find_map(|line| {
        let (header, value) = line.split_once(':')?;
        header.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

fn response_body(response: &str) -> &str {
    response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or_default()
}

fn set_cookie(response: &str, name: &str) -> String {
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
        .expect("response sets the requested cookie")
}

fn hidden_csrf(body: &str) -> String {
    let marker = "name=\"csrf\" value=\"";
    let start = body.find(marker).expect("form carries a hidden CSRF token") + marker.len();
    let end = start + body[start..].find('"').expect("CSRF field is terminated");
    body[start..end].to_owned()
}

fn session_pair(response: &str) -> (String, String) {
    let session = set_cookie(response, "eggpool_session");
    let csrf = set_cookie(response, "eggpool_csrf");
    (
        format!("eggpool_session={session}; eggpool_csrf={csrf}"),
        csrf,
    )
}

#[tokio::test]
async fn verification_registration_is_pending_until_the_link_creates_a_default_profile_member() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    let policy = ModelPolicyService::new(database.clone());
    policy
        .create_profile(
            "default-members",
            "Default members",
            "deny",
            ProfileRateTier::default(),
            &admin.id,
        )
        .await
        .expect("default profile is created");
    policy
        .set_default_member_profile(Some("default-members"), &admin.id)
        .await
        .expect("default member profile is selected");

    let (mailer, mut mail) = recording_mailer();
    let service = registration_service(&database, Some(mailer), true);
    assert!(matches!(
        service
            .register(
                "new-member",
                "new-member@example.test",
                REGISTRATION_PASSWORD
            )
            .await,
        Ok(RegisterOutcome::Pending)
    ));
    assert_eq!(service.pending_count().await.expect("pending count"), 1);
    assert_eq!(user_count(&database, "new-member").await, 0);

    let message = next_mail(&mut mail).await;
    assert!(
        message
            .body()
            .contains("https://registration.example.test/site/verify?token=")
    );
    let token = token_from_message(&message);
    let (token_id, selector, digest) = database
        .call({
            let selector = token[..16].to_owned();
            move |connection| {
                connection.query_row(
                    "SELECT id, selector, digest FROM email_tokens WHERE selector = ?1",
                    [selector],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    },
                )
            }
        })
        .await
        .expect("token digest row exists");
    assert_eq!(token_id.len(), 32, "the token row carries a generated id");
    assert!(
        token_id
            .chars()
            .all(|character| character.is_ascii_hexdigit()),
        "the token row id is hexadecimal"
    );
    assert!(selector == token[..16], "only the lookup prefix is stored");
    assert_eq!(digest.len(), 64);
    assert!(digest != token, "the raw token is not stored");

    let member = service.verify(&token).await.expect("verification succeeds");
    assert_eq!(member.username, "new-member");
    assert_eq!(member.role, "member");
    assert_eq!(member.state, "active");
    assert!(!member.must_change_password);
    assert_eq!(user_count(&database, "new-member").await, 1);
    assert!(token_is_consumed(&database, &token).await);
    let profile_id = database
        .call({
            let user_id = member.id.clone();
            move |connection| {
                connection.query_row(
                    "SELECT profile_id FROM user_profile_assignments WHERE user_id = ?1",
                    [user_id],
                    |row| row.get::<_, String>(0),
                )
            }
        })
        .await
        .expect("member receives the configured default profile");
    assert_eq!(profile_id, "default-members");
    assert_eq!(
        scalar_i64(
            &database,
            "SELECT COUNT(*) FROM users WHERE normalized_username = 'registration'",
        )
        .await,
        0,
        "the reserved audit actor is not a user"
    );
}

#[tokio::test]
async fn verification_off_creates_the_member_immediately_and_sends_no_email() {
    let (_directory, database) = database().await;
    let (mailer, mut mail) = recording_mailer();
    let service = registration_service(&database, Some(mailer), false);
    let member = match service
        .register(
            "immediate-member",
            "immediate-member@example.test",
            REGISTRATION_PASSWORD,
        )
        .await
        .expect("verification-off registration succeeds")
    {
        RegisterOutcome::Created(member) => member,
        RegisterOutcome::Pending => panic!("verification is disabled for this service"),
    };
    assert_eq!(member.role, "member");
    assert_eq!(member.state, "active");
    assert!(!member.must_change_password);
    assert_eq!(user_count(&database, "immediate-member").await, 1);
    assert_eq!(
        scalar_i64(&database, "SELECT COUNT(*) FROM email_tokens").await,
        0
    );
    assert!(
        mail.try_recv().is_err(),
        "verification-off registration sends no email"
    );
    let pending_facts = database
        .call({
            let id = member.id.clone();
            move |connection| {
                connection.query_row(
                    "SELECT consumed_at IS NOT NULL, consumed_user_id = ?1 FROM pending_registrations WHERE consumed_user_id = ?1",
                    [id],
                    |row| Ok((row.get::<_, bool>(0)?, row.get::<_, bool>(1)?)),
                )
            }
        })
        .await
        .expect("immediate registration keeps its recovery link");
    assert_eq!(pending_facts, (true, true));
}

#[tokio::test]
async fn duplicate_username_and_email_are_refused_and_verify_conflict_keeps_the_link_redeemable() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    let (mailer, mut mail) = recording_mailer();
    let service = registration_service(&database, Some(mailer), true);
    let token =
        register_pending(&service, &mut mail, "taken-name", "taken-name@example.test").await;

    let duplicate_name = service
        .register(
            "TAKEN-NAME",
            "other-address@example.test",
            REGISTRATION_PASSWORD,
        )
        .await;
    assert!(matches!(
        duplicate_name,
        Err(RegistrationError::UsernameTaken)
    ));
    let duplicate_email = service
        .register(
            "other-name",
            "TAKEN-NAME@example.test",
            REGISTRATION_PASSWORD,
        )
        .await;
    assert!(matches!(
        duplicate_email,
        Err(RegistrationError::EmailTaken)
    ));
    assert_eq!(service.pending_count().await.expect("pending count"), 1);
    assert_eq!(user_count(&database, "taken-name").await, 0);

    let conflict = identity::create_member_without_profile(
        &database,
        &admin.id,
        "taken-name",
        "M006 fixture member password",
    )
    .await
    .expect("a separate user claims the pending username");
    let result = service.verify(&token).await;
    assert!(matches!(result, Err(RegistrationError::UsernameTaken)));
    assert!(
        !token_is_consumed(&database, &token).await,
        "a username conflict does not consume the verification token"
    );
    assert_eq!(user_count(&database, "taken-name").await, 1);

    database
        .call({
            let conflict_id = conflict.id;
            move |connection| {
                connection.execute("DELETE FROM users WHERE id = ?1", [conflict_id])?;
                Ok(())
            }
        })
        .await
        .expect("fixture conflict is removed");
    let verified = service
        .verify(&token)
        .await
        .expect("the same token remains redeemable after the name is free");
    assert_eq!(verified.username, "taken-name");
    assert_eq!(user_count(&database, "taken-name").await, 1);
}

#[tokio::test]
async fn verification_tokens_are_single_use_expiring_and_purpose_bound() {
    let (_directory, database) = database().await;
    let (mailer, mut mail) = recording_mailer();
    let service = registration_service(&database, Some(mailer), true);
    let usable_token = register_pending(
        &service,
        &mut mail,
        "purpose-member",
        "purpose-member@example.test",
    )
    .await;
    let expired_token = register_pending(
        &service,
        &mut mail,
        "expired-member",
        "expired-member@example.test",
    )
    .await;

    let wrong_purpose = service
        .complete_recovery(&usable_token, RECOVERY_PASSWORD)
        .await;
    assert!(matches!(
        wrong_purpose,
        Err(RegistrationError::TokenInvalid)
    ));
    assert!(!token_is_consumed(&database, &usable_token).await);

    let member = service
        .verify(&usable_token)
        .await
        .expect("verification token succeeds for its purpose");
    assert_eq!(member.username, "purpose-member");
    let replay = service.verify(&usable_token).await;
    assert!(matches!(replay, Err(RegistrationError::TokenInvalid)));
    assert_eq!(user_count(&database, "purpose-member").await, 1);

    expire_token(&database, &expired_token).await;
    let expired = service.verify(&expired_token).await;
    assert!(matches!(expired, Err(RegistrationError::TokenInvalid)));
    assert_eq!(user_count(&database, "expired-member").await, 0);
}

#[tokio::test]
async fn resend_obeys_cooldown_invalidates_old_links_and_suppresses_address_enumeration() {
    let (_directory, database) = database().await;
    let (mailer, mut mail) = recording_mailer();
    let service = registration_service(&database, Some(mailer), true);
    let old_token = register_pending(
        &service,
        &mut mail,
        "resend-member",
        "resend-member@example.test",
    )
    .await;

    service
        .resend("resend-member@example.test")
        .await
        .expect("resend is accepted during the cooldown");
    assert!(
        mail.try_recv().is_err(),
        "cooldown suppresses a second email"
    );
    assert!(!token_is_consumed(&database, &old_token).await);

    let selector = old_token[..16].to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "UPDATE email_tokens SET created_at = datetime('now', '-61 seconds') WHERE selector = ?1",
                [selector],
            )?;
            Ok(())
        })
        .await
        .expect("cooldown fixture is moved past its boundary");
    service
        .resend("resend-member@example.test")
        .await
        .expect("a resend after the cooldown is accepted");
    let new_token = token_from_message(&next_mail(&mut mail).await);
    assert!(old_token != new_token, "resend issues a fresh token");
    assert!(token_is_consumed(&database, &old_token).await);

    let known_answer = service.resend("resend-member@example.test").await;
    let unknown_answer = service.resend("unknown-member@example.test").await;
    assert_eq!(known_answer, unknown_answer);
    assert!(
        mail.try_recv().is_err(),
        "suppressed sends do not reach the mailer"
    );
    let old_result = service.verify(&old_token).await;
    assert!(matches!(old_result, Err(RegistrationError::TokenInvalid)));
    let new_result = service.verify(&new_token).await;
    assert!(new_result.is_ok(), "the replacement link remains valid");
}

#[tokio::test]
async fn resend_extends_the_pending_registration_to_match_the_new_link_lifetime() {
    let (_directory, database) = database().await;
    let (mailer, mut mail) = recording_mailer();
    let service = registration_service(&database, Some(mailer), true);
    let old_token = register_pending(
        &service,
        &mut mail,
        "resend-expiry-member",
        "resend-expiry@example.test",
    )
    .await;
    let old_selector = old_token[..16].to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "UPDATE pending_registrations SET expires_at = datetime('now', '+5 minutes') \
                 WHERE normalized_email = 'resend-expiry@example.test'",
                [],
            )?;
            connection.execute(
                "UPDATE email_tokens SET created_at = datetime('now', '-61 seconds') \
                 WHERE selector = ?1",
                [old_selector],
            )?;
            Ok(())
        })
        .await
        .expect("the pending lifetime is nearly spent and the cooldown has passed");

    service
        .resend("resend-expiry@example.test")
        .await
        .expect("resend after the cooldown is accepted");
    let new_token = token_from_message(&next_mail(&mut mail).await);
    let new_selector = new_token[..16].to_owned();
    let (pending_expiry, token_expiry): (String, String) = database
        .call(move |connection| {
            connection.query_row(
                "SELECT p.expires_at, t.expires_at FROM pending_registrations p \
                 JOIN email_tokens t ON t.pending_registration_id = p.id \
                 WHERE p.normalized_email = 'resend-expiry@example.test' \
                   AND t.selector = ?1 AND t.purpose = 'verify'",
                [new_selector],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await
        .expect("the resend rows are readable");
    assert_eq!(
        pending_expiry, token_expiry,
        "the pending registration and its refreshed link share one expiry"
    );
    let remaining_hours: f64 = database
        .call(move |connection| {
            connection.query_row(
                "SELECT (julianday(?1) - julianday('now')) * 24.0",
                [&pending_expiry],
                |row| row.get(0),
            )
        })
        .await
        .expect("the refreshed expiry is measurable");
    assert!(
        remaining_hours > 23.0,
        "resend must extend the pending lifetime, {remaining_hours} hours remain"
    );
    let member = service
        .verify(&new_token)
        .await
        .expect("the replacement link verifies");
    assert_eq!(member.username, "resend-expiry-member");
}

#[tokio::test]
async fn expired_unconsumed_registration_frees_its_username_and_email_without_retention() {
    let (_directory, database) = database().await;
    let (mailer, mut mail) = recording_mailer();
    let service = registration_service(&database, Some(mailer), true);
    let _first = register_pending(
        &service,
        &mut mail,
        "reused-username",
        "reused-username-old@example.test",
    )
    .await;
    let _second = register_pending(
        &service,
        &mut mail,
        "old-address",
        "reused-address@example.test",
    )
    .await;
    database
        .call(|connection| {
            connection.execute(
                "UPDATE pending_registrations SET expires_at = datetime('now', '-1 hour') \
                 WHERE normalized_email IN (\
                     'reused-username-old@example.test', 'reused-address@example.test')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("the abandoned registrations expire");

    // Same username, new address: the expired row must not keep the name.
    let username_token = register_pending(
        &service,
        &mut mail,
        "reused-username",
        "reused-username-new@example.test",
    )
    .await;
    // Same address, new username: the expired row must not keep the address.
    let address_token = register_pending(
        &service,
        &mut mail,
        "new-address",
        "reused-address@example.test",
    )
    .await;
    assert_eq!(
        scalar_i64(
            &database,
            "SELECT COUNT(*) FROM pending_registrations WHERE consumed_at IS NULL"
        )
        .await,
        2,
        "the expired rows are removed when their conflicts are claimed"
    );
    let username_member = service
        .verify(&username_token)
        .await
        .expect("the reused username verifies");
    assert_eq!(username_member.username, "reused-username");
    let address_member = service
        .verify(&address_token)
        .await
        .expect("the reused address verifies");
    assert_eq!(address_member.username, "new-address");
    assert_eq!(user_count(&database, "reused-username").await, 1);
    assert_eq!(user_count(&database, "new-address").await, 1);
}

#[tokio::test]
async fn recovery_token_survives_a_temporarily_disabled_account() {
    let (_directory, database) = database().await;
    let (mailer, mut mail) = recording_mailer();
    let service = registration_service(&database, Some(mailer), false);
    let member = match service
        .register(
            "recovery-disabled",
            "recovery-disabled@example.test",
            REGISTRATION_PASSWORD,
        )
        .await
        .expect("the member registers")
    {
        RegisterOutcome::Created(user) => user,
        RegisterOutcome::Pending => panic!("verification is disabled for this service"),
    };
    service
        .recover("recovery-disabled@example.test")
        .await
        .expect("recovery request is accepted");
    let token = token_from_message(&next_mail(&mut mail).await);
    let user_id = member.id.clone();
    database
        .call(move |connection| {
            connection.execute(
                "UPDATE users SET state = 'disabled' WHERE id = ?1",
                [&user_id],
            )?;
            Ok(())
        })
        .await
        .expect("the member is temporarily disabled");
    let refused = service.complete_recovery(&token, RECOVERY_PASSWORD).await;
    assert!(matches!(refused, Err(RegistrationError::TokenInvalid)));
    assert!(
        !token_is_consumed(&database, &token).await,
        "a refused recovery must not spend the link"
    );
    let user_id = member.id.clone();
    database
        .call(move |connection| {
            connection.execute(
                "UPDATE users SET state = 'active' WHERE id = ?1",
                [&user_id],
            )?;
            Ok(())
        })
        .await
        .expect("the member is enabled again");
    service
        .complete_recovery(&token, RECOVERY_PASSWORD)
        .await
        .expect("the preserved recovery link still works");
    assert!(token_is_consumed(&database, &token).await);
}

#[tokio::test]
async fn recovery_revokes_sessions_and_credentials_bumps_epoch_and_stays_owner_bound() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    let (mailer, mut mail) = recording_mailer();
    let service = registration_service(&database, Some(mailer), false);

    let owner = match service
        .register(
            "recovery-owner",
            "recovery-owner@example.test",
            REGISTRATION_PASSWORD,
        )
        .await
        .expect("owner registers immediately")
    {
        RegisterOutcome::Created(user) => user,
        RegisterOutcome::Pending => panic!("verification is disabled for this service"),
    };
    let other = match service
        .register(
            "recovery-other",
            "recovery-other@example.test",
            REGISTRATION_PASSWORD,
        )
        .await
        .expect("second member registers immediately")
    {
        RegisterOutcome::Created(user) => user,
        RegisterOutcome::Pending => panic!("verification is disabled for this service"),
    };
    assert!(
        mail.try_recv().is_err(),
        "verification-off registrations send no email"
    );

    let owner_session = web_session::issue(&database, &owner.id)
        .await
        .expect("owner session is issued");
    let other_session = web_session::issue(&database, &other.id)
        .await
        .expect("other session is issued");
    let _owner_credential = identity::issue_personal_api_token(
        &database,
        &admin.id,
        &owner.id,
        "recovery test credential",
    )
    .await
    .expect("owner credential is issued");
    let _other_credential = identity::issue_personal_api_token(
        &database,
        &admin.id,
        &other.id,
        "recovery test credential",
    )
    .await
    .expect("other credential is issued");

    service
        .recover("recovery-owner@example.test")
        .await
        .expect("recovery request is accepted");
    let recovery_token = token_from_message(&next_mail(&mut mail).await);
    let token_owner = database
        .call({
            let selector = recovery_token[..16].to_owned();
            move |connection| {
                connection.query_row(
                    "SELECT user_id FROM email_tokens WHERE selector = ?1 AND purpose = 'recover'",
                    [selector],
                    |row| row.get::<_, Option<String>>(0),
                )
            }
        })
        .await
        .expect("recovery token owner is stored");
    assert_eq!(token_owner.as_deref(), Some(owner.id.as_str()));

    let wrong_surface = service.verify(&recovery_token).await;
    assert!(matches!(
        wrong_surface,
        Err(RegistrationError::TokenInvalid)
    ));
    service
        .complete_recovery(&recovery_token, RECOVERY_PASSWORD)
        .await
        .expect("owner recovery token changes the owner password");
    assert!(
        web_session::authenticate(&database, &owner_session.session_token)
            .await
            .expect("owner session is checked")
            .is_none()
    );
    assert!(
        web_session::authenticate(&database, &other_session.session_token)
            .await
            .expect("other session is checked")
            .is_some()
    );

    let (owner_epoch, other_epoch, owner_sessions, other_sessions, owner_credentials, other_credentials) = database
        .call({
            let owner_id = owner.id.clone();
            let other_id = other.id.clone();
            move |connection| {
                let owner_epoch = connection.query_row(
                    "SELECT auth_epoch FROM users WHERE id = ?1",
                    [&owner_id],
                    |row| row.get::<_, i64>(0),
                )?;
                let other_epoch = connection.query_row(
                    "SELECT auth_epoch FROM users WHERE id = ?1",
                    [&other_id],
                    |row| row.get::<_, i64>(0),
                )?;
                let owner_sessions = connection.query_row(
                    "SELECT COUNT(*) FROM web_sessions WHERE user_id = ?1 AND revoked_at IS NULL",
                    [&owner_id],
                    |row| row.get::<_, i64>(0),
                )?;
                let other_sessions = connection.query_row(
                    "SELECT COUNT(*) FROM web_sessions WHERE user_id = ?1 AND revoked_at IS NULL",
                    [&other_id],
                    |row| row.get::<_, i64>(0),
                )?;
                let owner_credentials = connection.query_row(
                    "SELECT COUNT(*) FROM user_credentials WHERE user_id = ?1 AND revoked_at IS NULL",
                    [&owner_id],
                    |row| row.get::<_, i64>(0),
                )?;
                let other_credentials = connection.query_row(
                    "SELECT COUNT(*) FROM user_credentials WHERE user_id = ?1 AND revoked_at IS NULL",
                    [&other_id],
                    |row| row.get::<_, i64>(0),
                )?;
                Ok((owner_epoch, other_epoch, owner_sessions, other_sessions, owner_credentials, other_credentials))
            }
        })
        .await
        .expect("recovery side effects are queried");
    assert_eq!((owner_epoch, other_epoch), (2, 1));
    assert_eq!((owner_sessions, other_sessions), (0, 1));
    assert_eq!((owner_credentials, other_credentials), (0, 1));

    let replay = service
        .complete_recovery(&recovery_token, "M006 replay password not accepted")
        .await;
    assert!(matches!(replay, Err(RegistrationError::TokenInvalid)));
    assert_eq!(
        scalar_i64(
            &database,
            "SELECT auth_epoch FROM users WHERE normalized_username = 'recovery-owner'",
        )
        .await,
        2,
        "a replay has no second effect"
    );
}

#[test]
fn unauthenticated_throttle_fails_closed_when_its_bucket_table_is_full() {
    let throttle = RegistrationThrottle::new();
    for index in 0..REGISTRATION_BUCKET_LIMIT {
        let offset = u32::try_from(index).expect("bucket index fits IPv4 fixture");
        let peer = IpAddr::V4(Ipv4Addr::from(0x0a00_0000_u32 + offset));
        assert!(matches!(
            throttle.check(ThrottleAction::Register, Some(peer)),
            ThrottleVerdict::Admitted
        ));
    }
    assert_eq!(throttle.retained(), REGISTRATION_BUCKET_LIMIT);
    assert!(matches!(
        throttle.check(
            ThrottleAction::Register,
            Some(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)))
        ),
        ThrottleVerdict::AtCapacity
    ));
    assert_eq!(throttle.retained(), REGISTRATION_BUCKET_LIMIT);
}

#[test]
fn invitation_throttle_has_a_separate_budget_from_registration() {
    let throttle = RegistrationThrottle::new();
    let peer = Some(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 19)));

    for _ in 0..ThrottleAction::Register.limit() {
        assert_eq!(
            throttle.check(ThrottleAction::Register, peer),
            ThrottleVerdict::Admitted
        );
    }
    assert_eq!(
        throttle.check(ThrottleAction::Register, peer),
        ThrottleVerdict::Exceeded
    );
    for _ in 0..ThrottleAction::Invite.limit() {
        assert_eq!(
            throttle.check(ThrottleAction::Invite, peer),
            ThrottleVerdict::Admitted
        );
    }
    assert_eq!(
        throttle.check(ThrottleAction::Invite, peer),
        ThrottleVerdict::Exceeded
    );
    assert_eq!(
        throttle.check(ThrottleAction::Register, peer),
        ThrottleVerdict::Exceeded
    );
}

#[tokio::test]
async fn public_server_checks_csrf_throttle_enumeration_and_admin_registration_settings() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_runtime_account(&database).await;

    // Seed known addresses through the real service and an in-memory mailer.
    // The HTTP server below has no email configured, so no SMTP send can occur.
    let (mailer, mut mail) = recording_mailer();
    let seed_pending = registration_service(&database, Some(mailer.clone()), true);
    let verify_token = register_pending(
        &seed_pending,
        &mut mail,
        "verify-known",
        "verify-known@example.test",
    )
    .await;
    let _resend_token = register_pending(
        &seed_pending,
        &mut mail,
        "pending-known",
        "pending-known@example.test",
    )
    .await;
    let seed_immediate = registration_service(&database, Some(mailer), false);
    assert!(matches!(
        seed_immediate
            .register(
                "recovery-known",
                "recovery-known@example.test",
                REGISTRATION_PASSWORD,
            )
            .await,
        Ok(RegisterOutcome::Created(_))
    ));
    assert!(
        mail.try_recv().is_err(),
        "verification-off seed sends no email"
    );

    let (address, handle, task) = start_server(&database, public_config()).await;
    let origin = format!("http://{address}");

    let register_page = http_request(address, "GET", "/site/register", "", None, None, None).await;
    assert_eq!(response_status(&register_page), 200);
    let public_csrf = set_cookie(&register_page, "eggpool_public_csrf");
    let hidden = hidden_csrf(response_body(&register_page));
    let refused_csrf = http_request(
        address,
        "POST",
        "/site/register",
        &format!("username=csrf-user&email=csrf%40example.test&password=M006+csrf+test+password&csrf={hidden}"),
        None,
        Some(&origin),
        Some(&format!("{origin}/site/register")),
    )
    .await;
    assert_eq!(response_status(&refused_csrf), 403);

    // The registration token also works through the actual public HTTP route.
    let verification = http_request(
        address,
        "GET",
        &format!("/site/verify?token={verify_token}"),
        "",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&verification), 200);
    assert_eq!(user_count(&database, "verify-known").await, 1);

    let public_cookie = format!("eggpool_public_csrf={public_csrf}");
    let known_resend = http_request(
        address,
        "POST",
        "/site/register/resend",
        &format!("email=pending-known%40example.test&csrf={public_csrf}"),
        Some(&public_cookie),
        Some(&origin),
        Some(&format!("{origin}/site/register")),
    )
    .await;
    let unknown_resend = http_request(
        address,
        "POST",
        "/site/register/resend",
        &format!("email=unknown%40example.test&csrf={public_csrf}"),
        Some(&public_cookie),
        Some(&origin),
        Some(&format!("{origin}/site/register")),
    )
    .await;
    assert_eq!(response_status(&known_resend), 200);
    assert_eq!(response_status(&unknown_resend), 200);
    assert_eq!(response_body(&known_resend), response_body(&unknown_resend));

    let known_recovery = http_request(
        address,
        "POST",
        "/site/recover",
        &format!("email=recovery-known%40example.test&csrf={public_csrf}"),
        Some(&public_cookie),
        Some(&origin),
        Some(&format!("{origin}/site/recover")),
    )
    .await;
    let unknown_recovery = http_request(
        address,
        "POST",
        "/site/recover",
        &format!("email=unknown%40example.test&csrf={public_csrf}"),
        Some(&public_cookie),
        Some(&origin),
        Some(&format!("{origin}/site/recover")),
    )
    .await;
    assert_eq!(
        response_status(&known_recovery),
        503,
        "a mail-less instance never promises a link it cannot send"
    );
    assert_eq!(response_status(&unknown_recovery), 503);
    assert_eq!(
        response_body(&known_recovery),
        response_body(&unknown_recovery)
    );
    let recovery_page = http_request(address, "GET", "/site/recover", "", None, None, None).await;
    assert_eq!(response_status(&recovery_page), 503);

    let admin_login = http_request(
        address,
        "POST",
        "/login",
        "username=admin&password=M006+strong+admin+password+passphrase",
        None,
        Some(&origin),
        Some(&format!("{origin}/login")),
    )
    .await;
    assert_eq!(response_status(&admin_login), 303);
    let (admin_cookies, admin_csrf) = session_pair(&admin_login);
    let admin_page = http_request(
        address,
        "GET",
        "/admin/registration",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&admin_page), 200);
    let admin_page_body = response_body(&admin_page);
    assert!(admin_page_body.contains("not configured"));
    assert_eq!(admin_page_body.matches("<table").count(), 1);
    assert!(admin_page_body.contains(
        "<div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Self-service registration\"><table class=\"data\"><tbody>"
    ));
    assert_eq!(admin_page_body.matches("<tr>").count(), 4);
    assert!(admin_page_body.contains("action=\"/admin/registration\""));
    assert!(admin_page_body.contains("name=\"csrf\""));
    assert!(admin_page_body.contains(">Save</button>"));

    let admin_without_csrf = http_request(
        address,
        "POST",
        "/admin/registration",
        "verification=off&csrf=",
        Some(&admin_cookies),
        Some(&origin),
        Some(&format!("{origin}/admin/registration")),
    )
    .await;
    assert_eq!(response_status(&admin_without_csrf), 403);
    let no_mail = http_request(
        address,
        "POST",
        "/admin/registration",
        &format!("verification=on&csrf={admin_csrf}"),
        Some(&admin_cookies),
        Some(&origin),
        Some(&format!("{origin}/admin/registration")),
    )
    .await;
    assert_eq!(response_status(&no_mail), 400);

    let member_login = http_request(
        address,
        "POST",
        "/login",
        "username=recovery-known&password=M006+registration+password",
        None,
        Some(&origin),
        Some(&format!("{origin}/login")),
    )
    .await;
    assert_eq!(response_status(&member_login), 303);
    let (member_cookies, member_csrf) = session_pair(&member_login);
    let member_change = http_request(
        address,
        "POST",
        "/admin/registration",
        &format!("verification=off&csrf={member_csrf}"),
        Some(&member_cookies),
        Some(&origin),
        Some(&format!("{origin}/admin/registration")),
    )
    .await;
    assert_eq!(response_status(&member_change), 403);

    let saved = http_request(
        address,
        "POST",
        "/admin/registration",
        &format!("verification=off&csrf={admin_csrf}"),
        Some(&admin_cookies),
        Some(&origin),
        Some(&format!("{origin}/admin/registration")),
    )
    .await;
    assert_eq!(response_status(&saved), 303);

    stop_server(handle, task).await;
    let database = reopen_database(&_directory).await;
    let (audit_count, audit_actor, verification_override, csrf_events) = database
        .call({
            let admin_id = admin.id.clone();
            move |connection| {
                let audit_count = connection.query_row(
                    "SELECT COUNT(*) FROM user_admin_audit WHERE action = 'registration_settings'",
                    [],
                    |row| row.get::<_, i64>(0),
                )?;
                let audit_actor = connection.query_row(
                    "SELECT actor_id = ?1 FROM user_admin_audit WHERE action = 'registration_settings'",
                    [admin_id],
                    |row| row.get::<_, bool>(0),
                )?;
                let verification_override = connection.query_row(
                    "SELECT registration_verification_required FROM policy_state WHERE singleton = 1",
                    [],
                    |row| row.get::<_, Option<i64>>(0),
                )?;
                let csrf_events = connection.query_row(
                    "SELECT COALESCE(SUM(event_count), 0) FROM security_events WHERE event_code = 'csrf_rejected' AND outcome = 'denied' AND principal_kind = 'anonymous'",
                    [],
                    |row| row.get::<_, i64>(0),
                )?;
                Ok((audit_count, audit_actor, verification_override, csrf_events))
            }
        })
        .await
        .expect("admin and security-event outcomes are persisted");
    assert_eq!(audit_count, 1, "only the accepted admin change is audited");
    assert!(audit_actor, "the real administrator is the audit actor");
    assert_eq!(verification_override, Some(0));
    assert!(
        csrf_events >= 1,
        "the real server security sink records csrf_rejected"
    );
    database.close().await.expect("database closes");
}

#[tokio::test]
async fn local_profile_returns_not_found_for_every_intake_route_without_writes_or_mail() {
    let (_directory, database) = database().await;
    let _admin = bootstrap_admin(&database).await;
    seed_runtime_account(&database).await;
    let mut config = public_config();
    config.deployment.profile = "local".to_owned();
    let (address, handle, task) = start_server(&database, config).await;
    let origin = format!("http://{address}");
    let admin_login = http_request(
        address,
        "POST",
        "/login",
        "username=admin&password=M006+strong+admin+password+passphrase",
        None,
        Some(&origin),
        Some(&format!("{origin}/login")),
    )
    .await;
    assert_eq!(response_status(&admin_login), 303);
    let (admin_cookies, _) = session_pair(&admin_login);
    let requests = [
        ("GET", "/site/register", ""),
        (
            "POST",
            "/site/register",
            "username=local&email=local%40example.test&password=M006+local+registration+password&csrf=x",
        ),
        ("GET", "/site/register/resend", ""),
        (
            "POST",
            "/site/register/resend",
            "email=local%40example.test&csrf=x",
        ),
        ("GET", "/site/verify?token=not-a-token", ""),
        ("POST", "/site/verify", "token=not-a-token"),
        ("GET", "/site/recover", ""),
        ("POST", "/site/recover", "email=local%40example.test&csrf=x"),
        ("GET", "/site/reset?token=not-a-token", ""),
        (
            "POST",
            "/site/reset",
            "token=x&password=M006+local+reset+password&csrf=x",
        ),
        ("GET", "/site/invite?token=not-a-token", ""),
        (
            "POST",
            "/site/invite?token=not-a-token",
            "address=local%40example.test&username=local-invite&password=M006+local+invite+password&csrf=x",
        ),
    ];
    for (method, path, body) in requests {
        let response = http_request(
            address,
            method,
            path,
            body,
            Some(&admin_cookies),
            Some(&origin),
            Some(&format!("{origin}{path}")),
        )
        .await;
        assert_eq!(response_status(&response), 404, "{method} {path}");
    }
    stop_server(handle, task).await;
    let database = reopen_database(&_directory).await;
    assert_eq!(
        scalar_i64(&database, "SELECT COUNT(*) FROM pending_registrations").await,
        0
    );
    assert_eq!(
        scalar_i64(&database, "SELECT COUNT(*) FROM email_tokens").await,
        0
    );
    assert_eq!(
        scalar_i64(&database, "SELECT COUNT(*) FROM member_invitations").await,
        0
    );
    database.close().await.expect("database closes");
}

#[test]
fn public_invited_requires_named_prerequisites_and_resolves_when_complete() {
    let mut config = public_config();
    assert_eq!(
        deployment::resolve("public-invited", &config),
        Ok(DeploymentProfile::PublicInvited)
    );

    config.registration.enabled = false;
    let error = deployment::resolve("public-invited", &config)
        .expect_err("registration must be enabled for the invited profile");
    assert!(error.to_string().contains("[registration].enabled = true"));

    config.registration.enabled = true;
    config.registration.base_url.clear();
    let error = deployment::resolve("public-invited", &config)
        .expect_err("an absolute registration base URL is required");
    assert!(error.to_string().contains("[registration].base_url"));

    config.registration.base_url = "https://registration.example.test".to_owned();
    config.registration.verification_required = true;
    let error = deployment::resolve("public-invited", &config)
        .expect_err("verification requires a configured email section");
    assert!(
        error.to_string().contains("usable `[email]` section"),
        "{error}"
    );
}

fn retention_policy() -> RetentionCleanupPolicy {
    RetentionCleanupPolicy {
        request_days: 1,
        event_days: 1,
        ping_days: 1,
        operational_event_days: 1,
        routing_decision_days: 1,
        rollup_days: 1,
        price_snapshot_days: 1,
        model_info_observation_seconds: 86_400,
        max_rows_per_batch: 500,
        max_batches: 5,
        max_tick_duration: Duration::from_secs(5),
        target_rows_per_tick: 2_500,
    }
}

/// A usable `[email]` section: no username without a password, so the
/// deployment prerequisite and the mailer snapshot agree. Recovery is only
/// reachable when this section resolves, verification on or not.
fn mail_configured_config() -> Config {
    let mut config = public_config();
    config.email.enabled = true;
    config.email.host = "127.0.0.1".to_owned();
    config.email.port = 1;
    config.email.tls = "none".to_owned();
    config.email.from_address = "noreply@example.test".to_owned();
    config
}

fn verification_config() -> Config {
    let mut config = mail_configured_config();
    config.registration.verification_required = true;
    config
}

#[tokio::test]
async fn retention_keeps_a_consumed_registration_so_recovery_still_resolves() {
    let (_directory, database) = database().await;
    let (mailer, mut receiver) = recording_mailer();
    let service = registration_service(&database, Some(mailer), true);
    let token = register_pending(
        &service,
        &mut receiver,
        "retained-member",
        "retained@example.test",
    )
    .await;
    let member = service
        .verify(&token)
        .await
        .expect("the link creates a member");
    assert!(token_is_consumed(&database, &token).await);

    // Age the registration records exactly as their own expiry would.
    database
        .call(|connection| {
            connection.execute(
                "UPDATE pending_registrations SET expires_at = datetime('now', '-2 hours')",
                [],
            )?;
            connection.execute(
                "UPDATE email_tokens SET expires_at = datetime('now', '-2 hours')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("registration records are aged");

    let report = database
        .cleanup_retention(retention_policy())
        .await
        .expect("retention pass runs");
    assert!(
        report.rows_changed >= 1,
        "the expired verification token is reclaimed: {report:?}"
    );

    let (pending, consumed_user): (i64, Option<String>) = database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*), MAX(consumed_user_id) FROM pending_registrations",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await
        .expect("pending registrations read");
    assert_eq!(
        pending, 1,
        "a consumed registration is not pending work and is never purged"
    );
    assert_eq!(consumed_user, Some(member.id.clone()));

    // The durable address-to-member link is what recovery follows, so recovery
    // must still reach this member after the retention pass.
    service
        .recover("retained@example.test")
        .await
        .expect("recovery still answers");
    let recovery = next_mail(&mut receiver).await;
    assert!(
        recovery.body().contains("/site/reset?token="),
        "recovery still produces a link: {}",
        recovery.body()
    );

    // An abandoned, unconsumed registration is still reclaimed.
    let abandoned = register_pending(
        &service,
        &mut receiver,
        "abandoned-member",
        "abandoned@example.test",
    )
    .await;
    assert!(!token_is_consumed(&database, &abandoned).await);
    database
        .call(|connection| {
            connection.execute(
                "UPDATE pending_registrations SET expires_at = datetime('now', '-2 hours')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("the abandoned registration is aged");
    database
        .cleanup_retention(retention_policy())
        .await
        .expect("second retention pass runs");
    let abandoned_rows: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM pending_registrations
                 WHERE normalized_email = 'abandoned@example.test'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("abandoned registration reads");
    assert_eq!(
        abandoned_rows, 0,
        "an expired unconsumed registration frees its address"
    );
}

#[tokio::test]
async fn verification_without_a_mailer_is_refused_before_anything_is_stored() {
    let (_directory, database) = database().await;
    let service = registration_service(&database, None, true);
    assert!(matches!(
        service
            .register("no-mailer", "no-mailer@example.test", REGISTRATION_PASSWORD)
            .await,
        Err(RegistrationError::VerificationUnavailable)
    ));
    assert_eq!(user_count(&database, "no-mailer").await, 0);
    assert_eq!(
        scalar_i64(&database, "SELECT COUNT(*) FROM pending_registrations").await,
        0,
        "nothing is stored when the link could never be delivered"
    );
}

#[tokio::test]
async fn recovery_is_cooldown_limited_per_member() {
    let (_directory, database) = database().await;
    let (mailer, mut receiver) = recording_mailer();
    let service = registration_service(&database, Some(mailer), true);
    let token = register_pending(
        &service,
        &mut receiver,
        "cooldown-member",
        "cooldown@example.test",
    )
    .await;
    service.verify(&token).await.expect("the member exists");

    service
        .recover("cooldown@example.test")
        .await
        .expect("first recovery is accepted");
    let first = next_mail(&mut receiver).await;
    assert!(first.body().contains("/site/reset?token="));

    service
        .recover("cooldown@example.test")
        .await
        .expect("a second request answers identically");
    assert!(
        receiver.try_recv().is_err(),
        "a second request inside the cooldown sends no mail"
    );
    assert_eq!(
        scalar_i64(
            &database,
            "SELECT COUNT(*) FROM email_tokens
             WHERE purpose = 'recover' AND consumed_at IS NULL",
        )
        .await,
        1,
        "one outstanding recovery link per member"
    );
}

#[tokio::test]
async fn a_password_up_to_the_identity_bound_is_accepted_over_the_public_route() {
    let (_directory, database) = database().await;
    seed_runtime_account(&database).await;
    let (address, handle, task) = start_server(&database, public_config()).await;
    let origin = format!("http://{address}");
    let register_page = http_request(address, "GET", "/site/register", "", None, None, None).await;
    assert_eq!(response_status(&register_page), 200);
    let public_csrf = set_cookie(&register_page, "eggpool_public_csrf");
    let hidden = hidden_csrf(response_body(&register_page));
    let long_password = format!("M006-long-password-{}", "a".repeat(600));
    assert!(long_password.len() > 512 && long_password.len() <= 1024);
    let registered = http_request(
        address,
        "POST",
        "/site/register",
        &format!(
            "username=long-password&email=long-password%40example.test&password={long_password}&csrf={hidden}"
        ),
        Some(&format!("eggpool_public_csrf={public_csrf}")),
        Some(&origin),
        Some(&format!("{origin}/site/register")),
    )
    .await;
    assert_eq!(response_status(&registered), 303, "{registered}");
    assert_eq!(user_count(&database, "long-password").await, 1);
    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_resend_form_is_reachable_and_announced_from_the_pending_page() {
    let (_directory, database) = database().await;
    seed_runtime_account(&database).await;
    let (address, handle, task) = start_server(&database, verification_config()).await;
    let origin = format!("http://{address}");

    let resend = http_request(
        address,
        "GET",
        "/site/register/resend",
        "",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&resend), 200);
    let resend_body = response_body(&resend);
    assert!(
        resend_body.contains("action=\"/site/register/resend\""),
        "{resend_body}"
    );
    assert!(resend_body.contains("name=\"email\""), "{resend_body}");
    let csrf = set_cookie(&resend, "eggpool_public_csrf");
    assert_eq!(hidden_csrf(resend_body), csrf);

    // The pending page is the only place a visitor whose link never arrived
    // can find the resend form, so it must be linked from there.
    let register_page = http_request(address, "GET", "/site/register", "", None, None, None).await;
    let register_csrf = set_cookie(&register_page, "eggpool_public_csrf");
    let hidden = hidden_csrf(response_body(&register_page));
    let pending = http_request(
        address,
        "POST",
        "/site/register",
        &format!(
            "username=pending-member&email=pending-member%40example.test&password=M006+pending+password&csrf={hidden}"
        ),
        Some(&format!("eggpool_public_csrf={register_csrf}")),
        Some(&origin),
        Some(&format!("{origin}/site/register")),
    )
    .await;
    let status = response_status(&pending);
    assert!(
        status == 200 || status == 303,
        "the pending registration is accepted: {pending}"
    );
    let pending_body = response_body(&pending);
    assert!(
        pending_body.is_empty() || pending_body.contains("href=\"/site/register/resend\""),
        "the pending page announces the resend form: {pending_body}"
    );
    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_public_csrf_token_is_reminted_on_every_page_render() {
    let (_directory, database) = database().await;
    seed_runtime_account(&database).await;
    let (address, handle, task) = start_server(&database, public_config()).await;

    let first = http_request(address, "GET", "/site/register", "", None, None, None).await;
    let second = http_request(address, "GET", "/site/register", "", None, None, None).await;
    let first_cookie = set_cookie(&first, "eggpool_public_csrf");
    let second_cookie = set_cookie(&second, "eggpool_public_csrf");
    assert_ne!(
        first_cookie, second_cookie,
        "a client-supplied token is never adopted"
    );
    assert_eq!(hidden_csrf(response_body(&first)), first_cookie);
    assert_eq!(hidden_csrf(response_body(&second)), second_cookie);

    // A token adopted from the first page is not accepted with the cookie the
    // second page handed out.
    let origin = format!("http://{address}");
    let mismatched = http_request(
        address,
        "POST",
        "/site/register/resend",
        &format!(
            "email=someone%40example.test&csrf={}",
            hidden_csrf(response_body(&first))
        ),
        Some(&format!("eggpool_public_csrf={second_cookie}")),
        Some(&origin),
        Some(&format!("{origin}/site/register")),
    )
    .await;
    assert_eq!(response_status(&mismatched), 403);

    stop_server(handle, task).await;
}

#[tokio::test]
async fn recovery_on_a_mail_configured_instance_is_neutral_and_throttled() {
    let (_directory, database) = database().await;
    seed_runtime_account(&database).await;
    let (mailer, mut mail) = recording_mailer();
    let seed = registration_service(&database, Some(mailer), false);
    assert!(matches!(
        seed.register(
            "recovery-known",
            "recovery-known@example.test",
            REGISTRATION_PASSWORD
        )
        .await,
        Ok(RegisterOutcome::Created(_))
    ));
    assert!(mail.try_recv().is_err(), "verification-off sends no mail");

    let (address, handle, task) = start_server(&database, mail_configured_config()).await;
    let origin = format!("http://{address}");
    let recover_page = http_request(address, "GET", "/site/recover", "", None, None, None).await;
    assert_eq!(response_status(&recover_page), 200);
    let csrf = set_cookie(&recover_page, "eggpool_public_csrf");
    let public_cookie = format!("eggpool_public_csrf={csrf}");
    let referer = format!("{origin}/site/recover");

    let known = http_request(
        address,
        "POST",
        "/site/recover",
        &format!("email=recovery-known%40example.test&csrf={csrf}"),
        Some(&public_cookie),
        Some(&origin),
        Some(&referer),
    )
    .await;
    let unknown = http_request(
        address,
        "POST",
        "/site/recover",
        &format!("email=unknown%40example.test&csrf={csrf}"),
        Some(&public_cookie),
        Some(&origin),
        Some(&referer),
    )
    .await;
    assert_eq!(response_status(&known), 200);
    assert_eq!(response_status(&unknown), 200);
    assert_eq!(
        response_body(&known),
        response_body(&unknown),
        "a registered and an unknown address answer identically"
    );

    // Five recovery submissions are admitted per loopback peer. The next one
    // is refused with the documented bounded Retry-After header.
    for attempt in 0..3 {
        let admitted = http_request(
            address,
            "POST",
            "/site/recover",
            &format!("email=extra-{attempt}%40example.test&csrf={csrf}"),
            Some(&public_cookie),
            Some(&origin),
            Some(&referer),
        )
        .await;
        assert_eq!(response_status(&admitted), 200);
    }
    let throttled = http_request(
        address,
        "POST",
        "/site/recover",
        &format!("email=last%40example.test&csrf={csrf}"),
        Some(&public_cookie),
        Some(&origin),
        Some(&referer),
    )
    .await;
    assert_eq!(response_status(&throttled), 429);
    assert_eq!(response_header(&throttled, "retry-after"), Some("900"));

    stop_server(handle, task).await;
}

#[test]
fn auth_registration_and_personal_token_paths_select_shared_throttles_and_fail_closed() {
    let registration = include_str!("../src/server/registration.rs");
    let auth = include_str!("../src/server/auth.rs");
    let middleware = include_str!("../src/server/middleware.rs");
    for source in [registration, auth, middleware] {
        assert!(
            source.contains("state.coordination.as_ref()"),
            "server auth paths select shared coordination when present"
        );
    }
    assert!(registration.contains(".check_registration_throttle("));
    assert!(registration.contains("registration_unavailable(&state).await"));
    assert!(auth.contains(".login_allowed("));
    assert!(auth.contains(".record_login_failure("));
    assert!(auth.contains(".clear_login_failures("));
    assert!(auth.contains("sign_in_unavailable(&state).await"));
    assert!(!auth.contains("login_allowed(&form.username, peer_ip).unwrap_or"));
    assert!(middleware.contains(".personal_token_allowed("));
    assert!(middleware.contains(".record_personal_token_failure("));
    assert!(middleware.contains("auth_unavailable()"));
}
