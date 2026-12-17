use super::*;

pub(in crate::server::dashboard) fn render_invitations_admin(
    invitations: &[crate::registration::InvitationSummary],
    profiles: &[crate::model_policy::PolicyProfileSummary],
    csrf: &str,
) -> String {
    let profile_options = profiles
        .iter()
        .map(|profile| {
            format!(
                "<option value=\"{}\">{}</option>",
                html_escape(&profile.id),
                html_escape(&profile.name)
            )
        })
        .collect::<String>();
    let rows = invitations
        .iter()
        .map(|invitation| {
            let revoke = if invitation.state == "outstanding" {
                format!(
                    "<form method=\"post\" action=\"/admin/invitations/revoke\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"invitation_id\" value=\"{}\"><button type=\"submit\">Revoke</button></form>",
                    html_escape(csrf),
                    html_escape(&invitation.id)
                )
            } else {
                String::new()
            };
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                html_escape(&invitation.address),
                html_escape(&invitation.invited_by),
                html_escape(&invitation.created_at),
                html_escape(&invitation.expires_at),
                html_escape(&invitation.state),
                revoke
            )
        })
        .collect::<String>();
    let rows = if rows.is_empty() {
        "<tr><td colspan=\"6\">No invitations yet.</td></tr>".to_owned()
    } else {
        rows
    };
    format!(
        "<section><div class=\"section-head\"><h2>Invitations</h2></div><p>Invite one person by email. Links expire in seven days and can be used once; the recipient chooses their username and password.</p><form method=\"post\" action=\"/admin/invitations/create\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><p><label>Email address<br><input name=\"address\" type=\"email\" required maxlength=\"320\"></label></p><p><label>Member profile<br><select name=\"profile_id\"><option value=\"\">Use instance default</option>{}</select></label></p><p><button type=\"submit\">Send invitation</button></p></form><h3>Recent invitations</h3><div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Invitations\">{DASHBOARD_TABLE_OPEN}<thead><tr><th>Address</th><th>Invited by</th><th>Created</th><th>Expires</th><th>State</th><th>Action</th></tr></thead><tbody>{}</tbody></table></div></section>",
        html_escape(csrf),
        profile_options,
        rows
    )
}

#[cfg(test)]
mod tests {
    use super::render_invitations_admin;
    use crate::model_policy::{PolicyProfileSummary, ProfileRateTier};
    use crate::registration::InvitationSummary;

    #[test]
    fn invitation_page_escapes_addresses_and_never_renders_digest() {
        let invitation = InvitationSummary {
            id: "0123456789abcdef0123456789abcdef".to_owned(),
            address: "<operator@example.test>".to_owned(),
            invited_by: "admin".to_owned(),
            created_at: "now".to_owned(),
            expires_at: "later".to_owned(),
            state: "outstanding".to_owned(),
        };
        let profile = PolicyProfileSummary {
            id: "default".to_owned(),
            name: "Default".to_owned(),
            default_effect: "deny".to_owned(),
            preferred_model_id: None,
            rate_tier: ProfileRateTier::default(),
            version: 1,
            assigned_users: 0,
            model_rules: 0,
            is_default_member_profile: true,
        };
        let html = render_invitations_admin(&[invitation], &[profile], "csrf");
        assert!(html.contains("&lt;operator@example.test&gt;"));
        assert!(!html.contains("<operator@example.test>"));
        assert!(!html.contains("digest"));
        assert!(html.contains("Revoke"));
    }
}
