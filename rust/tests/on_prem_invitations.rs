//! M013 invitation provisioning: durable issue, delivery, and one-time acceptance.

use std::{sync::Arc, time::Duration};

use eggpool::{
    db::{Database, DatabaseConfig, MigrationRunner},
    email::{EmailError, MailFuture, Mailer, OutboundMessage},
    identity,
    model_policy::{ModelPolicyService, ProfileRateTier},
    registration::{
        RegistrationError, RegistrationService, RegistrationThrottle, ThrottleAction,
        ThrottleVerdict,
    },
};
use tokio::sync::mpsc;

const ADMIN_PASSWORD: &str = "M013 integration administrator password";
const MEMBER_PASSWORD: &str = "M013 invited member password";
const BASE_URL: &str = "https://invite.example.test";
const INVITATION_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);

async fn database() -> (tempfile::TempDir, Database) {
    let directory = tempfile::tempdir().expect("temporary invitation directory");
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

async fn bootstrap_admin(database: &Database) -> identity::UserSummary {
    identity::mark_fresh_uninitialized(database)
        .await
        .expect("identity state initializes");
    let (admin, _) = identity::bootstrap_admin(database, "admin", ADMIN_PASSWORD)
        .await
        .expect("administrator bootstraps");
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

struct FailingMailer;

impl Mailer for FailingMailer {
    fn send<'a>(&'a self, _message: &'a OutboundMessage) -> MailFuture<'a> {
        Box::pin(async { Err(EmailError::Delivery) })
    }
}

fn service(database: &Database, mailer: Option<Arc<dyn Mailer>>) -> RegistrationService {
    RegistrationService::new(
        database.clone(),
        mailer,
        BASE_URL,
        false,
        Arc::new(RegistrationThrottle::new()),
    )
}

fn recording_service(
    database: &Database,
) -> (
    RegistrationService,
    mpsc::UnboundedReceiver<OutboundMessage>,
) {
    let (sender, receiver) = mpsc::unbounded_channel();
    (
        service(database, Some(Arc::new(RecordingMailer { sender }))),
        receiver,
    )
}

async fn token_from_mail(receiver: &mut mpsc::UnboundedReceiver<OutboundMessage>) -> String {
    let message = tokio::time::timeout(Duration::from_secs(5), receiver.recv())
        .await
        .expect("invitation mail arrives within the test bound")
        .expect("recording mailer remains connected");
    assert!(message.body().contains("/site/invite?token="));
    let marker = "/site/invite?token=";
    let start = message.body().find(marker).expect("link has a token") + marker.len();
    let token = message.body()[start..]
        .chars()
        .take_while(char::is_ascii_hexdigit)
        .collect::<String>();
    assert_eq!(token.len(), 64, "the link token is bounded and well formed");
    token
}

async fn issue_token(
    service: &RegistrationService,
    receiver: &mut mpsc::UnboundedReceiver<OutboundMessage>,
    actor: &str,
    address: &str,
    profile_id: Option<&str>,
) -> (String, String) {
    let invitation_id = service
        .issue(actor, address, profile_id, INVITATION_TTL)
        .await
        .expect("invitation issues and is delivered");
    let token = token_from_mail(receiver).await;
    (invitation_id, token)
}

async fn scalar_i64(database: &Database, sql: &'static str) -> i64 {
    database
        .call(move |connection| connection.query_row(sql, [], |row| row.get(0)))
        .await
        .expect("scalar query succeeds")
}

#[tokio::test]
async fn issue_accept_and_replay_keep_only_selector_digest_and_address_link() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    let policy = ModelPolicyService::new(database.clone());
    policy
        .create_profile(
            "member-default",
            "Member default",
            "deny",
            ProfileRateTier::default(),
            &admin.id,
        )
        .await
        .expect("default profile is created");
    policy
        .create_profile(
            "member-special",
            "Special member",
            "allow",
            ProfileRateTier::default(),
            &admin.id,
        )
        .await
        .expect("explicit profile is created");
    policy
        .set_default_member_profile(Some("member-default"), &admin.id)
        .await
        .expect("default member profile is selected");
    let (service, mut mail) = recording_service(&database);

    let (special_id, special_token) = issue_token(
        &service,
        &mut mail,
        &admin.id,
        " Special@Example.Test ",
        Some("member-special"),
    )
    .await;
    let preview = service
        .invitation_preview(&special_token)
        .await
        .expect("live token has a safe preview");
    assert_eq!(preview.address, "Special@Example.Test");
    assert_eq!(preview.profile_name.as_deref(), Some("Special member"));
    let rows = service
        .list_invitations()
        .await
        .expect("operator list reads");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, special_id);
    assert_eq!(rows[0].state, "outstanding");

    let stored = database
        .call({
            move |connection| {
                connection.query_row(
                    "SELECT selector, digest FROM member_invitations WHERE id = ?1",
                    [&special_id],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                )
            }
        })
        .await
        .expect("selector and digest are stored");
    assert_eq!(stored.0, special_token[..16]);
    assert_eq!(stored.1.len(), 64);
    assert_ne!(stored.1, special_token);
    assert!(stored.0 != special_token);
    assert_eq!(
        database
            .call({
                let raw = special_token.clone();
                move |connection| {
                    connection.query_row(
                        "SELECT COUNT(*) FROM member_invitations WHERE selector = ?1 OR digest = ?1",
                        [&raw],
                        |row| row.get::<_, i64>(0),
                    )
                }
            })
            .await
            .expect("raw token lookup is absent"),
        0
    );

    let special = service
        .accept_with_address(
            &special_token,
            "special-member",
            MEMBER_PASSWORD,
            "special@example.test",
        )
        .await
        .expect("invitation creates a member using its stored address");
    assert_eq!(special.role, "member");
    assert_eq!(special.state, "active");
    assert!(!special.must_change_password);
    let assigned_profile = database
        .call({
            let user_id = special.id.clone();
            move |connection| {
                connection.query_row(
                    "SELECT profile_id FROM user_profile_assignments WHERE user_id = ?1",
                    [&user_id],
                    |row| row.get::<_, String>(0),
                )
            }
        })
        .await
        .expect("explicit profile is assigned");
    assert_eq!(assigned_profile, "member-special");
    assert!(matches!(
        service
            .accept(&special_token, "replay-member", MEMBER_PASSWORD)
            .await,
        Err(RegistrationError::TokenInvalid)
    ));
    assert!(matches!(
        service.invitation_preview(&special_token).await,
        Err(RegistrationError::TokenInvalid)
    ));

    let (default_id, default_token) =
        issue_token(&service, &mut mail, &admin.id, "default@example.test", None).await;
    let default_member = service
        .accept(&default_token, "default-member", MEMBER_PASSWORD)
        .await
        .expect("invitation without a profile uses the default");
    let default_profile = database
        .call({
            let user_id = default_member.id.clone();
            move |connection| {
                connection.query_row(
                    "SELECT profile_id FROM user_profile_assignments WHERE user_id = ?1",
                    [&user_id],
                    |row| row.get::<_, String>(0),
                )
            }
        })
        .await
        .expect("default profile is assigned");
    assert_eq!(default_profile, "member-default");

    let invitation_state: (String, Option<String>) = database
        .call({
            let id = default_id.clone();
            move |connection| {
                connection.query_row(
                    "SELECT state, consumed_user_id FROM (                       SELECT CASE WHEN consumed_at IS NOT NULL THEN 'accepted' ELSE 'outstanding' END AS state,                               consumed_user_id FROM member_invitations WHERE id = ?1                     )",
                    [&id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
            }
        })
        .await
        .expect("consumption is recorded");
    assert_eq!(invitation_state.0, "accepted");
    assert_eq!(
        invitation_state.1.as_deref(),
        Some(default_member.id.as_str())
    );
    assert_eq!(
        database
            .call({
                let address = "default@example.test".to_owned();
                let user_id = default_member.id.clone();
                move |connection| {
                    connection.query_row(
                        "SELECT COUNT(*) FROM pending_registrations                          WHERE normalized_email = ?1 AND consumed_at IS NOT NULL AND consumed_user_id = ?2",
                        (&address, &user_id),
                        |row| row.get::<_, i64>(0),
                    )
                }
            })
            .await
            .expect("consumed address link is retained"),
        1
    );
    assert_eq!(
        database
            .call(|connection| {
                connection.query_row(
                    "SELECT COUNT(*) FROM user_admin_audit WHERE target_id LIKE '%@%'",
                    [],
                    |row| row.get::<_, i64>(0),
                )
            })
            .await
            .expect("audit contains no addresses"),
        0
    );
    assert_eq!(
        scalar_i64(
            &database,
            "SELECT COUNT(*) FROM users WHERE role = 'member'"
        )
        .await,
        2
    );
    assert!(matches!(
        service
            .issue(&admin.id, "default@example.test", None, INVITATION_TTL)
            .await,
        Err(RegistrationError::EmailTaken)
    ));
}

#[tokio::test]
async fn invalid_address_username_and_token_attempts_leave_the_invitation_live() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    let (service, mut mail) = recording_service(&database);
    let (invitation_id, token) =
        issue_token(&service, &mut mail, &admin.id, "bound@example.test", None).await;

    assert!(matches!(
        service.accept(&token, "admin", MEMBER_PASSWORD).await,
        Err(RegistrationError::UsernameTaken)
    ));
    assert!(matches!(
        service
            .accept_with_address(
                &token,
                "bound-member",
                MEMBER_PASSWORD,
                "other@example.test"
            )
            .await,
        Err(RegistrationError::TokenInvalid)
    ));
    assert!(matches!(
        service.invitation_preview(&"z".repeat(64)).await,
        Err(RegistrationError::TokenInvalid)
    ));
    assert!(matches!(
        service.invitation_preview("not-a-token").await,
        Err(RegistrationError::TokenInvalid)
    ));

    let state = database
        .call({
            let id = invitation_id.clone();
            move |connection| {
                connection.query_row(
                    "SELECT consumed_at IS NULL FROM member_invitations WHERE id = ?1",
                    [&id],
                    |row| row.get::<_, bool>(0),
                )
            }
        })
        .await
        .expect("invalid attempts do not consume the invitation");
    assert!(state);
    let member = service
        .accept(&token, "bound-member", MEMBER_PASSWORD)
        .await
        .expect("the same token remains redeemable after invalid attempts");
    assert_eq!(member.username, "bound-member");
}

#[tokio::test]
async fn revoked_and_expired_invitations_refuse_without_creating_members() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    let (service, mut mail) = recording_service(&database);

    let (revoked_id, revoked_token) =
        issue_token(&service, &mut mail, &admin.id, "revoked@example.test", None).await;
    service
        .revoke(&admin.id, &revoked_id)
        .await
        .expect("outstanding invitation revokes");
    assert!(matches!(
        service
            .accept(&revoked_token, "revoked-member", MEMBER_PASSWORD)
            .await,
        Err(RegistrationError::TokenInvalid)
    ));
    assert!(matches!(
        service.revoke(&admin.id, &revoked_id).await,
        Err(RegistrationError::TokenInvalid)
    ));

    let (expired_id, expired_token) =
        issue_token(&service, &mut mail, &admin.id, "expired@example.test", None).await;
    database
        .call({
            let id = expired_id;
            move |connection| {
                connection.execute(
                    "UPDATE member_invitations SET created_at = datetime('now', '-2 seconds'),                      expires_at = datetime('now', '-1 seconds') WHERE id = ?1",
                    [&id],
                )?;
                Ok(())
            }
        })
        .await
        .expect("invitation is made expired while preserving its CHECK");
    assert!(matches!(
        service
            .accept(&expired_token, "expired-member", MEMBER_PASSWORD)
            .await,
        Err(RegistrationError::TokenInvalid)
    ));
    assert_eq!(
        scalar_i64(
            &database,
            "SELECT COUNT(*) FROM users WHERE role = 'member'"
        )
        .await,
        0
    );
}

#[tokio::test]
async fn expired_unconsumed_registration_frees_an_address_for_invitation_issue() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    let (service, mut mail) = recording_service(&database);
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO pending_registrations(id, username, normalized_username, email, \
                 normalized_email, password_hash, created_at, expires_at) \
                 VALUES ('expired-pending', 'expired-pending', 'expired-pending', \
                 'expired-address@example.test', 'expired-address@example.test', 'unused', \
                 datetime('now', '-2 days'), datetime('now', '-1 day'))",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("an expired unconsumed registration is seeded");
    let (invitation_id, token) = issue_token(
        &service,
        &mut mail,
        &admin.id,
        "expired-address@example.test",
        None,
    )
    .await;
    assert!(!invitation_id.is_empty());
    let member = service
        .accept(&token, "expired-address-member", MEMBER_PASSWORD)
        .await
        .expect("the invitation is accepted after the expired row is reclaimed");
    assert_eq!(member.username, "expired-address-member");
}

#[tokio::test]
async fn expired_unconsumed_registrations_do_not_block_invitation_acceptance() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    let (service, mut mail) = recording_service(&database);
    let (_invitation_id, token) =
        issue_token(&service, &mut mail, &admin.id, "invitee@example.test", None).await;
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO pending_registrations(id, username, normalized_username, email, \
                 normalized_email, password_hash, created_at, expires_at) \
                 VALUES ('expired-email', 'expired-email', 'expired-email', \
                 'invitee@example.test', 'invitee@example.test', 'unused', \
                 datetime('now', '-2 days'), datetime('now', '-1 day'))",
                [],
            )?;
            connection.execute(
                "INSERT INTO pending_registrations(id, username, normalized_username, email, \
                 normalized_email, password_hash, created_at, expires_at) \
                 VALUES ('expired-username', 'wanted-name', 'wanted-name', \
                 'expired-username@example.test', 'expired-username@example.test', 'unused', \
                 datetime('now', '-2 days'), datetime('now', '-1 day'))",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("expired rows conflicting on address and username are seeded");
    let member = service
        .accept(&token, "wanted-name", MEMBER_PASSWORD)
        .await
        .expect("expired rows do not block acceptance");
    assert_eq!(member.username, "wanted-name");
}

#[tokio::test]
async fn failed_delivery_compensates_by_removing_the_undelivered_invitation() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    let service = service(&database, Some(Arc::new(FailingMailer)));

    assert!(matches!(
        service
            .issue(&admin.id, "failure@example.test", None, INVITATION_TTL)
            .await,
        Err(RegistrationError::InvitationDeliveryFailed)
    ));
    assert!(
        service
            .list_invitations()
            .await
            .expect("list reads")
            .is_empty()
    );
    assert_eq!(
        scalar_i64(&database, "SELECT COUNT(*) FROM member_invitations").await,
        0
    );
}

#[test]
fn invitation_throttle_has_its_own_five_attempt_bucket() {
    let throttle = RegistrationThrottle::new();
    let peer = Some(std::net::IpAddr::from([192, 0, 2, 13]));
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
        ThrottleVerdict::Admitted
    );
}
