//! Public-deployment M015: the console-editable public site content store.
//!
//! These tests cover the store rather than the public surface: the fixed
//! vocabulary, the field bounds and grammars in both the Rust layer and the
//! SQL constraints, the stored-override resolution, the audit row every
//! mutation writes, and the plan listing flag.
//!
//! Every assertion here is about the durable contract. Nothing in this file
//! reaches an HTTP route, because the public renderer is exercised in
//! `public_site.rs` and the console editor in `on_prem_admin_ui.rs`.

use eggpool::{
    Config,
    db::{Database, DatabaseConfig, MigrationRunner},
    public_site,
    public_site_content::{
        MAX_CURRENCY_LABEL_CHARS, MAX_PAGE_BODY_CHARS, MAX_PAGE_SUBTITLE_CHARS,
        MAX_PAGE_TITLE_CHARS, PAGE_SLUGS, PageUpdate, PublicSiteContentError, StateUpdate,
        body_paragraphs, default_page, effective_branding, effective_page, is_known_slug,
        listed_plans, read_page, read_pages, read_state, set_plan_listed, write_page, write_state,
    },
};
use tokio_rusqlite::rusqlite::params;

const ACTOR: &str = "m015-admin";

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

/// A state write that changes nothing, so a test can set exactly one field.
fn empty_state() -> StateUpdate {
    StateUpdate {
        support_contact: None,
        stats_enabled: false,
        currency_label: None,
        brand_name: None,
        tagline: None,
        intro: None,
        pricing_copy: None,
        primary_color: None,
        accent_color: None,
        terms_url: None,
        privacy_url: None,
        theme: None,
        page_color: None,
        surface_color: None,
        surface_alt_color: None,
        text_color: None,
        muted_color: None,
        border_color: None,
    }
}

/// The stored appearance round-trips and is audited with the rest.
#[tokio::test]
async fn the_stored_appearance_round_trips_and_is_audited() {
    let (_directory, database) = database().await;
    let mut update = empty_state();
    update.theme = Some("Nord".to_owned());
    update.page_color = Some("#101820".to_owned());
    update.surface_color = Some("#1b2530".to_owned());
    update.surface_alt_color = Some("#232f3b".to_owned());
    update.text_color = Some("#f2f2f2".to_owned());
    update.muted_color = Some("#b6c2cf".to_owned());
    update.border_color = Some("#3a4756".to_owned());
    write_state(&database, "m019-admin", &update)
        .await
        .expect("the state writes");

    let state = read_state(&database).await.expect("the state reads");
    assert_eq!(state.theme.as_deref(), Some("Nord"));
    assert_eq!(state.page_color.as_deref(), Some("#101820"));
    assert_eq!(state.surface_color.as_deref(), Some("#1b2530"));
    assert_eq!(state.surface_alt_color.as_deref(), Some("#232f3b"));
    assert_eq!(state.text_color.as_deref(), Some("#f2f2f2"));
    assert_eq!(state.muted_color.as_deref(), Some("#b6c2cf"));
    assert_eq!(state.border_color.as_deref(), Some("#3a4756"));

    let rows = audit_rows(&database).await;
    assert!(
        rows.iter()
            .any(|(_, action, _, _)| action == "public_site_state_update"),
        "the appearance write is audited: {rows:?}"
    );
}

/// An unknown theme name is refused before any write.
#[tokio::test]
async fn an_unknown_theme_name_is_refused_and_nothing_is_written() {
    let (_directory, database) = database().await;
    let mut update = empty_state();
    update.theme = Some("not-a-bundled-theme".to_owned());
    let error = write_state(&database, "m019-admin", &update)
        .await
        .expect_err("an unknown theme is refused");
    assert!(
        matches!(error, PublicSiteContentError::UnknownTheme(_)),
        "{error}"
    );
    assert!(
        audit_rows(&database).await.is_empty(),
        "a refused write leaves no audit row"
    );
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

async fn insert_plan(database: &Database, id: &str, price_microdollars: i64) {
    let id = id.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO commercial_plans(
                    id, name, description, price_microdollars, interval, version)
                 VALUES (?1, ?2, ?3, ?4, 'month', 1)",
                params![
                    id.as_str(),
                    "Starter plan",
                    "A plan for the tests",
                    price_microdollars
                ],
            )?;
            Ok(())
        })
        .await
        .expect("plan row inserted");
}

#[tokio::test]
async fn a_fresh_database_seeds_the_vocabulary_with_the_switch_off() {
    let (_directory, database) = database().await;

    let state = read_state(&database).await.expect("state reads");
    assert!(
        !state.stats_enabled,
        "statistics stay off until an operator enables them"
    );
    assert_eq!(state.currency_label, None);
    assert_eq!(state.brand_name, None);
    assert_eq!(state.revision, 1);

    let pages = read_pages(&database).await.expect("pages read");
    assert_eq!(
        pages
            .iter()
            .map(|page| page.slug.as_str())
            .collect::<Vec<_>>(),
        PAGE_SLUGS.to_vec(),
        "the stored pages follow the fixed vocabulary order"
    );
    for page in &pages {
        assert!(page.enabled, "{} starts enabled", page.slug);
        assert!(page.title.is_empty(), "{} starts blank", page.slug);
        assert!(page.body.is_empty(), "{} starts blank", page.slug);
    }
}

#[tokio::test]
async fn the_vocabulary_is_fixed_and_an_unknown_slug_is_refused_before_any_write() {
    let (_directory, database) = database().await;
    assert!(is_known_slug("home"));
    assert!(!is_known_slug("blog"));
    assert!(!is_known_slug(""));
    assert!(default_page("blog").is_none());
    assert_eq!(PAGE_SLUGS.len(), 8);

    let before = audit_rows(&database).await;
    let error = write_page(
        &database,
        ACTOR,
        &PageUpdate {
            slug: "blog".to_owned(),
            title: "Blog".to_owned(),
            subtitle: String::new(),
            body: String::new(),
            enabled: true,
        },
    )
    .await
    .expect_err("an unknown slug is refused");
    assert!(
        matches!(error, PublicSiteContentError::UnknownPage(ref slug) if slug == "blog"),
        "{error:?}"
    );
    assert_eq!(
        audit_rows(&database).await,
        before,
        "a refused write audits nothing"
    );
}

#[tokio::test]
async fn an_absent_override_inherits_the_configured_baseline() {
    let (_directory, database) = database().await;
    let state = read_state(&database).await.expect("state reads");

    let mut config = Config::default();
    config.public_site.brand_name = "Acme Gateway".to_owned();
    config.public_site.tagline = "One gateway, many upstreams.".to_owned();
    config.public_site.intro = "A single endpoint in front of several upstreams.".to_owned();
    config.public_site.pricing_copy = "Ask the operator.".to_owned();
    config.public_site.primary_color = "#112233".to_owned();
    config.public_site.accent_color = "#445566".to_owned();
    config.public_site.terms_url = "https://example.test/terms".to_owned();
    config.public_site.privacy_url = "https://example.test/privacy".to_owned();
    let snapshot = public_site::default_for(&config);

    let branding = effective_branding(&snapshot, &state);
    assert_eq!(branding.brand_name, "Acme Gateway");
    assert_eq!(branding.tagline, "One gateway, many upstreams.");
    assert_eq!(
        branding.intro,
        "A single endpoint in front of several upstreams."
    );
    assert_eq!(branding.pricing_copy, "Ask the operator.");
    assert_eq!(branding.primary_color, "#112233");
    assert_eq!(branding.accent_color, "#445566");
    assert_eq!(branding.terms_url, "https://example.test/terms");
    assert_eq!(branding.privacy_url, "https://example.test/privacy");
}

#[tokio::test]
async fn a_stored_override_wins_over_the_configured_baseline() {
    let (_directory, database) = database().await;
    let mut update = empty_state();
    update.brand_name = Some("Stored Brand".to_owned());
    update.tagline = Some("Stored tagline".to_owned());
    update.primary_color = Some("#aabbcc".to_owned());
    update.terms_url = Some("https://stored.test/terms".to_owned());
    write_state(&database, ACTOR, &update)
        .await
        .expect("state writes");

    let mut config = Config::default();
    config.public_site.brand_name = "Configured Brand".to_owned();
    config.public_site.tagline = "Configured tagline".to_owned();
    config.public_site.primary_color = "#112233".to_owned();
    config.public_site.terms_url = "https://configured.test/terms".to_owned();
    let snapshot = public_site::default_for(&config);

    let state = read_state(&database).await.expect("state reads");
    let branding = effective_branding(&snapshot, &state);
    assert_eq!(branding.brand_name, "Stored Brand");
    assert_eq!(branding.tagline, "Stored tagline");
    assert_eq!(branding.primary_color, "#aabbcc");
    assert_eq!(branding.terms_url, "https://stored.test/terms");
}

#[tokio::test]
async fn a_cleared_override_returns_to_the_configured_baseline() {
    let (_directory, database) = database().await;
    let mut update = empty_state();
    update.brand_name = Some("Stored Brand".to_owned());
    write_state(&database, ACTOR, &update)
        .await
        .expect("state writes");

    let mut cleared = empty_state();
    cleared.brand_name = None;
    write_state(&database, ACTOR, &cleared)
        .await
        .expect("state writes");

    let state = read_state(&database).await.expect("state reads");
    assert_eq!(
        state.brand_name, None,
        "a cleared override stores no override"
    );

    let mut config = Config::default();
    config.public_site.brand_name = "Configured Brand".to_owned();
    let snapshot = public_site::default_for(&config);
    assert_eq!(
        effective_branding(&snapshot, &state).brand_name,
        "Configured Brand"
    );
}

#[tokio::test]
async fn a_blank_stored_page_field_falls_back_to_the_embedded_default() {
    let (_directory, database) = database().await;
    write_page(
        &database,
        ACTOR,
        &PageUpdate {
            slug: "about".to_owned(),
            title: "A written title".to_owned(),
            subtitle: String::new(),
            body: String::new(),
            enabled: true,
        },
    )
    .await
    .expect("page writes");

    let page = read_page(&database, "about")
        .await
        .expect("page reads")
        .expect("the page exists");
    let rendered = effective_page(&page);
    assert_eq!(rendered.title, "A written title");
    let fallback = default_page("about").expect("the default exists");
    assert_eq!(rendered.subtitle, fallback.subtitle);
    assert_eq!(rendered.body, fallback.body);
}

#[tokio::test]
async fn a_page_body_splits_into_paragraphs_on_blank_lines() {
    let paragraphs = body_paragraphs("first line\nsecond line\n\nsecond paragraph");
    assert_eq!(
        paragraphs,
        vec![
            "first line second line".to_owned(),
            "second paragraph".to_owned()
        ]
    );
    assert!(body_paragraphs("   \n\n  ").is_empty());
}

#[tokio::test]
async fn a_field_above_its_bound_is_refused_and_no_row_changes() {
    let (_directory, database) = database().await;
    let before = read_state(&database).await.expect("state reads");

    let mut update = empty_state();
    update.brand_name = Some("x".repeat(121));
    let error = write_state(&database, ACTOR, &update)
        .await
        .expect_err("an overlong brand name is refused");
    assert!(
        matches!(
            error,
            PublicSiteContentError::TooLong {
                field: "brand_name",
                max: 120
            }
        ),
        "{error:?}"
    );

    let mut update = empty_state();
    update.currency_label = Some("x".repeat(MAX_CURRENCY_LABEL_CHARS + 1));
    let error = write_state(&database, ACTOR, &update)
        .await
        .expect_err("an overlong currency label is refused");
    assert!(
        matches!(
            error,
            PublicSiteContentError::TooLong {
                field: "currency_label",
                ..
            }
        ),
        "{error:?}"
    );

    let error = write_page(
        &database,
        ACTOR,
        &PageUpdate {
            slug: "faq".to_owned(),
            title: "x".repeat(MAX_PAGE_TITLE_CHARS + 1),
            subtitle: String::new(),
            body: String::new(),
            enabled: true,
        },
    )
    .await
    .expect_err("an overlong page title is refused");
    assert!(
        matches!(
            error,
            PublicSiteContentError::TooLong {
                field: "title",
                max: MAX_PAGE_TITLE_CHARS
            }
        ),
        "{error:?}"
    );

    let error = write_page(
        &database,
        ACTOR,
        &PageUpdate {
            slug: "faq".to_owned(),
            title: String::new(),
            subtitle: "x".repeat(MAX_PAGE_SUBTITLE_CHARS + 1),
            body: String::new(),
            enabled: true,
        },
    )
    .await
    .expect_err("an overlong page subtitle is refused");
    assert!(
        matches!(
            error,
            PublicSiteContentError::TooLong {
                field: "subtitle",
                max: MAX_PAGE_SUBTITLE_CHARS
            }
        ),
        "{error:?}"
    );

    let error = write_page(
        &database,
        ACTOR,
        &PageUpdate {
            slug: "faq".to_owned(),
            title: String::new(),
            subtitle: String::new(),
            body: "x".repeat(MAX_PAGE_BODY_CHARS + 1),
            enabled: true,
        },
    )
    .await
    .expect_err("an overlong page body is refused");
    assert!(
        matches!(
            error,
            PublicSiteContentError::TooLong {
                field: "body",
                max: MAX_PAGE_BODY_CHARS
            }
        ),
        "{error:?}"
    );

    assert_eq!(read_state(&database).await.expect("state reads"), before);
    assert!(
        audit_rows(&database).await.is_empty(),
        "a refused write audits nothing"
    );
}

#[tokio::test]
async fn a_malformed_color_and_url_are_refused_and_no_row_changes() {
    let (_directory, database) = database().await;

    for bad in ["red", "#12345", "#gggggg", "#1234567"] {
        let mut update = empty_state();
        update.primary_color = Some(bad.to_owned());
        let error = write_state(&database, ACTOR, &update)
            .await
            .expect_err("a malformed color is refused");
        assert!(
            matches!(
                error,
                PublicSiteContentError::InvalidColor {
                    field: "primary_color"
                }
            ),
            "{bad}: {error:?}"
        );
    }

    for bad in [
        "javascript:alert(1)",
        "terms",
        "/terms",
        "ftp://example.test/terms",
    ] {
        let mut update = empty_state();
        update.terms_url = Some(bad.to_owned());
        let error = write_state(&database, ACTOR, &update)
            .await
            .expect_err("a malformed url is refused");
        assert!(
            matches!(
                error,
                PublicSiteContentError::InvalidUrl { field: "terms_url" }
            ),
            "{bad}: {error:?}"
        );
    }

    assert!(
        audit_rows(&database).await.is_empty(),
        "a refused write audits nothing"
    );
}

#[tokio::test]
async fn the_sql_constraints_refuse_a_direct_write_above_the_bound() {
    let (_directory, database) = database().await;

    let error = database
        .call(|connection| {
            connection.execute(
                "UPDATE public_site_state SET brand_name = ?1 WHERE singleton = 1",
                params!["x".repeat(121)],
            )?;
            Ok(())
        })
        .await
        .expect_err("the SQL bound refuses an overlong brand name");
    assert!(
        error.to_string().contains("CHECK constraint failed"),
        "{error}"
    );

    let error = database
        .call(|connection| {
            connection.execute(
                "UPDATE public_site_state SET primary_color = ?1 WHERE singleton = 1",
                params!["red"],
            )?;
            Ok(())
        })
        .await
        .expect_err("the SQL grammar refuses a malformed color");
    assert!(
        error.to_string().contains("CHECK constraint failed"),
        "{error}"
    );

    let error = database
        .call(|connection| {
            connection.execute(
                "UPDATE public_site_state SET terms_url = ?1 WHERE singleton = 1",
                params!["javascript:alert(1)"],
            )?;
            Ok(())
        })
        .await
        .expect_err("the SQL grammar refuses a malformed url");
    assert!(
        error.to_string().contains("CHECK constraint failed"),
        "{error}"
    );

    let error = database
        .call(|connection| {
            connection.execute("INSERT INTO public_site_pages(slug) VALUES ('blog')", [])?;
            Ok(())
        })
        .await
        .expect_err("the SQL vocabulary refuses an unknown slug");
    assert!(
        error.to_string().contains("CHECK constraint failed"),
        "{error}"
    );
}

#[tokio::test]
async fn every_write_writes_an_audit_row_naming_the_actor_and_the_target() {
    let (_directory, database) = database().await;

    let mut update = empty_state();
    update.stats_enabled = true;
    update.brand_name = Some("Audited Brand".to_owned());
    write_state(&database, ACTOR, &update)
        .await
        .expect("state writes");
    write_page(
        &database,
        ACTOR,
        &PageUpdate {
            slug: "pricing".to_owned(),
            title: "Plans".to_owned(),
            subtitle: String::new(),
            body: String::new(),
            enabled: true,
        },
    )
    .await
    .expect("page writes");
    insert_plan(&database, "starter", 1_500_000).await;
    set_plan_listed(&database, ACTOR, "starter", true)
        .await
        .expect("the plan is listed");

    let rows = audit_rows(&database).await;
    assert_eq!(
        rows,
        vec![
            (
                ACTOR.to_owned(),
                "public_site_state_update".to_owned(),
                "instance".to_owned(),
                "singleton".to_owned()
            ),
            (
                ACTOR.to_owned(),
                "public_site_page_update".to_owned(),
                "public_site_page".to_owned(),
                "pricing".to_owned()
            ),
            (
                ACTOR.to_owned(),
                "plan_public_listing".to_owned(),
                "commercial_plan".to_owned(),
                "starter".to_owned()
            ),
        ],
        "every write names the actor and the target"
    );
}

#[tokio::test]
async fn a_content_write_bumps_the_state_revision() {
    let (_directory, database) = database().await;
    let before = read_state(&database).await.expect("state reads").revision;

    let mut update = empty_state();
    update.brand_name = Some("Revised".to_owned());
    write_state(&database, ACTOR, &update)
        .await
        .expect("state writes");

    let after = read_state(&database).await.expect("state reads").revision;
    assert!(after > before, "a copy edit advances the revision");
}

#[tokio::test]
async fn a_plan_is_listed_and_unlisted_with_an_audit_row_each_way() {
    let (_directory, database) = database().await;
    insert_plan(&database, "starter", 1_500_000).await;
    insert_plan(&database, "hidden", 0).await;

    assert!(
        listed_plans(&database)
            .await
            .expect("plans read")
            .is_empty(),
        "no plan is public until an operator lists one"
    );

    assert!(
        set_plan_listed(&database, ACTOR, "starter", true)
            .await
            .expect("the plan is listed")
    );
    let plans = listed_plans(&database).await.expect("plans read");
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].id, "starter");
    assert_eq!(plans[0].name, "Starter plan");
    assert_eq!(plans[0].description, "A plan for the tests");
    assert_eq!(plans[0].price_microdollars, 1_500_000);
    assert_eq!(plans[0].interval, "month");

    assert!(
        set_plan_listed(&database, ACTOR, "starter", false)
            .await
            .expect("the plan is unlisted")
    );
    assert!(
        listed_plans(&database)
            .await
            .expect("plans read")
            .is_empty(),
        "an unlisted plan disappears again"
    );

    let actions = audit_rows(&database)
        .await
        .into_iter()
        .map(|(_, action, _, _)| action)
        .collect::<Vec<_>>();
    assert_eq!(
        actions,
        vec![
            "plan_public_listing".to_owned(),
            "plan_public_listing".to_owned()
        ]
    );
}

#[tokio::test]
async fn an_unknown_plan_is_refused_and_audits_nothing() {
    let (_directory, database) = database().await;
    let error = set_plan_listed(&database, ACTOR, "missing", true)
        .await
        .expect_err("an unknown plan is refused");
    assert!(
        matches!(error, PublicSiteContentError::UnknownPlan(ref id) if id == "missing"),
        "{error:?}"
    );
    assert!(audit_rows(&database).await.is_empty());
}

#[tokio::test]
async fn a_disabled_page_keeps_its_copy_and_reports_itself_disabled() {
    let (_directory, database) = database().await;
    write_page(
        &database,
        ACTOR,
        &PageUpdate {
            slug: "terms".to_owned(),
            title: "Terms of use".to_owned(),
            subtitle: String::new(),
            body: "A stored copy that is not served.".to_owned(),
            enabled: false,
        },
    )
    .await
    .expect("page writes");

    let page = read_page(&database, "terms")
        .await
        .expect("page reads")
        .expect("the page exists");
    assert!(!page.enabled);
    assert_eq!(page.body, "A stored copy that is not served.");
}
