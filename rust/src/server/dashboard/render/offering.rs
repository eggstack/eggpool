use super::*;

/// One servable model as the offering editor shows it.
pub(in crate::server::dashboard) struct OfferingModel {
    /// The model's catalog identifier.
    pub model_id: String,
    /// The catalog's display name, when the catalog carries one.
    pub display_name: String,
    /// True when the operator already declared this model.
    pub declared: bool,
    /// True when the declared model is currently servable, so it is published.
    pub published: bool,
}

/// The console's view of the declared public model offering.
///
/// The page states the rule the offering follows: publication is a
/// description of what the instance offers, and it grants no access. It
/// shows the declaration in the operator's order, names each declared model
/// the instance cannot currently serve, and offers the bounded bootstrap.
pub(in crate::server::dashboard) fn render_offering_admin(
    declared: &[String],
    models: &[OfferingModel],
    disagreements: &[String],
    servable_total: usize,
    csrf: &str,
) -> String {
    let published_count = models.iter().filter(|model| model.published).count();
    let withheld = declared.len().saturating_sub(published_count);
    let truncation = if servable_total > models.len() {
        format!(
            "This instance serves {total} models; the list below names the first {shown}.",
            total = servable_total,
            shown = models.len(),
        )
    } else {
        String::new()
    };

    let mut rows = String::new();
    for (index, model_id) in declared.iter().enumerate() {
        let published = models
            .iter()
            .any(|model| model.model_id == *model_id && model.published);
        let state = if published { "Published" } else { "Withheld" };
        rows.push_str(&format!(
            r#"<tr><td>{index}</td><td><code>{model_id}</code></td><td>{state}</td><td><form method="post" action="/admin/site/offering"><input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="action" value="remove"><input type="hidden" name="model_id" value="{model_id}"><button type="submit">Remove</button></form></td></tr>"#,
            index = index + 1,
            model_id = html_escape(model_id),
            state = state,
            csrf = html_escape(csrf),
        ));
    }
    if rows.is_empty() {
        rows.push_str("<tr><td colspan=4>No model is declared yet.</td></tr>");
    }
    let declared_table = format!(
        r#"<div class="table-scroll" tabindex="0" role="region" aria-label="Declared public models">{DASHBOARD_TABLE_OPEN}<thead><tr><th>Position</th><th>Model</th><th>Public state</th><th></th></tr></thead><tbody>{rows}</tbody></table></div>"#,
        rows = rows,
    );

    let order_value = declared.join(", ");
    let order_form = format!(
        r#"<form method="post" action="/admin/site/offering"><input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="action" value="order"><label>Published order <input name="order" value="{order_value}" maxlength="4000"></label><small>The declared model identifiers, comma separated, in the order a reader should see them.</small><p><button type="submit">Save order</button></p></form>"#,
        csrf = html_escape(csrf),
        order_value = html_escape(&order_value),
    );

    let mut available = String::new();
    for model in models {
        let action = if model.declared { "remove" } else { "add" };
        let label = if model.declared { "Remove" } else { "Publish" };
        let name = if model.display_name.is_empty() {
            model.model_id.clone()
        } else {
            format!("{} ({})", model.display_name, model.model_id)
        };
        available.push_str(&format!(
            r#"<tr><td><code>{model_id}</code></td><td>{name}</td><td>{state}</td><td><form method="post" action="/admin/site/offering"><input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="action" value="{action}"><input type="hidden" name="model_id" value="{model_id}"><button type="submit">{label}</button></form></td></tr>"#,
            model_id = html_escape(&model.model_id),
            name = html_escape(&name),
            state = if model.declared {
                "Declared"
            } else {
                "Not declared"
            },
            csrf = html_escape(csrf),
            action = action,
            label = label,
        ));
    }
    if available.is_empty() {
        available.push_str("<tr><td colspan=4>This instance currently serves no model.</td></tr>");
    }
    let available_table = format!(
        r#"<div class="table-scroll" tabindex="0" role="region" aria-label="Servable models">{DASHBOARD_TABLE_OPEN}<thead><tr><th>Model</th><th>Name</th><th>Offering</th><th></th></tr></thead><tbody>{available}</tbody></table></div>"#,
        available = available,
    );

    let disagreement_list = if disagreements.is_empty() {
        "Every declared model can currently be served.".to_owned()
    } else {
        let mut list = String::new();
        for model_id in disagreements {
            list.push_str(&format!("<li><code>{}</code></li>", html_escape(model_id)));
        }
        format!("<ul>{list}</ul>")
    };

    let counts = format!(
        "{} declared, {} published, {} withheld.",
        declared.len(),
        published_count,
        withheld
    );

    format!(
        r#"<section class="panel"><h1>Public model offering</h1><p>Publishing a model here describes it on the public site, at <code>/site/models</code> and at a page of its own. Publication grants no access: a published model is callable only by the users already entitled to call it, and a model you do not publish stays callable.</p><p>The public directory lists the declared models this instance can currently serve, in the order below. A declared model that cannot currently be served is withheld from the public pages and named in the disagreement list.</p><p>The declaration is bounded at {limit} models. An empty declaration publishes nothing.</p></section><section class="panel"><h2>Declared models</h2><p>{counts}</p>{declared_table}{order_form}</section><section class="panel"><h2>Models this instance can serve</h2><p>{truncation}</p>{available_table}<form method="post" action="/admin/site/offering"><input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="action" value="bootstrap"><p><button type="submit">Publish every currently served model</button></p></form></section><section class="panel"><h2>Declared but not currently served</h2>{disagreements}</section>"#,
        limit = crate::public_offering::PUBLIC_OFFERING_MODEL_LIMIT,
        declared_table = declared_table,
        order_form = order_form,
        available_table = available_table,
        counts = counts,
        truncation = truncation,
        csrf = html_escape(csrf),
        disagreements = disagreement_list,
    )
}
