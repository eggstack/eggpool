//! Integration tests for the operator-authored Markdown page store.

use eggpool::{
    db::{Database, DatabaseConfig, MigrationRunner},
    public_site_content::{
        MARKDOWN_PAGE_BODY_MAX, MARKDOWN_PAGE_LIMIT, MARKDOWN_PAGE_NAV_LIMIT,
        MARKDOWN_PAGE_SLUG_MAX, MARKDOWN_PAGE_SUMMARY_MAX, MARKDOWN_PAGE_TITLE_MAX,
        MarkdownPageSummary, MarkdownPageUpdate, PAGE_SLUGS, PublicSiteContentError,
        delete_markdown_page, is_reserved_markdown_slug, is_valid_markdown_slug,
        read_markdown_page, read_markdown_page_summaries, validate_markdown_page,
        write_markdown_page,
    },
};
use tokio_rusqlite::rusqlite::{self, params};

const ACTOR: &str = "markdown-admin";

async fn database() -> (tempfile::TempDir, Database) {
    let directory = tempfile::tempdir().expect("temporary directory");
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

fn update(slug: &str) -> MarkdownPageUpdate {
    MarkdownPageUpdate {
        slug: slug.to_owned(),
        title: "A page title".to_owned(),
        summary: "A short summary".to_owned(),
        body: "## A heading\n\nMarkdown source.".to_owned(),
        enabled: true,
        in_nav: true,
        nav_position: 0,
    }
}

/// Every audit row the store wrote, newest last.
async fn audit_rows(database: &Database) -> Vec<(String, String, String, String)> {
    database
        .call(|connection| {
            let mut statement = connection.prepare(
                "SELECT actor_id, action, target_kind, target_id FROM user_admin_audit ORDER BY id",
            )?;
            let rows = statement
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await
        .expect("audit rows read")
}

/// The pages the public navigation shows.
///
/// The rule lives in the public surface, not in the store: the store reads
/// the rows and the surface decides which of them the navigation carries.
/// The mirror here is the same rule, so a change to one is a change to both.
fn navigation_pages(pages: &[MarkdownPageSummary]) -> Vec<&MarkdownPageSummary> {
    pages
        .iter()
        .filter(|page| page.enabled && page.in_nav)
        .take(MARKDOWN_PAGE_NAV_LIMIT)
        .collect()
}

fn table_columns(connection: &rusqlite::Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let sql = format!("PRAGMA table_info({table})");
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([], |row| row.get::<_, String>(1))?;
    rows.collect()
}

fn insert_raw_page(
    connection: &rusqlite::Connection,
    slug: &str,
    title: &str,
    summary: &str,
    body: &str,
    enabled: i64,
    in_nav: i64,
) -> rusqlite::Result<usize> {
    connection.execute(
        "INSERT INTO public_site_markdown_pages \
         (slug, title, summary, body, enabled, in_nav) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![slug, title, summary, body, enabled, in_nav],
    )
}

#[tokio::test]
async fn a_stored_markdown_page_round_trips() {
    let (_directory, database) = database().await;
    let mut page = update("quickstart-guide");
    page.title = "Quickstart guide".to_owned();
    page.summary = "Get started quickly".to_owned();
    page.body = "## Start here\n\nUse Markdown.".to_owned();
    page.enabled = true;
    page.in_nav = false;
    page.nav_position = 27;

    write_markdown_page(&database, ACTOR, &page)
        .await
        .expect("page writes");
    let stored = read_markdown_page(&database, "quickstart-guide")
        .await
        .expect("page reads")
        .expect("page exists");

    assert_eq!(stored.slug, page.slug);
    assert_eq!(stored.title, page.title);
    assert_eq!(stored.summary, page.summary);
    assert_eq!(stored.body, page.body);
    assert_eq!(stored.enabled, page.enabled);
    assert_eq!(stored.in_nav, page.in_nav);
    assert_eq!(stored.nav_position, page.nav_position);
    assert_eq!(stored.updated_by.as_deref(), Some(ACTOR));
    assert!(!stored.updated_at.is_empty());
    assert!(
        read_markdown_page(&database, "missing-page")
            .await
            .expect("missing page lookup succeeds")
            .is_none()
    );
}

#[test]
fn markdown_slug_grammar_accepts_tokens_and_rejects_malformed_values() {
    for slug in ["quickstart-guide", "v2", "a1-b2-c3"] {
        assert!(is_valid_markdown_slug(slug), "{slug:?} is valid");
    }
    let too_long = "a".repeat(MARKDOWN_PAGE_SLUG_MAX + 1);
    for slug in [
        "",
        "A",
        "-lead",
        "trail-",
        "double--hyphen",
        "under_score",
        "a/b",
        "a b",
        too_long.as_str(),
        "caf\u{e9}",
    ] {
        assert!(!is_valid_markdown_slug(slug), "{slug:?} is invalid");
    }
}

#[test]
fn reserved_markdown_slugs_are_refused() {
    let page = update("docs");
    let error = validate_markdown_page(&page).expect_err("docs is reserved");
    assert!(matches!(
        error,
        PublicSiteContentError::ReservedMarkdownSlug(ref slug) if slug == "docs"
    ));
    assert!(is_reserved_markdown_slug("quickstart"));
    assert!(is_reserved_markdown_slug("robots.txt"));
    assert!(is_reserved_markdown_slug("sitemap.xml"));
    assert!(!is_reserved_markdown_slug("quickstart-guide"));
}

#[test]
fn markdown_fields_are_bounded_without_trimming() {
    let mut page = update("bounded-page");
    page.title = "t".repeat(MARKDOWN_PAGE_TITLE_MAX + 1);
    assert!(matches!(
        validate_markdown_page(&page),
        Err(PublicSiteContentError::TooLong { field: "title", .. })
    ));

    let mut page = update("bounded-page");
    page.summary = "s".repeat(MARKDOWN_PAGE_SUMMARY_MAX + 1);
    assert!(matches!(
        validate_markdown_page(&page),
        Err(PublicSiteContentError::TooLong {
            field: "summary",
            ..
        })
    ));

    let mut page = update("bounded-page");
    page.body = "b".repeat(MARKDOWN_PAGE_BODY_MAX + 1);
    assert!(matches!(
        validate_markdown_page(&page),
        Err(PublicSiteContentError::TooLong { field: "body", .. })
    ));

    let mut page = update("bounded-page");
    page.title = "  title  ".to_owned();
    page.summary = "  summary  ".to_owned();
    assert!(validate_markdown_page(&page).is_ok());
    assert_eq!(page.title, "  title  ");
    assert_eq!(page.summary, "  summary  ");
}

#[test]
fn invalid_navigation_positions_are_refused() {
    let mut page = update("bounded-page");
    page.nav_position = -1;
    assert!(matches!(
        validate_markdown_page(&page),
        Err(PublicSiteContentError::InvalidNavPosition(-1))
    ));
    page.nav_position = 1001;
    assert!(matches!(
        validate_markdown_page(&page),
        Err(PublicSiteContentError::InvalidNavPosition(1001))
    ));
}

#[tokio::test]
async fn a_markdown_page_write_audits_the_actor_and_slug() {
    let (_directory, database) = database().await;
    write_markdown_page(&database, ACTOR, &update("migration-guide"))
        .await
        .expect("page writes");
    assert_eq!(
        audit_rows(&database).await,
        vec![(
            ACTOR.to_owned(),
            "public_site_markdown_page_update".to_owned(),
            "public_site_markdown_page".to_owned(),
            "migration-guide".to_owned(),
        )]
    );
}

#[tokio::test]
async fn a_markdown_page_upsert_updates_the_existing_row() {
    let (_directory, database) = database().await;
    let page = update("release-notes");
    write_markdown_page(&database, ACTOR, &page)
        .await
        .expect("first page write");
    let mut revised = page.clone();
    revised.title = "Revised release notes".to_owned();
    revised.nav_position = 12;
    write_markdown_page(&database, "second-admin", &revised)
        .await
        .expect("upsert updates page");

    let pages = read_markdown_page_summaries(&database)
        .await
        .expect("pages read");
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].title, "Revised release notes");
    assert_eq!(pages[0].nav_position, 12);
    let stored = read_markdown_page(&database, "release-notes")
        .await
        .expect("page reads")
        .expect("page exists");
    assert_eq!(stored.updated_by.as_deref(), Some("second-admin"));
    assert_eq!(audit_rows(&database).await.len(), 2);
}

#[tokio::test]
async fn markdown_page_delete_is_audited_only_when_a_row_is_removed() {
    let (_directory, database) = database().await;
    write_markdown_page(&database, ACTOR, &update("old-guide"))
        .await
        .expect("page writes");
    assert!(
        delete_markdown_page(&database, ACTOR, "old-guide")
            .await
            .expect("existing page deletes")
    );
    assert!(
        read_markdown_page(&database, "old-guide")
            .await
            .expect("page lookup succeeds")
            .is_none()
    );
    let after_delete = audit_rows(&database).await;
    assert_eq!(after_delete.len(), 2);
    assert_eq!(
        after_delete[1],
        (
            ACTOR.to_owned(),
            "public_site_markdown_page_delete".to_owned(),
            "public_site_markdown_page".to_owned(),
            "old-guide".to_owned(),
        )
    );

    assert!(
        !delete_markdown_page(&database, ACTOR, "unknown-guide")
            .await
            .expect("unknown page delete is a no-op")
    );
    assert_eq!(audit_rows(&database).await, after_delete);
}

#[tokio::test]
async fn markdown_navigation_filters_orders_and_limits_pages() {
    let (_directory, database) = database().await;
    for index in 0_i64..10 {
        let slug = format!("entry-{index:02}");
        let mut page = update(&slug);
        page.nav_position = 9 - index;
        write_markdown_page(&database, ACTOR, &page)
            .await
            .expect("navigation page writes");
    }
    let mut disabled = update("disabled-entry");
    disabled.enabled = false;
    disabled.nav_position = 0;
    write_markdown_page(&database, ACTOR, &disabled)
        .await
        .expect("disabled page writes");
    let mut unlisted = update("unlisted-entry");
    unlisted.in_nav = false;
    unlisted.nav_position = 1;
    write_markdown_page(&database, ACTOR, &unlisted)
        .await
        .expect("unlisted page writes");

    let rows = read_markdown_page_summaries(&database)
        .await
        .expect("pages read");
    let nav = navigation_pages(&rows);
    assert_eq!(nav.len(), MARKDOWN_PAGE_NAV_LIMIT);
    assert_eq!(
        nav.iter()
            .map(|page| page.slug.as_str())
            .collect::<Vec<_>>(),
        vec![
            "entry-09", "entry-08", "entry-07", "entry-06", "entry-05", "entry-04", "entry-03",
            "entry-02",
        ]
    );
}

#[tokio::test]
async fn disabled_markdown_pages_remain_in_the_store_but_not_navigation() {
    let (_directory, database) = database().await;
    let mut disabled = update("internal-note");
    disabled.enabled = false;
    disabled.in_nav = true;
    disabled.nav_position = 1;
    write_markdown_page(&database, ACTOR, &disabled)
        .await
        .expect("disabled page writes");
    let mut listed = update("listed-note");
    listed.nav_position = 4;
    write_markdown_page(&database, ACTOR, &listed)
        .await
        .expect("listed page writes");

    let pages = read_markdown_page_summaries(&database)
        .await
        .expect("all pages read");
    assert_eq!(
        pages
            .iter()
            .map(|page| page.slug.as_str())
            .collect::<Vec<_>>(),
        vec!["internal-note", "listed-note"]
    );
    assert!(!pages[0].enabled);
    assert_eq!(
        navigation_pages(&pages)
            .iter()
            .map(|page| page.slug.as_str())
            .collect::<Vec<_>>(),
        vec!["listed-note"]
    );
}

#[tokio::test]
async fn the_page_row_read_is_bounded_and_carries_no_body() {
    let (_directory, database) = database().await;
    for index in 0_i64..(MARKDOWN_PAGE_LIMIT as i64 + 5) {
        let slug = format!("row-{index:03}");
        let mut page = update(&slug);
        page.body = "b".repeat(512);
        write_markdown_page(&database, ACTOR, &page)
            .await
            .expect("row page writes");
    }
    let rows = read_markdown_page_summaries(&database)
        .await
        .expect("rows read");
    // The read is bounded, so a large set cannot make every public page
    // render an unbounded list of links.
    assert_eq!(rows.len(), MARKDOWN_PAGE_LIMIT);
    // The rows carry no body, so the navigation, the footer, and the sitemap
    // never carry a page's whole prose.
    let stored = read_markdown_page(&database, "row-000")
        .await
        .expect("page reads")
        .expect("page exists");
    assert_eq!(stored.body.len(), 512);
    assert_eq!(rows[0].slug, stored.slug);
    assert_eq!(rows[0].title, stored.title);
    assert_eq!(rows[0].summary, stored.summary);
}

#[tokio::test]
async fn migration_adds_only_the_markdown_store_and_preserves_fixed_tables() {
    let (_directory, database) = database().await;
    let (markdown_columns, page_columns, state_columns, fixed_slugs, sql_constraints) = database
        .call(|connection| {
            let markdown_columns = table_columns(connection, "public_site_markdown_pages")?;
            let page_columns = table_columns(connection, "public_site_pages")?;
            let state_columns = table_columns(connection, "public_site_state")?;
            let mut statement =
                connection.prepare("SELECT slug FROM public_site_pages ORDER BY slug")?;
            let fixed_slugs = statement
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            let long_slug = "a".repeat(MARKDOWN_PAGE_SLUG_MAX + 1);
            let long_title = "t".repeat(MARKDOWN_PAGE_TITLE_MAX + 1);
            let long_summary = "s".repeat(MARKDOWN_PAGE_SUMMARY_MAX + 1);
            let long_body = "b".repeat(MARKDOWN_PAGE_BODY_MAX + 1);
            let sql_constraints = [
                insert_raw_page(connection, &long_slug, "", "", "", 0, 0).is_err(),
                insert_raw_page(connection, "bad-title", &long_title, "", "", 0, 0).is_err(),
                insert_raw_page(connection, "bad-summary", "", &long_summary, "", 0, 0).is_err(),
                insert_raw_page(connection, "bad-body", "", "", &long_body, 0, 0).is_err(),
                insert_raw_page(connection, "bad-enabled", "", "", "", 2, 0).is_err(),
                insert_raw_page(connection, "bad-nav", "", "", "", 0, 2).is_err(),
            ];
            Ok((
                markdown_columns,
                page_columns,
                state_columns,
                fixed_slugs,
                sql_constraints,
            ))
        })
        .await
        .expect("migration schema can be inspected");

    assert_eq!(
        markdown_columns,
        [
            "slug",
            "title",
            "summary",
            "body",
            "enabled",
            "in_nav",
            "nav_position",
            "created_at",
            "updated_at",
            "updated_by",
        ]
    );
    assert_eq!(
        page_columns,
        [
            "slug",
            "title",
            "subtitle",
            "body",
            "enabled",
            "updated_at",
            "updated_by"
        ]
    );
    assert_eq!(
        state_columns,
        [
            "singleton",
            "revision",
            "stats_enabled",
            "currency_label",
            "brand_name",
            "tagline",
            "intro",
            "pricing_copy",
            "primary_color",
            "accent_color",
            "terms_url",
            "privacy_url",
            "updated_at",
            "updated_by",
            "theme",
            "page_color",
            "surface_color",
            "surface_alt_color",
            "text_color",
            "muted_color",
            "border_color",
            "support_contact",
        ]
    );
    let mut expected_slugs = PAGE_SLUGS
        .iter()
        .map(|slug| (*slug).to_owned())
        .collect::<Vec<_>>();
    expected_slugs.sort();
    assert_eq!(fixed_slugs, expected_slugs);
    assert!(sql_constraints.into_iter().all(|rejected| rejected));
}
