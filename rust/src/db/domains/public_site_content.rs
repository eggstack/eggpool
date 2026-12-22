//! Typed persistence operations for public-site content and projections.
use crate::db::sql;

use crate::db::sql::OptionalExtension;

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::{Database, DatabaseError};
use crate::public_site_content::{
    MARKDOWN_PAGE_LIMIT, MarkdownPage, MarkdownPageSummary, MarkdownPageUpdate, PAGE_SLUGS,
    PageUpdate, PublicPlan, PublicPlanLimit, PublicRate, PublicSitePage, PublicSiteState,
    StateUpdate,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicSiteContentOperation {
    ReadState,
    ReadPages,
    ReadPage,
    ReadMarkdownPage,
    ReadMarkdownPageSummaries,
    ReadShell,
    WriteState,
    WritePage,
    WriteMarkdownPage,
    DeleteMarkdownPage,
    SetPlanListed,
    ListedPlans,
    PublicRates,
    PlanListingFlags,
}

impl PublicSiteContentOperation {
    pub const ALL: &'static [Self] = &[
        Self::ReadState,
        Self::ReadPages,
        Self::ReadPage,
        Self::ReadMarkdownPage,
        Self::ReadMarkdownPageSummaries,
        Self::ReadShell,
        Self::WriteState,
        Self::WritePage,
        Self::WriteMarkdownPage,
        Self::DeleteMarkdownPage,
        Self::SetPlanListed,
        Self::ListedPlans,
        Self::PublicRates,
        Self::PlanListingFlags,
    ];
}

pub const fn public_site_content_operation_spec(
    operation: PublicSiteContentOperation,
) -> OperationSpec {
    use PublicSiteContentOperation::*;
    match operation {
        ReadState
        | ReadPages
        | ReadPage
        | ReadMarkdownPage
        | ReadMarkdownPageSummaries
        | ReadShell
        | ListedPlans
        | PublicRates
        | PlanListingFlags => OperationSpec {
            name: match operation {
                ReadState => "public_site_content.read_state",
                ReadPages => "public_site_content.read_pages",
                ReadPage => "public_site_content.read_page",
                ReadMarkdownPage => "public_site_content.read_markdown_page",
                ReadMarkdownPageSummaries => "public_site_content.read_markdown_page_summaries",
                ReadShell => "public_site_content.read_shell",
                ListedPlans => "public_site_content.listed_plans",
                PublicRates => "public_site_content.public_rates",
                PlanListingFlags => "public_site_content.plan_listing_flags",
                _ => unreachable!(),
            },
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        WriteState => OperationSpec {
            name: "public_site_content.write_state",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock public_site_state.singleton",
                    "state update and audit row commit in the same transaction",
                ],
            },
        },
        WritePage => OperationSpec {
            name: "public_site_content.write_page",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock the public_site_pages.slug row",
                    "page update and audit row commit in the same transaction",
                ],
            },
        },
        WriteMarkdownPage => OperationSpec {
            name: "public_site_content.write_markdown_page",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "public_site_markdown_pages.slug primary key serializes the upsert",
                    "page upsert and audit row commit in the same transaction",
                ],
            },
        },
        DeleteMarkdownPage => OperationSpec {
            name: "public_site_content.delete_markdown_page",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock the public_site_markdown_pages.slug row",
                    "delete and conditional audit row commit in the same transaction",
                ],
            },
        },
        SetPlanListed => OperationSpec {
            name: "public_site_content.set_plan_listed",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock the commercial_plans.id row",
                    "listing update and audit row commit in the same transaction",
                ],
            },
        },
    }
}

#[derive(Debug, Clone)]
pub struct PublicSiteShellRead {
    pub state: Option<PublicSiteState>,
    pub pages: Option<Vec<PublicSitePage>>,
    pub markdown_pages: Option<Vec<MarkdownPageSummary>>,
}

pub async fn read_state(database: &Database) -> Result<PublicSiteState, DatabaseError> {
    database
        .sql_call(|connection| read_state_on_connection(connection))
        .await
}

pub async fn read_pages(database: &Database) -> Result<Vec<PublicSitePage>, DatabaseError> {
    database
        .sql_call(|connection| read_pages_on_connection(connection))
        .await
}

pub async fn read_page(
    database: &Database,
    slug: &str,
) -> Result<Option<PublicSitePage>, DatabaseError> {
    if !PAGE_SLUGS.contains(&slug) {
        return Ok(None);
    }
    let slug = slug.to_owned();
    database
        .sql_call(move |connection| {
            connection
                .query_row(
                    "SELECT slug, title, subtitle, body, enabled, updated_at, updated_by \
                     FROM public_site_pages WHERE slug = ?1",
                    [&slug],
                    public_site_page_from_row,
                )
                .optional()
        })
        .await
}

pub async fn read_markdown_page(
    database: &Database,
    slug: &str,
) -> Result<Option<MarkdownPage>, DatabaseError> {
    let slug = slug.to_owned();
    database
        .sql_call(move |connection| {
            connection
                .query_row(
                    "SELECT slug, title, summary, body, enabled, in_nav, nav_position, \
                     updated_at, updated_by FROM public_site_markdown_pages WHERE slug = ?1",
                    [&slug],
                    markdown_page_from_row,
                )
                .optional()
        })
        .await
}

pub async fn read_markdown_page_summaries(
    database: &Database,
) -> Result<Vec<MarkdownPageSummary>, DatabaseError> {
    database
        .sql_call(|connection| read_markdown_page_summaries_on_connection(connection))
        .await
}

/// Read the shell inputs in the single acquisition the public site uses.
pub async fn read_shell(database: &Database) -> Result<PublicSiteShellRead, DatabaseError> {
    let (state, pages, markdown_pages) = database
        .sql_call(|connection| {
            Ok((
                read_state_on_connection(connection).ok(),
                read_pages_on_connection(connection).ok(),
                read_markdown_page_summaries_on_connection(connection).ok(),
            ))
        })
        .await?;
    Ok(PublicSiteShellRead {
        state,
        pages,
        markdown_pages,
    })
}

fn lock_public_site_state(connection: &sql::Connection<'_>) -> sql::Result<()> {
    let query = format!(
        "SELECT singleton FROM public_site_state WHERE singleton = 1{}",
        connection.row_lock_clause()
    );
    connection.query_row(&query, sql::params![], |row| row.get::<_, i64>(0))?;
    Ok(())
}

pub async fn write_state(
    database: &Database,
    actor_id: &str,
    update: &StateUpdate,
) -> Result<(), DatabaseError> {
    let actor_id = actor_id.to_owned();
    let update = update.clone();
    database
        .sql_transaction_by_name("public_site_content.write_state", move |connection| {
            lock_public_site_state(connection)?;
            connection.execute(
                "UPDATE public_site_state SET stats_enabled = ?1, currency_label = ?2, \
                 brand_name = ?3, tagline = ?4, intro = ?5, pricing_copy = ?6, \
                 primary_color = ?7, accent_color = ?8, terms_url = ?9, privacy_url = ?10, \
                 theme = ?11, page_color = ?12, surface_color = ?13, \
                 surface_alt_color = ?14, text_color = ?15, muted_color = ?16, \
                 border_color = ?17, support_contact = ?18, updated_at = datetime('now'), \
                 updated_by = ?19 WHERE singleton = 1",
                sql::params![
                    i64::from(update.stats_enabled),
                    update.currency_label,
                    update.brand_name,
                    update.tagline,
                    update.intro,
                    update.pricing_copy,
                    update.primary_color,
                    update.accent_color,
                    update.terms_url,
                    update.privacy_url,
                    update.theme,
                    update.page_color,
                    update.surface_color,
                    update.surface_alt_color,
                    update.text_color,
                    update.muted_color,
                    update.border_color,
                    update.support_contact,
                    actor_id,
                ],
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'public_site_state_update', 'instance', 'singleton')",
                [&actor_id],
            )?;
            Ok(())
        })
        .await
}

pub async fn write_page(
    database: &Database,
    actor_id: &str,
    update: &PageUpdate,
) -> Result<(), DatabaseError> {
    let actor_id = actor_id.to_owned();
    let update = update.clone();
    database
        .sql_transaction_by_name("public_site_content.write_page", move |connection| {
            let changed = connection.execute(
                "UPDATE public_site_pages SET title = ?2, subtitle = ?3, body = ?4, \
                 enabled = ?5, updated_at = datetime('now'), updated_by = ?6 \
                 WHERE slug = ?1",
                sql::params![
                    update.slug,
                    update.title,
                    update.subtitle,
                    update.body,
                    i64::from(update.enabled),
                    actor_id,
                ],
            )?;
            if changed != 1 {
                return Err(sql::Error::QueryReturnedNoRows);
            }
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'public_site_page_update', 'public_site_page', ?2)",
                sql::params![actor_id, update.slug],
            )?;
            Ok(())
        })
        .await
}

pub async fn write_markdown_page(
    database: &Database,
    actor_id: &str,
    update: &MarkdownPageUpdate,
) -> Result<(), DatabaseError> {
    let actor_id = actor_id.to_owned();
    let update = update.clone();
    database.sql_transaction_by_name("public_site_content.write_markdown_page",move |connection| {
            connection.execute(
                "INSERT INTO public_site_markdown_pages \
                 (slug, title, summary, body, enabled, in_nav, nav_position, updated_at, updated_by) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, datetime('now'), ?8) \
                 ON CONFLICT(slug) DO UPDATE SET title = excluded.title, \
                 summary = excluded.summary, body = excluded.body, enabled = excluded.enabled, \
                 in_nav = excluded.in_nav, nav_position = excluded.nav_position, \
                 updated_at = datetime('now'), updated_by = excluded.updated_by",
                sql::params![
                    update.slug, update.title, update.summary, update.body,
                    i64::from(update.enabled), i64::from(update.in_nav),
                    update.nav_position, actor_id,
                ],
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'public_site_markdown_page_update', 'public_site_markdown_page', ?2)",
                sql::params![actor_id, update.slug],
            )?;
            Ok(())
        })
        .await
}

pub async fn delete_markdown_page(
    database: &Database,
    actor_id: &str,
    slug: &str,
) -> Result<bool, DatabaseError> {
    let actor_id = actor_id.to_owned();
    let slug = slug.to_owned();
    database.sql_transaction_by_name("public_site_content.delete_markdown_page",move |connection| {
            let changed = connection.execute(
                "DELETE FROM public_site_markdown_pages WHERE slug = ?1",
                [slug.as_str()],
            )?;
            if changed > 0 {
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'public_site_markdown_page_delete', 'public_site_markdown_page', ?2)",
                    sql::params![actor_id, slug],
                )?;
            }
            Ok(changed > 0)
        })
        .await
}

pub async fn set_plan_listed(
    database: &Database,
    actor_id: &str,
    plan_id: &str,
    listed: bool,
) -> Result<usize, DatabaseError> {
    let actor_id = actor_id.to_owned();
    let plan_id = plan_id.to_owned();
    database
        .sql_transaction_by_name("public_site_content.set_plan_listed", move |connection| {
            let changed = connection.execute(
                "UPDATE commercial_plans SET listed_publicly = ?2, updated_by = ?3, \
                 updated_at = datetime('now') WHERE id = ?1",
                sql::params![plan_id.as_str(), i64::from(listed), actor_id.as_str()],
            )?;
            if changed == 1 {
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'plan_public_listing', 'commercial_plan', ?2)",
                    sql::params![actor_id.as_str(), plan_id.as_str()],
                )?;
            }
            Ok(changed)
        })
        .await
}

pub async fn listed_plans(database: &Database) -> Result<Vec<PublicPlan>, DatabaseError> {
    database
        .sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT p.id, p.name, p.description, p.price_microdollars, p.interval, \
                        l.model_id, l.\"window\", l.max_requests, l.max_tokens, \
                        l.max_microdollars, l.max_concurrent \
                 FROM commercial_plans AS p \
                 LEFT JOIN commercial_plan_limits AS l ON l.plan_id = p.id \
                 WHERE p.listed_publicly = TRUE \
                 ORDER BY p.id, ifnull(l.model_id, ''), l.\"window\"",
            )?;
            let rows = statement
                .query_map(sql::params![], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, Option<String>>(5)?,
                        row.get::<_, Option<String>>(6)?,
                        row.get::<_, Option<i64>>(7)?,
                        row.get::<_, Option<i64>>(8)?,
                        row.get::<_, Option<i64>>(9)?,
                        row.get::<_, Option<i64>>(10)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let mut plans: Vec<PublicPlan> = Vec::new();
            for (
                id,
                name,
                description,
                price,
                interval,
                model_id,
                window,
                requests,
                tokens,
                microdollars,
                concurrent,
            ) in rows
            {
                let index = match plans.iter().position(|plan| plan.id == id) {
                    Some(index) => index,
                    None => {
                        plans.push(PublicPlan {
                            id: id.clone(),
                            name,
                            description,
                            price_microdollars: price,
                            interval,
                            limits: Vec::new(),
                        });
                        plans.len() - 1
                    }
                };
                if let Some(window) = window {
                    plans[index].limits.push(PublicPlanLimit {
                        model_id,
                        window,
                        max_requests: requests,
                        max_tokens: tokens,
                        max_microdollars: microdollars,
                        max_concurrent: concurrent,
                    });
                }
            }
            Ok(plans)
        })
        .await
}

#[derive(Debug)]
struct PublicRateRow {
    model_id: String,
    input_price: i64,
    output_price: i64,
    cache_read_price: i64,
    cache_write_price: i64,
    free: bool,
}

pub(crate) fn read_public_rates_on_connection(
    connection: &sql::Connection,
) -> sql::Result<Vec<PublicRate>> {
    let revision: Option<i64> = connection.query_row(
        "SELECT MAX(revision) FROM billing_tariff_revisions",
        sql::params![],
        |row| row.get(0),
    )?;
    let Some(revision) = revision else {
        return Ok(Vec::new());
    };
    let mut statement = connection.prepare(
        "SELECT model_id, input_price, output_price, cache_read_price, \
                        cache_write_price, free \
                 FROM billing_tariff_revisions WHERE revision = ?1 \
                 ORDER BY model_id LIMIT 5000",
    )?;
    let rows = statement
        .query_map([revision], |row| {
            Ok(PublicRateRow {
                model_id: row.get(0)?,
                input_price: row.get(1)?,
                output_price: row.get(2)?,
                cache_read_price: row.get(3)?,
                cache_write_price: row.get(4)?,
                free: row.get::<_, i64>(5)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut rates: Vec<PublicRate> = Vec::new();
    for row in rows {
        match rates.iter_mut().find(|rate| rate.model_id == row.model_id) {
            Some(rate) => {
                let differs = rate.input_price != row.input_price
                    || rate.output_price != row.output_price
                    || rate.cache_read_price != row.cache_read_price
                    || rate.cache_write_price != row.cache_write_price;
                rate.upper_bound |= differs;
                rate.input_price = rate.input_price.max(row.input_price);
                rate.output_price = rate.output_price.max(row.output_price);
                rate.cache_read_price = rate.cache_read_price.max(row.cache_read_price);
                rate.cache_write_price = rate.cache_write_price.max(row.cache_write_price);
                rate.free &= row.free;
            }
            None => rates.push(PublicRate {
                model_id: row.model_id,
                input_price: row.input_price,
                output_price: row.output_price,
                cache_read_price: row.cache_read_price,
                cache_write_price: row.cache_write_price,
                free: row.free,
                upper_bound: false,
            }),
        }
    }
    Ok(rates)
}

/// Pricing is intentionally fresh for every caller; this operation adds no cache.
pub async fn public_rates(database: &Database) -> Result<Vec<PublicRate>, DatabaseError> {
    database
        .sql_call(|connection| read_public_rates_on_connection(connection))
        .await
}

pub async fn plan_listing_flags(
    database: &Database,
) -> Result<std::collections::BTreeMap<String, bool>, DatabaseError> {
    database
        .sql_call(|connection| {
            let mut statement = connection
                .prepare("SELECT id, listed_publicly FROM commercial_plans ORDER BY id")?;
            let rows = statement.query_map(sql::params![], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? != 0))
            })?;
            let mut flags = std::collections::BTreeMap::new();
            for row in rows {
                let (id, listed) = row?;
                flags.insert(id, listed);
            }
            Ok(flags)
        })
        .await
}

fn read_state_on_connection(connection: &sql::Connection) -> sql::Result<PublicSiteState> {
    connection.query_row(
        "SELECT revision, stats_enabled, currency_label, brand_name, tagline, intro, \
                 pricing_copy, primary_color, accent_color, terms_url, privacy_url, \
                 theme, page_color, surface_color, surface_alt_color, text_color, \
                 muted_color, border_color, support_contact, updated_at, updated_by \
                 FROM public_site_state WHERE singleton = 1",
        sql::params![],
        |row| {
            Ok(PublicSiteState {
                revision: row.get(0)?,
                stats_enabled: row.get::<_, i64>(1)? != 0,
                currency_label: row.get(2)?,
                brand_name: row.get(3)?,
                tagline: row.get(4)?,
                intro: row.get(5)?,
                pricing_copy: row.get(6)?,
                primary_color: row.get(7)?,
                accent_color: row.get(8)?,
                terms_url: row.get(9)?,
                privacy_url: row.get(10)?,
                theme: row.get(11)?,
                page_color: row.get(12)?,
                surface_color: row.get(13)?,
                surface_alt_color: row.get(14)?,
                text_color: row.get(15)?,
                muted_color: row.get(16)?,
                border_color: row.get(17)?,
                support_contact: row.get(18)?,
                updated_at: row.get(19)?,
                updated_by: row.get(20)?,
            })
        },
    )
}

fn read_pages_on_connection(connection: &sql::Connection) -> sql::Result<Vec<PublicSitePage>> {
    let mut statement = connection.prepare(
        "SELECT slug, title, subtitle, body, enabled, updated_at, updated_by \
                 FROM public_site_pages",
    )?;
    let rows = statement
        .query_map(sql::params![], public_site_page_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut pages = rows;
    pages.sort_by_key(|page| {
        PAGE_SLUGS
            .iter()
            .position(|slug| *slug == page.slug)
            .unwrap_or(usize::MAX)
    });
    Ok(pages)
}

fn public_site_page_from_row(row: &sql::Row<'_>) -> sql::Result<PublicSitePage> {
    Ok(PublicSitePage {
        slug: row.get(0)?,
        title: row.get(1)?,
        subtitle: row.get(2)?,
        body: row.get(3)?,
        enabled: row.get::<_, i64>(4)? != 0,
        updated_at: row.get(5)?,
        updated_by: row.get(6)?,
    })
}

fn markdown_page_from_row(row: &sql::Row<'_>) -> sql::Result<MarkdownPage> {
    Ok(MarkdownPage {
        slug: row.get(0)?,
        title: row.get(1)?,
        summary: row.get(2)?,
        body: row.get(3)?,
        enabled: row.get::<_, i64>(4)? != 0,
        in_nav: row.get::<_, i64>(5)? != 0,
        nav_position: row.get(6)?,
        updated_at: row.get(7)?,
        updated_by: row.get(8)?,
    })
}

fn read_markdown_page_summaries_on_connection(
    connection: &sql::Connection,
) -> sql::Result<Vec<MarkdownPageSummary>> {
    let limit = MARKDOWN_PAGE_LIMIT as i64;
    let mut statement = connection.prepare(
        "SELECT slug, title, summary, enabled, in_nav, nav_position \
                 FROM public_site_markdown_pages ORDER BY nav_position, slug LIMIT ?1",
    )?;
    statement
        .query_map([limit], |row| {
            Ok(MarkdownPageSummary {
                slug: row.get(0)?,
                title: row.get(1)?,
                summary: row.get(2)?,
                enabled: row.get::<_, i64>(3)? != 0,
                in_nav: row.get::<_, i64>(4)? != 0,
                nav_position: row.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()
}
