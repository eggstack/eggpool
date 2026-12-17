use eggpool::{
    db::{Database, DatabaseConfig, MigrationRunner},
    identity,
    model_policy::{
        ModelPolicyError, ModelPolicyService, OPERATOR_PUBLIC_MEMBER_DEFAULT_RATE_TIER,
        ProfileRateTier, RateFundingSource, resolve_operator_public_member_rate_tier,
        resolve_rate_tier,
    },
    web_session,
};

async fn database() -> Database {
    let database = Database::open(DatabaseConfig::default())
        .await
        .expect("in-memory database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("schema migrates");
    database
}

async fn add_user(database: &Database, id: &'static str, role: &'static str) {
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash)\
                 VALUES (?1, ?1, ?1, ?2, 'test-hash')",
                (id, role),
            )?;
            Ok(())
        })
        .await
        .expect("user inserts");
}

#[tokio::test]
async fn profiles_are_default_deny_and_precedence_is_hard_deny_user_profile_default() {
    let database = database().await;
    add_user(&database, "admin-a", "admin").await;
    add_user(&database, "member-a", "member").await;
    let policy = ModelPolicyService::new(database.clone());

    let admin = policy.snapshot("admin-a").await.unwrap();
    let unassigned_member = policy.snapshot("member-a").await.unwrap();
    assert!(admin.allows("unlisted-model", None));
    assert!(!unassigned_member.allows("unlisted-model", None));

    policy
        .create_profile(
            "restricted",
            "Restricted",
            "deny",
            ProfileRateTier::default(),
            "admin-a",
        )
        .await
        .unwrap();
    policy
        .set_profile_rule("restricted", "model-a", "allow", "admin-a")
        .await
        .unwrap();
    policy
        .set_profile_rule("restricted", "model-a/provider-a", "deny", "admin-a")
        .await
        .unwrap();
    policy
        .set_profile_preference("restricted", Some("model-a"), "admin-a")
        .await
        .unwrap();
    let denied_preference = policy
        .set_profile_preference("restricted", Some("model-b"), "admin-a")
        .await;
    assert!(
        matches!(
            denied_preference,
            Err(ModelPolicyError::PreferredModelDenied)
        ),
        "unexpected preferred-model result: {denied_preference:?}"
    );
    policy
        .assign_profile("member-a", "restricted", "admin-a")
        .await
        .unwrap();

    let profile = policy.snapshot("member-a").await.unwrap();
    assert_eq!(profile.preferred_model_id(), Some("model-a"));
    assert!(profile.allows("model-a", None));
    assert!(!profile.allows("model-b", None));
    assert!(!profile.allows("model-a", Some("provider-a")));

    policy
        .set_user_override("member-a", "model-a", "allow", "admin-a")
        .await
        .unwrap();
    let user_override = policy.snapshot("member-a").await.unwrap();
    assert!(user_override.revision() > profile.revision());
    assert!(user_override.allows("model-a", Some("provider-a")));
    assert!(
        profile.allows("model-a", None),
        "old snapshots stay immutable"
    );

    policy
        .set_instance_denial("model-a", "admin-a", true)
        .await
        .unwrap();
    let denied = policy.snapshot("member-a").await.unwrap();
    assert!(!denied.allows("model-a", None));
    assert!(!denied.allows("model-a", Some("provider-a")));
    assert!(admin.allows("model-a", None), "admitted policy is frozen");

    database
        .call(|connection| {
            connection.execute(
                "UPDATE users SET state = 'disabled' WHERE id = 'member-a'",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    assert!(matches!(
        policy.snapshot("member-a").await,
        Err(ModelPolicyError::UserUnavailable)
    ));
    database.close().await.unwrap();
}

#[tokio::test]
async fn wildcard_and_noncanonical_policy_keys_are_rejected() {
    let database = database().await;
    add_user(&database, "admin-a", "admin").await;
    let policy = ModelPolicyService::new(database.clone());
    assert!(
        policy
            .create_profile(
                "restricted",
                &"x".repeat(65),
                "deny",
                ProfileRateTier::default(),
                "admin-a"
            )
            .await
            .is_err()
    );
    assert!(
        policy
            .set_profile_rule("restricted", "model-*", "allow", "admin-a")
            .await
            .is_err()
    );
    assert!(
        policy
            .set_profile_rule("restricted", " model-a", "allow", "admin-a")
            .await
            .is_err()
    );
    database.close().await.unwrap();
}

#[tokio::test]
async fn concurrent_policy_edit_keeps_each_snapshot_consistent_and_refreshes_new_work() {
    let database = database().await;
    add_user(&database, "admin-a", "admin").await;
    add_user(&database, "member-a", "member").await;
    let policy = ModelPolicyService::new(database.clone());
    let before = policy.snapshot("member-a").await.unwrap();
    assert!(!before.allows("model-a", None));

    let (edit, observed) = tokio::join!(
        policy.set_user_override("member-a", "model-a", "allow", "admin-a"),
        policy.snapshot("member-a"),
    );
    edit.unwrap();
    let observed = observed.unwrap();
    let after = policy.snapshot("member-a").await.unwrap();
    if observed.revision() == before.revision() {
        assert!(!observed.allows("model-a", None));
    } else {
        assert!(observed.allows("model-a", None));
    }
    assert!(after.revision() > before.revision());
    assert!(after.allows("model-a", None));
    assert!(
        !before.allows("model-a", None),
        "in-flight policy is immutable"
    );
    database.close().await.unwrap();
}

#[tokio::test]
async fn default_profile_provisions_future_members_only_and_is_audited() {
    let database = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) =
        identity::bootstrap_admin(&database, "admin-a", "M021 strong administrator password")
            .await
            .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    let policy = ModelPolicyService::new(database.clone());
    policy
        .create_profile(
            "team",
            "Team",
            "allow",
            ProfileRateTier::default(),
            &admin.id,
        )
        .await
        .unwrap();
    policy
        .set_profile_rule("team", "model-a/provider-a", "deny", &admin.id)
        .await
        .unwrap();
    policy
        .create_profile(
            "unused",
            "Unused",
            "deny",
            ProfileRateTier::default(),
            &admin.id,
        )
        .await
        .unwrap();

    let before_default = identity::create_member_with_profile(
        &database,
        &admin.id,
        "before-default",
        "M021 temporary password",
        None,
    )
    .await
    .unwrap();
    let before = policy.snapshot(&before_default.id).await.unwrap();
    assert!(!before.has_profile());
    assert!(!before.allows("model-a", None));

    policy
        .set_default_member_profile(Some("team"), &admin.id)
        .await
        .unwrap();
    assert!(
        policy
            .snapshot(&before_default.id)
            .await
            .unwrap()
            .revision()
            > before.revision()
    );
    let profiles = policy.list_profiles().await.unwrap();
    assert!(
        profiles
            .iter()
            .any(|profile| profile.id == "team" && profile.is_default_member_profile)
    );
    assert!(!policy.delete_profile("team", 2, &admin.id).await.unwrap());

    let created = identity::create_member_with_profile(
        &database,
        &admin.id,
        "after-default",
        "M021 temporary password",
        None,
    )
    .await
    .unwrap();
    let provisioned = policy.snapshot(&created.id).await.unwrap();
    assert!(provisioned.has_profile());
    assert!(provisioned.allows("model-a", None));
    assert!(!provisioned.allows("model-a", Some("provider-a")));
    assert!(!before.has_profile(), "existing snapshot stays unchanged");
    let still_unassigned = policy.snapshot(&before_default.id).await.unwrap();
    assert!(
        !still_unassigned.has_profile(),
        "default does not reassign existing members"
    );
    let explicitly_unassigned = identity::create_member_without_profile(
        &database,
        &admin.id,
        "explicit-no-profile",
        "M021 temporary password",
    )
    .await
    .unwrap();
    assert!(
        !policy
            .snapshot(&explicitly_unassigned.id)
            .await
            .unwrap()
            .has_profile(),
        "explicit no-profile bypasses the instance default"
    );

    policy
        .set_default_member_profile(None, &admin.id)
        .await
        .unwrap();
    let no_default_member = identity::create_member_with_profile(
        &database,
        &admin.id,
        "after-clear",
        "M021 temporary password",
        None,
    )
    .await
    .unwrap();
    assert!(
        !policy
            .snapshot(&no_default_member.id)
            .await
            .unwrap()
            .has_profile()
    );
    assert!(policy.delete_profile("unused", 1, &admin.id).await.unwrap());
    let audit = identity::admin_audit(&database, 100).await.unwrap();
    assert!(
        audit
            .iter()
            .any(|entry| entry.action == "set_default_member_profile")
    );
    assert!(
        audit
            .iter()
            .any(|entry| entry.action == "clear_default_member_profile")
    );
    database.close().await.unwrap();
}

#[tokio::test]
async fn member_creation_racing_default_change_observes_one_complete_policy() {
    let database = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(
        &database,
        "admin-race",
        "M021 strong administrator password",
    )
    .await
    .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    let policy = ModelPolicyService::new(database.clone());
    policy
        .create_profile(
            "before",
            "Before",
            "deny",
            ProfileRateTier::default(),
            &admin.id,
        )
        .await
        .unwrap();
    policy
        .create_profile(
            "after",
            "After",
            "allow",
            ProfileRateTier::default(),
            &admin.id,
        )
        .await
        .unwrap();
    policy
        .set_default_member_profile(Some("before"), &admin.id)
        .await
        .unwrap();

    let (changed, created) = tokio::join!(
        policy.set_default_member_profile(Some("after"), &admin.id),
        identity::create_member_with_profile(
            &database,
            &admin.id,
            "racing-member",
            "M021 temporary password",
            None,
        ),
    );
    changed.unwrap();
    let created = created.unwrap();
    let assigned = database
        .call(move |connection| {
            let mut statement = connection
                .prepare("SELECT profile_id FROM user_profile_assignments WHERE user_id = ?1")?;
            statement
                .query_map([created.id], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()
        })
        .await
        .unwrap();
    assert_eq!(assigned.len(), 1);
    assert!(assigned[0] == "before" || assigned[0] == "after");
    let member_policy = policy
        .snapshot(
            &identity::get_user_by_name(&database, "racing-member")
                .await
                .unwrap()
                .unwrap()
                .id,
        )
        .await
        .unwrap();
    assert!(member_policy.has_profile());
    database.close().await.unwrap();
}

#[tokio::test]
async fn revoked_admin_session_cannot_commit_a_policy_mutation() {
    let database = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(
        &database,
        "policy-admin",
        "M015 admin password before reset",
    )
    .await
    .unwrap();
    let issued = web_session::issue(&database, &admin.id).await.unwrap();
    let stale_principal = web_session::authenticate(&database, &issued.session_token)
        .await
        .unwrap()
        .expect("browser session is initially active");

    identity::reset_password(
        &database,
        &admin.username,
        "M015 admin password after reset",
    )
    .await
    .unwrap();
    let result = ModelPolicyService::new(database.clone())
        .with_browser_admin_session(&stale_principal)
        .create_profile(
            "stale-session-profile",
            "Stale session profile",
            "deny",
            ProfileRateTier::default(),
            &admin.id,
        )
        .await;
    assert!(matches!(result, Err(ModelPolicyError::Database(_))));
    let profile_exists = database
        .call(|connection| {
            connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM policy_profiles WHERE id = 'stale-session-profile')",
                [],
                |row| row.get::<_, bool>(0),
            )
        })
        .await
        .unwrap();
    assert!(
        !profile_exists,
        "revoked session must not commit policy state"
    );
    database.close().await.unwrap();
}

fn policy_decision(snapshot: &eggpool::model_policy::ModelPolicySnapshot) -> (i64, bool, bool) {
    (
        snapshot.revision(),
        snapshot.allows("model-a", None),
        snapshot.allows("other-model", None),
    )
}

async fn assert_policy_matches_fresh_load(
    database: &Database,
    service: &ModelPolicyService,
    user_id: &str,
) {
    let live = service.snapshot(user_id).await;
    let fresh = ModelPolicyService::new(database.clone())
        .snapshot(user_id)
        .await;
    match (live, fresh) {
        (Ok(live), Ok(fresh)) => assert_eq!(policy_decision(&live), policy_decision(&fresh)),
        (Err(live), Err(fresh)) => assert_eq!(live.to_string(), fresh.to_string()),
        (live, fresh) => panic!("policy snapshot diverged from a fresh load: {live:?} {fresh:?}"),
    }
}

#[tokio::test]
async fn policy_snapshot_matches_a_fresh_load_after_every_revision_class() {
    let database = database().await;
    add_user(&database, "admin-a", "admin").await;
    add_user(&database, "member-a", "member").await;
    let policy = ModelPolicyService::new(database.clone());
    assert_policy_matches_fresh_load(&database, &policy, "member-a").await;

    policy
        .create_profile(
            "restricted",
            "Restricted",
            "deny",
            ProfileRateTier::default(),
            "admin-a",
        )
        .await
        .unwrap();
    policy
        .set_profile_rule("restricted", "model-a", "allow", "admin-a")
        .await
        .unwrap();
    policy
        .assign_profile("member-a", "restricted", "admin-a")
        .await
        .unwrap();
    assert_policy_matches_fresh_load(&database, &policy, "member-a").await;

    policy
        .set_user_override("member-a", "other-model", "allow", "admin-a")
        .await
        .unwrap();
    assert_policy_matches_fresh_load(&database, &policy, "member-a").await;

    let admitted = policy.snapshot("member-a").await.unwrap();
    policy
        .set_instance_denial("model-a", "admin-a", true)
        .await
        .unwrap();
    let denied = policy.snapshot("member-a").await.unwrap();
    assert_ne!(
        policy_decision(&admitted),
        policy_decision(&denied),
        "a stale admitted snapshot must fail comparison with the current revision"
    );
    assert!(
        admitted.allows("model-a", None),
        "an in-flight admitted snapshot stays immutable"
    );
    assert!(!denied.allows("model-a", None));
    assert_policy_matches_fresh_load(&database, &policy, "member-a").await;

    database
        .call(|connection| {
            connection.execute("UPDATE users SET role = 'member' WHERE id = 'admin-a'", [])?;
            Ok(())
        })
        .await
        .unwrap();
    assert_policy_matches_fresh_load(&database, &policy, "admin-a").await;
    database
        .call(|connection| {
            connection.execute("UPDATE users SET role = 'admin' WHERE id = 'admin-a'", [])?;
            connection.execute(
                "UPDATE users SET auth_epoch = auth_epoch + 1 WHERE id = 'member-a'",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    assert_policy_matches_fresh_load(&database, &policy, "member-a").await;

    eggpool::user_budget::UserBudgetService::new(database.clone())
        .set_rule(
            "admin-a",
            "member-a",
            None,
            eggpool::user_budget::BudgetWindow::Day,
            eggpool::user_budget::BudgetLimits {
                requests: Some(4),
                ..eggpool::user_budget::BudgetLimits::default()
            },
        )
        .await
        .unwrap();
    assert_policy_matches_fresh_load(&database, &policy, "member-a").await;

    eggpool::instance_budget::InstanceBudgetService::new(database.clone())
        .set_rule(
            "admin-a",
            None,
            eggpool::user_budget::BudgetWindow::Day,
            eggpool::user_budget::BudgetLimits {
                requests: Some(4),
                ..eggpool::user_budget::BudgetLimits::default()
            },
        )
        .await
        .unwrap();
    assert_policy_matches_fresh_load(&database, &policy, "member-a").await;

    policy
        .set_default_member_profile(Some("restricted"), "admin-a")
        .await
        .unwrap();
    assert_policy_matches_fresh_load(&database, &policy, "member-a").await;

    let before_disable = policy.snapshot("member-a").await.unwrap();
    identity::set_user_enabled(&database, "admin-a", "member-a", false)
        .await
        .unwrap();
    assert!(before_disable.allows("other-model", None));
    assert_policy_matches_fresh_load(&database, &policy, "member-a").await;
    let denied_user = policy.snapshot("member-a").await.unwrap_err();
    assert!(matches!(denied_user, ModelPolicyError::UserUnavailable));
    database.close().await.unwrap();
}

#[tokio::test]
async fn profile_rate_tiers_resolve_through_assignment_and_the_default_profile() {
    let database = database().await;
    add_user(&database, "admin-a", "admin").await;
    add_user(&database, "member-a", "member").await;
    add_user(&database, "member-b", "member").await;
    let policy = ModelPolicyService::new(database.clone());

    let tier = ProfileRateTier {
        max_concurrent: Some(4),
        max_requests_per_minute: Some(120),
        max_tokens_per_second: Some(50_000),
    };
    policy
        .create_profile("metered", "Metered", "allow", tier, "admin-a")
        .await
        .unwrap();
    policy
        .assign_profile("member-a", "metered", "admin-a")
        .await
        .unwrap();
    let assigned = policy.snapshot("member-a").await.unwrap();
    assert_eq!(
        assigned.rate_tier(),
        tier,
        "an assigned profile supplies the member ceilings"
    );
    assert_eq!(assigned.prepaid_rate_tier(), tier);
    let unassigned = policy.snapshot("member-b").await.unwrap();
    assert!(
        unassigned.rate_tier().is_empty(),
        "an unassigned member without a default profile keeps no ceiling"
    );
    assert!(unassigned.prepaid_rate_tier().is_empty());

    policy
        .set_default_member_profile(Some("metered"), "admin-a")
        .await
        .unwrap();
    let defaulted = policy.snapshot("member-b").await.unwrap();
    assert_eq!(
        defaulted.rate_tier(),
        tier,
        "the default member profile supplies a ceiling for future members"
    );
    assert_eq!(defaulted.prepaid_rate_tier(), tier);

    policy
        .create_profile(
            "plain",
            "Plain",
            "allow",
            ProfileRateTier::default(),
            "admin-a",
        )
        .await
        .unwrap();
    policy
        .assign_profile("member-b", "plain", "admin-a")
        .await
        .unwrap();
    let explicitly_assigned = policy.snapshot("member-b").await.unwrap();
    assert!(
        explicitly_assigned.rate_tier().is_empty(),
        "an assigned profile without ceilings is never widened by the default"
    );
    assert!(explicitly_assigned.prepaid_rate_tier().is_empty());

    let narrowed = ProfileRateTier {
        max_concurrent: Some(2),
        ..ProfileRateTier::default()
    };
    let version = policy
        .list_profiles()
        .await
        .unwrap()
        .into_iter()
        .find(|profile| profile.id == "metered")
        .expect("metered profile is listed")
        .version;
    assert!(
        policy
            .update_profile("metered", "Metered", "allow", narrowed, version, "admin-a")
            .await
            .unwrap()
    );
    let metered = policy
        .list_profiles()
        .await
        .unwrap()
        .into_iter()
        .find(|profile| profile.id == "metered")
        .expect("metered profile is listed");
    assert_eq!(metered.rate_tier, narrowed);
    assert_eq!(
        policy.snapshot("member-a").await.unwrap().rate_tier(),
        narrowed
    );
    assert!(
        policy
            .snapshot("member-b")
            .await
            .unwrap()
            .rate_tier()
            .is_empty(),
        "the assigned profile, not the default, owns member-b's ceiling"
    );
    database.close().await.unwrap();
}

#[test]
fn funding_source_resolver_selects_one_complete_rate_tier() {
    let plan = ProfileRateTier {
        max_concurrent: Some(2),
        ..ProfileRateTier::default()
    };
    let prepaid = ProfileRateTier {
        max_requests_per_minute: Some(120),
        max_tokens_per_second: Some(50_000),
        ..ProfileRateTier::default()
    };
    let cases = [
        ("plan-only", RateFundingSource::Plan, plan),
        ("prepaid-only", RateFundingSource::Prepaid, prepaid),
        ("both sources", RateFundingSource::Plan, plan),
        ("neither source", RateFundingSource::Prepaid, prepaid),
    ];
    for (case, source, expected) in cases {
        assert_eq!(resolve_rate_tier(plan, prepaid, source), expected, "{case}");
    }
}

#[test]
fn operator_public_member_default_only_fills_a_wholly_empty_non_admin_tier() {
    let empty = ProfileRateTier::default();
    // The documented ceilings are spelled out here instead of referenced
    // through the production constant, so a change to that constant fails
    // this test rather than silently redefining the expectation.
    let expected_default = ProfileRateTier {
        max_concurrent: Some(2),
        max_requests_per_minute: Some(30),
        max_tokens_per_second: Some(20_000),
    };
    let partial = ProfileRateTier {
        max_concurrent: Some(7),
        ..ProfileRateTier::default()
    };
    let full = ProfileRateTier {
        max_concurrent: Some(8),
        max_requests_per_minute: Some(90),
        max_tokens_per_second: Some(40_000),
    };
    let cases = [
        (
            "invited member empty",
            eggpool::deployment::DeploymentProfile::PublicInvited,
            "member",
            empty,
            expected_default,
        ),
        (
            "paid member empty",
            eggpool::deployment::DeploymentProfile::PublicPaid,
            "member",
            empty,
            expected_default,
        ),
        (
            "member partial",
            eggpool::deployment::DeploymentProfile::PublicInvited,
            "member",
            partial,
            partial,
        ),
        (
            "member full",
            eggpool::deployment::DeploymentProfile::PublicPaid,
            "member",
            full,
            full,
        ),
        (
            "public admin",
            eggpool::deployment::DeploymentProfile::PublicInvited,
            "admin",
            empty,
            empty,
        ),
        (
            "local member",
            eggpool::deployment::DeploymentProfile::Local,
            "member",
            empty,
            empty,
        ),
    ];
    for (case, profile, role, configured, expected) in cases {
        assert_eq!(
            resolve_operator_public_member_rate_tier(profile, role, configured),
            expected,
            "{case}",
        );
    }
}

#[test]
fn the_operator_public_member_default_constant_is_the_documented_ceiling() {
    assert_eq!(
        OPERATOR_PUBLIC_MEMBER_DEFAULT_RATE_TIER,
        ProfileRateTier {
            max_concurrent: Some(2),
            max_requests_per_minute: Some(30),
            max_tokens_per_second: Some(20_000),
        }
    );
}

#[tokio::test]
async fn designated_prepaid_tier_overrides_displaced_member_profile_and_clears_back() {
    let database = database().await;
    add_user(&database, "admin-a", "admin").await;
    add_user(&database, "member-a", "member").await;
    let policy = ModelPolicyService::new(database.clone());

    let plan_tier = ProfileRateTier {
        max_concurrent: Some(2),
        max_requests_per_minute: Some(30),
        max_tokens_per_second: Some(5_000),
    };
    let member_tier = ProfileRateTier {
        max_concurrent: Some(4),
        max_requests_per_minute: Some(60),
        max_tokens_per_second: Some(10_000),
    };
    let prepaid_tier = ProfileRateTier {
        max_concurrent: Some(8),
        max_requests_per_minute: Some(120),
        max_tokens_per_second: Some(50_000),
    };
    policy
        .create_profile("plan-profile", "Plan profile", "deny", plan_tier, "admin-a")
        .await
        .unwrap();
    policy
        .set_profile_rule("plan-profile", "entitled-model", "allow", "admin-a")
        .await
        .unwrap();
    policy
        .create_profile("member-own", "Member own", "allow", member_tier, "admin-a")
        .await
        .unwrap();
    policy
        .create_profile(
            "prepaid-tier",
            "Prepaid tier",
            "allow",
            prepaid_tier,
            "admin-a",
        )
        .await
        .unwrap();
    policy
        .assign_profile("member-a", "plan-profile", "admin-a")
        .await
        .unwrap();
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO commercial_plans(id, name, policy_profile_id) \
                 VALUES ('assigned-plan', 'Assigned plan', 'plan-profile')",
                [],
            )?;
            connection.execute(
                "INSERT INTO user_plan_assignments( \
                    user_id, plan_id, assigned_by, displaced_profile_id) \
                 VALUES ('member-a', 'assigned-plan', 'admin-a', 'member-own')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();

    let fallback = policy.snapshot("member-a").await.unwrap();
    assert_eq!(fallback.rate_tier(), plan_tier);
    assert_eq!(fallback.prepaid_rate_tier(), member_tier);
    assert_eq!(fallback.rate_tier_for(RateFundingSource::Plan), plan_tier);
    assert_eq!(
        fallback.rate_tier_for(RateFundingSource::Prepaid),
        member_tier
    );
    assert!(fallback.allows("entitled-model", None));
    assert!(!fallback.allows("prepaid-only-model", None));
    assert!(matches!(
        policy.set_prepaid_profile(Some(""), "admin-a").await,
        Err(ModelPolicyError::InvalidPolicyInput)
    ));
    assert!(matches!(
        policy
            .set_prepaid_profile(Some("missing-profile"), "admin-a")
            .await,
        Err(ModelPolicyError::DefaultProfileNotFound)
    ));
    assert_eq!(policy.prepaid_profile().await.unwrap(), None);

    assert!(
        policy
            .set_prepaid_profile(Some("prepaid-tier"), "admin-a")
            .await
            .unwrap()
    );
    assert_eq!(
        policy.prepaid_profile().await.unwrap().as_deref(),
        Some("prepaid-tier")
    );
    assert!(
        !policy
            .set_prepaid_profile(Some("prepaid-tier"), "admin-a")
            .await
            .unwrap()
    );
    let designated = policy.snapshot("member-a").await.unwrap();
    assert!(designated.revision() > fallback.revision());
    assert_eq!(designated.rate_tier(), plan_tier);
    assert_eq!(designated.prepaid_rate_tier(), prepaid_tier);
    assert_eq!(designated.rate_tier_for(RateFundingSource::Plan), plan_tier);
    assert_eq!(
        designated.rate_tier_for(RateFundingSource::Prepaid),
        prepaid_tier
    );
    assert!(designated.allows("entitled-model", None));
    assert!(!designated.allows("prepaid-only-model", None));

    let prepaid_profile_version = policy
        .list_profiles()
        .await
        .unwrap()
        .into_iter()
        .find(|profile| profile.id == "prepaid-tier")
        .expect("prepaid profile remains listed with its own tier")
        .version;
    assert!(matches!(
        policy
            .delete_profile("prepaid-tier", prepaid_profile_version, "admin-a")
            .await,
        Err(ModelPolicyError::Database(_))
    ));

    assert!(policy.set_prepaid_profile(None, "admin-a").await.unwrap());
    assert_eq!(policy.prepaid_profile().await.unwrap(), None);
    assert!(!policy.set_prepaid_profile(None, "admin-a").await.unwrap());
    let cleared = policy.snapshot("member-a").await.unwrap();
    assert!(cleared.revision() > designated.revision());
    assert_eq!(cleared.rate_tier(), plan_tier);
    assert_eq!(cleared.prepaid_rate_tier(), member_tier);
    assert!(cleared.allows("entitled-model", None));
    assert!(!cleared.allows("prepaid-only-model", None));

    let listed_prepaid = policy
        .list_profiles()
        .await
        .unwrap()
        .into_iter()
        .find(|profile| profile.id == "prepaid-tier")
        .expect("profile remains listed after rejected deletion");
    assert_eq!(listed_prepaid.rate_tier, prepaid_tier);
    let audit = identity::admin_audit(&database, 100).await.unwrap();
    assert_eq!(
        audit
            .iter()
            .filter(|entry| entry.action == "set_prepaid_profile")
            .count(),
        1
    );
    assert_eq!(
        audit
            .iter()
            .filter(|entry| entry.action == "clear_prepaid_profile")
            .count(),
        1
    );
    database.close().await.unwrap();
}

#[tokio::test]
async fn profile_rate_tiers_reject_zero_and_out_of_range_ceilings() {
    let database = database().await;
    add_user(&database, "admin-a", "admin").await;
    let policy = ModelPolicyService::new(database.clone());
    let invalid = [
        ProfileRateTier {
            max_concurrent: Some(0),
            ..ProfileRateTier::default()
        },
        ProfileRateTier {
            max_concurrent: Some(eggpool::model_policy::MAX_PROFILE_CONCURRENT + 1),
            ..ProfileRateTier::default()
        },
        ProfileRateTier {
            max_requests_per_minute: Some(0),
            ..ProfileRateTier::default()
        },
        ProfileRateTier {
            max_requests_per_minute: Some(
                eggpool::model_policy::MAX_PROFILE_REQUESTS_PER_MINUTE + 1,
            ),
            ..ProfileRateTier::default()
        },
        ProfileRateTier {
            max_tokens_per_second: Some(0),
            ..ProfileRateTier::default()
        },
        ProfileRateTier {
            max_tokens_per_second: Some(eggpool::model_policy::MAX_PROFILE_TOKENS_PER_SECOND + 1),
            ..ProfileRateTier::default()
        },
    ];
    for (index, tier) in invalid.into_iter().enumerate() {
        let id = format!("too-fast-{index}");
        assert!(
            matches!(
                policy
                    .create_profile(&id, "Too fast", "allow", tier, "admin-a")
                    .await,
                Err(ModelPolicyError::InvalidPolicyInput)
            ),
            "invalid ceiling was accepted: {tier:?}"
        );
    }
    assert!(policy.list_profiles().await.unwrap().is_empty());
    database.close().await.unwrap();
}
