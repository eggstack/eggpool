use std::{sync::Arc, time::Duration};

use eggpool::{
    Config,
    db::{Database, DatabaseConfig, MigrationRunner},
    identity,
    model_policy::{ModelPolicyService, ProfileRateTier},
    public_site_content::{listed_plans, read_markdown_page, read_page, read_state},
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager},
    server::{ServerRuntime, ServerRuntimeHandle, ShutdownReason},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

async fn database() -> (tempfile::TempDir, Database) {
    let directory = tempfile::tempdir().expect("temporary admin directory");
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

async fn http_request(
    address: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: &str,
    cookies: Option<&str>,
    origin: Option<&str>,
    bearer: Option<&str>,
) -> String {
    request_with_provenance(address, method, path, body, cookies, origin, None, bearer).await
}

/// A same-origin browser form POST sends `Origin` and `Referer` together, which
/// is the header set the raw helper above never produces.
#[allow(clippy::too_many_arguments)]
async fn browser_form_post(
    address: std::net::SocketAddr,
    path: &str,
    body: &str,
    cookies: Option<&str>,
    origin: &str,
    referer: &str,
) -> String {
    request_with_provenance(
        address,
        "POST",
        path,
        body,
        cookies,
        Some(origin),
        Some(referer),
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn request_with_provenance(
    address: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: &str,
    cookies: Option<&str>,
    origin: Option<&str>,
    referer: Option<&str>,
    bearer: Option<&str>,
) -> String {
    let mut stream = TcpStream::connect(address).await.expect("connect");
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
    if let Some(token) = bearer {
        request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write request");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .await
        .expect("read response");
    response
}

fn session_pair(response: &str) -> (String, String, String) {
    let session = cookie(response, "eggpool_session");
    let csrf = cookie(response, "eggpool_csrf");
    let header = format!("eggpool_session={session}; eggpool_csrf={csrf}");
    (session, csrf, header)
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

#[tokio::test]
async fn profile_edits_use_compare_and_swap_and_are_audited() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) =
        identity::bootstrap_admin(&database, "admin", "M006 strong admin password passphrase")
            .await
            .unwrap();
    let policy = ModelPolicyService::new(database.clone());
    policy
        .create_profile(
            "restricted",
            "Restricted",
            "deny",
            ProfileRateTier::default(),
            &admin.id,
        )
        .await
        .unwrap();
    let profile = policy.list_profiles().await.unwrap().remove(0);
    assert_eq!(profile.version, 1);
    assert!(
        policy
            .update_profile(
                "restricted",
                "Restricted v2",
                "deny",
                ProfileRateTier::default(),
                profile.version,
                &admin.id,
            )
            .await
            .unwrap()
    );
    assert!(
        !policy
            .update_profile(
                "restricted",
                "Stale edit",
                "allow",
                ProfileRateTier::default(),
                profile.version,
                &admin.id,
            )
            .await
            .unwrap()
    );
    policy
        .set_profile_rule("restricted", "model-a", "allow", &admin.id)
        .await
        .unwrap();
    assert_eq!(policy.list_profile_rules().await.unwrap().len(), 1);
    assert!(
        policy
            .remove_profile_rule("restricted", "model-a", &admin.id)
            .await
            .unwrap()
    );
    let audit = identity::admin_audit(&database, 20).await.unwrap();
    assert!(audit.iter().any(|entry| entry.action == "create_profile"));
    assert!(audit.iter().any(|entry| entry.action == "update_profile"));
    assert!(
        audit
            .iter()
            .any(|entry| entry.action == "remove_profile_rule")
    );
    database.close().await.unwrap();
}

#[tokio::test]
async fn two_user_browser_journey_fences_admin_data_and_personal_credentials() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, admin_token) =
        identity::bootstrap_admin(&database, "admin", "M006 strong admin password passphrase")
            .await
            .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();

    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    let candidate =
        RuntimeGenerationFactory::prepare(&process, config.clone(), "admin-ui".into(), 1)
            .await
            .expect("runtime generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });
    let origin = format!("http://{address}");

    let login_form = "username=admin&password=M006+strong+admin+password+passphrase";
    let admin_login = http_request(
        address,
        "POST",
        "/login",
        login_form,
        None,
        Some(&origin),
        None,
    )
    .await;
    assert!(admin_login.starts_with("HTTP/1.1 303"), "{admin_login}");
    let (_, csrf, admin_cookies) = session_pair(&admin_login);
    let personal_admin_token_to_users = http_request(
        address,
        "GET",
        "/users",
        "",
        None,
        None,
        Some(&admin_token.token),
    )
    .await;
    assert!(
        personal_admin_token_to_users.starts_with("HTTP/1.1 401"),
        "{personal_admin_token_to_users}"
    );
    let admin_only_users = http_request(
        address,
        "GET",
        "/users",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(
        admin_only_users.starts_with("HTTP/1.1 200"),
        "{admin_only_users}"
    );
    assert!(
        admin_only_users.contains("<h3>Member spend preference</h3><p>Not applicable.</p>"),
        "an administrator-only roster loads without a member spend-order claim: {admin_only_users}"
    );
    assert!(!admin_only_users.contains("Preference: auto;"));

    let profile_form = format!("profile_id=team&name=Team&default_effect=deny&csrf={csrf}");
    let profile_created = http_request(
        address,
        "POST",
        "/admin/profiles/create",
        &profile_form,
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(
        profile_created.starts_with("HTTP/1.1 303"),
        "{profile_created}"
    );

    let default_form = format!("profile_id=team&csrf={csrf}");
    let default_saved = http_request(
        address,
        "POST",
        "/admin/profiles/default",
        &default_form,
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(default_saved.starts_with("HTTP/1.1 303"), "{default_saved}");
    let profiles_page = http_request(
        address,
        "GET",
        "/profiles",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(
        profiles_page.contains("Default member profile"),
        "{profiles_page}"
    );
    assert!(
        profiles_page.contains("<option value=\"team\" selected>Team</option>"),
        "the saved default must be reflected in the profile controls: {profiles_page}"
    );
    assert!(
        profiles_page.contains("No default profile"),
        "the operator must retain a way to clear the default: {profiles_page}"
    );
    assert!(
        profiles_page.contains("Prepaid rate tier"),
        "the prepaid funding tier is an operator designation: {profiles_page}"
    );

    let prepaid_saved = http_request(
        address,
        "POST",
        "/admin/profiles/prepaid",
        &format!("profile_id=team&csrf={csrf}"),
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(
        prepaid_saved.starts_with("HTTP/1.1 303"),
        "administrator can save the prepaid tier"
    );
    assert_eq!(
        ModelPolicyService::new(database.clone())
            .prepaid_profile()
            .await
            .unwrap()
            .as_deref(),
        Some("team")
    );
    let prepaid_cleared = http_request(
        address,
        "POST",
        "/admin/profiles/prepaid",
        &format!("profile_id=&csrf={csrf}"),
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(
        prepaid_cleared.starts_with("HTTP/1.1 303"),
        "administrator can clear the prepaid tier"
    );
    assert_eq!(
        ModelPolicyService::new(database.clone())
            .prepaid_profile()
            .await
            .unwrap(),
        None
    );
    let prepaid_audit = identity::admin_audit(&database, 100).await.unwrap();
    assert_eq!(
        prepaid_audit
            .iter()
            .filter(|entry| entry.action == "set_prepaid_profile")
            .count(),
        1
    );
    assert_eq!(
        prepaid_audit
            .iter()
            .filter(|entry| entry.action == "clear_prepaid_profile")
            .count(),
        1
    );

    let create_form =
        format!("username=member&password=M006+temporary+member+password&profile_id=&csrf={csrf}");
    let created = http_request(
        address,
        "POST",
        "/admin/users/create",
        &create_form,
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(created.starts_with("HTTP/1.1 303"), "{created}");
    let assigned_default: bool = database
        .call(|connection| {
            connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM user_profile_assignments a JOIN users u ON u.id = a.user_id WHERE u.username = 'member' AND a.profile_id = 'team')",
                [],
                |row| row.get(0),
            )
        })
        .await
        .unwrap();
    assert!(
        assigned_default,
        "browser creation applies the selected instance default"
    );
    let explicit_none_form = format!(
        "username=without-profile&password=M006+temporary+member+password&profile_id=__none&csrf={csrf}"
    );
    let explicit_none_created = http_request(
        address,
        "POST",
        "/admin/users/create",
        &explicit_none_form,
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(
        explicit_none_created.starts_with("HTTP/1.1 303"),
        "{explicit_none_created}"
    );
    let explicitly_unassigned: bool = database
        .call(|connection| {
            connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM user_profile_assignments a JOIN users u ON u.id = a.user_id WHERE u.username = 'without-profile')",
                [],
                |row| row.get(0),
            )
        })
        .await
        .unwrap();
    assert!(
        !explicitly_unassigned,
        "explicit no-profile choice bypasses default"
    );
    let preference_member = identity::list_users(&database)
        .await
        .unwrap()
        .into_iter()
        .find(|user| user.username == "member")
        .expect("member exists for the preference fixture");
    let preference_state = eggpool::billing::ledger::BillingService::new(database.clone())
        .set_spend_preference(
            &preference_member.id,
            &preference_member.id,
            eggpool::billing::ledger::SpendPreference::PrepaidFirst,
            Some(15),
            true,
        )
        .await
        .expect("member preference is stored");
    let preference_expiry = preference_state
        .until
        .expect("prepaid-first preference has an expiry");
    let preference_acknowledged_at = preference_state
        .acknowledged_at
        .expect("prepaid-first preference has an acknowledgement");
    let user_page = http_request(
        address,
        "GET",
        "/users",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(user_page.starts_with("HTTP/1.1 200"), "{user_page}");
    assert!(user_page.contains("member"), "{user_page}");
    assert!(
        user_page.contains("Preference: prepaid_first; effective order: prepaid_first;"),
        "the administrator sees the member's effective spend order: {user_page}"
    );
    assert!(
        user_page.contains(&format!("expiry: {preference_expiry};")),
        "the administrator sees the preference expiry: {user_page}"
    );
    assert!(
        user_page.contains(&preference_acknowledged_at),
        "the administrator sees the acknowledgement instant: {user_page}"
    );
    assert!(
        user_page.contains(
            "Preference: auto; effective order: plan_first; expiry: none; acknowledged: none."
        ),
        "a member with no stored preference sees the auto default: {user_page}"
    );
    assert!(
        user_page.contains("<h3>Member spend preference</h3><p>Not applicable.</p>"),
        "an administrator row has no member spend-order claim: {user_page}"
    );
    let preference_write_affordance = user_page.split("<form").skip(1).any(|form| {
        let opening_tag = form.split('>').next().unwrap_or_default();
        opening_tag.contains("method=\"post\"")
            && [
                "/admin/users/spend-preference",
                "/admin/users/prepaid",
                "/admin/users/spend-order",
                "/account/billing/spend-order",
            ]
            .iter()
            .any(|route| opening_tag.contains(route))
    });
    assert!(
        !preference_write_affordance,
        "the read-only member preference has no POST form: {user_page}"
    );
    assert!(
        user_page.contains("<option value=\"team\" selected>Team</option>"),
        "{user_page}"
    );
    assert!(
        user_page.contains("Unassigned. Models are denied until a profile is assigned."),
        "{user_page}"
    );
    assert!(
        !user_page.contains("M006 temporary member password")
            && !user_page.contains("M006+temporary+member+password"),
        "{user_page}"
    );
    // The budget form distinguishes hard versus estimated enforcement
    // instead of labeling every dimension an estimate.
    assert!(user_page.contains("name=\"enforcement\""), "{user_page}");
    assert!(
        user_page.contains("Hard (prove worst-case bound or deny)"),
        "{user_page}"
    );
    assert!(
        user_page.contains("Estimated (approximate hold)"),
        "{user_page}"
    );

    // Hard-mode budget rules are manageable through the admin form; invalid
    // modes are rejected, and members see the mode on their page.
    let budget_member_id = identity::list_users(&database)
        .await
        .unwrap()
        .into_iter()
        .find(|user| user.username == "member")
        .expect("created member is listed")
        .id;
    let hard_budget_form = format!(
        "user_id={budget_member_id}&model_id=&window=day&max_requests=&max_tokens=5000&max_microdollars=&max_concurrent=&enforcement=hard&csrf={csrf}"
    );
    let hard_budget_saved = http_request(
        address,
        "POST",
        "/admin/users/budget",
        &hard_budget_form,
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(
        hard_budget_saved.starts_with("HTTP/1.1 303"),
        "{hard_budget_saved}"
    );
    let invalid_budget_form = format!(
        "user_id={budget_member_id}&model_id=&window=day&max_requests=&max_tokens=5000&max_microdollars=&max_concurrent=&enforcement=guaranteed&csrf={csrf}"
    );
    let invalid_budget_rejected = http_request(
        address,
        "POST",
        "/admin/users/budget",
        &invalid_budget_form,
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(
        invalid_budget_rejected.starts_with("HTTP/1.1 400"),
        "{invalid_budget_rejected}"
    );

    // Instance ceilings share the admin page and remain separate from member
    // credentials.
    assert!(
        user_page.contains("Instance budget ceilings"),
        "{user_page}"
    );
    let instance_form = format!(
        "model_id=&window=day&max_requests=100&max_tokens=&max_microdollars=&max_concurrent=&enforcement=estimated&csrf={csrf}"
    );
    let instance_saved = http_request(
        address,
        "POST",
        "/admin/budget/instance",
        &instance_form,
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(
        instance_saved.starts_with("HTTP/1.1 303"),
        "{instance_saved}"
    );
    let users_after_instance = http_request(
        address,
        "GET",
        "/users",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(
        users_after_instance.contains("All models"),
        "{users_after_instance}"
    );
    let instance_remove_form = format!(
        "model_id=&window=day&max_requests=&max_tokens=&max_microdollars=&max_concurrent=&csrf={csrf}"
    );
    let instance_removed = http_request(
        address,
        "POST",
        "/admin/budget/instance/remove",
        &instance_remove_form,
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(
        instance_removed.starts_with("HTTP/1.1 303"),
        "{instance_removed}"
    );

    let missing_csrf =
        "username=intruder&password=M006+temporary+member+password&profile_id=&csrf=";
    let csrf_rejected = http_request(
        address,
        "POST",
        "/admin/users/create",
        missing_csrf,
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(csrf_rejected.starts_with("HTTP/1.1 403"), "{csrf_rejected}");

    let member_login_form = "username=member&password=M006+temporary+member+password";
    let member_login = http_request(
        address,
        "POST",
        "/login",
        member_login_form,
        None,
        Some(&origin),
        None,
    )
    .await;
    assert!(member_login.starts_with("HTTP/1.1 303"), "{member_login}");
    assert!(
        member_login.contains("/account?password=required"),
        "{member_login}"
    );
    let (_, member_csrf, member_cookies) = session_pair(&member_login);
    let member_prepaid_post = http_request(
        address,
        "POST",
        "/admin/profiles/prepaid",
        &format!("profile_id=team&csrf={member_csrf}"),
        Some(&member_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(
        member_prepaid_post.starts_with("HTTP/1.1 403"),
        "a non-administrator cannot designate the prepaid tier"
    );
    let member_profiles = http_request(
        address,
        "GET",
        "/profiles",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(
        member_profiles.starts_with("HTTP/1.1 403"),
        "a non-administrator cannot view the profile administration page"
    );
    assert!(
        !member_profiles.contains("/admin/profiles/prepaid")
            && !member_profiles.contains("Prepaid rate tier"),
        "the refused response does not expose the administrator-only prepaid designation"
    );
    assert_eq!(
        ModelPolicyService::new(database.clone())
            .prepaid_profile()
            .await
            .unwrap(),
        None,
        "a denied non-administrator POST leaves the prepaid designation unchanged"
    );
    let forbidden_users = http_request(
        address,
        "GET",
        "/users",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(
        forbidden_users.starts_with("HTTP/1.1 403"),
        "{forbidden_users}"
    );
    let member_admin_post = format!(
        "username=intruder&password=M006+temporary+member+password&profile_id=&csrf={member_csrf}"
    );
    let member_create_forbidden = http_request(
        address,
        "POST",
        "/admin/users/create",
        &member_admin_post,
        Some(&member_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(
        member_create_forbidden.starts_with("HTTP/1.1 403"),
        "{member_create_forbidden}"
    );
    let member_instance_post = format!(
        "model_id=&window=day&max_requests=1&max_tokens=&max_microdollars=&max_concurrent=&enforcement=estimated&csrf={member_csrf}"
    );
    let member_instance_forbidden = http_request(
        address,
        "POST",
        "/admin/budget/instance",
        &member_instance_post,
        Some(&member_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(
        member_instance_forbidden.starts_with("HTTP/1.1 403"),
        "{member_instance_forbidden}"
    );

    let change_password = format!(
        "current_password=M006+temporary+member+password&new_password=M006+new+member+password+passphrase&csrf={member_csrf}"
    );
    let changed = http_request(
        address,
        "POST",
        "/account/password",
        &change_password,
        Some(&member_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(changed.starts_with("HTTP/1.1 303"), "{changed}");
    let member_login_form = "username=member&password=M006+new+member+password+passphrase";
    let member_login = http_request(
        address,
        "POST",
        "/login",
        member_login_form,
        None,
        Some(&origin),
        None,
    )
    .await;
    assert!(member_login.starts_with("HTTP/1.1 303"), "{member_login}");
    let (_, member_csrf, member_cookies) = session_pair(&member_login);

    let my_account = http_request(
        address,
        "GET",
        "/my-account",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(my_account.starts_with("HTTP/1.1 200"), "{my_account}");
    assert!(my_account.contains("My accessible models"), "{my_account}");
    assert!(!my_account.contains(&admin.username), "{my_account}");

    let member_usage = http_request(
        address,
        "GET",
        "/usage",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(member_usage.starts_with("HTTP/1.1 200"), "{member_usage}");
    assert!(!member_usage.contains(&admin.username), "{member_usage}");
    assert!(
        member_usage.contains("<td>hard</td>"),
        "member usage page must show the hard enforcement mode: {member_usage}"
    );

    let token_form = format!("label=member+laptop&csrf={member_csrf}");
    let token_created = http_request(
        address,
        "POST",
        "/account/tokens",
        &token_form,
        Some(&member_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(token_created.starts_with("HTTP/1.1 200"), "{token_created}");
    assert_html_security_headers(&token_created);
    assert!(
        token_created
            .to_ascii_lowercase()
            .contains("cache-control: no-store")
    );
    let token_start = token_created
        .find("epk1_")
        .expect("one-time token appears once in issue response");
    let token = token_created[token_start..]
        .split('<')
        .next()
        .expect("token text is present")
        .to_owned();
    assert!(token.starts_with("epk1_"));
    assert_eq!(token_created.matches(&token).count(), 1);
    let member_models =
        http_request(address, "GET", "/v1/models", "", None, None, Some(&token)).await;
    assert!(member_models.starts_with("HTTP/1.1 200"), "{member_models}");
    let token_to_admin = http_request(address, "GET", "/users", "", None, None, Some(&token)).await;
    assert!(
        token_to_admin.starts_with("HTTP/1.1 401"),
        "{token_to_admin}"
    );
    let member_id = identity::list_users(&database)
        .await
        .unwrap()
        .into_iter()
        .find(|user| user.username == "member")
        .expect("created member is listed")
        .id;
    let member_credential = identity::list_user_credentials(&database, &member_id)
        .await
        .unwrap()
        .remove(0);
    let revoke_form = format!("credential_id={}&csrf={member_csrf}", member_credential.id);
    let revoked = http_request(
        address,
        "POST",
        "/account/tokens/revoke",
        &revoke_form,
        Some(&member_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(revoked.starts_with("HTTP/1.1 303"), "{revoked}");
    let revoked_token =
        http_request(address, "GET", "/v1/models", "", None, None, Some(&token)).await;
    assert!(revoked_token.starts_with("HTTP/1.1 401"), "{revoked_token}");
    let refreshed_account = http_request(
        address,
        "GET",
        "/my-account",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(!refreshed_account.contains(&token), "{refreshed_account}");

    let known_user_id = admin.id.clone();
    database
        .call(move |connection| {
            let window_start: i64 = connection.query_row(
                "SELECT (CAST(strftime('%s', 'now') AS INTEGER) / 60) * 60",
                [],
                |row| row.get(0),
            )?;
            connection.execute(
                "INSERT INTO security_events(window_start, event_code, outcome, principal_kind, user_id, event_count) \
                 VALUES (?1, 'scope_denied', 'denied', 'agent_token', ?2, 3)",
                (window_start, known_user_id),
            )?;
            connection.execute(
                "INSERT INTO security_events(window_start, event_code, outcome, principal_kind, user_id, event_count) \
                 VALUES (?1, 'session_rejected', 'refused', 'browser_session', 'removed-user-id', 2)",
                [window_start],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let audit = http_request(
        address,
        "GET",
        "/admin/audit",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(audit.starts_with("HTTP/1.1 200"), "{audit}");
    assert_html_security_headers(&audit);
    assert!(audit.contains("create_user"), "{audit}");
    assert!(audit.contains("assign_profile"), "{audit}");
    assert!(audit.contains("issue_token"), "{audit}");
    assert!(audit.contains("Security events"), "{audit}");
    assert!(
        audit.contains(
            "<td>scope_denied</td><td>denied</td><td>agent_token</td><td>3</td><td>admin</td>"
        ),
        "security events resolve an existing user for display: {audit}"
    );
    assert!(
        audit.contains(
            "<td>session_rejected</td><td>refused</td><td>browser_session</td><td>2</td><td>-</td>"
        ),
        "a deleted user's event renders without an identity: {audit}"
    );
    let member_audit = http_request(
        address,
        "GET",
        "/admin/audit",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(member_audit.starts_with("HTTP/1.1 403"), "{member_audit}");
    assert!(
        !member_audit.contains("Security events"),
        "members cannot read the administrator audit section: {member_audit}"
    );

    assert!(matches!(
        identity::set_user_enabled(&database, &admin.id, &admin.id, false).await,
        Err(identity::IdentityError::LastAdminProtected)
    ));
    handle.request_shutdown(ShutdownReason::Requested);
    tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .expect("server shutdown completes")
        .unwrap()
        .unwrap();
    database.close().await.unwrap();
}

/// Start the managed dashboard on an ephemeral loopback port.
async fn managed_server(
    database: &Database,
) -> (
    std::net::SocketAddr,
    ServerRuntimeHandle,
    tokio::task::JoinHandle<()>,
) {
    managed_server_with_proxies(database, Vec::new()).await
}

/// Start the managed dashboard with a trusted-proxy list.
async fn managed_server_with_proxies(
    database: &Database,
    trusted_proxies: Vec<String>,
) -> (
    std::net::SocketAddr,
    ServerRuntimeHandle,
    tokio::task::JoinHandle<()>,
) {
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    config.security.trusted_proxies = trusted_proxies;
    managed_server_with_config(database, config).await
}

/// Start a managed dashboard carrying the supplied configuration.
async fn managed_server_with_config(
    database: &Database,
    config: Config,
) -> (
    std::net::SocketAddr,
    ServerRuntimeHandle,
    tokio::task::JoinHandle<()>,
) {
    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let candidate =
        RuntimeGenerationFactory::prepare(&process, config.clone(), "browser-signin".into(), 1)
            .await
            .expect("runtime generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let _ = runtime.serve_listener(listener).await;
    });
    (address, handle, task)
}

/// A managed dashboard with an operator-public deployment profile and one
/// configured upstream provider, so the public model pages are mounted.
fn public_managed_config() -> Config {
    let mut config = Config::default();
    config.deployment.profile = "public-invited".to_owned();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    config.models.startup_refresh = false;
    config.registration.enabled = true;
    config.registration.verification_required = false;
    config.registration.base_url = "https://member.example.test".to_owned();

    let mut provider = eggpool::config::ProviderConfig {
        id: "provider-a".to_owned(),
        base_url: "https://provider-a.invalid/v1".to_owned(),
        protocols: vec!["openai".to_owned()],
        auth: eggpool::config::ProviderAuthConfig {
            mode: "none".to_owned(),
            ..eggpool::config::ProviderAuthConfig::default()
        },
        ..eggpool::config::ProviderConfig::default()
    };
    provider.accounts.push(eggpool::config::AccountConfig {
        name: "account-a".to_owned(),
        ..eggpool::config::AccountConfig::default()
    });
    config.providers.insert("provider-a".to_owned(), provider);
    config
}

#[tokio::test]
async fn browser_sign_in_accepts_the_origin_and_referer_pair_a_real_browser_sends() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) =
        identity::bootstrap_admin(&database, "admin", "M011 strong admin password passphrase")
            .await
            .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    let (address, handle, task) = managed_server(&database).await;
    let origin = format!("http://{address}");
    let form = "username=admin&password=M011+strong+admin+password+passphrase";

    // Chrome sends both headers on a same-origin form POST; rejecting that pair
    // would make the admin and member sign-in screens unusable in any browser.
    let signed_in = browser_form_post(
        address,
        "/login",
        form,
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    assert!(signed_in.contains("eggpool_session="), "{signed_in}");
    let (_, _csrf, cookies) = session_pair(&signed_in);

    let users = http_request(address, "GET", "/users", "", Some(&cookies), None, None).await;
    assert!(users.starts_with("HTTP/1.1 200"), "{users}");

    // The same pair must still fail closed when the referer is cross-site.
    let refused = browser_form_post(
        address,
        "/login",
        form,
        None,
        &origin,
        "https://attacker.test/login",
    )
    .await;
    assert!(refused.starts_with("HTTP/1.1 403"), "{refused}");
    assert!(!refused.contains("eggpool_session="), "{refused}");

    handle.request_shutdown(ShutdownReason::Requested);
    tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .expect("server shutdown completes")
        .expect("server task joins");
    database.close().await.unwrap();
}

const ADMIN_PASSWORD: &str = "M024 strong admin password passphrase";
const MEMBER_PASSWORD: &str = "M024 member password passphrase";
const MEMBER_TEMPORARY_PASSWORD: &str = "M024 temporary member password";

/// The full `Set-Cookie` header for one cookie, so the attributes can be
/// asserted rather than only the value.
fn set_cookie_header(response: &str, name: &str) -> String {
    response
        .lines()
        .find_map(|line| {
            let (header, value) = line.split_once(':')?;
            if !header.eq_ignore_ascii_case("set-cookie") {
                return None;
            }
            value
                .trim()
                .strip_prefix(&format!("{name}="))
                .map(str::to_owned)
        })
        .expect("cookie is set")
}

/// One response header value, for the redirect targets.
fn response_header(response: &str, name: &str) -> Option<String> {
    response.lines().find_map(|line| {
        let (header, value) = line.split_once(':')?;
        header
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_owned())
    })
}

/// The value of the page's hidden CSRF field.
fn hidden_csrf(body: &str) -> String {
    let marker = "name=\"csrf\" value=\"";
    let start = body
        .find(marker)
        .expect("the page carries a hidden csrf field")
        + marker.len();
    let end = start + body[start..].find('"').expect("the csrf field is closed");
    body[start..end].to_owned()
}

/// A managed instance with an administrator and a member.
///
/// `forced_change` keeps the member's forced password change, so the sign-in
/// lands on the forced-change redirect rather than on the member landing
/// page.
async fn managed_member_instance(
    forced_change: bool,
) -> (
    tempfile::TempDir,
    Database,
    std::net::SocketAddr,
    ServerRuntimeHandle,
    tokio::task::JoinHandle<()>,
) {
    let (directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", ADMIN_PASSWORD)
        .await
        .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    identity::create_member_without_profile(
        &database,
        &admin.id,
        "member",
        MEMBER_TEMPORARY_PASSWORD,
    )
    .await
    .unwrap();
    if !forced_change {
        identity::reset_password(&database, "member", MEMBER_PASSWORD)
            .await
            .unwrap();
    }
    let (address, handle, task) = managed_server(&database).await;
    (directory, database, address, handle, task)
}

async fn shutdown(handle: ServerRuntimeHandle, task: tokio::task::JoinHandle<()>) {
    handle.request_shutdown(ShutdownReason::Requested);
    tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .expect("server shutdown completes")
        .expect("server task joins");
}

/// The account and the client address the sign-in throttle test spends.
///
/// The throttle table is process-local, so the test claims an account and a
/// client address of its own and keeps its budget out of the other tests in
/// this binary.
const THROTTLE_ACCOUNT: &str = "throttle-account";
const THROTTLE_PASSWORD: &str = "M024 throttle account password";
const THROTTLE_CLIENT: &str = "198.51.100.77";

/// A managed instance that trusts the loopback listener as a proxy, so a
/// request can name its own client address in `X-Forwarded-For`.
async fn managed_throttle_instance() -> (
    tempfile::TempDir,
    Database,
    std::net::SocketAddr,
    ServerRuntimeHandle,
    tokio::task::JoinHandle<()>,
) {
    let (directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", ADMIN_PASSWORD)
        .await
        .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    identity::create_member_without_profile(
        &database,
        &admin.id,
        THROTTLE_ACCOUNT,
        THROTTLE_PASSWORD,
    )
    .await
    .unwrap();
    identity::reset_password(&database, THROTTLE_ACCOUNT, THROTTLE_PASSWORD)
        .await
        .unwrap();
    let (address, handle, task) =
        managed_server_with_proxies(&database, vec!["127.0.0.1".to_owned()]).await;
    (directory, database, address, handle, task)
}

/// A form POST that names its client address in `X-Forwarded-For`.
async fn throttle_form_post(
    address: std::net::SocketAddr,
    path: &str,
    body: &str,
    origin: &str,
    referer: &str,
) -> String {
    let mut stream = TcpStream::connect(address).await.expect("connect");
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nOrigin: {origin}\r\nReferer: {referer}\r\nX-Forwarded-For: {THROTTLE_CLIENT}\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write request");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .await
        .expect("read response");
    response
}

#[tokio::test]
async fn browser_sign_in_sets_both_cookies_with_the_same_attributes() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", ADMIN_PASSWORD)
        .await
        .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    let (address, handle, task) = managed_server(&database).await;
    let origin = format!("http://{address}");

    let signed_in = browser_form_post(
        address,
        "/login",
        "username=admin&password=M024+strong+admin+password+passphrase",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");

    // The CSRF cookie is delivered on exactly the requests that carry the
    // session cookie, so both carry the same attributes.
    for name in ["eggpool_session", "eggpool_csrf"] {
        let header = set_cookie_header(&signed_in, name);
        assert!(header.contains("Path=/"), "{name}: {header}");
        assert!(header.contains("HttpOnly"), "{name}: {header}");
        assert!(header.contains("SameSite=Lax"), "{name}: {header}");
        assert!(header.contains("Max-Age=604800"), "{name}: {header}");
        assert!(!header.contains("SameSite=Strict"), "{name}: {header}");
        // The loopback listener is not secure, so `Secure` is not added.
        assert!(!header.contains("Secure"), "{name}: {header}");
    }

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn every_sign_in_failure_is_a_no_store_html_page_with_an_alert() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    let origin = format!("http://{address}");

    let refused = browser_form_post(
        address,
        "/login",
        "username=admin&password=not-the-admin-password",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(refused.starts_with("HTTP/1.1 401"), "{refused}");
    assert!(refused.contains("text/html"), "{refused}");
    assert!(refused.contains("role=\"alert\""), "{refused}");
    assert!(
        refused
            .to_ascii_lowercase()
            .contains("cache-control: no-store"),
        "{refused}"
    );

    let cross_origin = browser_form_post(
        address,
        "/login",
        "username=admin&password=M024+strong+admin+password+passphrase",
        None,
        "http://attacker.test",
        "http://attacker.test/login",
    )
    .await;
    assert!(cross_origin.starts_with("HTTP/1.1 403"), "{cross_origin}");
    assert!(cross_origin.contains("text/html"), "{cross_origin}");
    assert!(cross_origin.contains("role=\"alert\""), "{cross_origin}");
    assert!(
        cross_origin
            .to_ascii_lowercase()
            .contains("cache-control: no-store"),
        "{cross_origin}"
    );
    assert!(
        cross_origin.contains("Cross-origin sign-in is not allowed."),
        "{cross_origin}"
    );

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn a_session_without_the_csrf_cookie_renders_an_empty_field_and_the_mutation_is_refused() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    let origin = format!("http://{address}");
    let signed_in = browser_form_post(
        address,
        "/login",
        "username=admin&password=M024+strong+admin+password+passphrase",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    let (session, _csrf, _cookies) = session_pair(&signed_in);
    let session_only = format!("eggpool_session={session}");

    // The rendered field is derived from the cookie alone, so a request that
    // carries the session but not the CSRF cookie renders an empty field.
    let account = http_request(
        address,
        "GET",
        "/account",
        "",
        Some(&session_only),
        None,
        None,
    )
    .await;
    assert!(account.starts_with("HTTP/1.1 200"), "{account}");
    assert_eq!(hidden_csrf(&account), "");

    let refused = browser_form_post(
        address,
        "/account/password",
        "current_password=M024+strong+admin+password+passphrase&new_password=M024+new+admin+password+passphrase&csrf=",
        Some(&session_only),
        &origin,
        &format!("{origin}/account"),
    )
    .await;
    assert!(refused.starts_with("HTTP/1.1 403"), "{refused}");
    assert!(refused.contains("Invalid request token."), "{refused}");

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn a_session_with_both_cookies_renders_a_verifying_field_and_the_mutation_succeeds() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    let origin = format!("http://{address}");
    let signed_in = browser_form_post(
        address,
        "/login",
        "username=admin&password=M024+strong+admin+password+passphrase",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    let (_session, csrf, cookies) = session_pair(&signed_in);

    let account = http_request(address, "GET", "/account", "", Some(&cookies), None, None).await;
    assert!(account.starts_with("HTTP/1.1 200"), "{account}");
    let field = hidden_csrf(&account);
    assert!(!field.is_empty());
    // The rendered field is the token the session's CSRF digest verifies.
    assert!(field == csrf);

    let changed = browser_form_post(
        address,
        "/account/password",
        &format!("current_password=M024+strong+admin+password+passphrase&new_password=M024+new+admin+password+passphrase&csrf={field}"),
        Some(&cookies),
        &origin,
        &format!("{origin}/account"),
    )
    .await;
    assert!(changed.starts_with("HTTP/1.1 303"), "{changed}");

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn a_successful_sign_in_clears_the_account_failure_counter() {
    let (_directory, database, address, handle, task) = managed_throttle_instance().await;
    let origin = format!("http://{address}");
    let wrong = format!("username={THROTTLE_ACCOUNT}&password=not-the-account-password");
    let right = format!("username={THROTTLE_ACCOUNT}&password=M024+throttle+account+password");

    // Nine failures spend nine of the account's ten attempts.
    for _ in 0..9 {
        let refused = throttle_form_post(
            address,
            "/login",
            &wrong,
            &origin,
            &format!("{origin}/login"),
        )
        .await;
        assert!(refused.starts_with("HTTP/1.1 401"), "{refused}");
    }

    // The successful sign-in clears the account counter.
    let signed_in = throttle_form_post(
        address,
        "/login",
        &right,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");

    // Nine more failures fit inside the account's budget again. Without the
    // clear the counter would already stand at ten and these attempts would
    // be refused as throttled.
    for _ in 0..9 {
        let refused = throttle_form_post(
            address,
            "/login",
            &wrong,
            &origin,
            &format!("{origin}/login"),
        )
        .await;
        assert!(refused.starts_with("HTTP/1.1 401"), "{refused}");
    }

    // The tenth attempt is still inside the budget.
    let allowed = throttle_form_post(
        address,
        "/login",
        &wrong,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(allowed.starts_with("HTTP/1.1 401"), "{allowed}");

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn a_cross_site_unsafe_request_is_rejected_by_the_origin_check_before_the_handler_runs() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    let origin = format!("http://{address}");
    let signed_in = browser_form_post(
        address,
        "/login",
        "username=admin&password=M024+strong+admin+password+passphrase",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    let (_session, _csrf, cookies) = session_pair(&signed_in);

    // A cross-site form POST that carries the session but no CSRF cookie is
    // refused by the server-side origin check. The handler's own token
    // rejection is a different answer, so the two are distinguishable.
    let refused = browser_form_post(
        address,
        "/account/password",
        "current_password=M024+strong+admin+password+passphrase&new_password=M024+new+admin+password+passphrase&csrf=",
        Some(&cookies),
        "http://attacker.test",
        "http://attacker.test/attack",
    )
    .await;
    assert!(refused.starts_with("HTTP/1.1 403"), "{refused}");
    assert!(
        refused.contains("Cross-origin or insecure request rejected."),
        "{refused}"
    );
    assert!(!refused.contains("Invalid request token."), "{refused}");

    // A cross-site form POST that carries no cookie at all is refused by the
    // sign-in surface's own origin check, again before any credential check.
    let anonymous = browser_form_post(
        address,
        "/login",
        "username=admin&password=M024+strong+admin+password+passphrase",
        None,
        "http://attacker.test",
        "http://attacker.test/attack",
    )
    .await;
    assert!(anonymous.starts_with("HTTP/1.1 403"), "{anonymous}");
    assert!(
        anonymous.contains("Cross-origin sign-in is not allowed."),
        "{anonymous}"
    );
    assert!(!anonymous.contains("Invalid request token."), "{anonymous}");
    assert!(!anonymous.contains("eggpool_session="), "{anonymous}");

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn a_member_lands_on_the_member_landing_page_and_reaches_the_member_surface() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    let origin = format!("http://{address}");
    let signed_in = browser_form_post(
        address,
        "/login",
        "username=member&password=M024+member+password+passphrase",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    assert_eq!(
        response_header(&signed_in, "location").as_deref(),
        Some("/account/landing")
    );
    let (_session, _csrf, member_cookies) = session_pair(&signed_in);

    let landing = http_request(
        address,
        "GET",
        "/account/landing",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(landing.starts_with("HTTP/1.1 200"), "{landing}");
    for destination in ["/my-account", "/my-account/models", "/usage"] {
        assert!(
            landing.contains(&format!("href=\"{destination}\"")),
            "{landing}"
        );
    }
    // The landing page exposes no administrative route.
    for administrative in ["href=\"/users\"", "href=\"/profiles\"", "href=\"/admin/"] {
        assert!(!landing.contains(administrative), "{landing}");
    }

    // Every member destination is reachable from the landing page.
    for path in ["/my-account", "/my-account/models", "/usage"] {
        let page = http_request(address, "GET", path, "", Some(&member_cookies), None, None).await;
        assert!(page.starts_with("HTTP/1.1 200"), "{path}: {page}");
        for forbidden in [
            "href=\"/users",
            "href=\"/accounts",
            "href=\"/profiles",
            "href=\"/runtime",
        ] {
            assert!(
                !page.contains(forbidden),
                "{path} navigation contains {forbidden}: {page}"
            );
        }
        assert!(page.contains("href=\"/my-account"), "{path}: {page}");
        assert!(page.contains("href=\"/usage"), "{path}: {page}");
    }

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn an_administrator_still_lands_on_the_account_page_which_links_the_dashboard() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    let origin = format!("http://{address}");
    let signed_in = browser_form_post(
        address,
        "/login",
        "username=admin&password=M024+strong+admin+password+passphrase",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    assert_eq!(
        response_header(&signed_in, "location").as_deref(),
        Some("/account")
    );
    let (_session, _csrf, admin_cookies) = session_pair(&signed_in);

    let account = http_request(
        address,
        "GET",
        "/account",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(account.starts_with("HTTP/1.1 200"), "{account}");
    assert!(account.contains("href=\"/\""), "{account}");

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn a_member_refused_an_administrative_page_gets_an_actionable_html_page() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    let origin = format!("http://{address}");
    let signed_in = browser_form_post(
        address,
        "/login",
        "username=member&password=M024+member+password+passphrase",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    let (_session, _csrf, member_cookies) = session_pair(&signed_in);

    for path in [
        "/users",
        "/profiles",
        "/accounts",
        "/models",
        "/admin/audit",
        "/admin/users/create",
    ] {
        let refused =
            http_request(address, "GET", path, "", Some(&member_cookies), None, None).await;
        assert!(refused.starts_with("HTTP/1.1 403"), "{path}: {refused}");
        assert!(refused.contains("text/html"), "{path}: {refused}");
        assert!(
            refused.contains("Administrator access required."),
            "{path}: {refused}"
        );
        assert!(
            refused.contains("href=\"/account/landing\""),
            "{path}: {refused}"
        );
    }

    // The member surface itself is unchanged: those paths stay reachable.
    for path in [
        "/account",
        "/account/landing",
        "/my-account",
        "/my-account/models",
        "/usage",
    ] {
        let page = http_request(address, "GET", path, "", Some(&member_cookies), None, None).await;
        assert!(page.starts_with("HTTP/1.1 200"), "{path}: {page}");
    }

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn an_operator_who_must_change_their_password_is_still_redirected_to_the_account_page() {
    let (_directory, database, address, handle, task) = managed_member_instance(true).await;
    let origin = format!("http://{address}");
    let signed_in = browser_form_post(
        address,
        "/login",
        "username=member&password=M024+temporary+member+password",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    assert_eq!(
        response_header(&signed_in, "location").as_deref(),
        Some("/account?password=required")
    );
    let (_session, _csrf, member_cookies) = session_pair(&signed_in);

    // The middleware's forced-change redirect is unchanged: the member is
    // sent to the account page from any other page.
    let redirected = http_request(
        address,
        "GET",
        "/my-account",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(redirected.starts_with("HTTP/1.1 303"), "{redirected}");
    assert_eq!(
        response_header(&redirected, "location").as_deref(),
        Some("/account?password=required")
    );

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn personal_upstream_browser_grant_never_echoes_the_key() {
    let (directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, admin_token) =
        identity::bootstrap_admin(&database, "admin", "M006 strong admin password passphrase")
            .await
            .unwrap();
    identity::enable_managed(&database, &admin.id)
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
    database
        .call(|connection| {
            connection.execute(
                "UPDATE users SET must_change_password = 0 WHERE username = 'member'",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let config_path = directory.path().join("config.toml");
    std::fs::write(&config_path, include_str!("../config.example.toml")).unwrap();
    let env_path = directory.path().join(".env");
    let secret = "sk-personal-browser-sentinel";

    let process =
        ProcessRuntime::with_config_path(database.clone(), &config_path).expect("process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    let candidate =
        RuntimeGenerationFactory::prepare(&process, config.clone(), "upstream-ui".into(), 1)
            .await
            .expect("runtime generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let _ = runtime.serve_listener(listener).await;
    });
    let origin = format!("http://{address}");

    let member_login = http_request(
        address,
        "POST",
        "/login",
        "username=member&password=temporary+member+password+123",
        None,
        Some(&origin),
        None,
    )
    .await;
    assert!(member_login.starts_with("HTTP/1.1 303"), "{member_login}");
    let (_, member_csrf, member_cookies) = session_pair(&member_login);
    let denied_page = http_request(
        address,
        "GET",
        "/my-account",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(denied_page.contains("not granted"), "{denied_page}");
    assert!(!denied_page.contains("name=\"secret\""));
    let denied_post = http_request(
        address,
        "POST",
        "/my-account/upstreams",
        &format!("provider=opencode-go&name=personal-browser&secret={secret}&csrf={member_csrf}"),
        Some(&member_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(denied_post.starts_with("HTTP/1.1 403"), "{denied_post}");
    assert!(!denied_post.contains(secret));
    assert!(!env_path.exists());
    assert!(
        eggpool::personal_upstream::list_bindings(&database, Some(&member.id))
            .await
            .unwrap()
            .is_empty()
    );

    let admin_login = http_request(
        address,
        "POST",
        "/login",
        "username=admin&password=M006+strong+admin+password+passphrase",
        None,
        Some(&origin),
        None,
    )
    .await;
    let (_, admin_csrf, admin_cookies) = session_pair(&admin_login);
    let users = http_request(
        address,
        "GET",
        "/users",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(users.contains("action=\"/admin/users/upstream/grant\""));
    assert!(users.contains("action=\"/admin/users/upstream/add\""));
    assert!(users.contains("type=\"password\" name=\"secret\""));
    assert!(!users.contains(secret));
    let granted = http_request(
        address,
        "POST",
        "/admin/users/upstream/grant",
        &format!("user_id={}&effect=allow&csrf={admin_csrf}", member.id),
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(granted.starts_with("HTTP/1.1 303"), "{granted}");

    let allowed_page = http_request(
        address,
        "GET",
        "/my-account",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(allowed_page.contains("name=\"secret\""), "{allowed_page}");
    assert!(allowed_page.contains("value=\"opencode-go\""));
    assert!(!allowed_page.contains(secret));
    let added = http_request(
        address,
        "POST",
        "/my-account/upstreams",
        &format!("provider=opencode-go&name=personal-browser&secret={secret}&csrf={member_csrf}"),
        Some(&member_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(added.starts_with("HTTP/1.1 303"), "{added}");
    assert!(!added.contains(secret));
    let env_text = std::fs::read_to_string(&env_path).unwrap();
    let config_text = std::fs::read_to_string(&config_path).unwrap();
    assert!(env_text.contains(secret));
    assert!(!config_text.contains(secret));
    let account_page = http_request(
        address,
        "GET",
        "/my-account",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(account_page.contains("personal-browser"));
    assert!(!account_page.contains(secret));
    let stored = database
        .call(|connection| {
            let text: String = connection.query_row(
                "SELECT group_concat(effect || ' ' || provider_id || ' ' || account_name || ' ' || state || ' ' || action || ' ' || target_id, ' ')
                 FROM personal_upstream_grants, personal_upstream_bindings, user_admin_audit",
                [],
                |row| row.get(0),
            )?;
            Ok(text)
        })
        .await
        .unwrap();
    assert!(!stored.contains(secret));

    let denied_again = http_request(
        address,
        "POST",
        "/admin/users/upstream/grant",
        &format!("user_id={}&effect=deny&csrf={admin_csrf}", member.id),
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(denied_again.starts_with("HTTP/1.1 303"), "{denied_again}");
    assert_eq!(
        eggpool::personal_upstream::list_bindings(&database, Some(&member.id))
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(std::fs::read_to_string(&env_path).unwrap().contains(secret));
    let hidden = http_request(
        address,
        "GET",
        "/my-account",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(!hidden.contains("name=\"secret\""));
    assert!(!hidden.contains(secret));

    let token_post = http_request(
        address,
        "POST",
        "/my-account/upstreams",
        &format!("provider=opencode-go&name=other-browser&secret={secret}&csrf={member_csrf}"),
        None,
        Some(&origin),
        Some(&admin_token.token),
    )
    .await;
    assert!(token_post.starts_with("HTTP/1.1 401"), "{token_post}");
    assert!(!token_post.contains(secret));

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

/// Every routing-policy mutation class refuses a forged or missing token and a
/// non-admin principal, and a refused attempt writes nothing at all.
#[tokio::test]
async fn routing_policy_mutations_refuse_a_bad_token_and_a_non_admin_principal() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _admin_token) =
        identity::bootstrap_admin(&database, "admin", "M006 strong admin password passphrase")
            .await
            .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();

    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    let candidate =
        RuntimeGenerationFactory::prepare(&process, config.clone(), "routing-admin".into(), 1)
            .await
            .expect("runtime generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let _ = runtime.serve_listener(listener).await;
    });
    let origin = format!("http://{address}");

    let login_form = "username=admin&password=M006+strong+admin+password+passphrase";
    let admin_login = http_request(
        address,
        "POST",
        "/login",
        login_form,
        None,
        Some(&origin),
        None,
    )
    .await;
    assert!(admin_login.starts_with("HTTP/1.1 303"), "{admin_login}");
    let (_, admin_csrf, admin_cookies) = session_pair(&admin_login);

    let create_form = format!(
        "username=member&password=M006+temporary+member+password&profile_id=__none&csrf={admin_csrf}"
    );
    let created = http_request(
        address,
        "POST",
        "/admin/users/create",
        &create_form,
        Some(&admin_cookies),
        Some(&origin),
        None,
    )
    .await;
    assert!(created.starts_with("HTTP/1.1 303"), "{created}");
    let member_login = http_request(
        address,
        "POST",
        "/login",
        "username=member&password=M006+temporary+member+password",
        None,
        Some(&origin),
        None,
    )
    .await;
    assert!(member_login.starts_with("HTTP/1.1 303"), "{member_login}");
    let (_, member_csrf, member_cookies) = session_pair(&member_login);

    let mutations = [
        ("/admin/routing/mode", "mode=separate"),
        (
            "/admin/routing/model-policy",
            "provider=provider-a&model=model-a&enabled=1",
        ),
        (
            "/admin/routing/model-policy/remove",
            "provider=provider-a&model=model-a",
        ),
        (
            "/admin/routing/metadata",
            "model=model-a&display_name=Renamed&context_tokens=4096",
        ),
        (
            "/admin/routing/metadata/remove",
            "model=model-a&provider=provider-a",
        ),
        (
            "/admin/routing/capacity",
            "key_kind=provider&provider=provider-a&max_concurrent=2&queue_depth=1&wait_budget_ms=100&enabled=1",
        ),
        (
            "/admin/routing/capacity/remove",
            "key_kind=provider&provider=provider-a",
        ),
    ];
    for (path, fields) in mutations {
        let forged = format!("{fields}&csrf=forged-token");
        let response = http_request(
            address,
            "POST",
            path,
            &forged,
            Some(&admin_cookies),
            Some(&origin),
            None,
        )
        .await;
        assert!(
            response.starts_with("HTTP/1.1 403"),
            "{path} accepted a forged token: {response}"
        );
        let missing = format!("{fields}&csrf=");
        let response = http_request(
            address,
            "POST",
            path,
            &missing,
            Some(&admin_cookies),
            Some(&origin),
            None,
        )
        .await;
        assert!(
            response.starts_with("HTTP/1.1 403"),
            "{path} accepted a missing token: {response}"
        );
        let member = format!("{fields}&csrf={member_csrf}");
        let response = http_request(
            address,
            "POST",
            path,
            &member,
            Some(&member_cookies),
            Some(&origin),
            None,
        )
        .await;
        assert!(
            response.starts_with("HTTP/1.1 403"),
            "{path} let a non-admin principal mutate policy: {response}"
        );
    }

    let revision: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT revision FROM routing_policy_state WHERE singleton = 1",
                [],
                |row| row.get(0),
            )
        })
        .await
        .unwrap();
    assert_eq!(
        revision, 1,
        "a refused mutation never advances the revision"
    );
    let counts: (i64, i64, i64, i64) = database
        .call(|connection| {
            let policies =
                connection.query_row("SELECT COUNT(*) FROM provider_model_policy", [], |row| {
                    row.get(0)
                })?;
            let metadata = connection.query_row(
                "SELECT COUNT(*) FROM model_metadata_override",
                [],
                |row| row.get(0),
            )?;
            let audit =
                connection.query_row("SELECT COUNT(*) FROM routing_policy_audit", [], |row| {
                    row.get(0)
                })?;
            let capacity =
                connection
                    .query_row("SELECT COUNT(*) FROM capacity_policy", [], |row| row.get(0))?;
            Ok((policies, metadata, audit, capacity))
        })
        .await
        .unwrap();
    assert_eq!(
        counts,
        (0, 0, 0, 0),
        "a refused mutation writes no policy and no audit row"
    );
    let mode: String = database
        .call(|connection| {
            connection.query_row(
                "SELECT exposure_mode FROM routing_policy_state WHERE singleton = 1",
                [],
                |row| row.get(0),
            )
        })
        .await
        .unwrap();
    assert_eq!(mode, "consolidated");

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn the_accounts_page_shows_the_redistribution_attestation_state() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", ADMIN_PASSWORD)
        .await
        .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id)
                 VALUES (1, 'attested-account', 'UNUSED', 1, 'provider-a')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id)
                 VALUES (2, 'plain-account', 'UNUSED', 1, 'provider-a')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();

    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    config.models.startup_refresh = false;
    let mut provider = eggpool::config::ProviderConfig {
        id: "provider-a".into(),
        base_url: "https://provider-a.invalid/v1".into(),
        protocols: vec!["openai".into()],
        auth: eggpool::config::ProviderAuthConfig {
            mode: "none".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    provider.accounts.push(eggpool::config::AccountConfig {
        name: "attested-account".into(),
        ..Default::default()
    });
    provider.accounts.push(eggpool::config::AccountConfig {
        name: "plain-account".into(),
        ..Default::default()
    });
    config.providers.insert("provider-a".into(), provider);
    let candidate =
        RuntimeGenerationFactory::prepare(&process, config.clone(), "attestation-ui".into(), 1)
            .await
            .expect("runtime generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let _ = runtime.serve_listener(listener).await;
    });
    let origin = format!("http://{address}");

    let signed_in = browser_form_post(
        address,
        "/login",
        "username=admin&password=M024+strong+admin+password+passphrase",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    let (_session, _csrf, admin_cookies) = session_pair(&signed_in);

    let page = http_request(
        address,
        "GET",
        "/accounts",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(!page.contains(">Attested</th>"), "{page}");
    assert!(page.contains("attested-account"), "{page}");
    assert!(page.contains("plain-account"), "{page}");

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

// ---------------------------------------------------------------------------
// M015: the console editor for the public site content and the plan listing.
//
// These assertions are about DATA and about the fence, not about wording. A
// refused write must leave the store untouched, a valid write must be
// audited, every switch must go both ways, and an operator must be able to
// clear an override back to the configured baseline.
// ---------------------------------------------------------------------------

/// The administrator's session cookies and the CSRF token the editor renders.
async fn administrator_session(address: std::net::SocketAddr) -> (String, String, String) {
    let origin = format!("http://{address}");
    let signed_in = browser_form_post(
        address,
        "/login",
        "username=admin&password=M024+strong+admin+password+passphrase",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    let (session, csrf, cookies) = session_pair(&signed_in);
    (session, csrf, cookies)
}

#[tokio::test]
async fn the_public_site_editor_is_refused_without_a_session_and_to_a_member() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;

    // No session at all: the middleware hands an anonymous browser to the
    // sign-in page before the handler runs, exactly as for every other
    // administrative path, so the editor form is never rendered.
    let anonymous = http_request(address, "GET", "/admin/site", "", None, None, None).await;
    assert!(anonymous.starts_with("HTTP/1.1 303"), "{anonymous}");
    assert!(anonymous.contains("/login"), "{anonymous}");
    assert!(!anonymous.contains("name=\"csrf\""), "{anonymous}");

    // An anonymous write is refused outright, and it writes nothing.
    let anonymous_write = browser_form_post(
        address,
        "/admin/site/state",
        "brand_name=M015+forged&stats_enabled=1",
        None,
        &format!("http://{address}"),
        &format!("http://{address}/admin/site"),
    )
    .await;
    assert!(
        anonymous_write.starts_with("HTTP/1.1 401"),
        "{anonymous_write}"
    );

    // A member session: the administrative fence answers with the actionable
    // refusal page rather than the editor.
    let origin = format!("http://{address}");
    let signed_in = browser_form_post(
        address,
        "/login",
        "username=member&password=M024+member+password+passphrase",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    let (_session, _csrf, member_cookies) = session_pair(&signed_in);

    let refused = http_request(
        address,
        "GET",
        "/admin/site",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(refused.starts_with("HTTP/1.1 403"), "{refused}");
    assert!(
        refused.contains("Administrator access required."),
        "{refused}"
    );
    assert!(!refused.contains("name=\"csrf\""), "{refused}");

    // A refused page writes nothing.
    let state = read_state(&database).await.unwrap();
    assert_eq!(state.brand_name, None);
    let audit = identity::admin_audit(&database, 20).await.unwrap();
    assert!(
        !audit
            .iter()
            .any(|entry| entry.action == "public_site_state_update")
    );

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn a_member_cannot_write_the_public_site_content_and_no_row_is_written() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    let origin = format!("http://{address}");
    let signed_in = browser_form_post(
        address,
        "/login",
        "username=member&password=M024+member+password+passphrase",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    let (_session, csrf, member_cookies) = session_pair(&signed_in);

    for (path, body) in [
        (
            "/admin/site/state",
            "brand_name=M015+forged&stats_enabled=1&csrf=".to_owned(),
        ),
        (
            "/admin/site/page",
            "slug=about&title=M015+forged&csrf=".to_owned(),
        ),
        (
            "/admin/plans/listing",
            "plan_id=m015-plan&listed=1&csrf=".to_owned(),
        ),
    ] {
        let refused = browser_form_post(
            address,
            path,
            &format!("{body}{csrf}"),
            Some(&member_cookies),
            &origin,
            &format!("{origin}/admin/site"),
        )
        .await;
        assert!(!refused.starts_with("HTTP/1.1 303"), "{path}: {refused}");
    }

    // The store is untouched and no audit row was written.
    let state = read_state(&database).await.unwrap();
    assert_eq!(state.brand_name, None, "a refused write stores nothing");
    assert!(!state.stats_enabled, "a refused write flips no switch");
    let about = read_page(&database, "about")
        .await
        .unwrap()
        .expect("the page exists");
    assert_eq!(about.title, "");
    let audit = identity::admin_audit(&database, 20).await.unwrap();
    for action in [
        "public_site_state_update",
        "public_site_page_update",
        "plan_public_listing",
    ] {
        assert!(
            !audit.iter().any(|entry| entry.action == action),
            "{action} was written by a refused request"
        );
    }

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn an_administrator_writes_and_clears_the_public_site_state_and_the_switch_goes_both_ways() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    let origin = format!("http://{address}");
    let (_session, csrf, admin_cookies) = administrator_session(address).await;

    // The editor renders the form and the session's CSRF token.
    let editor = http_request(
        address,
        "GET",
        "/admin/site",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(editor.starts_with("HTTP/1.1 200"), "{editor}");
    let field = hidden_csrf(&editor);
    assert_eq!(field, csrf);

    // A write is audited and redirects back to the editor.
    let written = browser_form_post(
        address,
        "/admin/site/state",
        &format!("brand_name=M015+console+brand&stats_enabled=1&csrf={field}"),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/site"),
    )
    .await;
    assert!(written.starts_with("HTTP/1.1 303"), "{written}");
    assert_eq!(
        response_header(&written, "location").as_deref(),
        Some("/admin/site"),
        "{written}"
    );

    let state = read_state(&database).await.unwrap();
    assert_eq!(state.brand_name.as_deref(), Some("M015 console brand"));
    assert!(state.stats_enabled, "the stats switch stores on");
    let audit = identity::admin_audit(&database, 20).await.unwrap();
    assert!(
        audit
            .iter()
            .any(|entry| entry.action == "public_site_state_update"
                && entry.target_id == "singleton")
    );

    // A present but empty field clears the override, so the page falls back
    // to the configured baseline again.
    let cleared = browser_form_post(
        address,
        "/admin/site/state",
        &format!("brand_name=&csrf={field}"),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/site"),
    )
    .await;
    assert!(cleared.starts_with("HTTP/1.1 303"), "{cleared}");
    let state = read_state(&database).await.unwrap();
    assert_eq!(
        state.brand_name, None,
        "an emptied field clears the stored override"
    );
    assert!(
        state.stats_enabled,
        "a field the form did not mention is left as it was"
    );

    // The switch goes off again when the form says so.
    let switched_off = browser_form_post(
        address,
        "/admin/site/state",
        &format!("stats_enabled=0&csrf={field}"),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/site"),
    )
    .await;
    assert!(switched_off.starts_with("HTTP/1.1 303"), "{switched_off}");
    let state = read_state(&database).await.unwrap();
    assert!(
        !state.stats_enabled,
        "the stats switch stores off as well as on"
    );

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn an_administrator_writes_a_public_site_page_and_the_slug_vocabulary_is_fixed() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    let origin = format!("http://{address}");
    let (_session, _csrf, admin_cookies) = administrator_session(address).await;
    let editor = http_request(
        address,
        "GET",
        "/admin/site",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(editor.starts_with("HTTP/1.1 200"), "{editor}");
    let field = hidden_csrf(&editor);

    let written = browser_form_post(
        address,
        "/admin/site/page",
        &format!("slug=about&title=M015+about+title&body=M015+about+body&enabled=1&csrf={field}"),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/site"),
    )
    .await;
    assert!(written.starts_with("HTTP/1.1 303"), "{written}");
    assert_eq!(
        response_header(&written, "location").as_deref(),
        Some("/admin/site"),
        "{written}"
    );

    let about = read_page(&database, "about")
        .await
        .unwrap()
        .expect("the about page exists");
    assert_eq!(about.title, "M015 about title");
    assert_eq!(about.body, "M015 about body");
    assert!(about.enabled);
    let audit = identity::admin_audit(&database, 20).await.unwrap();
    assert!(
        audit
            .iter()
            .any(|entry| entry.action == "public_site_page_update" && entry.target_id == "about")
    );

    // A slug outside the fixed vocabulary is refused and stores nothing.
    let before = audit.len();
    let refused = browser_form_post(
        address,
        "/admin/site/page",
        &format!("slug=not-a-page&title=M015+forged&csrf={field}"),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/site"),
    )
    .await;
    assert!(!refused.starts_with("HTTP/1.1 303"), "{refused}");
    assert!(
        read_page(&database, "not-a-page").await.unwrap().is_none(),
        "an unknown slug stores no page"
    );
    let audit = identity::admin_audit(&database, 20).await.unwrap();
    assert_eq!(audit.len(), before, "a refused write writes no audit row");

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn the_public_page_editor_is_refused_without_a_session_and_to_a_member() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;

    // No session at all: the middleware hands an anonymous browser to the
    // sign-in page before the handler runs, so the editor form is never
    // rendered and the page holds no request token.
    let anonymous = http_request(address, "GET", "/admin/site/pages", "", None, None, None).await;
    assert!(anonymous.starts_with("HTTP/1.1 303"), "{anonymous}");
    assert!(anonymous.contains("/login"), "{anonymous}");
    assert!(!anonymous.contains("name=\"csrf\""), "{anonymous}");

    // An anonymous write is refused outright, and it writes nothing.
    let origin = format!("http://{address}");
    let anonymous_write = browser_form_post(
        address,
        "/admin/site/pages/save",
        "slug=forged&title=Forged+page&csrf=",
        None,
        &origin,
        &format!("{origin}/admin/site/pages"),
    )
    .await;
    assert!(
        anonymous_write.starts_with("HTTP/1.1 401"),
        "{anonymous_write}"
    );

    // A member session: the administrative fence answers with the actionable
    // refusal rather than the editor.
    let signed_in = browser_form_post(
        address,
        "/login",
        "username=member&password=M024+member+password+passphrase",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    let (_session, csrf, member_cookies) = session_pair(&signed_in);

    let refused = http_request(
        address,
        "GET",
        "/admin/site/pages",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert!(refused.starts_with("HTTP/1.1 403"), "{refused}");
    assert!(
        refused.contains("Administrator access required."),
        "{refused}"
    );
    assert!(!refused.contains("name=\"csrf\""), "{refused}");

    // Every write path refuses a member too, and none of them stores a row.
    for (path, body) in [
        (
            "/admin/site/pages/save",
            "slug=forged&title=Forged+page&csrf=".to_owned(),
        ),
        ("/admin/site/pages/delete", "slug=forged&csrf=".to_owned()),
        (
            "/admin/site/pages/preview",
            "slug=forged&title=Forged+page&body=Forged&csrf=".to_owned(),
        ),
    ] {
        let refused = browser_form_post(
            address,
            path,
            &format!("{body}{csrf}"),
            Some(&member_cookies),
            &origin,
            &format!("{origin}/admin/site/pages"),
        )
        .await;
        assert!(!refused.starts_with("HTTP/1.1 303"), "{path}: {refused}");
        assert!(refused.starts_with("HTTP/1.1 403"), "{path}: {refused}");
    }

    // The store is untouched and no audit row was written.
    assert!(
        read_markdown_page(&database, "forged")
            .await
            .unwrap()
            .is_none(),
        "a refused write stores no page"
    );
    let audit = identity::admin_audit(&database, 20).await.unwrap();
    for action in [
        "public_site_markdown_page_update",
        "public_site_markdown_page_delete",
    ] {
        assert!(
            !audit.iter().any(|entry| entry.action == action),
            "{action} was written by a refused request"
        );
    }

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn an_administrator_authors_a_public_page_and_the_preview_is_the_public_page() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    let origin = format!("http://{address}");
    let (_session, _csrf, admin_cookies) = administrator_session(address).await;

    // The list page carries the create form and the draft preview button.
    let pages = http_request(
        address,
        "GET",
        "/admin/site/pages",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(pages.starts_with("HTTP/1.1 200"), "{pages}");
    assert!(pages.contains("/admin/site/pages/save"), "{pages}");
    assert!(pages.contains("/admin/site/pages/preview"), "{pages}");
    let field = hidden_csrf(&pages);
    assert_eq!(field, _csrf);

    // A write is an upsert by slug, and it is audited.
    let body = "The+first+paragraph+of+the+guide.%0A%0A%23+Install%0A%0A1.+Add+the+base+URL.";
    let written = browser_form_post(
        address,
        "/admin/site/pages/save",
        &format!(
            "slug=migration-guide&title=The+migration+guide&summary=How+to+move+across.&body={body}&enabled=1&in_nav=1&nav_position=20&csrf={field}"
        ),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/site/pages"),
    )
    .await;
    assert!(written.starts_with("HTTP/1.1 303"), "{written}");
    assert_eq!(
        response_header(&written, "location").as_deref(),
        Some("/admin/site/pages"),
        "{written}"
    );

    let stored = read_markdown_page(&database, "migration-guide")
        .await
        .unwrap()
        .expect("the page is stored");
    assert_eq!(stored.title, "The migration guide");
    assert_eq!(stored.summary, "How to move across.");
    assert!(stored.enabled);
    assert!(stored.in_nav);
    assert_eq!(stored.nav_position, 20);
    let audit = identity::admin_audit(&database, 20).await.unwrap();
    assert!(
        audit
            .iter()
            .any(|entry| entry.action == "public_site_markdown_page_update"
                && entry.target_id == "migration-guide")
    );

    // The preview is the public page itself: the public policy, the public
    // stylesheet, and the body rendered from the Markdown.
    let preview = browser_form_post(
        address,
        "/admin/site/pages/preview",
        &format!(
            "slug=migration-guide&title=The+migration+guide&summary=How+to+move+across.&body={body}&csrf={field}"
        ),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/site/pages"),
    )
    .await;
    assert!(preview.starts_with("HTTP/1.1 200"), "{preview}");
    assert!(
        response_header(&preview, "content-security-policy")
            .is_some_and(|value| value.contains("default-src 'none'")),
        "the preview leaves under the public policy: {preview}"
    );
    assert!(
        preview.contains("<h1>The migration guide</h1>"),
        "{preview}"
    );
    assert!(
        preview.contains("The first paragraph of the guide."),
        "{preview}"
    );
    assert!(
        preview.contains("<h2 id=\"install\">Install</h2>"),
        "{preview}"
    );
    assert!(preview.contains("<li>Add the base URL.</li>"), "{preview}");
    // The preview is a draft, not a page anybody can open, so it publishes no
    // canonical of its own.
    assert!(!preview.contains("rel=\"canonical\""), "{preview}");

    // The editor shows the stored page again.
    let editor = http_request(
        address,
        "GET",
        "/admin/site/pages/edit?slug=migration-guide",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(editor.starts_with("HTTP/1.1 200"), "{editor}");
    assert!(editor.contains("The migration guide"), "{editor}");
    assert!(editor.contains("/site/pages/migration-guide"), "{editor}");

    // A slug the fixed vocabulary already owns is refused, and it stores
    // nothing: an operator page never shadows a built-in page.
    let refused = browser_form_post(
        address,
        "/admin/site/pages/save",
        &format!("slug=about&title=Forged&csrf={field}"),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/site/pages"),
    )
    .await;
    assert!(refused.starts_with("HTTP/1.1 400"), "{refused}");

    // The delete removes the page and audits it.
    let deleted = browser_form_post(
        address,
        "/admin/site/pages/delete",
        &format!("slug=migration-guide&csrf={field}"),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/site/pages"),
    )
    .await;
    assert!(deleted.starts_with("HTTP/1.1 303"), "{deleted}");
    assert!(
        read_markdown_page(&database, "migration-guide")
            .await
            .unwrap()
            .is_none(),
        "the withdrawn page is gone"
    );
    let audit = identity::admin_audit(&database, 20).await.unwrap();
    assert!(
        audit
            .iter()
            .any(|entry| entry.action == "public_site_markdown_page_delete"
                && entry.target_id == "migration-guide")
    );

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn the_plan_listing_toggle_publishes_a_plan_and_unpublishes_it_again() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO commercial_plans(
                    id, name, description, price_microdollars, interval, version)
                 VALUES ('m015-plan', 'M015 plan', 'A plan the operator published',
                    1500000, 'month', 1)",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();

    // A plan the operator has not published is not on the public list.
    assert!(listed_plans(&database).await.unwrap().is_empty());

    let origin = format!("http://{address}");
    let (_session, _csrf, admin_cookies) = administrator_session(address).await;
    let plans = http_request(
        address,
        "GET",
        "/admin/plans",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(plans.starts_with("HTTP/1.1 200"), "{plans}");
    assert!(
        plans.contains("/admin/plans/listing"),
        "the plans page offers the listing toggle: {plans}"
    );
    let field = hidden_csrf(&plans);

    let listed = browser_form_post(
        address,
        "/admin/plans/listing",
        &format!("plan_id=m015-plan&listed=1&csrf={field}"),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/plans"),
    )
    .await;
    assert!(listed.starts_with("HTTP/1.1 303"), "{listed}");
    assert_eq!(
        response_header(&listed, "location").as_deref(),
        Some("/admin/plans"),
        "{listed}"
    );
    let published = listed_plans(&database).await.unwrap();
    assert_eq!(published.len(), 1, "{published:?}");
    assert_eq!(published[0].id, "m015-plan");
    let audit = identity::admin_audit(&database, 20).await.unwrap();
    assert!(
        audit
            .iter()
            .any(|entry| entry.action == "plan_public_listing" && entry.target_id == "m015-plan")
    );

    // Unpublishing removes it from the public list again.
    let hidden = browser_form_post(
        address,
        "/admin/plans/listing",
        &format!("plan_id=m015-plan&listed=0&csrf={field}"),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/plans"),
    )
    .await;
    assert!(hidden.starts_with("HTTP/1.1 303"), "{hidden}");
    assert!(
        listed_plans(&database).await.unwrap().is_empty(),
        "an unpublished plan leaves the public list"
    );

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn an_administrator_authors_and_updates_a_plan_from_the_console() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    let (_session, _csrf, admin_cookies) = administrator_session(address).await;
    let origin = format!("http://{address}");

    let plans = http_request(
        address,
        "GET",
        "/admin/plans",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(plans.starts_with("HTTP/1.1 200"), "{plans}");
    assert!(
        plans.contains("/admin/plans/create"),
        "the plans page offers the create form: {plans}"
    );
    assert!(
        plans.contains(r#"name="grant_microdollars""#),
        "the plan form offers the allowance field: {plans}"
    );
    assert!(
        plans.contains(r#"name="grant_multiplier_bps""#),
        "the plan form offers the allowance multiplier field: {plans}"
    );
    let field = hidden_csrf(&plans);

    let created = browser_form_post(
        address,
        "/admin/plans/create",
        &format!(
            "plan_id=m021-plan&name=M021+Console+Plan&description=A+console+plan&price_microdollars=15000000&grant_microdollars=25000000&grant_multiplier_bps=15000&interval=month&limits=window%3Dday%2Cmax_requests%3D100&csrf={field}"
        ),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/plans"),
    )
    .await;
    assert!(created.starts_with("HTTP/1.1 303"), "{created}");
    assert_eq!(
        response_header(&created, "location").as_deref(),
        Some("/admin/plans"),
        "{created}"
    );

    let service = eggpool::commercial_plan::CommercialPlanService::new(database.clone());
    let stored = service.show("m021-plan").await.expect("the plan is stored");
    assert_eq!(stored.plan.price_microdollars, 15_000_000);
    assert_eq!(stored.plan.grant_microdollars, 25_000_000);
    assert_eq!(stored.plan.grant_multiplier_bps, Some(15_000));
    assert_eq!(stored.plan.interval, "month");
    assert_eq!(stored.limits.len(), 1);
    assert_eq!(stored.limits[0].max_requests, Some(100));
    assert_eq!(stored.limits[0].window.as_str(), "day");

    let audit = identity::admin_audit(&database, 20).await.unwrap();
    assert!(
        audit
            .iter()
            .any(|entry| entry.action == "plan.create" && entry.target_id == "m021-plan"),
        "a console plan creation is audited"
    );

    let plans = http_request(
        address,
        "GET",
        "/admin/plans",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(
        plans.contains("allowance: 25000000 microdollars ($25.00)"),
        "the plans page states the resolved allowance: {plans}"
    );
    let field = hidden_csrf(&plans);
    let updated = browser_form_post(
        address,
        "/admin/plans/update",
        &format!(
            "plan_id=m021-plan&name=M021+Console+Plan&description=A+revised+plan&price_microdollars=25000000&grant_microdollars=0&grant_multiplier_bps=12000&interval=month&limits=window%3Dmonth%2Cmax_tokens%3D1000000&csrf={field}"
        ),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/plans"),
    )
    .await;
    assert!(updated.starts_with("HTTP/1.1 303"), "{updated}");
    let stored = service
        .show("m021-plan")
        .await
        .expect("the plan is still stored");
    assert_eq!(stored.plan.price_microdollars, 25_000_000);
    assert_eq!(stored.plan.grant_microdollars, 0);
    assert_eq!(stored.plan.grant_multiplier_bps, Some(12_000));
    assert_eq!(stored.limits.len(), 1);
    assert_eq!(stored.limits[0].max_tokens, Some(1_000_000));
    let plans = http_request(
        address,
        "GET",
        "/admin/plans",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(
        plans.contains(
            "allowance: 30000000 microdollars ($30.00) from a 12000 bps price multiplier"
        ),
        "the plans page states the multiplier-derived allowance: {plans}"
    );
    let audit = identity::admin_audit(&database, 20).await.unwrap();
    assert!(
        audit
            .iter()
            .any(|entry| entry.action == "plan.update" && entry.target_id == "m021-plan"),
        "a console plan update is audited"
    );

    // A zero cap is refused before any write, and the stored plan is unchanged.
    let field = hidden_csrf(&plans);
    let refused = browser_form_post(
        address,
        "/admin/plans/update",
        &format!(
            "plan_id=m021-plan&name=M021+Console+Plan&description=A+revised+plan&price_microdollars=99000000&grant_microdollars=0&grant_multiplier_bps=12000&interval=month&limits=window%3Dday%2Cmax_requests%3D0&csrf={field}"
        ),
        Some(&admin_cookies),
        &origin,
        &format!("{origin}/admin/plans"),
    )
    .await;
    assert!(refused.starts_with("HTTP/1.1 400"), "{refused}");
    let stored = service
        .show("m021-plan")
        .await
        .expect("the plan is still stored");
    assert_eq!(
        stored.plan.price_microdollars, 25_000_000,
        "a refused write changes nothing"
    );

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

// ---------------------------------------------------------------------------
// M004: the console states the admission ceiling a declared public capacity
// posture puts in force.
//
// The render unit test proves the statement's wording. This proves that a
// running instance under a declared public posture actually states it, on the
// page an administrator reads, that the half the operator left unset is named
// as the code-owned default, and that the half the operator configured is
// named as the operator's own.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_profiles_page_states_the_declared_public_admission_ceiling() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", ADMIN_PASSWORD)
        .await
        .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    // The configured account and the stored account are the same account, so
    // the generation reconciles them.
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id)
                 VALUES (1, 'capacity-account', 'UNUSED', 1, 'provider-a')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();

    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    config.models.startup_refresh = false;
    // A declared public capacity posture asks the operator to declare at least
    // one admission rate, so the instance-wide half is configured here and the
    // per-principal half is the code-owned default the posture supplies.
    config.deployment.capacity = "public".to_owned();
    config.admission_fairness.global_requests_per_minute = Some(600_000);
    let mut provider = eggpool::config::ProviderConfig {
        id: "provider-a".into(),
        base_url: "https://provider-a.invalid/v1".into(),
        protocols: vec!["openai".into()],
        auth: eggpool::config::ProviderAuthConfig {
            mode: "none".into(),
            ..Default::default()
        },
        // One enabled account at sixty-four connections reaches the fan-in a
        // declared public posture requires, and the pool wait stays inside the
        // posture's own bound, so the posture resolves.
        max_connections: 64,
        pool_timeout_s: 10.0,
        ..Default::default()
    };
    provider.accounts.push(eggpool::config::AccountConfig {
        name: "capacity-account".into(),
        enabled: true,
        ..Default::default()
    });
    config.providers.insert("provider-a".into(), provider);
    let candidate =
        RuntimeGenerationFactory::prepare(&process, config.clone(), "capacity-ui".into(), 1)
            .await
            .expect("runtime generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let _ = runtime.serve_listener(listener).await;
    });

    let (_session, _csrf, admin_cookies) = administrator_session(address).await;
    let page = http_request(
        address,
        "GET",
        "/profiles",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(
        page.contains("Declared public admission ceiling"),
        "the console states the ceiling a declared public posture puts in force: {page}"
    );
    assert!(
        page.contains(&format!(
            "{} requests per minute per principal (code-owned default)",
            eggpool::deployment::PUBLIC_REQUESTS_PER_MINUTE_PER_PRINCIPAL
        )),
        "the half the operator left unset is named as the code-owned default: {page}"
    );
    assert!(
        page.contains("600000 requests per minute across the instance (operator-configured)"),
        "the half the operator configured is named as the operator's own: {page}"
    );

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

/// The console's model facts form writes through the shared service: the
/// default "Unchanged" visibility, blank optional facts, and the clear-all
/// benchmark submit must all reach the handler instead of failing form parsing.
#[tokio::test]
async fn the_administrator_model_facts_form_saves_sparse_facts_and_clears_benchmarks() {
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models (model_id, display_name, protocol, capabilities, source_metadata) \
                 VALUES ('m051-console', 'm051-console', 'openai', '{}', '{}')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let origin = format!("http://{address}");
    let (_session, csrf, admin_cookies) = administrator_session(address).await;
    let referer = format!("{origin}/models/m051-console");

    // Default "Unchanged" visibility plus empty optional inputs must save the
    // one supplied fact and leave the other facts absent.
    let saved = browser_form_post(
        address,
        "/admin/models/facts",
        &format!(
            "action=facts&model_id=m051-console&family=Console+family&license=&display_name=&operator_note=&hidden=&csrf={csrf}"
        ),
        Some(&admin_cookies),
        &origin,
        &referer,
    )
    .await;
    assert!(saved.starts_with("HTTP/1.1 303"), "{saved}");
    assert_eq!(
        response_header(&saved, "location").as_deref(),
        Some("/models")
    );
    let detail_json: String = database
        .call(|connection| {
            connection.query_row(
                "SELECT detail_json FROM model_info_canonical WHERE model_id='m051-console'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .unwrap();
    let detail: serde_json::Value = serde_json::from_str(&detail_json).unwrap();
    assert_eq!(detail["family"], "Console family");
    assert!(detail.get("license").is_none(), "{detail}");
    assert!(detail.get("display_name").is_none(), "{detail}");
    assert!(detail.get("operator_note").is_none(), "{detail}");

    // A visibility-only save with every fact input blank must not be refused
    // as an empty fact update.
    let hidden = browser_form_post(
        address,
        "/admin/models/facts",
        &format!(
            "action=facts&model_id=m051-console&family=&license=&display_name=&operator_note=&hidden=1&csrf={csrf}"
        ),
        Some(&admin_cookies),
        &origin,
        &referer,
    )
    .await;
    assert!(hidden.starts_with("HTTP/1.1 303"), "{hidden}");
    let hide_benchmark_sources: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT hide_benchmark_sources FROM model_info_overrides WHERE model_id='m051-console'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .unwrap();
    assert_eq!(hide_benchmark_sources, 1);

    // Adding a benchmark and then clearing every benchmark both work through
    // the console.
    let added = browser_form_post(
        address,
        "/admin/models/facts",
        &format!(
            "action=benchmark&model_id=m051-console&benchmark_name=mmlu&benchmark_score=0.82&benchmark_source=vendor-a&benchmark_observed_at=2026-01-01T00%3A00%3A00Z&csrf={csrf}"
        ),
        Some(&admin_cookies),
        &origin,
        &referer,
    )
    .await;
    assert!(added.starts_with("HTTP/1.1 303"), "{added}");
    let cleared = browser_form_post(
        address,
        "/admin/models/facts",
        &format!(
            "action=clear-benchmark&model_id=m051-console&benchmark_name=&benchmark_source=&clear_all=1&csrf={csrf}"
        ),
        Some(&admin_cookies),
        &origin,
        &referer,
    )
    .await;
    assert!(cleared.starts_with("HTTP/1.1 303"), "{cleared}");
    let detail_json: String = database
        .call(|connection| {
            connection.query_row(
                "SELECT detail_json FROM model_info_canonical WHERE model_id='m051-console'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .unwrap();
    let detail: serde_json::Value = serde_json::from_str(&detail_json).unwrap();
    assert!(detail.get("benchmarks").is_none(), "{detail}");

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn the_console_model_list_shows_identifiers_without_dead_public_links_on_a_closed_instance() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", ADMIN_PASSWORD)
        .await
        .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models (model_id, display_name, protocol, provider_id, resolution_status) \
                 VALUES ('model-a', 'Published Model A', 'openai', 'provider-a', 'resolved')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    eggpool::public_offering::add_model(&database, "operator", "model-a")
        .await
        .expect("the offering accepts model-a");
    let (address, handle, task) = managed_server(&database).await;
    let origin = format!("http://{address}");
    let signed_in = browser_form_post(
        address,
        "/login",
        &format!(
            "username=admin&password={}",
            ADMIN_PASSWORD.replace(' ', "+")
        ),
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    let (_session, _csrf, admin_cookies) = session_pair(&signed_in);

    let page = http_request(
        address,
        "GET",
        "/my-account/models",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(
        page.contains("<code>model-a</code>"),
        "the console model list keeps the identifier visible: {page}"
    );
    assert!(
        !page.contains("href=\"/site/models/model-a\""),
        "a closed instance emits no dead public link: {page}"
    );
    assert!(
        !page.contains("Published Model A"),
        "a closed instance shows no published display name: {page}"
    );
    assert!(
        page.contains("href=\"/my-account") && page.contains("href=\"/usage?"),
        "the member navigation remains intact: {page}"
    );

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn an_administrator_reaches_the_facts_form_for_a_known_catalog_model_without_a_canonical_row()
{
    let (_directory, database, address, handle, task) = managed_member_instance(false).await;
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models (model_id, display_name, protocol, provider_id, resolution_status) \
                 VALUES ('m067-console', 'Catalog Display', 'openai', 'provider-a', 'resolved')",
                [],
            )?;
            connection.execute(
                "INSERT INTO model_info_overrides (model_id, family, display_name, notes) \
                 VALUES ('m067-console', 'Stored family', 'Stored display', 'Stored note')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let origin = format!("http://{address}");
    let referer = format!("{origin}/models/m067-console");
    let (_session, csrf, admin_cookies) = administrator_session(address).await;

    let page = http_request(
        address,
        "GET",
        "/models/m067-console",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(
        page.contains("has not been materialized for this model yet"),
        "{page}"
    );
    assert!(page.contains("Operator facts"), "{page}");
    assert!(
        page.contains(r#"name="family" maxlength="128" value="Stored family""#),
        "{page}"
    );
    assert!(
        page.contains(r#"name="display_name" maxlength="128" value="Stored display""#),
        "{page}"
    );
    assert!(
        page.contains(r#"name="operator_note" maxlength="256" value="Stored note""#),
        "{page}"
    );
    assert!(
        page.contains(r#"name="license" maxlength="128" value="""#),
        "{page}"
    );
    assert!(
        !page.contains(r#"name="display_name" maxlength="128" value="Catalog Display""#),
        "the catalog name is not synthesized into the operator draft: {page}"
    );
    assert!(
        page.contains(
            "Family, license, and operator note are console and CLI metadata, not public fact-sheet keys."
        ),
        "{page}"
    );
    assert!(page.contains("Publication grants no access."), "{page}");

    let missing_csrf = browser_form_post(
        address,
        "/admin/models/facts",
        "action=facts&model_id=m067-console&family=Refused&license=&display_name=&operator_note=&hidden=&csrf=",
        Some(&admin_cookies),
        &origin,
        &referer,
    )
    .await;
    assert!(missing_csrf.starts_with("HTTP/1.1 403"), "{missing_csrf}");
    assert!(
        missing_csrf.contains("Invalid request token."),
        "{missing_csrf}"
    );

    let forged_csrf = browser_form_post(
        address,
        "/admin/models/facts",
        "action=facts&model_id=m067-console&family=Refused&license=&display_name=&operator_note=&hidden=&csrf=forged",
        Some(&admin_cookies),
        &origin,
        &referer,
    )
    .await;
    assert!(forged_csrf.starts_with("HTTP/1.1 403"), "{forged_csrf}");

    let member_login = browser_form_post(
        address,
        "/login",
        &format!(
            "username=member&password={}",
            MEMBER_PASSWORD.replace(' ', "+")
        ),
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert!(member_login.starts_with("HTTP/1.1 303"), "{member_login}");
    let (_, member_csrf, member_cookies) = session_pair(&member_login);
    let member_write = browser_form_post(
        address,
        "/admin/models/facts",
        &format!(
            "action=facts&model_id=m067-console&family=Member+family&license=&display_name=&operator_note=&hidden=&csrf={member_csrf}"
        ),
        Some(&member_cookies),
        &origin,
        &referer,
    )
    .await;
    assert!(member_write.starts_with("HTTP/1.1 403"), "{member_write}");
    assert!(
        member_write.contains("Administrator access required."),
        "{member_write}"
    );

    let unknown_write = browser_form_post(
        address,
        "/admin/models/facts",
        &format!(
            "action=facts&model_id=m067-unknown&family=Ghost+family&license=&display_name=&operator_note=&hidden=&csrf={csrf}"
        ),
        Some(&admin_cookies),
        &origin,
        &referer,
    )
    .await;
    assert!(unknown_write.starts_with("HTTP/1.1 400"), "{unknown_write}");
    assert!(
        unknown_write.contains("Could not save the model facts."),
        "{unknown_write}"
    );

    let (canonical_after_refusals, overrides_after_refusals, unknown_rows): (i64, i64, i64) =
        database
            .call(|connection| {
                let canonical = connection.query_row(
                    "SELECT COUNT(*) FROM model_info_canonical WHERE model_id='m067-console'",
                    [],
                    |row| row.get(0),
                )?;
                let overrides = connection.query_row(
                    "SELECT COUNT(*) FROM model_info_overrides WHERE model_id='m067-console' AND display_name='Stored display'",
                    [],
                    |row| row.get(0),
                )?;
                let unknown = connection.query_row(
                    "SELECT COUNT(*) FROM model_info_canonical WHERE model_id='m067-unknown'",
                    [],
                    |row| row.get(0),
                )?;
                Ok((canonical, overrides, unknown))
            })
            .await
            .unwrap();
    assert_eq!(
        canonical_after_refusals, 0,
        "a refused write creates no canonical row"
    );
    assert_eq!(
        overrides_after_refusals, 1,
        "a refused write leaves the stored override unchanged"
    );
    assert_eq!(unknown_rows, 0, "an unknown model writes nothing");

    let saved = browser_form_post(
        address,
        "/admin/models/facts",
        &format!(
            "action=facts&model_id=m067-console&family=Console+family&license=MIT&display_name=Console+Display+Name&operator_note=Console+note&hidden=1&csrf={csrf}"
        ),
        Some(&admin_cookies),
        &origin,
        &referer,
    )
    .await;
    assert!(saved.starts_with("HTTP/1.1 303"), "{saved}");
    assert_eq!(
        response_header(&saved, "location").as_deref(),
        Some("/models")
    );
    let detail_json: String = database
        .call(|connection| {
            connection.query_row(
                "SELECT detail_json FROM model_info_canonical WHERE model_id='m067-console'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .unwrap();
    let detail: serde_json::Value = serde_json::from_str(&detail_json).unwrap();
    assert_eq!(detail["family"], "Console family", "{detail}");
    assert_eq!(detail["license"], "MIT", "{detail}");
    assert_eq!(detail["display_name"], "Console Display Name", "{detail}");
    assert_eq!(detail["operator_note"], "Console note", "{detail}");
    let (family, display_name, notes, hidden): (String, String, String, i64) = database
        .call(|connection| {
            connection.query_row(
                "SELECT family, display_name, notes, hide_benchmark_sources FROM model_info_overrides WHERE model_id='m067-console'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
        })
        .await
        .unwrap();
    assert_eq!(family, "Console family");
    assert_eq!(display_name, "Console Display Name");
    assert_eq!(notes, "Console note");
    assert_eq!(hidden, 1);
    let audit = identity::admin_audit(&database, 100).await.unwrap();
    assert!(
        audit.iter().any(
            |entry| entry.action == "model_info_facts_set" && entry.target_id == "m067-console"
        ),
        "the console facts write is audited: {audit:?}"
    );

    let refreshed = http_request(
        address,
        "GET",
        "/models/m067-console",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(refreshed.starts_with("HTTP/1.1 200"), "{refreshed}");
    assert!(
        !refreshed.contains("has not been materialized for this model yet"),
        "{refreshed}"
    );
    assert!(
        refreshed.contains(r#"name="family" maxlength="128" value="Console family""#),
        "{refreshed}"
    );
    assert!(
        refreshed.contains(r#"name="display_name" maxlength="128" value="Console Display Name""#),
        "{refreshed}"
    );

    shutdown(handle, task).await;
    database.close().await.unwrap();
}

#[tokio::test]
async fn a_console_display_name_reaches_the_public_page_and_hidden_benchmarks_republish() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", ADMIN_PASSWORD)
        .await
        .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id) \
                 VALUES (1, 'account-a', 'UNUSED', 1, 'provider-a')",
                [],
            )?;
            connection.execute(
                "INSERT INTO models (model_id, display_name, protocol, provider_id, resolution_status) \
                 VALUES ('m067-public', 'Catalog Public Name', 'openai', 'provider-a', 'resolved')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    eggpool::public_offering::add_model(&database, "operator", "m067-public")
        .await
        .expect("the offering accepts the model");
    let (address, handle, task) =
        managed_server_with_config(&database, public_managed_config()).await;
    let origin = format!("http://{address}");
    let referer = format!("{origin}/models/m067-public");
    let (_session, csrf, admin_cookies) = administrator_session(address).await;

    let page = http_request(
        address,
        "GET",
        "/models/m067-public",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(page.contains("Operator facts"), "{page}");
    assert!(
        page.contains("has not been materialized for this model yet"),
        "{page}"
    );

    let named = browser_form_post(
        address,
        "/admin/models/facts",
        &format!(
            "action=facts&model_id=m067-public&family=&license=&display_name=Console+Public+Name&operator_note=&hidden=&csrf={csrf}"
        ),
        Some(&admin_cookies),
        &origin,
        &referer,
    )
    .await;
    assert!(named.starts_with("HTTP/1.1 303"), "{named}");

    let added = browser_form_post(
        address,
        "/admin/models/facts",
        &format!(
            "action=benchmark&model_id=m067-public&benchmark_name=mmlu&benchmark_score=0.82&benchmark_source=vendor-a&benchmark_observed_at=2026-01-01T00%3A00%3A00Z&csrf={csrf}"
        ),
        Some(&admin_cookies),
        &origin,
        &referer,
    )
    .await;
    assert!(added.starts_with("HTTP/1.1 303"), "{added}");

    let public_page = http_request(
        address,
        "GET",
        "/site/models/m067-public",
        "",
        None,
        None,
        None,
    )
    .await;
    assert!(public_page.starts_with("HTTP/1.1 200"), "{public_page}");
    assert!(public_page.contains("Console Public Name"), "{public_page}");
    assert!(
        public_page.contains("The operator&#x27;s declaration"),
        "{public_page}"
    );
    assert!(
        !public_page.contains("Catalog Public Name"),
        "{public_page}"
    );
    assert!(
        public_page.contains("vendor-a") && public_page.contains("mmlu"),
        "the published benchmark row is shown before hiding: {public_page}"
    );

    let hidden = browser_form_post(
        address,
        "/admin/models/facts",
        &format!(
            "action=facts&model_id=m067-public&family=&license=&display_name=&operator_note=&hidden=1&csrf={csrf}"
        ),
        Some(&admin_cookies),
        &origin,
        &referer,
    )
    .await;
    assert!(hidden.starts_with("HTTP/1.1 303"), "{hidden}");
    let hidden_page = http_request(
        address,
        "GET",
        "/site/models/m067-public",
        "",
        None,
        None,
        None,
    )
    .await;
    assert!(hidden_page.starts_with("HTTP/1.1 200"), "{hidden_page}");
    assert!(
        hidden_page.contains("Benchmark sources are hidden by the operator."),
        "{hidden_page}"
    );
    assert!(
        !hidden_page.contains("vendor-a"),
        "hiding covers every benchmark source: {hidden_page}"
    );
    let detail_json: String = database
        .call(|connection| {
            connection.query_row(
                "SELECT detail_json FROM model_info_canonical WHERE model_id='m067-public'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .unwrap();
    let detail: serde_json::Value = serde_json::from_str(&detail_json).unwrap();
    assert!(
        detail["benchmarks"]
            .as_array()
            .is_some_and(|rows| rows.len() == 1),
        "hidden benchmark rows stay stored: {detail}"
    );

    let republished = browser_form_post(
        address,
        "/admin/models/facts",
        &format!(
            "action=facts&model_id=m067-public&family=&license=&display_name=&operator_note=&hidden=0&csrf={csrf}"
        ),
        Some(&admin_cookies),
        &origin,
        &referer,
    )
    .await;
    assert!(republished.starts_with("HTTP/1.1 303"), "{republished}");
    let republished_page = http_request(
        address,
        "GET",
        "/site/models/m067-public",
        "",
        None,
        None,
        None,
    )
    .await;
    assert!(
        republished_page.starts_with("HTTP/1.1 200"),
        "{republished_page}"
    );
    assert!(
        republished_page.contains("vendor-a") && republished_page.contains("mmlu"),
        "republishing restores the benchmark rows: {republished_page}"
    );

    shutdown(handle, task).await;
    database.close().await.unwrap();
}
