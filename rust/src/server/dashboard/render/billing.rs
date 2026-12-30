use super::*;

/// Render one microdollar amount as dollars for a human.
///
/// Integer arithmetic only: a balance is never a float, on this path or any
/// other. The sign is rendered as part of the currency so a negative
/// adjustment cannot be misread as a positive amount.
fn money(microdollars: i64) -> String {
    let negative = microdollars < 0;
    let magnitude = microdollars.unsigned_abs();
    let dollars = magnitude / 1_000_000;
    let cents = (magnitude % 1_000_000) / 10_000;
    let unit = if negative { "-$" } else { "$" };
    format!("{unit}{dollars}.{cents:02}")
}

/// Render one microdollar amount with its fractional precision intact.
///
/// Tariff and settlement amounts can be smaller than one cent, so this keeps
/// at least two and at most six decimal places and trims only trailing zeros.
/// Integer arithmetic only: a money value is never a float.
pub(in crate::server::dashboard) fn precise_money(microdollars: i64) -> String {
    let negative = microdollars < 0;
    let magnitude = microdollars.unsigned_abs();
    let dollars = magnitude / 1_000_000;
    let fraction = magnitude % 1_000_000;
    let fractional = format!("{fraction:06}");
    let trimmed = fractional.trim_end_matches('0');
    let digits = if trimmed.is_empty() {
        "00".to_owned()
    } else if trimmed.len() == 1 {
        format!("{trimmed}0")
    } else {
        trimmed.to_owned()
    };
    let unit = if negative { "-$" } else { "$" };
    format!("{unit}{dollars}.{digits}")
}

/// A body row that says the table has no row to show.
///
/// An empty `<tbody>` beneath a header reads as a rendering fault rather
/// than an answer, so every table that can be empty states its emptiness in
/// one cell that spans the table's columns.
fn empty_row(colspan: usize, message: &str) -> String {
    format!(
        r#"<tr><td class="empty-row" colspan="{colspan}">{message}</td></tr>"#,
        message = html_escape(message)
    )
}

/// The payment boundary as the operator sees it.
///
/// Presence, hosts, and bounds only. No credential is representable here, and
/// a host carries neither a path, a query, nor a userinfo component, exactly
/// as the settlement line in `check-config` reports.
#[derive(Debug, Clone, Default)]
pub(in crate::server::dashboard) struct PaymentsAdminFacts {
    pub(in crate::server::dashboard) configured: bool,
    pub(in crate::server::dashboard) checkout: bool,
    pub(in crate::server::dashboard) grants: bool,
    pub(in crate::server::dashboard) topup: bool,
    pub(in crate::server::dashboard) default_amount_microdollars: i64,
    pub(in crate::server::dashboard) max_amount_microdollars: i64,
    pub(in crate::server::dashboard) auto_topup_threshold_microdollars: i64,
    pub(in crate::server::dashboard) checkout_host: String,
    pub(in crate::server::dashboard) topup_host: String,
}

pub(in crate::server::dashboard) struct BillingAdminInputs<'a> {
    pub(in crate::server::dashboard) revision: i64,
    pub(in crate::server::dashboard) tariffs: &'a [crate::billing::tariff::TariffListingEntry],
    pub(in crate::server::dashboard) settlements:
        &'a [crate::billing::delivery::SettlementAdminRow],
    pub(in crate::server::dashboard) summary:
        Option<&'a crate::billing::summary::BillingSummaryRead>,
    pub(in crate::server::dashboard) balances: &'a [crate::billing::ledger::AccountBalanceRow],
    pub(in crate::server::dashboard) topups: &'a [crate::billing::payments::TopupAdminRow],
    pub(in crate::server::dashboard) accounting_enabled: bool,
    pub(in crate::server::dashboard) payments: &'a PaymentsAdminFacts,
    pub(in crate::server::dashboard) csrf: &'a str,
}

fn render_tariff_rows(tariffs: &[crate::billing::tariff::TariffListingEntry]) -> String {
    tariffs
        .iter()
        .map(|price| {
            let status = match price.status {
                crate::billing::tariff::TariffPriceStatus::Priced => "priced",
                crate::billing::tariff::TariffPriceStatus::Free => "free",
                crate::billing::tariff::TariffPriceStatus::Unpriced => "unpriced",
            };
            let amount = |value: Option<i64>| {
                value.map_or_else(
                    || "—".to_owned(),
                    |value| {
                        format!(
                            r#"<span title="{value} microdollars per million tokens">{}</span>"#,
                            precise_money(value)
                        )
                    },
                )
            };
            format!(
                r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
                html_escape(&price.provider_id), html_escape(&price.model_id),
                amount(price.input_price), amount(price.output_price),
                amount(price.cache_read_price), amount(price.cache_write_price), status,
            )
        })
        .collect()
}

fn render_diagnostic_facts(
    summary: Option<&crate::billing::summary::BillingSummaryRead>,
) -> (String, String) {
    let Some(summary) = summary else {
        return (
            "<p role=\"alert\">Billing diagnostic summary is unavailable; delivery and reconciliation counts are unknown, not zero.</p>".to_owned(),
            "<p>Reconciliation findings are unknown because the diagnostic summary is not available.</p>".to_owned(),
        );
    };
    let mut notice = String::new();
    if let Some(refresh) = summary.refresh.as_ref() {
        notice.push_str(&format!(
            "<p role=\"status\">Billing diagnostic summary refresh is in progress ({} of {} scans complete); counts remain unknown until the refresh completes.</p>",
            refresh.completed_scans,
            crate::billing::summary::DIAGNOSTIC_SCAN_COUNT,
        ));
        if refresh.stale {
            notice.push_str(&format!(
                "<p role=\"alert\">Refresh progress has not advanced since {}; the next leader may abandon it.</p>",
                html_escape(&refresh.updated_at),
            ));
        }
    }
    let Some(snapshot) = summary.snapshot.as_ref() else {
        let state = if summary.refresh.is_some() {
            "in progress"
        } else {
            "not yet computed"
        };
        notice.push_str(&format!(
            "<p>Billing diagnostic summary is {state}; delivery and unbillable counts are unknown, not zero.</p>"
        ));
        return (
            notice,
            "<p>Reconciliation findings are unknown because no complete diagnostic snapshot exists.</p>".to_owned(),
        );
    };
    if !snapshot.fresh {
        notice.push_str(&format!(
            "<p role=\"alert\">Billing diagnostic snapshot is stale (completed at {}); delivery and unbillable counts are the last complete snapshot, not current zeros.</p>",
            html_escape(&snapshot.completed_at),
        ));
    } else {
        notice.push_str(&format!(
            "<p>Billing diagnostic snapshot completed at {} (fresh).</p>",
            html_escape(&snapshot.completed_at),
        ));
    }
    notice.push_str(&format!(
        "<ul><li>Pending deliveries: {}</li><li>Delivered: {}</li><li>Failed: {}</li><li>Unbillable completed logical requests in the last seven days: {}</li><li>Reconciled buckets checked: {}</li></ul>",
        snapshot.pending_count,
        snapshot.delivered_count,
        snapshot.failed_count,
        snapshot.unbillable_count,
        snapshot.reconciled_bucket_count,
    ));
    let reconciliation = if snapshot.mismatch_count == 0 {
        "<p>Every cached bucket equals the sum of its postings.</p>".to_owned()
    } else {
        let mut note = format!(
            "<p role=\"alert\">{} bucket(s) diverged with net delta {}; this view reports the difference and repairs nothing. The cache is derived, so investigate the posting path rather than editing a balance.</p>",
            snapshot.mismatch_count,
            money(snapshot.mismatch_delta_microdollars),
        );
        if snapshot.findings_truncated {
            note.push_str(&format!(
                "<p>Findings are truncated: showing {} of {} mismatched bucket(s).</p>",
                summary.findings.len(),
                snapshot.mismatch_count,
            ));
        }
        let rows = summary
            .findings
            .iter()
            .map(|row| {
                format!(
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                    html_escape(&row.account_id),
                    html_escape(&row.bucket),
                    money(row.cached_microdollars),
                    money(row.posted_microdollars),
                    money(row.delta_microdollars),
                )
            })
            .collect::<String>();
        note.push_str(&format!(
            "<div class=\"table-scroll\">{DASHBOARD_TABLE_OPEN}<thead><tr><th>Account</th><th>Bucket</th><th>Cached</th><th>Posted</th><th>Delta</th></tr></thead><tbody>{rows}</tbody></table></div>"
        ));
        note
    };
    (notice, reconciliation)
}

pub(in crate::server::dashboard) fn render_billing_admin(inputs: BillingAdminInputs<'_>) -> String {
    let BillingAdminInputs {
        revision,
        tariffs,
        settlements,
        summary,
        balances,
        topups,
        accounting_enabled,
        payments,
        csrf,
    } = inputs;
    let tariff_rows = render_tariff_rows(tariffs);
    let tariff_rows = if tariff_rows.is_empty() {
        empty_row(7, "No tariff revision is recorded yet.")
    } else {
        tariff_rows
    };
    let settlement_rows = settlements
        .iter()
        .map(|row| {
            let retry = if row.state == "failed" {
                format!(
                    r#"<form method="post" action="/admin/billing/settlements/{}/retry"><input type="hidden" name="csrf" value="{}"><button type="submit">Retry</button></form>"#,
                    html_escape(&row.settlement_id), html_escape(csrf),
                )
            } else {
                String::new()
            };
            format!(
                r#"<tr><td>{}</td><td>{}</td><td>{}</td><td title="{} microdollars">{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{retry}</td></tr>"#,
                html_escape(&row.settlement_id), html_escape(&row.request_id),
                html_escape(&row.user_id), row.amount_microdollars,
                precise_money(row.amount_microdollars),
                if row.free { "yes" } else { "no" }, html_escape(&row.state),
                row.attempts, row.last_outcome.as_deref().map(html_escape).unwrap_or_else(|| "—".to_owned()),
            )
        })
        .collect::<String>();
    let settlement_rows = if settlement_rows.is_empty() {
        empty_row(9, "No settlement is recorded yet.")
    } else {
        settlement_rows
    };
    let balance_rows = balances
        .iter()
        .map(|row| {
            format!(
                r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
                html_escape(&row.username), html_escape(&row.account_id),
                money(row.plan_microdollars), money(row.prepaid_microdollars),
                row.period_end.as_deref().map(html_escape).unwrap_or_else(|| "no open period".to_owned()),
                if row.overflow_enabled { "on" } else { "off" },
                if row.cache_matches_postings { "matches postings" } else { "DRIFTED" },
            )
        })
        .collect::<String>();
    let balance_rows = if balance_rows.is_empty() {
        empty_row(7, "No member balance is recorded yet.")
    } else {
        balance_rows
    };
    let (diagnostic_summary, reconciliation_note) = render_diagnostic_facts(summary);
    let topup_rows = topups
        .iter()
        .map(|row| {
            let action = format!(
                r#"<form method="post" action="/admin/billing/topup/reenable"><input type="hidden" name="csrf" value="{}"><input type="hidden" name="account_id" value="{}"><button type="submit">Re-enable</button></form>"#,
                html_escape(csrf), html_escape(&row.account_id),
            );
            format!(
                r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{action}</td></tr>"#,
                html_escape(&row.topup_request_id), html_escape(&row.account_id),
                money(row.amount_microdollars), html_escape(&row.state), row.attempts,
                row.last_outcome.as_deref().map(html_escape).unwrap_or_else(|| "—".to_owned()),
            )
        })
        .collect::<String>();
    let topup_rows = if topup_rows.is_empty() {
        empty_row(7, "No top-up request is recorded yet.")
    } else {
        topup_rows
    };
    let payments_summary = if payments.configured {
        format!(
            "<ul><li>Checkout: {} (host {})</li><li>Credit confirmations: {}</li><li>Automatic top-up delivery: {} (host {})</li><li>Default amount: {}</li><li>Ceiling: {}</li></ul>",
            if payments.checkout {
                "mounted"
            } else {
                "not configured"
            },
            html_escape(&payments.checkout_host),
            if payments.grants {
                "route mounted"
            } else {
                "route not mounted"
            },
            if payments.topup {
                "configured"
            } else {
                "not configured"
            },
            html_escape(&payments.topup_host),
            money(payments.default_amount_microdollars),
            money(payments.max_amount_microdollars),
        )
    } else {
        "<p>No payment boundary is configured on this instance: membership of the member money surfaces is closed and no credit route is mounted.</p>".to_owned()
    };
    let accounting_note = if accounting_enabled {
        "<p>Prepaid accounting is <strong>enabled</strong>: admission reads these buckets and a request neither bucket can fund is refused.</p>"
    } else {
        "<p>Prepaid accounting is <strong>disabled</strong>: the ledger records operator actions but no balance funds admission.</p>"
    };
    format!(
        r#"<section class="panel"><h1>Billing</h1><p>Active tariff revision: <strong>{revision}</strong></p>
        <h2>Billing diagnostics</h2>{diagnostic_summary}
        <h2>Prepaid accounting</h2>{accounting_note}</section>
        <section class="panel"><h2>Balances</h2><div class="table-scroll">{DASHBOARD_TABLE_OPEN}<thead><tr><th>Member</th><th>Account</th><th>Plan allowance</th><th>Prepaid</th><th>Period ends (UTC)</th><th>Overflow</th><th>Cache</th></tr></thead><tbody>{balance_rows}</tbody></table></div>
        <h2>Reconciliation</h2>{reconciliation_note}</section>
        <section class="panel"><h2>Grant a plan allowance</h2><p>The amount comes from the plan's stored allowance, not from this form. Configure the allowance or multiplier on <a href="/admin/plans">Plans</a>; a plan with no resolvable allowance cannot open a period.</p><form method="post" action="/admin/billing/grant"><input type="hidden" name="csrf" value="{}"><div class="form-stack"><div class="form-field"><label>Account ID <input name="account_id" required maxlength="128"></label></div><div class="form-field"><label>Plan ID <input name="plan_id" required maxlength="128"></label></div><div class="form-field"><label>Period start (UTC) <input name="period_start" required maxlength="32" placeholder="YYYY-MM-DD HH:MM:SS"></label></div><div class="form-field"><label>Period end (UTC) <input name="period_end" required maxlength="32" placeholder="YYYY-MM-DD HH:MM:SS"></label></div></div><button type="submit">Open the period and post the grant</button></form></section>
        <section class="panel"><h2>Adjust a bucket</h2><form method="post" action="/admin/billing/adjustment"><input type="hidden" name="csrf" value="{}"><div class="form-stack"><div class="form-field"><label>Account ID <input name="account_id" required maxlength="128"></label></div><div class="form-field"><label>Bucket <select name="bucket"><option value="prepaid">Prepaid</option><option value="plan_allowance">Plan allowance</option></select></label></div><div class="form-field"><label>Amount (whole dollars, negative to debit) <input name="amount_dollars" type="number" step="1" required></label></div><div class="form-field"><label>Reason <input name="reason" maxlength="128"></label></div></div><button type="submit">Post adjustment</button></form></section>
        <section class="panel"><h2>Payment boundary</h2>{payments_summary}
        <h2>Pending and failed top-ups</h2><div class="table-scroll">{DASHBOARD_TABLE_OPEN}<thead><tr><th>Request</th><th>Account</th><th>Amount</th><th>State</th><th>Attempts</th><th>Last outcome</th><th>Action</th></tr></thead><tbody>{topup_rows}</tbody></table></div></section>
        <section class="panel"><h2>Current tariff</h2><p>Tariff prices are stored in integer microdollars per million tokens and shown here in dollars (1,000,000 microdollars = $1.00). Hover a price for its stored microdollar value.</p><div class="table-scroll">{DASHBOARD_TABLE_OPEN}<thead><tr><th>Provider</th><th>Model</th><th>Input ($/1M tokens)</th><th>Output ($/1M tokens)</th><th>Cache read ($/1M tokens)</th><th>Cache write ($/1M tokens)</th><th>Status</th></tr></thead><tbody>{tariff_rows}</tbody></table></div>
        <h2>Set tariff path</h2><p>Enter prices in integer microdollars per million tokens; 1,000,000 microdollars is $1.00, so $3.00 per million tokens is 3000000. A catalogued path without a complete tariff is unpriced, not free. Mark a path free only with a complete zero-price row.</p><form method="post" action="/admin/billing/tariff"><input type="hidden" name="csrf" value="{}">
        <div class="form-stack"><div class="form-field"><label>Provider <input name="provider_id" required maxlength="2048"></label></div><div class="form-field"><label>Model <input name="model_id" required maxlength="2048"></label></div><div class="form-field"><label>Input price (microdollars per 1M tokens) <input type="number" min="0" name="input_price" required></label></div><div class="form-field"><label>Output price (microdollars per 1M tokens) <input type="number" min="0" name="output_price" required></label></div><div class="form-field"><label>Cache-read price (microdollars per 1M tokens) <input type="number" min="0" name="cache_read_price" required></label></div><div class="form-field"><label>Cache-write price (microdollars per 1M tokens) <input type="number" min="0" name="cache_write_price" required></label></div></div><p><label><input type="checkbox" name="free"> Free</label></p><button type="submit">Create tariff revision</button></form></section>
        <section class="panel"><h2>Recent settlements</h2><p>Amounts are shown in dollars with microdollar precision; hover a value for its stored integer microdollars.</p><div class="table-scroll">{DASHBOARD_TABLE_OPEN}<thead><tr><th>Settlement</th><th>Request</th><th>User</th><th>Amount ($)</th><th>Free</th><th>State</th><th>Attempts</th><th>Last outcome</th><th>Action</th></tr></thead><tbody>{settlement_rows}</tbody></table></div></section>"#,
        html_escape(csrf),
        html_escape(csrf),
        html_escape(csrf),
    )
}
/// One member's own money surface.
pub(in crate::server::dashboard) struct MemberBillingInputs<'a> {
    pub(in crate::server::dashboard) balance: &'a crate::billing::ledger::MemberBalance,
    pub(in crate::server::dashboard) preference: &'a crate::billing::ledger::SpendPreferenceState,
    pub(in crate::server::dashboard) consent_current: bool,
    pub(in crate::server::dashboard) history: &'a [crate::billing::ledger::PostingRow],
    pub(in crate::server::dashboard) plans: &'a [crate::commercial_plan::CommercialPlan],
    pub(in crate::server::dashboard) payments: &'a PaymentsAdminFacts,
    pub(in crate::server::dashboard) csrf: &'a str,
}

/// The vocabulary a member's money section speaks.
///
/// The console and the public product state the same facts and post to the
/// same member paths; only the wrapper differs. One set of facts and one set
/// of terms, so the two surfaces cannot drift apart.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::server::dashboard) enum MemberVocabulary {
    /// The operator console.
    Console,
    /// The public product.
    Public,
}

/// One section, in the vocabulary the surface speaks.
fn section(vocabulary: MemberVocabulary, title: &str, public_note: &str, body: &str) -> String {
    match vocabulary {
        MemberVocabulary::Console => {
            format!("<section><h2>{}</h2>{body}</section>", html_escape(title))
        }
        MemberVocabulary::Public => {
            crate::server::member_surface::section(title, public_note, body)
        }
    }
}

/// Render the member balance, the overflow control, the purchase actions, the
/// automatic top-up settings, the consent control, and the posting history.
///
/// Every action posts to a member path and carries the session CSRF token. The
/// account is never a form field: the handler reads it from the session, so a
/// crafted body cannot act on another member's ledger.
pub(in crate::server::dashboard) fn render_member_billing(
    inputs: MemberBillingInputs<'_>,
    vocabulary: MemberVocabulary,
) -> String {
    let MemberBillingInputs {
        balance,
        preference,
        consent_current,
        history,
        plans,
        payments,
        csrf,
    } = inputs;
    let history_rows = history
        .iter()
        .map(|row| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                html_escape(match row.bucket.as_str() {
                    "plan_allowance" => "Plan allowance",
                    "prepaid" => "Prepaid",
                    other => other,
                }),
                html_escape(&row.kind),
                money(row.amount_microdollars),
                html_escape(&row.created_at),
            )
        })
        .collect::<String>();
    let history_table = if history.is_empty() {
        "<p role=\"status\">No postings yet.</p>".to_owned()
    } else {
        match vocabulary {
            MemberVocabulary::Console => {
                format!(
                    "<div class=\"table-scroll\">{DASHBOARD_TABLE_OPEN}<thead><tr><th>Bucket</th><th>Kind</th><th>Amount</th><th>UTC time</th></tr></thead><tbody>{history_rows}</tbody></table></div>"
                )
            }
            MemberVocabulary::Public => crate::server::member_surface::table(
                "Posting history",
                &["Bucket", "Kind", "Amount", "UTC time"],
                &history_rows,
            ),
        }
    };
    let period_end = balance
        .period_end
        .as_deref()
        .map(html_escape)
        .unwrap_or_else(|| "no open period".to_owned());
    let checkout_note = if payments.checkout {
        String::new()
    } else {
        "<p role=\"status\">Top-ups are not available on this instance.</p>".to_owned()
    };
    let priced = plans
        .iter()
        .filter(|plan| plan.price_microdollars > 0)
        .map(|plan| {
            format!(
                "<option value=\"{}\">{} — {}</option>",
                html_escape(&plan.id),
                html_escape(&plan.name),
                money(plan.price_microdollars),
            )
        })
        .collect::<String>();
    let plan_form = if payments.checkout && !priced.is_empty() {
        format!(
            "<form class=\"site-form\" method=\"post\" action=\"/account/billing/plan\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><label>Plan <select name=\"plan_id\">{priced}</select></label> <button type=\"submit\">Continue to payment</button></form>",
            html_escape(csrf),
        )
    } else {
        String::new()
    };
    let topup_form = if payments.checkout {
        format!(
            "<form class=\"site-form\" method=\"post\" action=\"/account/billing/topup\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><label>Amount (whole dollars) <input name=\"amount_dollars\" type=\"number\" min=\"1\" max=\"{}\" step=\"1\" value=\"{}\" required></label> <button type=\"submit\">Continue to payment</button></form>",
            html_escape(csrf),
            payments.max_amount_microdollars / 1_000_000,
            payments.default_amount_microdollars / 1_000_000,
        )
    } else {
        String::new()
    };
    let auto_amount = balance
        .auto_topup_amount_microdollars
        .unwrap_or(payments.default_amount_microdollars)
        / 1_000_000;
    let auto_threshold = balance
        .auto_topup_threshold_microdollars
        .unwrap_or(payments.auto_topup_threshold_microdollars)
        / 1_000_000;
    let auto_checked = if balance.auto_topup_enabled {
        " checked"
    } else {
        ""
    };
    let auto_disabled = if consent_current { "" } else { " disabled" };
    let auto_form = if payments.configured {
        format!(
            "<form class=\"site-form\" method=\"post\" action=\"/account/billing/auto-topup\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\"><p><label><input type=\"checkbox\" name=\"enabled\"{auto_checked}{auto_disabled}> Top up automatically when my prepaid balance falls below the threshold</label></p><p><label>Top-up amount (whole dollars) <input name=\"amount_dollars\" type=\"number\" min=\"1\" max=\"{max}\" step=\"1\" value=\"{auto_amount}\"></label> <label>Threshold (whole dollars) <input name=\"threshold_dollars\" type=\"number\" min=\"0\" max=\"{max}\" step=\"1\" value=\"{auto_threshold}\"></label></p><button type=\"submit\">Save automatic top-up</button></form>",
            csrf = html_escape(csrf),
            max = payments.max_amount_microdollars / 1_000_000,
        )
    } else {
        String::new()
    };
    let consent_section = if consent_current {
        format!(
            "<p>You accepted terms version <strong>{}</strong>. A new version needs fresh acceptance before the next automatic top-up.</p>",
            html_escape(crate::billing::payments::TERMS_VERSION),
        )
    } else {
        format!(
            "<p>Automatic top-up is a charge you authorize in advance: it runs without further action from you when your prepaid balance falls below your threshold, for the amount you set, through the operator's payment service. EggPool stores no card or payment instrument. Accept terms version <strong>{}</strong> to enable it, and clear the checkbox above at any time to stop it.</p><form class=\"site-form\" method=\"post\" action=\"/account/billing/consent\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><label><input type=\"checkbox\" name=\"accepted\" required> I accept these terms</label> <button type=\"submit\">Record acceptance</button></form>",
            html_escape(crate::billing::payments::TERMS_VERSION),
            html_escape(csrf),
        )
    };
    let selected_auto = if preference.preference == crate::billing::ledger::SpendPreference::Auto {
        " selected"
    } else {
        ""
    };
    let selected_plan_only =
        if preference.preference == crate::billing::ledger::SpendPreference::PlanOnly {
            " selected"
        } else {
            ""
        };
    let selected_prepaid_first =
        if preference.preference == crate::billing::ledger::SpendPreference::PrepaidFirst {
            " selected"
        } else {
            ""
        };
    let effective_order_label = match (preference.preference, preference.effective_order) {
        (crate::billing::ledger::SpendPreference::PlanOnly, _) => "Plan allowance only",
        (_, crate::billing::ledger::SpendOrder::PrepaidFirst) => "Prepaid first",
        (crate::billing::ledger::SpendPreference::PrepaidFirst, _) => {
            "Plan allowance first (burst ended)"
        }
        _ => "Plan allowance first",
    };
    let expiry_note = match (preference.preference, preference.until.as_deref()) {
        (crate::billing::ledger::SpendPreference::PrepaidFirst, Some(until))
            if preference.effective_order == crate::billing::ledger::SpendOrder::PrepaidFirst =>
        {
            format!(
                "<p>Prepaid-first is active until {}.</p>",
                html_escape(until)
            )
        }
        (crate::billing::ledger::SpendPreference::PrepaidFirst, Some(until)) => {
            format!(
                "<p>The prepaid-first burst ended at {}; the default order is active again.</p>",
                html_escape(until)
            )
        }
        (crate::billing::ledger::SpendPreference::PrepaidFirst, None) => {
            "<p>Prepaid-first remains active until you change this preference.</p>".to_owned()
        }
        _ => String::new(),
    };
    let spend_form = format!(
        r#"<p>Effective spending order: <strong>{effective_order_label}</strong></p>{expiry_note}<form class="site-form" method="post" action="/account/billing/spend-order"><input type="hidden" name="csrf" value="{csrf}"><label>Spending preference <select name="preference"><option value="auto"{selected_auto}>Automatic (plan first)</option><option value="plan_only"{selected_plan_only}>Plan only (never spend prepaid on a plan)</option><option value="prepaid_first"{selected_prepaid_first}>Prepaid first</option></select></label> <label>Prepaid-first duration <select name="minutes"><option value="">No expiry (until I change it)</option><option value="5">5 minutes</option><option value="15">15 minutes</option><option value="30">30 minutes</option><option value="60">60 minutes</option><option value="custom">Custom</option></select></label> <label>Custom duration in minutes <input name="custom_minutes" type="number" min="1" max="1440" step="1"></label><p><strong>Price warning:</strong> Prepaid is charged at the API price, while plan allowance is a discounted grant. The same work may therefore cost more. Prepaid-first leaves unused plan allowance untouched; a free model consumes neither source.</p><label><input type="checkbox" name="acknowledged"> I understand and acknowledge the prepaid price difference.</label> <button type="submit">Save spending preference</button></form>"#,
        effective_order_label = effective_order_label,
        expiry_note = expiry_note,
        csrf = html_escape(csrf),
        selected_auto = selected_auto,
        selected_plan_only = selected_plan_only,
        selected_prepaid_first = selected_prepaid_first,
    );
    let overflow_checked = if balance.overflow_enabled {
        " checked"
    } else {
        ""
    };
    let overflow_form = format!(
        r#"<form class="site-form" method="post" action="/account/billing/overflow"><input type="hidden" name="csrf" value="{csrf}"><p><label><input type="checkbox" name="enabled"{overflow_checked}> Overflow: use prepaid balance when the plan allowance cannot cover a request</label></p><p>When unchecked, requests are limited to the plan allowance and the prepaid balance is not used.</p><button type="submit">Save overflow</button></form>"#,
        csrf = html_escape(csrf),
        overflow_checked = overflow_checked,
    );
    let balance_body = format!(
        "<ul class=\"site-list\"><li>Plan allowance: <strong>{plan}</strong></li><li>Prepaid balance: <strong>{prepaid}</strong></li><li>Current plan period ends (UTC): {period_end}</li></ul>{overflow_form}{spend_form}",
        plan = money(balance.plan_microdollars),
        prepaid = money(balance.prepaid_microdollars),
        period_end = period_end,
        overflow_form = overflow_form,
        spend_form = spend_form,
    );
    let funds_body = format!(
        "{checkout_note}{topup_form}{plan_form}<p>Your balance rises only after the operator's payment service confirms the payment. Returning to this page is not a confirmation.</p>",
        checkout_note = checkout_note,
        topup_form = topup_form,
        plan_form = plan_form,
    );
    let automatic_body = format!(
        "{auto_form}{consent_section}",
        auto_form = auto_form,
        consent_section = consent_section,
    );
    format!(
        "{balance}{funds}{automatic}{history}",
        balance = section(
            vocabulary,
            "Balance",
            "What your own balance holds, and the order your requests spend it in.",
            &balance_body,
        ),
        funds = section(
            vocabulary,
            "Add funds",
            "Top up your prepaid balance or start a plan.",
            &funds_body,
        ),
        automatic = section(
            vocabulary,
            "Automatic top-up",
            "Charge your prepaid balance automatically when it falls below your threshold.",
            &automatic_body,
        ),
        history = section(
            vocabulary,
            "Posting history",
            "What has been charged to your own balance.",
            &history_table,
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::billing::ledger::{SpendOrder, SpendPreference, SpendPreferenceState};

    fn render(preference: SpendPreferenceState) -> String {
        let balance = crate::billing::ledger::MemberBalance {
            account_id: "member-1".to_owned(),
            plan_microdollars: 10_000_000,
            prepaid_microdollars: 5_000_000,
            period_end: None,
            overflow_enabled: true,
            auto_topup_enabled: false,
            auto_topup_amount_microdollars: None,
            auto_topup_threshold_microdollars: None,
        };
        let payments = PaymentsAdminFacts::default();
        render_member_billing(
            MemberBillingInputs {
                balance: &balance,
                preference: &preference,
                consent_current: false,
                history: &[],
                plans: &[],
                payments: &payments,
                csrf: "csrf<&",
            },
            MemberVocabulary::Console,
        )
    }

    #[test]
    fn member_billing_renders_the_spend_preference_form_and_price_warning() {
        let html = render(SpendPreferenceState {
            preference: SpendPreference::Auto,
            until: None,
            acknowledged_at: None,
            effective_order: SpendOrder::PlanFirst,
        });
        assert!(html.contains(r#"action="/account/billing/spend-order""#));
        assert!(html.contains(r#"value="auto" selected"#));
        assert!(html.contains(r#"value="plan_only""#));
        assert!(html.contains(r#"value="prepaid_first""#));
        assert!(html.contains("csrf&lt;&amp;"));
        assert!(html.contains("Prepaid is charged at the API price"));
        assert!(html.contains("same work may therefore cost more"));
        assert!(html.contains("unused plan allowance untouched"));
        assert!(html.contains("free model consumes neither source"));
        assert!(html.contains(r#"action="/account/billing/overflow""#));
        assert!(html.contains(r#"name="enabled" checked"#));
        assert!(html.contains("Current plan period ends (UTC): no open period"));
    }

    #[test]
    fn member_billing_overflow_toggle_reflects_a_disabled_balance() {
        let balance = crate::billing::ledger::MemberBalance {
            account_id: "member-1".to_owned(),
            plan_microdollars: 10_000_000,
            prepaid_microdollars: 5_000_000,
            period_end: Some("2027-01-30 00:00:00".to_owned()),
            overflow_enabled: false,
            auto_topup_enabled: false,
            auto_topup_amount_microdollars: None,
            auto_topup_threshold_microdollars: None,
        };
        let preference = SpendPreferenceState {
            preference: SpendPreference::PlanOnly,
            until: None,
            acknowledged_at: None,
            effective_order: SpendOrder::PlanFirst,
        };
        let payments = PaymentsAdminFacts::default();
        let html = render_member_billing(
            MemberBillingInputs {
                balance: &balance,
                preference: &preference,
                consent_current: false,
                history: &[],
                plans: &[],
                payments: &payments,
                csrf: "csrf",
            },
            MemberVocabulary::Public,
        );
        assert!(html.contains(r#"action="/account/billing/overflow""#));
        assert!(html.contains(r#"name="enabled">"#), "{html}");
        assert!(!html.contains(r#"name="enabled" checked"#), "{html}");
        assert!(html.contains("Current plan period ends (UTC): 2027-01-30 00:00:00"));
        assert!(
            html.contains(
                "class=\"site-form\" method=\"post\" action=\"/account/billing/overflow\""
            ),
            "{html}"
        );
    }

    #[test]
    fn an_expired_prepaid_first_burst_is_rendered_as_ended() {
        let html = render(SpendPreferenceState {
            preference: SpendPreference::PrepaidFirst,
            until: Some("2025-12-31 23:59:59".to_owned()),
            acknowledged_at: Some("2025-12-31 23:44:59".to_owned()),
            effective_order: SpendOrder::PlanFirst,
        });
        assert!(html.contains("Plan allowance first (burst ended)"));
        assert!(html.contains("The prepaid-first burst ended at 2025-12-31 23:59:59"));
        assert!(!html.contains("Prepaid-first is active until"));
    }

    #[test]
    fn an_unset_auto_topup_threshold_renders_the_configured_default() {
        let preference = SpendPreferenceState {
            preference: SpendPreference::Auto,
            until: None,
            acknowledged_at: None,
            effective_order: SpendOrder::PlanFirst,
        };
        let payments = PaymentsAdminFacts {
            configured: true,
            default_amount_microdollars: 20_000_000,
            max_amount_microdollars: 50_000_000,
            auto_topup_threshold_microdollars: 7_000_000,
            ..PaymentsAdminFacts::default()
        };
        let render_with_threshold = |threshold: Option<i64>| {
            let balance = crate::billing::ledger::MemberBalance {
                account_id: "member-1".to_owned(),
                plan_microdollars: 0,
                prepaid_microdollars: 0,
                period_end: None,
                overflow_enabled: false,
                auto_topup_enabled: false,
                auto_topup_amount_microdollars: None,
                auto_topup_threshold_microdollars: threshold,
            };
            render_member_billing(
                MemberBillingInputs {
                    balance: &balance,
                    preference: &preference,
                    consent_current: true,
                    history: &[],
                    plans: &[],
                    payments: &payments,
                    csrf: "csrf",
                },
                MemberVocabulary::Console,
            )
        };
        let inherited = render_with_threshold(None);
        assert!(
            inherited.contains(
                r#"name="threshold_dollars" type="number" min="0" max="50" step="1" value="7""#
            ),
            "{inherited}"
        );
        let stored = render_with_threshold(Some(0));
        assert!(
            stored.contains(
                r#"name="threshold_dollars" type="number" min="0" max="50" step="1" value="0""#
            ),
            "{stored}"
        );
    }

    #[test]
    fn tariff_rows_render_free_and_unpriced_as_distinct_states() {
        let rows = [
            crate::billing::tariff::TariffListingEntry {
                provider_id: "provider-a".to_owned(),
                model_id: "paid".to_owned(),
                input_price: Some(10),
                output_price: Some(20),
                cache_read_price: Some(0),
                cache_write_price: Some(0),
                status: crate::billing::tariff::TariffPriceStatus::Priced,
            },
            crate::billing::tariff::TariffListingEntry {
                provider_id: "provider-a".to_owned(),
                model_id: "free".to_owned(),
                input_price: Some(0),
                output_price: Some(0),
                cache_read_price: Some(0),
                cache_write_price: Some(0),
                status: crate::billing::tariff::TariffPriceStatus::Free,
            },
            crate::billing::tariff::TariffListingEntry {
                provider_id: "provider-b".to_owned(),
                model_id: "unpriced".to_owned(),
                input_price: None,
                output_price: None,
                cache_read_price: None,
                cache_write_price: None,
                status: crate::billing::tariff::TariffPriceStatus::Unpriced,
            },
        ];
        let rendered = super::render_tariff_rows(&rows);
        for state in ["priced", "free", "unpriced"] {
            assert!(rendered.contains(&format!("<td>{state}</td>")));
        }
        assert!(rendered.contains("<td>unpriced</td>"));
        assert!(rendered.contains("<td>—</td>"));
        assert!(
            rendered.contains("$0.00001"),
            "small tariff prices keep microdollar precision: {rendered}"
        );
        assert!(rendered.contains("$0.00"), "{rendered}");
        assert!(
            rendered.contains(r#"title="10 microdollars per million tokens""#),
            "{rendered}"
        );
    }
}
