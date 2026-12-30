use super::*;
use std::collections::BTreeMap;

pub(in crate::server::dashboard) struct UserAdminFacts {
    pub profile_id: Option<String>,
    pub overrides: Vec<(String, String)>,
    pub rules: Vec<crate::user_budget::UserBudgetRule>,
    pub credentials: Vec<crate::identity::CredentialSummary>,
    /// Stored self-service effect: `allow`, `deny`, or `inherit`.
    pub upstream_grant: String,
    /// Provider, account name, and binding state. No secret and no env var.
    pub upstreams: Vec<(String, String, String)>,
    /// Member-only read-only spend preference; administrators have no such fact.
    pub spend_preference: Option<crate::billing::ledger::SpendPreferenceState>,
}

pub(in crate::server::dashboard) fn render_users_admin(
    users: &[crate::identity::UserSummary],
    profiles: &[crate::model_policy::PolicyProfileSummary],
    instance_rules: &[crate::instance_budget::InstanceBudgetRule],
    facts: &std::collections::BTreeMap<String, UserAdminFacts>,
    providers: &[String],
    csrf: &str,
    instance_grant: &str,
) -> String {
    let upstream_providers = providers
        .iter()
        .map(|provider| {
            format!(
                "<option value=\"{}\">{}</option>",
                html_escape(provider),
                html_escape(provider)
            )
        })
        .collect::<String>();
    let default_profile = profiles
        .iter()
        .find(|profile| profile.is_default_member_profile);
    let initial_profile = default_profile.map_or_else(
        || "<option value=\"\">No instance default (deny all)</option>".to_owned(),
        |profile| {
            format!(
                "<option value=\"\">Use instance default: {}</option>",
                html_escape(&profile.name)
            )
        },
    );
    let options = profiles
        .iter()
        .map(|profile| {
            format!(
                "<option value=\"{}\">{}</option>",
                html_escape(&profile.id),
                html_escape(&profile.name)
            )
        })
        .collect::<String>();
    let rows = users
        .iter()
        .map(|user| {
            let active = user.state == "active";
            let state_label = if active { "Disable" } else { "Reactivate" };
            let Some(facts) = facts.get(&user.id) else {
                return format!(
                    "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td><td>{}</td><td>Roster details could not be loaded.</td></tr>",
                    html_escape(&user.username),
                    html_escape(&user.role),
                    html_escape(&user.state),
                    if user.must_change_password {
                        "Must change password"
                    } else {
                        "—"
                    },
                );
            };
            let options = profiles
                .iter()
                .map(|profile| {
                    let selected = if facts.profile_id.as_deref() == Some(profile.id.as_str()) {
                        " selected"
                    } else {
                        ""
                    };
                    format!(
                        "<option value=\"{}\"{selected}>{}</option>",
                        html_escape(&profile.id),
                        html_escape(&profile.name)
                    )
                })
                .collect::<String>();
            let profile_status = match facts.profile_id.as_deref() {
                Some(profile_id) => {
                    let name = profiles
                        .iter()
                        .find(|profile| profile.id == profile_id)
                        .map_or(profile_id, |profile| profile.name.as_str());
                    format!("Assigned profile: {}", html_escape(name))
                }
                None if user.role == "member" => {
                    "Unassigned. Models are denied until a profile is assigned.".to_owned()
                }
                None => "No profile assignment.".to_owned(),
            };
            let spend_preference = match facts.spend_preference.as_ref() {
                None => {
                    "<h3>Member spend preference</h3><p>Not applicable.</p>".to_owned()
                }
                Some(preference) => {
                    let expired = preference.preference
                        == crate::billing::ledger::SpendPreference::PrepaidFirst
                        && preference.effective_order
                            != crate::billing::ledger::SpendOrder::PrepaidFirst;
                    let preference_label = if expired {
                        format!(
                            "{} (ended)",
                            html_escape(preference.preference.as_str())
                        )
                    } else {
                        html_escape(preference.preference.as_str())
                    };
                    let expiry = match preference.preference {
                        crate::billing::ledger::SpendPreference::Auto
                        | crate::billing::ledger::SpendPreference::PlanOnly => {
                            "none".to_owned()
                        }
                        crate::billing::ledger::SpendPreference::PrepaidFirst if expired => {
                            preference.until.as_deref().map_or_else(
                                || "ended".to_owned(),
                                |until| format!("ended at {}", html_escape(until)),
                            )
                        }
                        crate::billing::ledger::SpendPreference::PrepaidFirst => preference
                            .until
                            .as_deref()
                            .map(html_escape)
                            .unwrap_or_else(|| "none".to_owned()),
                    };
                    let acknowledged = match preference.preference {
                        crate::billing::ledger::SpendPreference::Auto
                        | crate::billing::ledger::SpendPreference::PlanOnly => {
                            "none".to_owned()
                        }
                        crate::billing::ledger::SpendPreference::PrepaidFirst => preference
                            .acknowledged_at
                            .as_deref()
                            .map(html_escape)
                            .unwrap_or_else(|| "none".to_owned()),
                    };
                    format!(
                        "<h3>Member spend preference</h3><p>Preference: {preference_label}; effective order: {}; expiry: {expiry}; acknowledged: {acknowledged}.</p>",
                        html_escape(preference.effective_order.as_str())
                    )
                }
            };
            let state_form = format!(
                "<form method=\"post\" action=\"/admin/users/state\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"user_id\" value=\"{}\"><input type=\"hidden\" name=\"enabled\" value=\"{}\"><button type=\"submit\">{}</button></form>",
                html_escape(csrf), html_escape(&user.id), !active, state_label
            );
            let password_form = format!(
                "<form method=\"post\" action=\"/admin/users/password\"><label>Temporary password <input type=\"password\" name=\"password\" minlength=\"12\" maxlength=\"1024\" required></label><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"user_id\" value=\"{}\"><button type=\"submit\">Reset password</button></form>",
                html_escape(csrf), html_escape(&user.id)
            );
            let profile_form = format!(
                "<form method=\"post\" action=\"/admin/users/profile\"><label>Profile <select name=\"profile_id\" aria-label=\"Profile for {}\">{}</select></label><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"user_id\" value=\"{}\"><button type=\"submit\">Assign</button></form>",
                html_escape(&user.username), options, html_escape(csrf), html_escape(&user.id)
            );
            let override_form = format!(
                "<form method=\"post\" action=\"/admin/users/override\"><label>Exact model override <input name=\"model_id\" maxlength=\"512\" required></label><select name=\"effect\" aria-label=\"Model override effect\"><option>allow</option><option>deny</option></select><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"user_id\" value=\"{}\"><button type=\"submit\">Save override</button></form>",
                html_escape(csrf), html_escape(&user.id)
            );
            let remove_override_form = format!(
                "<form method=\"post\" action=\"/admin/users/override/remove\"><label>Exact model override to remove <input name=\"model_id\" maxlength=\"512\" required></label><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"user_id\" value=\"{}\"><button type=\"submit\">Remove override</button></form>",
                html_escape(csrf), html_escape(&user.id)
            );
            let budget_form = format!(
                "<details><summary>Set budget</summary><form method=\"post\" action=\"/admin/users/budget\"><label>Exact model (blank for all) <input name=\"model_id\" maxlength=\"512\"></label><label>Window <select name=\"window\"><option value=\"day\">UTC day</option><option value=\"five_hour\">5-hour session</option><option value=\"week\">Weekly session</option><option value=\"month\">UTC month</option></select></label><label>Mode <select name=\"enforcement\"><option value=\"estimated\">Estimated (approximate hold)</option><option value=\"hard\">Hard (prove worst-case bound or deny)</option></select></label><label>Max requests <input type=\"number\" min=\"1\" name=\"max_requests\"></label><label>Max tokens <input type=\"number\" min=\"1\" name=\"max_tokens\"></label><label>Max microdollars (integer microdollars) <input type=\"number\" min=\"1\" name=\"max_microdollars\"></label><label>Max concurrent <input type=\"number\" min=\"1\" name=\"max_concurrent\"></label><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"user_id\" value=\"{}\"><button type=\"submit\">Save budget</button></form></details><p>Hard token rules admit only requests with an explicit caller output cap and reserve a worst-case bound; hard USD rules additionally require an operator tariff in provider configuration. Estimated rules use approximate holds and are never a hard ceiling. The stored unit is microdollars.</p>",
                html_escape(csrf), html_escape(&user.id)
            );
            let override_list = if facts.overrides.is_empty() {
                "<p>No overrides.</p>".to_owned()
            } else {
                let items = facts
                    .overrides
                    .iter()
                    .map(|(model, effect)| {
                        format!(
                            "<li>{} {}</li>",
                            html_escape(model),
                            html_escape(effect)
                        )
                    })
                    .collect::<String>();
                format!("<ul>{items}</ul>")
            };
            let budget_list = if facts.rules.is_empty() {
                "<p>No budget rules.</p>".to_owned()
            } else {
                let items = facts
                    .rules
                    .iter()
                    .map(|rule| {
                        format!(
                            "<li>{} {} requests {} tokens {} concurrent {}</li>",
                            html_escape(rule.model_id.as_deref().unwrap_or("All models")),
                            html_escape(rule.window.as_str()),
                            optional_count(rule.max_requests),
                            optional_money(rule.max_microdollars),
                            optional_count(rule.max_concurrent)
                        )
                    })
                    .collect::<String>();
                format!("<ul>{items}</ul>")
            };
            let credential_list = if facts.credentials.is_empty() {
                "<p>No personal credentials.</p>".to_owned()
            } else {
                let items = facts
                    .credentials
                    .iter()
                    .map(|credential| {
                        format!(
                            "<li>{} created {} last used {}</li>",
                            html_escape(&credential.label),
                            html_escape(&credential.created_at),
                            html_escape(credential.last_used_at.as_deref().unwrap_or("never"))
                        )
                    })
                    .collect::<String>();
                format!("<ul>{items}</ul>")
            };
            let token_form = format!(
                "<form method=\"post\" action=\"/admin/users/token\"><label>One-time token label <input name=\"label\" maxlength=\"80\" required></label><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"user_id\" value=\"{}\"><button type=\"submit\">Issue token</button></form><form method=\"post\" action=\"/admin/users/revoke-tokens\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"user_id\" value=\"{}\"><button type=\"submit\">Revoke all tokens</button></form>",
                html_escape(csrf), html_escape(&user.id), html_escape(csrf), html_escape(&user.id)
            );
            let upstream_rows = if facts.upstreams.is_empty() {
                "<p>No personal upstream accounts.</p>".to_owned()
            } else {
                facts
                    .upstreams
                    .iter()
                    .map(|(provider, account, state)| {
                        format!(
                            "<li>{} {} {} <form method=\"post\" action=\"/admin/users/upstream/remove\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"user_id\" value=\"{}\"><input type=\"hidden\" name=\"provider\" value=\"{}\"><input type=\"hidden\" name=\"name\" value=\"{}\"><button type=\"submit\">Remove</button></form></li>",
                            html_escape(provider),
                            html_escape(account),
                            html_escape(state),
                            html_escape(csrf),
                            html_escape(&user.id),
                            html_escape(provider),
                            html_escape(account)
                        )
                    })
                    .collect::<String>()
            };
            let upstream_add_form = format!(
                "<form method=\"post\" action=\"/admin/users/upstream/add\"><label>Provider <select name=\"provider\" required>{upstream_providers}</select></label><label>Account name <input name=\"name\" minlength=\"1\" maxlength=\"96\" required autocomplete=\"off\"></label><label>API key <input type=\"password\" name=\"secret\" maxlength=\"4096\" required autocomplete=\"off\"></label><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"user_id\" value=\"{}\"><button type=\"submit\">Add personal account</button></form>",
                html_escape(csrf),
                html_escape(&user.id)
            );
            let grant = facts.upstream_grant.as_str();
            let grant_form = format!(
                "<form method=\"post\" action=\"/admin/users/upstream/grant\"><label>Self-service <select name=\"effect\" aria-label=\"Personal upstream grant for {}\"><option value=\"inherit\"{}>Inherit instance default</option><option value=\"allow\"{}>Allow</option><option value=\"deny\"{}>Deny</option></select></label><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"user_id\" value=\"{}\"><button type=\"submit\">Save grant</button></form>",
                html_escape(&user.username),
                if grant == "inherit" { " selected" } else { "" },
                if grant == "allow" { " selected" } else { "" },
                if grant == "deny" { " selected" } else { "" },
                html_escape(csrf),
                html_escape(&user.id)
            );
            let actions = format!(
                "<section><h3>Profile</h3><p>{profile_status}</p>{profile_form}{spend_preference}<h3>Overrides</h3>{override_list}{override_form}{remove_override_form}<h3>Budget rules</h3>{budget_list}{budget_form}<h3>Credentials</h3>{credential_list}{token_form}<h3>Personal upstream</h3><p>The key is written to the operator environment file and is not stored in the database. Changing the grant does not remove an account; removing an account withdraws its binding.</p><ul>{upstream_rows}</ul>{upstream_add_form}{grant_form}<h3>Account</h3>{state_form}{password_form}</section>"
            );
            format!(
                "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                html_escape(&user.username),
                html_escape(&user.role),
                html_escape(&user.state),
                if user.must_change_password { "Must change password" } else { "—" },
                actions
            )
        })
        .collect::<String>();
    let instance_rows = instance_rules
        .iter()
        .map(|rule| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td><form method=\"post\" action=\"/admin/budget/instance/remove\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"model_id\" value=\"{}\"><input type=\"hidden\" name=\"window\" value=\"{}\"><input type=\"hidden\" name=\"max_requests\" value=\"\"><input type=\"hidden\" name=\"max_tokens\" value=\"\"><input type=\"hidden\" name=\"max_microdollars\" value=\"\"><input type=\"hidden\" name=\"max_concurrent\" value=\"\"><button type=\"submit\">Remove</button></form></td></tr>",
                html_escape(rule.model_id.as_deref().unwrap_or("All models")),
                html_escape(rule.window.as_str()),
                html_escape(rule.enforcement.as_str()),
                rule.max_requests
                    .map_or_else(|| "—".to_owned(), |value| value.to_string()),
                rule.max_tokens
                    .map_or_else(|| "—".to_owned(), |value| value.to_string()),
                rule.max_microdollars
                    .map_or_else(|| "—".to_owned(), |value| value.to_string()),
                rule.max_concurrent
                    .map_or_else(|| "—".to_owned(), |value| value.to_string()),
                html_escape(csrf),
                html_escape(rule.model_id.as_deref().unwrap_or("")),
                html_escape(rule.window.as_str()),
            )
        })
        .collect::<String>();
    let instance_section = format!(
        "<section class=\"panel\"><h2>Instance budget ceilings</h2><p>One instance-wide ceiling intersected with every per-user rule: an admitted call must satisfy all applicable instance and user limits. Absent rules mean no additional cap. Members never see other users' usage here. Hard token rules need an explicit caller output cap; hard USD rules need an operator tariff in provider configuration.</p><div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Instance budget rules\">{DASHBOARD_TABLE_OPEN}<thead><tr><th>Model</th><th>Window</th><th>Mode</th><th>Max requests</th><th>Max tokens</th><th>Max microdollars</th><th>Max concurrent</th><th>Actions</th></tr></thead><tbody>{instance_rows}</tbody></table></div><details><summary>Set instance ceiling</summary><form method=\"post\" action=\"/admin/budget/instance\"><label>Exact model (blank for all) <input name=\"model_id\" maxlength=\"512\"></label><label>Window <select name=\"window\"><option value=\"day\">UTC day</option><option value=\"five_hour\">5-hour session</option><option value=\"week\">Weekly session</option><option value=\"month\">UTC month</option></select></label><label>Mode <select name=\"enforcement\"><option value=\"estimated\">Estimated (approximate hold)</option><option value=\"hard\">Hard (prove worst-case bound or deny)</option></select></label><label>Max requests <input type=\"number\" min=\"1\" name=\"max_requests\"></label><label>Max tokens <input type=\"number\" min=\"1\" name=\"max_tokens\"></label><label>Max microdollars <input type=\"number\" min=\"1\" name=\"max_microdollars\"></label><label>Max concurrent <input type=\"number\" min=\"1\" name=\"max_concurrent\"></label><input type=\"hidden\" name=\"csrf\" value=\"{}\"><button type=\"submit\">Save instance ceiling</button></form></details></section>",
        html_escape(csrf)
    );
    let grant_section = format!(
        "<section class=\"panel\"><h2>Personal upstream self-service</h2><p>The instance default is deny until an administrator changes it. Allow lets that member submit one bundled-provider key from My account. Deny does not withdraw an account that is already bound.</p><form method=\"post\" action=\"/admin/users/upstream/default\"><label>Instance default <select name=\"effect\"><option value=\"deny\"{}>Deny</option><option value=\"allow\"{}>Allow</option></select></label><input type=\"hidden\" name=\"csrf\" value=\"{}\"><button type=\"submit\">Save default</button></form></section>",
        if instance_grant == "deny" {
            " selected"
        } else {
            ""
        },
        if instance_grant == "allow" {
            " selected"
        } else {
            ""
        },
        html_escape(csrf)
    );
    format!(
        "{instance_section}{grant_section}<section class=\"panel\"><h2>Users</h2><p>Create local member accounts and assign policy profiles. The instance default applies only to new members; existing assignments are unchanged. There is no default budget template: user and instance budget rules stay independent. Temporary passwords are shown only to the administrator who enters them; users must change them at first login.</p><form method=\"post\" action=\"/admin/users/create\"><label>Username <input name=\"username\" minlength=\"1\" maxlength=\"64\" required autocomplete=\"off\"></label><label>Temporary password <input type=\"password\" name=\"password\" minlength=\"12\" maxlength=\"1024\" required autocomplete=\"new-password\"></label><label>Initial profile <select name=\"profile_id\">{initial_profile}<option value=\"__none\">No profile (deny all)</option>{options}</select></label><input type=\"hidden\" name=\"csrf\" value=\"{}\"><button type=\"submit\">Add member</button></form></section><section class=\"panel\"><h2>Local accounts</h2><div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Local users\">{DASHBOARD_TABLE_OPEN}<thead><tr><th>Username</th><th>Role</th><th>State</th><th>Password</th><th>Actions</th></tr></thead><tbody>{rows}</tbody></table></div></section>",
        html_escape(csrf)
    )
}

pub(in crate::server::dashboard) fn render_member_upstream(
    allowed: bool,
    rows: &[(String, String, String)],
    providers: &[String],
    csrf: &str,
) -> String {
    let listed = if rows.is_empty() {
        "<p>No personal upstream accounts.</p>".to_owned()
    } else {
        let items = rows
            .iter()
            .map(|(provider, account, state)| {
                let remove = if allowed {
                    format!(
                        " <form method=\"post\" action=\"/my-account/upstreams/remove\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"provider\" value=\"{}\"><input type=\"hidden\" name=\"name\" value=\"{}\"><button type=\"submit\">Remove</button></form>",
                        html_escape(csrf),
                        html_escape(provider),
                        html_escape(account)
                    )
                } else {
                    String::new()
                };
                format!(
                    "<li>{} {} {}{remove}</li>",
                    html_escape(provider),
                    html_escape(account),
                    html_escape(state)
                )
            })
            .collect::<String>();
        format!("<ul>{items}</ul>")
    };
    if !allowed {
        return format!(
            "<section><h2>Personal upstream account</h2><p>Personal upstream self-service is not granted. The instance operator can add an account from the command line. Changing a grant does not remove an account that is already bound.</p>{listed}</section>"
        );
    }
    let options = providers
        .iter()
        .map(|provider| {
            format!(
                "<option value=\"{}\">{}</option>",
                html_escape(provider),
                html_escape(provider)
            )
        })
        .collect::<String>();
    format!(
        "<section><h2>Personal upstream account</h2><p>The key is written to the operator environment file and is not stored in the database. The account is selectable only by you.</p><form method=\"post\" action=\"/my-account/upstreams\"><label>Provider <select name=\"provider\" required>{options}</select></label><label>Account name <input name=\"name\" minlength=\"1\" maxlength=\"96\" required autocomplete=\"off\"></label><label>API key <input type=\"password\" name=\"secret\" maxlength=\"4096\" required autocomplete=\"off\"></label><input type=\"hidden\" name=\"csrf\" value=\"{}\"><button type=\"submit\">Add personal account</button></form>{listed}</section>",
        html_escape(csrf)
    )
}

/// The plans administration page.
///
/// A plan bundles model authorization with per-window limits. Assigning one
/// materializes ordinary budget rules and a policy-profile assignment, so a
/// plan can only tighten an existing rule. The price shown here is display
/// metadata and is never an invoice.
fn interval_select(interval: &str) -> String {
    let mut options = String::new();
    for value in ["none", "day", "week", "month"] {
        let selected = if value == interval { " selected" } else { "" };
        options.push_str(&format!(
            r#"<option value="{value}"{selected}>{value}</option>"#
        ));
    }
    format!(r#"<label>Interval <select name="interval">{options}</select></label>"#)
}

/// The shared field set of the create and edit forms.
///
/// The create form owns the id; the edit form carries it hidden, so a stored
/// plan is never silently renamed. The limit textarea uses the CLI grammar, so
/// a plan round-trips between the two surfaces unchanged.
struct PlanFormFields<'a> {
    plan_id: &'a str,
    editable_id: bool,
    name: &'a str,
    description: &'a str,
    price_microdollars: i64,
    grant_microdollars: i64,
    grant_multiplier_bps: Option<i64>,
    interval: &'a str,
    profile: &'a str,
    limits: &'a str,
}

fn plan_fields(fields: PlanFormFields<'_>) -> String {
    let PlanFormFields {
        plan_id,
        editable_id,
        name,
        description,
        price_microdollars,
        grant_microdollars,
        grant_multiplier_bps,
        interval,
        profile,
        limits,
    } = fields;
    let grant_multiplier = grant_multiplier_bps
        .map(|bps| bps.to_string())
        .unwrap_or_default();
    let id_field = if editable_id {
        format!(
            r#"<div class="form-field"><label>Plan id <input name="plan_id" value="{}" maxlength="64" required></label></div>"#,
            html_escape(plan_id)
        )
    } else {
        format!(
            r#"<input type="hidden" name="plan_id" value="{}">"#,
            html_escape(plan_id)
        )
    };
    let interval_select = interval_select(interval);
    format!(
        r#"{id_field}<div class="form-stack"><div class="form-field"><label>Name <input name="name" value="{}" maxlength="64" required></label></div><div class="form-field"><label>Description <textarea name="description" maxlength="512" rows="2">{}</textarea></label></div><div class="form-field"><label>Price in microdollars (15 USD = 15000000) <input type="number" min="0" step="1" name="price_microdollars" value="{price_microdollars}"></label></div><div class="form-field"><label>Plan allowance in microdollars (25 USD = 25000000) <input type="number" min="0" step="1" name="grant_microdollars" value="{grant_microdollars}"></label></div><div class="form-field"><label>Allowance multiplier in basis points over the price (optional; 15000 = 150%) <input type="number" min="1" step="1" name="grant_multiplier_bps" value="{grant_multiplier}"></label></div><div class="form-field">{interval_select}</div><div class="form-field"><label>Policy profile id (optional) <input name="policy_profile_id" value="{}" maxlength="64"></label></div><div class="form-field"><label>Limits, one comma-separated line per cap <textarea name="limits" rows="3" placeholder="window=day,max_requests=100">{}</textarea></label></div></div><button type="submit">Save plan</button>"#,
        html_escape(name),
        html_escape(description),
        html_escape(profile),
        html_escape(limits),
    )
}

/// One stored limit in the grammar `parse_limit_spec` accepts.
fn limit_spec(limit: &crate::commercial_plan::CommercialPlanLimit) -> String {
    let mut parts = vec![format!("window={}", limit.window.as_str())];
    if let Some(model_id) = limit.model_id.as_deref() {
        parts.push(format!("model_id={model_id}"));
    }
    if let Some(value) = limit.max_requests {
        parts.push(format!("max_requests={value}"));
    }
    if let Some(value) = limit.max_tokens {
        parts.push(format!("max_tokens={value}"));
    }
    if let Some(value) = limit.max_microdollars {
        parts.push(format!("max_microdollars={value}"));
    }
    if let Some(value) = limit.max_concurrent {
        parts.push(format!("max_concurrent={value}"));
    }
    parts.push(format!("enforcement={}", limit.enforcement.as_str()));
    parts.join(",")
}

pub(in crate::server::dashboard) fn render_plans_admin(
    plans: &[crate::commercial_plan::CommercialPlanDetail],
    assignments: &[crate::commercial_plan::PlanAssignment],
    users: &BTreeMap<String, String>,
    csrf: &str,
    listing_flags: Option<&BTreeMap<String, bool>>,
) -> String {
    let plan_options = plans
        .iter()
        .map(|detail| {
            format!(
                "<option value=\"{}\">{}</option>",
                html_escape(&detail.plan.id),
                html_escape(&detail.plan.name)
            )
        })
        .collect::<String>();
    let user_options = users
        .iter()
        .map(|(user_id, username)| {
            format!(
                "<option value=\"{}\">{}</option>",
                html_escape(user_id),
                html_escape(username)
            )
        })
        .collect::<String>();
    let plan_sections = plans
        .iter()
        .map(|detail| {
            let limits = detail
                .limits
                .iter()
                .map(|limit| {
                    format!(
                        "<li>model {} · window {} · requests {} · tokens {} · microdollars {} · concurrent {} · {}</li>",
                        html_escape(limit.model_id.as_deref().unwrap_or("(all models)")),
                        limit.window.as_str(),
                        limit.max_requests.map_or_else(|| "-".to_owned(), |v| v.to_string()),
                        limit.max_tokens.map_or_else(|| "-".to_owned(), |v| v.to_string()),
                        limit.max_microdollars.map_or_else(|| "-".to_owned(), |v| v.to_string()),
                        limit.max_concurrent.map_or_else(|| "-".to_owned(), |v| v.to_string()),
                        limit.enforcement.as_str(),
                    )
                })
                .collect::<String>();
            let listing_status = listing_flags
                .map(|flags| flags.get(&detail.plan.id).copied().unwrap_or(false));
            let status_label = match listing_status {
                Some(true) => "Publicly listed",
                Some(false) => "Not listed",
                None => "Public listing status unknown",
            };
            let listing_buttons = match listing_status {
                Some(true) => {
                    "<button type=\"submit\" name=\"listed\" value=\"0\">Remove from public list</button>"
                }
                Some(false) => {
                    "<button type=\"submit\" name=\"listed\" value=\"1\">List publicly</button>"
                }
                None => {
                    "<button type=\"submit\" name=\"listed\" value=\"1\">List publicly</button><button type=\"submit\" name=\"listed\" value=\"0\">Remove from public list</button>"
                }
            };
            let listing_controls = format!(
                "<form method=\"post\" action=\"/admin/plans/listing\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"plan_id\" value=\"{}\">{listing_buttons}</form>",
                html_escape(csrf),
                html_escape(&detail.plan.id),
            );
            let limit_lines = detail
                .limits
                .iter()
                .map(limit_spec)
                .collect::<Vec<_>>()
                .join("\n");
            let edit_form = format!(
                r#"<details class="plan-editor"><summary>Edit plan</summary><form method="post" action="/admin/plans/update"><input type="hidden" name="csrf" value="{}">{}</form></details>"#,
                html_escape(csrf),
                plan_fields(PlanFormFields {
                    plan_id: &detail.plan.id,
                    editable_id: false,
                    name: &detail.plan.name,
                    description: &detail.plan.description,
                    price_microdollars: detail.plan.price_microdollars,
                    grant_microdollars: detail.plan.grant_microdollars,
                    grant_multiplier_bps: detail.plan.grant_multiplier_bps,
                    interval: &detail.plan.interval,
                    profile: detail.plan.policy_profile_id.as_deref().unwrap_or(""),
                    limits: &limit_lines,
                }),
            );
            let allowance = match crate::billing::ledger::resolve_grant(
                detail.plan.price_microdollars,
                detail.plan.grant_microdollars,
                detail.plan.grant_multiplier_bps,
            ) {
                Ok(amount) => format!(
                    "allowance: {} microdollars ({}){}",
                    amount,
                    super::billing::precise_money(amount),
                    if detail.plan.grant_microdollars == 0 {
                        format!(
                            " from a {} bps price multiplier",
                            detail.plan.grant_multiplier_bps.unwrap_or_default()
                        )
                    } else {
                        String::new()
                    }
                ),
                Err(_) => format!(
                    "allowance: {} microdollars{} (not resolvable; set an allowance or multiplier before opening a period)",
                    detail.plan.grant_microdollars,
                    detail
                        .plan
                        .grant_multiplier_bps
                        .map_or_else(String::new, |bps| format!(" with a {bps} bps multiplier"))
                ),
            };
            format!(
                "<section class=\"panel\"><h3>{}</h3><p>ID: <code>{}</code> · price: {} microdollars (display metadata, not an invoice) · {} · interval: {} · profile: {}</p><p>{}</p><p>{status_label}</p>{listing_controls}{edit_form}<ul>{limits}</ul></section>",
                html_escape(&detail.plan.name),
                html_escape(&detail.plan.id),
                detail.plan.price_microdollars,
                allowance,
                html_escape(&detail.plan.interval),
                html_escape(detail.plan.policy_profile_id.as_deref().unwrap_or("-")),
                html_escape(&detail.plan.description),
            )
        })
        .collect::<String>();
    let assignment_rows = assignments
        .iter()
        .map(|assignment| {
            format!(
                "<tr><td>{}</td><td><code>{}</code></td><td>{}</td><td>{}</td><td><form method=\"post\" action=\"/admin/users/plan/remove\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"user_id\" value=\"{}\"><button type=\"submit\">Clear plan</button></form></td></tr>",
                html_escape(
                    users
                        .get(&assignment.user_id)
                        .map(String::as_str)
                        .unwrap_or(assignment.user_id.as_str())
                ),
                html_escape(&assignment.plan_id),
                assignment.version,
                html_escape(assignment.displaced_profile_id.as_deref().unwrap_or("-")),
                html_escape(csrf),
                html_escape(&assignment.user_id),
            )
        })
        .collect::<String>();
    let create_form = format!(
        r#"<section class="panel"><h3>Create a plan</h3><p>A listed plan publishes its name, description, price, interval, and offer caps. It never publishes its policy profile or enforcement mode. The price is display metadata and is never an invoice.</p><form method="post" action="/admin/plans/create"><input type="hidden" name="csrf" value="{}">{}</form></section>"#,
        html_escape(csrf),
        plan_fields(PlanFormFields {
            plan_id: "",
            editable_id: true,
            name: "",
            description: "",
            price_microdollars: 0,
            grant_microdollars: 0,
            grant_multiplier_bps: None,
            interval: "month",
            profile: "",
            limits: "",
        }),
    );
    format!(
        "<h2>Plans</h2><p>A plan bundles model authorization with per-window limits. Assigning a plan materializes ordinary budget rules and a policy-profile assignment, so a plan can only tighten a rule and never loosens one. The price is display metadata and is never an invoice.</p><section class=\"panel\"><h3>Assign a plan</h3><form method=\"post\" action=\"/admin/users/plan\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\"><div class=\"form-stack\"><div class=\"form-field\"><label>Plan <select name=\"plan_id\" required>{plan_options}</select></label></div><div class=\"form-field\"><label>User <select name=\"user_id\" required>{user_options}</select></label></div><div class=\"form-field\"><label>Expected version <input name=\"expected_version\" inputmode=\"numeric\"></label></div></div><button type=\"submit\">Assign plan</button></form></section><section class=\"panel\"><h3>Current assignments</h3><div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Plan assignments\">{DASHBOARD_TABLE_OPEN}<thead><tr><th>User</th><th>Plan</th><th>Version</th><th>Displaced profile</th><th>Actions</th></tr></thead><tbody>{assignment_rows}</tbody></table></div></section>{create_form}<section class=\"panel\"><h3>Defined plans</h3>{plan_sections}</section>",
        plan_options = plan_options,
        user_options = user_options,
        csrf = html_escape(csrf),
        assignment_rows = assignment_rows,
        plan_sections = plan_sections,
    )
}

/// The live admission facts the console states.
///
/// The posture and the operator's own rates travel together because the
/// console states the effective ceiling, and the effective ceiling is the
/// posture applied to the operator's configuration.
pub(in crate::server::dashboard) struct AdmissionCeiling {
    /// The capacity posture the active generation was published under.
    pub capacity: crate::deployment::ResolvedCapacity,
    /// The operator's own short-window admission rates.
    pub fairness: crate::config::AdmissionFairnessConfig,
}

pub(in crate::server::dashboard) fn render_profiles_admin(
    profiles: &[crate::model_policy::PolicyProfileSummary],
    rules: &[crate::model_policy::PolicyProfileRuleSummary],
    csrf: &str,
    prepaid_profile_id: Option<&str>,
    deployment_profile: crate::deployment::DeploymentProfile,
    admission: &AdmissionCeiling,
    instance_budget_rules: &[crate::instance_budget::InstanceBudgetRule],
) -> String {
    let default_profile_id = profiles
        .iter()
        .find(|profile| profile.is_default_member_profile)
        .map(|profile| profile.id.as_str());
    let default_options = profiles
        .iter()
        .map(|profile| {
            format!(
                "<option value=\"{}\"{}>{}</option>",
                html_escape(&profile.id),
                if default_profile_id == Some(profile.id.as_str()) {
                    " selected"
                } else {
                    ""
                },
                html_escape(&profile.name)
            )
        })
        .collect::<String>();
    let prepaid_options = profiles
        .iter()
        .map(|profile| {
            format!(
                "<option value=\"{}\"{}>{}</option>",
                html_escape(&profile.id),
                if prepaid_profile_id == Some(profile.id.as_str()) {
                    " selected"
                } else {
                    ""
                },
                html_escape(&profile.name)
            )
        })
        .collect::<String>();
    let default_control = format!(
        "<form method=\"post\" action=\"/admin/profiles/default\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><label>Default member profile <select name=\"profile_id\"><option value=\"\"{}>No default profile</option>{default_options}</select></label><button type=\"submit\">Save default</button></form>",
        html_escape(csrf),
        if default_profile_id.is_none() {
            " selected"
        } else {
            ""
        },
    );
    let prepaid_control = format!(
        "<form method=\"post\" action=\"/admin/profiles/prepaid\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><label>Prepaid rate tier <select name=\"profile_id\"><option value=\"\"{}>Member's own profile fallback</option>{prepaid_options}</select></label><button type=\"submit\">Save prepaid tier</button></form>",
        html_escape(csrf),
        if prepaid_profile_id.is_none() {
            " selected"
        } else {
            ""
        },
    );
    let public_default = if deployment_profile.is_operator_public() {
        let defaults = crate::model_policy::OPERATOR_PUBLIC_MEMBER_DEFAULT_RATE_TIER;
        let default_profile = if profiles
            .iter()
            .any(|profile| profile.is_default_member_profile)
        {
            "configured"
        } else {
            "missing"
        };
        let instance_budget = if instance_budget_rules.is_empty() {
            "missing"
        } else {
            "configured"
        };
        format!(
            "<section class=\"panel\"><h2>Operator-public member rate default</h2><p>When the selected rate tier is wholly empty, non-administrator members on this instance are limited to {} concurrent requests, {} requests per minute, and {} tokens per second. Any configured ceiling in the selected tier wins unchanged; for example, configuring only concurrency leaves request-rate and token-rate ceilings unset.</p><p>Readiness (does not block startup): designated default member profile: {default_profile}; instance budget rule: {instance_budget}.</p><p>No spend cap is implied or provisioned. User and instance spend budgets remain separately operator-configured on Users and are visible on Usage.</p></section>",
            defaults.max_concurrent.unwrap_or_default(),
            defaults.max_requests_per_minute.unwrap_or_default(),
            defaults.max_tokens_per_second.unwrap_or_default(),
        )
    } else {
        String::new()
    };
    // The effective admission ceiling is never a number only the code knows.
    // The resolver is the same one the request path uses, so the console
    // states the ceiling that is actually in force.
    let public_admission = if admission.capacity.is_declared_public() {
        let effective = crate::request::resolve_effective_policy(&admission.fairness, None, true);
        let per_principal_source = if admission
            .fairness
            .requests_per_minute_per_principal
            .is_some()
        {
            "operator-configured"
        } else {
            "code-owned default"
        };
        let global_source = if admission.fairness.global_requests_per_minute.is_some() {
            "operator-configured"
        } else {
            "code-owned default"
        };
        format!(
            "<section class=\"panel\"><h2>Declared public admission ceiling</h2><p>This instance declares the public capacity posture, so the code-owned defaults fill any admission rate the operator left unset: {} requests per minute per principal ({per_principal_source}) and {} requests per minute across the instance ({global_source}). A configured rate always wins and is never replaced, rounded, or lowered; a member's own rate tier narrows the per-principal rate and is never raised by the default.</p><p>The refusal is the instance's existing short-window admission refusal: the same status, the same scope header, and the same retry delay as an operator-configured rate produces.</p></section>",
            effective
                .requests_per_minute_per_principal
                .unwrap_or_default(),
            effective.global_requests_per_minute.unwrap_or_default(),
        )
    } else {
        String::new()
    };
    let rows = profiles
        .iter()
        .map(|profile| {
            let profile_rules = rules
                .iter()
                .filter(|rule| rule.profile_id == profile.id)
                .map(|rule| {
                    format!(
                        "<li><code>{}</code>: {} <form method=\"post\" action=\"/admin/profiles/rule/remove\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"profile_id\" value=\"{}\"><input type=\"hidden\" name=\"model_id\" value=\"{}\"><button type=\"submit\">Remove rule</button></form></li>",
                        html_escape(&rule.model_id), html_escape(&rule.effect), html_escape(csrf),
                        html_escape(&profile.id), html_escape(&rule.model_id)
                    )
                })
                .collect::<String>();
            let rate_concurrent = profile
                .rate_tier
                .max_concurrent
                .map_or_else(String::new, |value| value.to_string());
            let rate_minute = profile
                .rate_tier
                .max_requests_per_minute
                .map_or_else(String::new, |value| value.to_string());
            let rate_tokens = profile
                .rate_tier
                .max_tokens_per_second
                .map_or_else(String::new, |value| value.to_string());
            let tier_facts = format!(
                "concurrency {}, minute rate {}, token rate {}",
                if rate_concurrent.is_empty() { "inherit" } else { &rate_concurrent },
                if rate_minute.is_empty() { "inherit" } else { &rate_minute },
                if rate_tokens.is_empty() { "inherit" } else { &rate_tokens },
            );
            format!(
                "<section class=\"panel\"><h3>{}</h3><p>ID: <code>{}</code> · default: {} · version: {} · assigned users: {} · exact model rules: {} · rate ceilings: {tier_facts}</p><form method=\"post\" action=\"/admin/profiles/update\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"profile_id\" value=\"{}\"><input type=\"hidden\" name=\"version\" value=\"{}\"><label>Name <input name=\"name\" value=\"{}\" maxlength=\"64\" required></label><label>Default <select name=\"default_effect\"><option value=\"allow\"{}>Allow</option><option value=\"deny\"{}>Deny</option></select></label><label>Max concurrent <input type='number' min='1' max='1000' name='max_concurrent' value='{rate_concurrent}' placeholder='inherit'></label><label>Max requests per minute <input type='number' min='1' max='100000' name='max_requests_per_minute' value='{rate_minute}' placeholder='inherit'></label><label>Max tokens per second <input type='number' min='1' max='10000000' name='max_tokens_per_second' value='{rate_tokens}' placeholder='inherit'></label><button type=\"submit\">Save profile</button></form><form method=\"post\" action=\"/admin/profiles/rule\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"profile_id\" value=\"{}\"><label>Exact model ID <input name=\"model_id\" maxlength=\"512\" required></label><label>Effect <select name=\"effect\"><option>allow</option><option>deny</option></select></label><button type=\"submit\">Add or update rule</button></form><ul>{profile_rules}</ul><form method=\"post\" action=\"/admin/profiles/prefer\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"profile_id\" value=\"{}\"><label>Preferred model ID <input name=\"model_id\" maxlength=\"512\" value=\"{}\"></label><button type=\"submit\">Save recommendation</button></form><form method=\"post\" action=\"/admin/profiles/delete\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"profile_id\" value=\"{}\"><input type=\"hidden\" name=\"version\" value=\"{}\"><button type=\"submit\">Delete unassigned profile</button></form></section>",
                html_escape(&profile.name), html_escape(&profile.id), html_escape(&profile.default_effect),
                profile.version, profile.assigned_users, profile.model_rules,
                html_escape(csrf), html_escape(&profile.id), profile.version, html_escape(&profile.name),
                if profile.default_effect == "allow" { " selected" } else { "" },
                if profile.default_effect == "deny" { " selected" } else { "" },
                html_escape(csrf), html_escape(&profile.id),
                html_escape(csrf), html_escape(&profile.id), html_escape(profile.preferred_model_id.as_deref().unwrap_or("")),
                html_escape(csrf), html_escape(&profile.id), profile.version,
            )
        })
        .collect::<String>();
    format!(
        "{public_default}{public_admission}<section class=\"panel\"><h2>Profiles</h2><p>Profiles control model access and client recommendations. The default member profile affects future members only. The prepaid tier applies to prepaid-funded and free requests; clearing it uses each member's own profile, then the default member profile. Budget rules remain separately configured per user and instance; no budget template is copied. Provider topology and upstream secrets remain in operator-owned configuration.</p><div class=\"profile-designations\">{default_control}{prepaid_control}</div></section><section class=\"panel\"><h2>Create profile</h2><form method=\"post\" action=\"/admin/profiles/create\"><label>Profile ID <input name=\"profile_id\" maxlength=\"64\" required></label><label>Name <input name=\"name\" maxlength=\"64\" required></label><label>Default <select name=\"default_effect\"><option value=\"deny\">Deny unless allowed</option><option value=\"allow\">Allow unless denied</option></select></label><label>Max concurrent <input type='number' min='1' max='1000' name='max_concurrent' placeholder='inherit'></label><label>Max requests per minute <input type='number' min='1' max='100000' name='max_requests_per_minute' placeholder='inherit'></label><label>Max tokens per second <input type='number' min='1' max='10000000' name='max_tokens_per_second' placeholder='inherit'></label><input type=\"hidden\" name=\"csrf\" value=\"{}\"><button type=\"submit\">Create profile</button></form></section>{rows}",
        html_escape(csrf)
    )
}

/// The disclosure a truncated usage table carries.
pub(in crate::server::dashboard) fn usage_truncation_notice(row_count: usize) -> String {
    if row_count < USAGE_ROW_CAP {
        return String::new();
    }
    format!(
        "<p class=\"sub\" role=\"status\">Showing the first {USAGE_ROW_CAP} rows returned by the usage query. The usage table is truncated.</p>"
    )
}

fn money_cell(microdollars: i64) -> String {
    format!("{microdollars} ({})", format_microdollar_usd(microdollars))
}

fn optional_count(value: Option<i64>) -> String {
    value.map_or_else(|| "—".to_owned(), |value| value.to_string())
}

fn optional_money(value: Option<i64>) -> String {
    value.map_or_else(|| "—".to_owned(), money_cell)
}

/// Wrap one table in the shared keyboard-reachable scroll region.
fn scroll_table(label: &str, table: &str) -> String {
    format!(
        "<div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"{}\">{table}</div>",
        html_escape(label)
    )
}

pub(in crate::server::dashboard) fn render_usage_admin(
    snapshot: &crate::user_budget::AdminUsageSnapshot,
    csrf: &str,
    theme: &str,
) -> String {
    let current_day = usage_window_table(
        "Current UTC day",
        snapshot
            .rows
            .iter()
            .filter(|row| {
                row.window == crate::user_budget::BudgetWindow::Day
                    && row.window_start == snapshot.day_start
            })
            .collect(),
    );
    let current_month = usage_window_table(
        "Current UTC month",
        snapshot
            .rows
            .iter()
            .filter(|row| {
                row.window == crate::user_budget::BudgetWindow::Month
                    && row.window_start == snapshot.month_start
            })
            .collect(),
    );
    let historical = usage_window_table(
        "Earlier windows",
        snapshot
            .rows
            .iter()
            .filter(|row| {
                !((row.window == crate::user_budget::BudgetWindow::Day
                    && row.window_start == snapshot.day_start)
                    || (row.window == crate::user_budget::BudgetWindow::Month
                        && row.window_start == snapshot.month_start))
            })
            .collect(),
    );
    let truncation = usage_truncation_notice(snapshot.rows.len());
    dashboard_standalone_page(
        "Usage",
        "usage",
        theme,
        &format!(
            "<section class=\"panel\"><h2>Usage</h2><p>Token and microdollar figures are usage estimates; estimated USD is not an invoice or a hard ceiling for unpriced models. Day and month totals are separate windows and are not added together.</p>{truncation}<h2>Current UTC day</h2>{current_day}<h2>Current UTC month</h2>{current_month}<h2>Earlier windows</h2>{historical}<form method=\"get\" action=\"/admin/audit\"><button type=\"submit\">View admin audit</button></form><input type=\"hidden\" value=\"{}\"></section>",
            html_escape(csrf)
        ),
    )
}

fn usage_window_table(label: &str, rows: Vec<&crate::user_budget::AdminUsageWindowRow>) -> String {
    let content = rows
        .iter()
        .map(|row| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                html_escape(&row.username),
                html_escape(&row.model_id),
                html_escape(row.window.as_str()),
                html_escape(&row.window_start),
                row.request_count,
                row.token_count,
                money_cell(row.cost_microdollars)
            )
        })
        .collect::<String>();
    scroll_table(
        label,
        &format!(
            "{DASHBOARD_TABLE_OPEN}<thead><tr><th>User</th><th>Model</th><th>Window</th><th>Window start (UTC)</th><th>Requests</th><th>Tokens</th><th>Estimated microdollars</th></tr></thead><tbody>{content}</tbody></table>"
        ),
    )
}

pub(in crate::server::dashboard) fn render_my_usage(
    user: &str,
    rules: &[crate::user_budget::UserBudgetRule],
    rows: &[crate::user_budget::UserBudgetUsage],
    allowance: &[crate::user_budget::UserBudgetAllowance],
    instance_rules: &[crate::instance_budget::InstanceBudgetRule],
    theme: &str,
) -> String {
    let rule_rows = rules
        .iter()
        .map(|rule| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                html_escape(rule.model_id.as_deref().unwrap_or("All models")),
                html_escape(rule.window.as_str()),
                html_escape(rule.enforcement.as_str()),
                optional_count(rule.max_requests),
                optional_count(rule.max_tokens),
                optional_money(rule.max_microdollars),
                optional_count(rule.max_concurrent),
            )
        })
        .collect::<String>();
    let usage_rows = rows
        .iter()
        .map(|row| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                html_escape(&row.model_id),
                html_escape(row.window.as_str()),
                html_escape(&row.window_start),
                row.request_count,
                row.token_count,
                money_cell(row.cost_microdollars)
            )
        })
        .collect::<String>();
    let limit_table = scroll_table(
        "Configured usage limits",
        &format!(
            "{DASHBOARD_TABLE_OPEN}<thead><tr><th>Model</th><th>Window</th><th>Mode</th><th>Max requests</th><th>Max tokens</th><th>Max microdollars</th><th>Max concurrent</th></tr></thead><tbody>{rule_rows}</tbody></table>"
        ),
    );
    let usage_table = scroll_table(
        "Settled usage",
        &format!(
            "{DASHBOARD_TABLE_OPEN}<thead><tr><th>Model</th><th>Window</th><th>Window start (UTC)</th><th>Requests</th><th>Tokens</th><th>Estimated microdollars</th></tr></thead><tbody>{usage_rows}</tbody></table>"
        ),
    );
    let remaining_rows = allowance
        .iter()
        .map(|row| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                html_escape(row.model_id.as_deref().unwrap_or("All models")),
                html_escape(row.window.as_str()),
                html_escape(&row.window_start),
                optional_count(row.requests.ceiling),
                optional_count(row.requests.remaining),
                optional_count(row.tokens.ceiling),
                optional_count(row.tokens.remaining),
                optional_money(row.microdollars.ceiling),
                optional_money(row.microdollars.remaining),
                optional_count(row.concurrent.ceiling),
                optional_count(row.concurrent.remaining),
            )
        })
        .collect::<String>();
    let remaining_table = scroll_table(
        "Remaining allowance",
        &format!(
            "{DASHBOARD_TABLE_OPEN}<thead><tr><th>Model</th><th>Window</th><th>Window start (UTC)</th><th>Request ceiling</th><th>Requests remaining</th><th>Token ceiling</th><th>Tokens remaining</th><th>Microdollar ceiling</th><th>Microdollars remaining</th><th>Concurrent ceiling</th><th>Concurrent remaining</th></tr></thead><tbody>{remaining_rows}</tbody></table>"
        ),
    );
    let instance_rows = instance_rules
        .iter()
        .map(|rule| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                html_escape(rule.model_id.as_deref().unwrap_or("All models")),
                html_escape(rule.window.as_str()),
                html_escape(rule.enforcement.as_str()),
                optional_count(rule.max_requests),
                optional_count(rule.max_tokens),
                optional_money(rule.max_microdollars),
                optional_count(rule.max_concurrent),
            )
        })
        .collect::<String>();
    let instance_table = scroll_table(
        "Instance ceilings",
        &format!(
            "{DASHBOARD_TABLE_OPEN}<thead><tr><th>Model</th><th>Window</th><th>Mode</th><th>Max requests</th><th>Max tokens</th><th>Max microdollars</th><th>Max concurrent</th></tr></thead><tbody>{instance_rows}</tbody></table>"
        ),
    );
    let truncation = usage_truncation_notice(rows.len());
    member_standalone_page(
        "My usage",
        "usage",
        theme,
        &format!(
            "<section class=\"panel\"><h1>My usage</h1><p>Account: {}</p><p>Daily/monthly periods use UTC. Rules marked <code>hard</code> enforce a provable worst-case bound (token rules need an explicit caller output cap; USD rules need an operator tariff) and deny otherwise; rules marked <code>estimated</code> use approximate holds and are not a guaranteed cap. Active requests hold budget before dispatch and may reduce admission headroom. Remaining allowance is the ceiling minus settled usage minus active holds for that rule. A dimension without a ceiling has no remaining figure.</p><h2>Configured limits</h2>{limit_table}<h2>Remaining allowance</h2>{remaining_table}<h2>Instance ceilings</h2><p>The shared ceiling also applies. Other people's consumption is not shown.</p>{instance_table}<h2>Settled usage</h2>{truncation}{usage_table}<p><a href=\"/my-account\">My account</a></p></section>",
            html_escape(user)
        ),
    )
}

#[cfg(test)]
mod operator_public_rate_default_tests {
    use super::{AdmissionCeiling, render_profiles_admin};
    use crate::config::AdmissionFairnessConfig;
    use crate::deployment::{CapacityDeclaration, CapacityPosture, DeploymentProfile};

    /// The admission facts for the combinations the console distinguishes.
    fn ceiling(
        posture: CapacityPosture,
        declaration: CapacityDeclaration,
        fairness: &AdmissionFairnessConfig,
    ) -> AdmissionCeiling {
        AdmissionCeiling {
            capacity: crate::deployment::ResolvedCapacity {
                posture,
                declaration,
            },
            fairness: fairness.clone(),
        }
    }

    #[test]
    fn public_profiles_show_default_and_readiness_but_local_does_not() {
        let public = render_profiles_admin(
            &[],
            &[],
            "",
            None,
            DeploymentProfile::PublicInvited,
            &ceiling(
                CapacityPosture::Local,
                CapacityDeclaration::Inherited,
                &AdmissionFairnessConfig::default(),
            ),
            &[],
        );
        assert!(public.contains(
            "2 concurrent requests, 30 requests per minute, and 20000 tokens per second"
        ));
        assert!(public.contains(
            "designated default member profile: missing; instance budget rule: missing."
        ));
        assert!(public.contains("No spend cap is implied or provisioned"));

        let local = render_profiles_admin(
            &[],
            &[],
            "",
            None,
            DeploymentProfile::Local,
            &ceiling(
                CapacityPosture::Local,
                CapacityDeclaration::Inherited,
                &AdmissionFairnessConfig::default(),
            ),
            &[],
        );
        assert!(!local.contains("Operator-public member rate default"));
    }

    #[test]
    fn a_declared_public_posture_states_both_effective_admission_ceilings() {
        let page = render_profiles_admin(
            &[],
            &[],
            "",
            None,
            DeploymentProfile::PublicInvited,
            &ceiling(
                CapacityPosture::Public,
                CapacityDeclaration::Declared,
                &AdmissionFairnessConfig::default(),
            ),
            &[],
        );
        assert!(page.contains("Declared public admission ceiling"));
        assert!(page.contains("120 requests per minute per principal (code-owned default)"));
        assert!(
            page.contains("180000 requests per minute across the instance (code-owned default)")
        );
        // The notice states the precedence and names no account, credential,
        // or upstream URL. The assertion is scoped to the notice, because the
        // surrounding page legitimately names rate units such as tokens per
        // second.
        assert!(page.contains("A configured rate always wins"));
        let notice = page
            .split("<h2>Declared public admission ceiling</h2>")
            .nth(1)
            .and_then(|rest| rest.split("</section>").next())
            .expect("the notice section is present");
        for forbidden in ["api_key", "http://", "https://", "@", "password", "secret"] {
            assert!(
                !notice.contains(forbidden),
                "{forbidden} must not be named by the notice"
            );
        }
    }

    #[test]
    fn a_configured_rate_is_stated_as_the_operator_s_own_value() {
        let configured = AdmissionFairnessConfig {
            requests_per_minute_per_principal: Some(45),
            global_requests_per_minute: Some(9_000),
            ..AdmissionFairnessConfig::default()
        };
        let page = render_profiles_admin(
            &[],
            &[],
            "",
            None,
            DeploymentProfile::PublicInvited,
            &ceiling(
                CapacityPosture::Public,
                CapacityDeclaration::Declared,
                &configured,
            ),
            &[],
        );
        assert!(page.contains("45 requests per minute per principal (operator-configured)"));
        assert!(
            page.contains("9000 requests per minute across the instance (operator-configured)")
        );
        assert!(!page.contains("120 requests per minute per principal"));
    }

    #[test]
    fn an_inherited_public_posture_states_no_admission_ceiling() {
        let page = render_profiles_admin(
            &[],
            &[],
            "",
            None,
            DeploymentProfile::PublicInvited,
            &ceiling(
                CapacityPosture::Public,
                CapacityDeclaration::Inherited,
                &AdmissionFairnessConfig::default(),
            ),
            &[],
        );
        assert!(!page.contains("Declared public admission ceiling"));
    }
}
