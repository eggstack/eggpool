use eggpool::{
    db::{Database, DatabaseConfig, MigrationRunner},
    identity::{self, IdentityError},
};

async fn database() -> Database {
    let database = Database::open(DatabaseConfig::default())
        .await
        .expect("in-memory DB opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("canonical schema migrates");
    database
}

#[tokio::test]
async fn bootstrap_is_atomic_and_personal_token_is_one_way() {
    let database = database().await;
    assert_eq!(
        identity::access_state(&database).await.unwrap(),
        "legacy_unmigrated"
    );
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    assert_eq!(
        identity::access_state(&database).await.unwrap(),
        "fresh_uninitialized"
    );
    let (admin, credential) =
        identity::bootstrap_admin(&database, "admin", "correct horse battery staple")
            .await
            .expect("first admin is created");

    assert_eq!(admin.role, "admin");
    assert_eq!(
        identity::access_state(&database).await.unwrap(),
        "admin_initialized"
    );
    assert!(
        identity::verify_api_token(&database, &credential.token)
            .await
            .expect("valid token check")
    );
    assert!(
        !identity::verify_api_token(&database, "not-a-token")
            .await
            .expect("invalid token check")
    );
    assert_eq!(
        identity::verify_password(&database, "ADMIN", "correct horse battery staple")
            .await
            .expect("password check")
            .expect("admin exists")
            .id,
        admin.id
    );

    let stored_hash = database
        .call({
            let admin_id = admin.id.clone();
            move |connection| {
                connection.query_row(
                    "SELECT password_hash FROM users WHERE id = ?1",
                    [&admin_id],
                    |row| row.get::<_, String>(0),
                )
            }
        })
        .await
        .expect("hash is readable for the invariant check");
    assert!(!stored_hash.contains("correct horse battery staple"));
    assert!(!stored_hash.is_empty());
    match identity::bootstrap_admin(&database, "other", "another valid password").await {
        Err(IdentityError::AdminAlreadyInitialized) => {}
        Err(error) => panic!("unexpected bootstrap error: {error}"),
        Ok(_) => panic!("second bootstrap unexpectedly succeeded"),
    }
    assert_eq!(identity::list_users(&database).await.unwrap().len(), 1);
    database.close().await.unwrap();
}

#[tokio::test]
async fn managed_transition_requires_an_active_admin_and_audits_once() {
    let database = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", "M020 strong admin password")
        .await
        .unwrap();

    assert!(matches!(
        identity::enable_managed(&database, "missing-admin").await,
        Err(IdentityError::AdministratorRequired)
    ));
    assert_eq!(
        identity::access_state(&database).await.unwrap(),
        "admin_initialized"
    );

    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    assert_eq!(identity::access_state(&database).await.unwrap(), "managed");
    let audit = identity::admin_audit(&database, 10).await.unwrap();
    assert_eq!(
        audit
            .iter()
            .filter(|entry| entry.action == "enable_managed")
            .count(),
        1
    );
    database.close().await.unwrap();
}

#[tokio::test]
async fn concurrent_first_member_creation_commits_one_transition_and_one_user() {
    let database = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", "M020 strong admin password")
        .await
        .unwrap();

    let (first, second) = tokio::join!(
        identity::create_member(
            &database,
            &admin.id,
            "ConcurrentMember",
            "M020 concurrent member password A"
        ),
        identity::create_member(
            &database,
            &admin.id,
            "concurrentmember",
            "M020 concurrent member password B"
        )
    );
    assert!(matches!(
        (&first, &second),
        (Ok(_), Err(IdentityError::UsernameConflict))
            | (Err(IdentityError::UsernameConflict), Ok(_))
    ));
    assert_eq!(identity::access_state(&database).await.unwrap(), "managed");
    assert_eq!(identity::list_users(&database).await.unwrap().len(), 2);
    let audit = identity::admin_audit(&database, 20).await.unwrap();
    assert_eq!(
        audit
            .iter()
            .filter(|entry| entry.action == "enable_managed")
            .count(),
        1
    );
    assert_eq!(
        audit
            .iter()
            .filter(|entry| entry.action == "create_user")
            .count(),
        1
    );
    database.close().await.unwrap();
}

#[tokio::test]
async fn simultaneous_bootstrap_commits_only_one_admin() {
    let database = database().await;
    let (first, second) = tokio::join!(
        identity::bootstrap_admin(&database, "admin", "first safe password 123"),
        identity::bootstrap_admin(&database, "admin", "second safe password 456"),
    );
    assert_ne!(first.is_ok(), second.is_ok());
    assert_eq!(identity::list_users(&database).await.unwrap().len(), 1);
    database.close().await.unwrap();
}

#[tokio::test]
async fn password_reset_revokes_api_credentials_and_rejects_bad_passwords() {
    let database = database().await;
    let (_, credential) =
        identity::bootstrap_admin(&database, "admin", "initial safe password 123")
            .await
            .unwrap();
    assert!(
        identity::verify_api_token(&database, &credential.token)
            .await
            .unwrap()
    );
    assert!(matches!(
        identity::reset_password(&database, "admin", "short").await,
        Err(IdentityError::InvalidPassword)
    ));

    identity::reset_password(&database, "admin", "replacement password 456")
        .await
        .expect("password is changed");
    assert!(
        !identity::verify_api_token(&database, &credential.token)
            .await
            .unwrap()
    );
    assert!(
        identity::verify_password(&database, "admin", "replacement password 456")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        identity::verify_password(&database, "admin", "initial safe password 123")
            .await
            .unwrap()
            .is_none()
    );
    let replacement_credential = identity::issue_api_token(&database, "admin", "test client")
        .await
        .expect("personal credential can be issued");
    assert_eq!(
        identity::revoke_api_tokens(&database, "admin")
            .await
            .expect("personal credentials can be revoked"),
        1
    );
    assert!(
        !identity::verify_api_token(&database, &replacement_credential.token)
            .await
            .unwrap()
    );
    database.close().await.unwrap();
}

#[tokio::test]
async fn personal_upstream_grant_defaults_to_deny_and_a_failed_publish_is_not_shared() {
    let database = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", "correct horse battery staple")
        .await
        .unwrap();
    let member = identity::create_member(
        &database,
        &admin.id,
        "member",
        "temporary member password 123",
    )
    .await
    .unwrap();
    assert_eq!(
        eggpool::personal_upstream::instance_grant(&database)
            .await
            .unwrap(),
        eggpool::personal_upstream::GrantEffect::Deny
    );
    assert_eq!(
        eggpool::personal_upstream::effective_grant(&database, &member.id)
            .await
            .unwrap(),
        eggpool::personal_upstream::GrantEffect::Deny
    );
    let directory = std::env::temp_dir().join(format!(
        "eggpool-upstream-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let config_path = directory.join("config.toml");
    let env_path = directory.join(".env");
    let original = include_str!("../config.example.toml");
    std::fs::write(&config_path, original).unwrap();
    let secret = "sk-personal-sentinel-value";
    let failed = eggpool::personal_upstream::add_personal_account_publishing(
        &database,
        eggpool::personal_upstream::PersonalAccountWrite {
            actor_id: &admin.id,
            user_id: &member.id,
            provider_id: "opencode-go",
            account_name: "personal-go",
            secret,
            config_path: &config_path,
            env_path: &env_path,
            cluster_mode: eggpool::config::ClusterMode::Single,
            require_self_service: false,
        },
        eggpool::personal_upstream::PublishMode::Fail,
    )
    .await;
    assert!(
        matches!(
            failed,
            Err(eggpool::personal_upstream::PersonalUpstreamError::PublicationRestored)
        ),
        "{failed:?}"
    );
    assert_eq!(std::fs::read_to_string(&config_path).unwrap(), original);
    assert!(!env_path.exists());
    assert!(
        eggpool::personal_upstream::list_bindings(&database, None)
            .await
            .unwrap()
            .is_empty()
    );

    eggpool::personal_upstream::add_personal_account(
        &database,
        eggpool::personal_upstream::PersonalAccountWrite {
            actor_id: &admin.id,
            user_id: &member.id,
            provider_id: "opencode-go",
            account_name: "personal-go",
            secret,
            config_path: &config_path,
            env_path: &env_path,
            cluster_mode: eggpool::config::ClusterMode::Single,
            require_self_service: false,
        },
    )
    .await
    .expect("personal account publishes when the server is not running");
    let config_text = std::fs::read_to_string(&config_path).unwrap();
    let env_text = std::fs::read_to_string(&env_path).unwrap();
    assert!(env_text.contains(secret));
    assert!(!config_text.contains(secret));
    assert!(config_text.contains("EGGPOOL_UPSTREAM_"));
    let stored = database
        .call(|connection| {
            let grants: String = connection.query_row(
                "SELECT group_concat(effect, ' ') FROM personal_upstream_grants",
                [],
                |row| row.get(0),
            )?;
            let bindings: String = connection.query_row(
                "SELECT group_concat(provider_id || ' ' || account_name || ' ' || user_id || ' ' || state, ' ')
                 FROM personal_upstream_bindings",
                [],
                |row| row.get(0),
            )?;
            let audit: String = connection.query_row(
                "SELECT group_concat(action || ' ' || target_id, ' ') FROM user_admin_audit",
                [],
                |row| row.get(0),
            )?;
            Ok(format!("{grants} {bindings} {audit}"))
        })
        .await
        .unwrap();
    assert!(!stored.contains(secret));
    let snapshot = eggpool::personal_upstream::load_snapshot(&database)
        .await
        .unwrap();
    assert!(!snapshot.excludes("opencode-go", "personal-go", Some(&member.id)));
    assert!(snapshot.excludes("opencode-go", "personal-go", Some("other-user")));
    assert!(snapshot.excludes("opencode-go", "personal-go", None));
    let collision = eggpool::personal_upstream::add_personal_account(
        &database,
        eggpool::personal_upstream::PersonalAccountWrite {
            actor_id: &admin.id,
            user_id: &member.id,
            provider_id: "opencode-go",
            account_name: "personal-go",
            secret,
            config_path: &config_path,
            env_path: &env_path,
            cluster_mode: eggpool::config::ClusterMode::Single,
            require_self_service: false,
        },
    )
    .await;
    assert!(matches!(
        collision,
        Err(eggpool::personal_upstream::PersonalUpstreamError::NameCollision)
    ));
    identity::set_user_enabled(&database, &admin.id, &member.id, false)
        .await
        .unwrap();
    let withdrawn = eggpool::personal_upstream::load_snapshot(&database)
        .await
        .unwrap();
    assert!(withdrawn.excludes("opencode-go", "personal-go", Some(&member.id)));
    identity::set_user_enabled(&database, &admin.id, &member.id, true)
        .await
        .unwrap();
    let still_withdrawn = eggpool::personal_upstream::load_snapshot(&database)
        .await
        .unwrap();
    assert!(still_withdrawn.excludes("opencode-go", "personal-go", Some(&member.id)));
    let _ = std::fs::remove_dir_all(&directory);
    database.close().await.unwrap();
}

#[tokio::test]
async fn multi_instance_member_upstream_writes_refuse_before_db_or_file_changes() {
    let database = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", "M020 strong admin password")
        .await
        .unwrap();
    let member = identity::create_member(
        &database,
        &admin.id,
        "member",
        "M020 strong member password",
    )
    .await
    .unwrap();
    eggpool::personal_upstream::set_instance_grant(
        &database,
        &admin.id,
        eggpool::personal_upstream::GrantEffect::Allow,
    )
    .await
    .unwrap();

    let directory = std::env::temp_dir().join(format!(
        "eggpool-multi-upstream-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let config_path = directory.join("config.toml");
    let env_path = directory.join(".env");
    let original = include_str!("../config.example.toml");
    std::fs::write(&config_path, original).unwrap();
    let secret = "sk-multi-member-upstream-secret";
    let refusal = "personal upstream mutation is unavailable in multi-instance mode; configuration is operator-owned";

    let add = eggpool::personal_upstream::add_personal_account(
        &database,
        eggpool::personal_upstream::PersonalAccountWrite {
            actor_id: &member.id,
            user_id: &member.id,
            provider_id: "opencode-go",
            account_name: "member-go",
            secret,
            config_path: &config_path,
            env_path: &env_path,
            cluster_mode: eggpool::config::ClusterMode::Multi,
            require_self_service: true,
        },
    )
    .await
    .expect_err("multi-instance member add is refused");
    assert!(matches!(
        &add,
        eggpool::personal_upstream::PersonalUpstreamError::MultiInstanceMutationUnavailable
    ));
    assert_eq!(add.to_string(), refusal);
    assert!(!add.to_string().contains(secret));
    assert!(!add.to_string().contains(config_path.to_str().unwrap()));
    assert_eq!(std::fs::read_to_string(&config_path).unwrap(), original);
    assert!(!env_path.exists());
    assert!(
        eggpool::personal_upstream::list_bindings(&database, None)
            .await
            .unwrap()
            .is_empty(),
        "the denied add writes no binding"
    );
    assert_eq!(
        eggpool::personal_upstream::instance_grant(&database)
            .await
            .unwrap(),
        eggpool::personal_upstream::GrantEffect::Allow,
        "the refused operation does not mutate grants"
    );

    eggpool::personal_upstream::add_personal_account(
        &database,
        eggpool::personal_upstream::PersonalAccountWrite {
            actor_id: &admin.id,
            user_id: &member.id,
            provider_id: "opencode-go",
            account_name: "operator-go",
            secret,
            config_path: &config_path,
            env_path: &env_path,
            cluster_mode: eggpool::config::ClusterMode::Multi,
            require_self_service: false,
        },
    )
    .await
    .expect("operator provisioning remains available in multi-instance mode");
    let operator_config = std::fs::read(&config_path).unwrap();
    let operator_env = std::fs::read(&env_path).unwrap();
    let before_remove = eggpool::personal_upstream::list_bindings(&database, Some(&member.id))
        .await
        .unwrap();
    assert_eq!(before_remove.len(), 1);
    assert_eq!(before_remove[0].account_name, "operator-go");

    let remove = eggpool::personal_upstream::remove_personal_account(
        &database,
        eggpool::personal_upstream::PersonalAccountWrite {
            actor_id: &member.id,
            user_id: &member.id,
            provider_id: "opencode-go",
            account_name: "operator-go",
            secret: "",
            config_path: &config_path,
            env_path: &env_path,
            cluster_mode: eggpool::config::ClusterMode::Multi,
            require_self_service: true,
        },
    )
    .await
    .expect_err("multi-instance member remove is refused");
    assert!(matches!(
        &remove,
        eggpool::personal_upstream::PersonalUpstreamError::MultiInstanceMutationUnavailable
    ));
    assert_eq!(remove.to_string(), refusal);
    assert_eq!(std::fs::read(&config_path).unwrap(), operator_config);
    assert_eq!(std::fs::read(&env_path).unwrap(), operator_env);
    assert_eq!(
        eggpool::personal_upstream::list_bindings(&database, Some(&member.id))
            .await
            .unwrap(),
        before_remove,
        "the denied remove leaves the existing binding unchanged"
    );
    let snapshot = eggpool::personal_upstream::load_snapshot(&database)
        .await
        .expect("operator-provisioned bindings remain readable");
    assert!(!snapshot.excludes("opencode-go", "operator-go", Some(&member.id)));
    assert!(snapshot.excludes("opencode-go", "operator-go", Some("another-member")));

    eggpool::personal_upstream::remove_personal_account(
        &database,
        eggpool::personal_upstream::PersonalAccountWrite {
            actor_id: &admin.id,
            user_id: &member.id,
            provider_id: "opencode-go",
            account_name: "operator-go",
            secret: "",
            config_path: &config_path,
            env_path: &env_path,
            cluster_mode: eggpool::config::ClusterMode::Multi,
            require_self_service: false,
        },
    )
    .await
    .expect("operator removal remains available in multi-instance mode");
    assert!(
        eggpool::personal_upstream::list_bindings(&database, Some(&member.id))
            .await
            .unwrap()
            .is_empty(),
        "operator removal withdraws the binding"
    );
    assert!(
        !std::fs::read_to_string(&config_path)
            .unwrap()
            .contains("operator-go")
    );
    assert!(!std::fs::read_to_string(&env_path).unwrap().contains(secret));

    let _ = std::fs::remove_dir_all(&directory);
    database.close().await.unwrap();
}

#[tokio::test]
async fn password_hash_keeps_argon2id_parameters_and_unknown_users_take_the_dummy_path() {
    let database = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) =
        identity::bootstrap_admin(&database, "admin", "M036 strong password phrase 0001")
            .await
            .expect("administrator bootstraps");
    let stored_hash = database
        .call({
            let admin_id = admin.id.clone();
            move |connection| {
                connection.query_row(
                    "SELECT password_hash FROM users WHERE id = ?1",
                    [&admin_id],
                    |row| row.get::<_, String>(0),
                )
            }
        })
        .await
        .expect("stored password hash reads");
    assert!(
        stored_hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"),
        "password hashes keep the exact Argon2id v19 parameter contract: {stored_hash}"
    );
    assert!(!stored_hash.contains("M036 strong password phrase 0001"));
    assert_eq!(
        identity::verify_password(
            &database,
            "missing-user",
            "M036 strong password phrase 0001"
        )
        .await
        .expect("unknown user verification returns cleanly"),
        None,
        "unknown users fail without revealing whether the account exists"
    );
    assert_eq!(
        identity::verify_password(&database, "admin", "wrong password phrase 0001")
            .await
            .expect("wrong password verification returns cleanly"),
        None
    );
    let (unknown, correct, wrong) = tokio::join!(
        identity::verify_password(
            &database,
            "missing-user",
            "M036 strong password phrase 0001"
        ),
        identity::verify_password(&database, "admin", "M036 strong password phrase 0001"),
        identity::verify_password(&database, "admin", "wrong password phrase 0001"),
    );
    assert!(
        unknown
            .expect("unknown concurrent verification returns")
            .is_none()
    );
    assert_eq!(
        correct
            .expect("correct concurrent verification returns")
            .expect("admin exists")
            .id,
        admin.id
    );
    assert!(
        wrong
            .expect("wrong concurrent verification returns")
            .is_none()
    );
    database.close().await.unwrap();
}
