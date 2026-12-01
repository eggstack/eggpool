use super::*;

pub(in crate::server::dashboard) fn render_billing_admin(
    revision: i64,
    tariffs: &[crate::billing::tariff::TariffPrice],
    settlements: &[crate::billing::delivery::SettlementAdminRow],
    counts: (i64, i64, i64),
    unbillable: i64,
    csrf: &str,
) -> String {
    let tariff_rows = tariffs
        .iter()
        .map(|price| {
            format!(
                r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
                html_escape(&price.provider_id), html_escape(&price.model_id),
                price.input_price, price.output_price, price.cache_read_price,
                price.cache_write_price, if price.free { "yes" } else { "no" },
            )
        })
        .collect::<String>();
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
                r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{retry}</td></tr>"#,
                html_escape(&row.settlement_id), html_escape(&row.request_id),
                html_escape(&row.user_id), row.amount_microdollars,
                if row.free { "yes" } else { "no" }, html_escape(&row.state),
                row.attempts, row.last_outcome.as_deref().map(html_escape).unwrap_or_else(|| "—".to_owned()),
            )
        })
        .collect::<String>();
    format!(
        r#"<section class="panel"><h1>Billing</h1><p>Active tariff revision: <strong>{revision}</strong></p>
        <ul><li>Pending deliveries: {}</li><li>Delivered: {}</li><li>Failed: {}</li><li>Unbillable completed logical requests in the last seven days: {unbillable}</li></ul>
        <h2>Current tariff</h2><div class="table-scroll"><table class="data"><thead><tr><th>Provider</th><th>Model</th><th>Input</th><th>Output</th><th>Cache read</th><th>Cache write</th><th>Free</th></tr></thead><tbody>{tariff_rows}</tbody></table></div>
        <h2>Set tariff path</h2><form method="post" action="/admin/billing/tariff"><input type="hidden" name="csrf" value="{}">
        <p><label>Provider <input name="provider_id" required maxlength="2048"></label> <label>Model <input name="model_id" required maxlength="2048"></label></p>
        <p><label>Input price <input type="number" min="0" name="input_price" required></label> <label>Output price <input type="number" min="0" name="output_price" required></label> <label>Cache-read price <input type="number" min="0" name="cache_read_price" required></label> <label>Cache-write price <input type="number" min="0" name="cache_write_price" required></label> <label><input type="checkbox" name="free"> Free</label></p><button type="submit">Create tariff revision</button></form>
        <h2>Recent settlements</h2><div class="table-scroll"><table class="data"><thead><tr><th>Settlement</th><th>Request</th><th>User</th><th>Microdollars</th><th>Free</th><th>State</th><th>Attempts</th><th>Last outcome</th><th>Action</th></tr></thead><tbody>{settlement_rows}</tbody></table></div></section>"#,
        counts.0,
        counts.1,
        counts.2,
        html_escape(csrf),
    )
}
