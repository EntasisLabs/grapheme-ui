//! The grapheme-lang.org port compiles and keeps the hooks a wasm runtime binds.

use std::path::PathBuf;

use grapheme_ui::html::{PageMeta, render_path};

fn landing() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/site/landing.gr")
}

fn meta() -> PageMeta {
    PageMeta {
        title: Some(
            "Grapheme — a typed language for governed workflows, reactive UI, and full-stack apps"
                .into(),
        ),
        description: Some(
            "Grapheme compiles .gr programs to a verified artifact with capability-gated side effects, renderer-free reactive UI, and mounted external capabilities like grapheme serve."
                .into(),
        ),
        canonical: Some("https://grapheme-lang.org/".into()),
        lang: Some("en".into()),
        og_image: Some("https://grapheme-lang.org/og.png".into()),
        og_image_width: Some(1200),
        og_image_height: Some(630),
        og_image_alt: Some(
            "Grapheme — a typed language for governed workflows, reactive UI, and full-stack apps"
                .into(),
        ),
        twitter_card: Some("summary_large_image".into()),
        theme_color: Some("#1f3528".into()),
        theme_color_dark: Some("#141a16".into()),
        favicon: Some("favicon.svg".into()),
        site_name: Some("Grapheme".into()),
        ..PageMeta::default()
    }
}

/// The cards are strings on the page, but the files are what the compiler
/// checks, so the two may not drift.
#[test]
fn syntax_cards_show_the_files_in_syntax() {
    let page = std::fs::read_to_string(landing()).expect("landing.gr");
    for id in ["view", "api", "mcp", "cli", "job"] {
        let file = landing().with_file_name("syntax").join(format!("{id}.gr"));
        let code = std::fs::read_to_string(&file).expect("syntax file");
        let literal = serde_json::to_string(&code).expect("quoted");
        assert!(
            page.contains(&format!("{{ id: \"{id}\", "))
                && page.contains(&format!("code: {literal}")),
            "the {id} card differs from {}",
            file.display()
        );
    }
}

#[test]
fn landing_page_renders_the_production_sections() {
    let page = render_path(&landing(), Some("LandingApp"), &meta()).expect("landing.gr renders");
    let html = &page.html;
    assert!(html.contains("data-gr-glyph=\"LandingApp\""), "{html}");
    assert!(html.contains("data-gr-hydrate=\"pending\""), "{html}");
    assert!(
        html.contains("A typed language for governed workflows, reactive UI, and full-stack apps."),
        "headline text"
    );
    assert!(
        html.contains("Renderer-free UI and mounted capabilities — zero core bloat."),
        "platform section heading"
    );
    assert!(
        html.contains("grapheme install serve"),
        "platform section shows capability install command"
    );
    assert!(
        html.contains("/docs/capabilities"),
        "landing links to capabilities documentation"
    );
    assert!(
        html.contains("cargo install grapheme-cli --locked"),
        "NextStep shows crates.io CLI install"
    );
    assert!(html.contains("v0.16"), "footer reflects v0.16 release");
    assert!(
        !html.contains("A counter the wasm runtime can drive."),
        "the counter demo is not on the production landing page"
    );
    assert!(
        !html.contains("data-gr-target-click=\"Increment\""),
        "Increment is not on this page"
    );
    assert!(html.contains("data-gr-element=\"Link\""), "nav uses Link");
    assert!(
        html.contains("aria-label=\"grapheme home\""),
        "the brand link names the hit target"
    );
    let brand = html.find("aria-label=\"grapheme home\"").unwrap();
    let open = html[..brand].rfind("<a ").unwrap();
    let close = html[brand..].find("</a>").unwrap() + brand;
    let anchor = &html[open..close];
    assert!(
        anchor.contains("|&gt;"),
        "the mark is inside the brand anchor"
    );
    assert!(
        anchor.contains(">grapheme<"),
        "the wordmark is inside the brand anchor"
    );
    assert!(
        html.contains("data-gr-element=\"Grid\""),
        "the footer is a Grid"
    );
    assert!(
        html.contains("grid-template-columns: 1.4fr 1fr 1fr 1fr"),
        "footer tracks are fr weights"
    );
    assert!(
        html.contains("data-gr-element=\"CodeBlock\""),
        "the live sample uses CodeBlock"
    );
    assert!(
        html.contains("data-gr-element=\"Markdown\""),
        "the refusal copy uses Markdown"
    );
    assert!(html.contains("<title>Grapheme — a typed language"));
    assert!(html.contains("https://grapheme-lang.org/"));
    assert!(html.contains("https://grapheme-lang.org/og.png"));
    assert!(html.contains("og:site_name"));
    assert!(html.contains("property=\"og:image:width\" content=\"1200\""));
    assert!(html.contains("property=\"og:image:height\" content=\"630\""));
    assert!(html.contains("property=\"og:image:alt\""));
    assert!(html.contains("name=\"twitter:card\" content=\"summary_large_image\""));
    assert!(html.contains("name=\"twitter:image\" content=\"https://grapheme-lang.org/og.png\""));
    assert!(html.contains(
        "name=\"theme-color\" content=\"#1f3528\" media=\"(prefers-color-scheme: light)\""
    ));
    assert!(html.contains(
        "name=\"theme-color\" content=\"#141a16\" media=\"(prefers-color-scheme: dark)\""
    ));
    assert!(html.contains("<link rel=\"icon\" href=\"favicon.svg\">"));
    assert!(html.contains("lang=\"en\""));
    assert!(html.contains("<header"), "the nav bar is a header");
    assert!(html.contains("<nav"), "the link row is a nav");
    assert!(html.contains("<main"), "the page body is a main");
    assert!(html.contains("<footer"), "the foot is a footer");
    assert!(html.contains("<section"), "page bands are sections");
    assert!(html.contains("<h1"), "the title role stays an h1");
    assert!(html.contains("<h2"), "the heading role stays an h2");
    assert!(
        !html.contains("max-width: 900px") && !html.contains("max-width: 560px"),
        "footer breakpoints are 800 and 600, not 900 and 560"
    );
    assert!(html.contains("max-width: 800px"));
    assert!(html.contains("max-width: 720px"));
    assert!(html.contains("max-width: 600px"));
    assert!(
        html.contains("clamp(1.75rem, 3vw, 2.5rem)"),
        "hero headline uses fluid clamp()"
    );
    assert!(
        html.contains("clamp(1rem, 4vw, 3rem)"),
        "page gutters use fluid clamp()"
    );
    assert!(
        html.contains("calc(100vh - 3.5rem - 5rem)"),
        "main min-height uses fluid length arithmetic"
    );
    assert!(
        html.contains("data-gr-target-click=\"ToggleMenu\""),
        "mobile menu button binds ToggleMenu"
    );
    assert!(
        html.contains("display: none"),
        "responsive visible emits display: none"
    );
    assert!(html.contains(" gr-ext\""), "off-site links carry the arrow");
    let docs_pos = html
        .find("href=\"/docs")
        .expect("internal docs link uses root-relative path");
    assert!(
        !html[docs_pos.saturating_sub(120)..(docs_pos + 80).min(html.len())].contains("gr-ext"),
        "a same-site link is not marked external"
    );
    assert!(
        html.contains("class=\"gr-ln\""),
        "code lines can hang-indent"
    );
    assert!(
        html.contains("gr-json-key"),
        "the final state colours JSON keys"
    );
    assert!(html.contains("gr-json-str"));
    assert!(html.contains("gr-json-num"));
    assert!(
        html.contains("--gr-theme-SiteTheme-ink: #ece8df"),
        "dark ink stays light on the mark"
    );
    assert!(html.contains("--gr-theme-SiteTheme-on_ink: #141a16"));
    assert!(html.contains("\"IBM Plex Sans\", Inter"));
    assert!(html.contains("animation: gr-slide-in"));
    assert_eq!(page.glyph.as_deref(), Some("LandingApp"));
    let css_default = html.find(":where(a).gr-link").expect("default link rule");
    let css_authored = html
        .find("text-decoration: none")
        .expect("authored links clear the underline");
    assert!(
        html.contains("data-gr-element=\"Scroll\""),
        "root view preserves Scroll for native hosts"
    );
    assert!(
        html.contains(".gr-root > .gr-scroll { overflow: visible; }"),
        "root Scroll flows with document scrolling in HTML"
    );
    assert!(
        css_default < css_authored,
        "the default link rule must come before authored rules"
    );
}

#[test]
fn landing_page_hydrates_mobile_menu_toggle() {
    use grapheme_ui::html::{HtmlDom, HtmlSession, RenderOptions};

    let source = std::fs::read_to_string(landing()).expect("read landing.gr");
    let page = render_path(&landing(), Some("LandingApp"), &meta()).expect("landing.gr renders");
    let mut dom = HtmlDom::parse(&page.html).expect("parse");
    let mut session = HtmlSession::open_with(
        &source,
        Some(&landing()),
        Some("LandingApp"),
        &RenderOptions::new(meta()),
    )
    .expect("session");
    let initial = session.reconcile(&dom).expect("reconcile");
    assert!(
        initial.is_empty(),
        "static page should match session: {initial:?}"
    );

    let open = dom
        .event_by_target("click", "ToggleMenu")
        .expect("mobile Menu button binds ToggleMenu");
    assert_eq!(dom.text(&open.key).as_deref(), Some("Menu"));
    assert!(
        !dom.keys().iter().any(|key| key.ends_with("/drawer")),
        "drawer starts closed before click"
    );

    let patches = session.dispatch(&open).expect("open menu");
    dom.apply(&patches).expect("apply open patches");
    assert_eq!(dom.text(&open.key).as_deref(), Some("Close"));
    let drawer_key = dom
        .keys()
        .into_iter()
        .find(|key| key.ends_with("/drawer"))
        .expect("clicking Menu inserts mobile drawer");
    let drawer_links: Vec<String> = dom
        .keys()
        .into_iter()
        .filter(|key| key.starts_with(&format!("{drawer_key}/")))
        .collect();
    let labels: Vec<String> = drawer_links
        .iter()
        .filter_map(|key| dom.text(key))
        .collect();
    assert_eq!(labels, vec!["Docs", "Tutorials", "Playground", "GitHub"]);
    let github_key = drawer_links
        .iter()
        .find(|key| dom.text(key).as_deref() == Some("GitHub"))
        .expect("GitHub drawer link");
    assert!(
        dom.attr(github_key, "class")
            .unwrap_or("")
            .contains("gr-ext"),
        "off-site GitHub link in drawer keeps external marker"
    );
    let docs_key = drawer_links
        .iter()
        .find(|key| dom.text(key).as_deref() == Some("Docs"))
        .expect("Docs drawer link");
    assert!(
        !dom.attr(docs_key, "class").unwrap_or("").contains("gr-ext"),
        "same-site Docs link in drawer stays internal"
    );

    let close = dom
        .event_by_target("click", "ToggleMenu")
        .expect("Close button still binds ToggleMenu");
    let patches = session.dispatch(&close).expect("close menu");
    dom.apply(&patches).expect("apply close patches");
    assert_eq!(dom.text(&close.key).as_deref(), Some("Menu"));
    assert!(
        !dom.keys().iter().any(|key| key.ends_with("/drawer")),
        "clicking Close removes mobile drawer"
    );
}

#[test]
fn landing_page_runs_live_hero_and_refusal() {
    use grapheme_ui::html::{HtmlDom, HtmlSession, RenderOptions};

    let source = std::fs::read_to_string(landing()).expect("read landing.gr");
    let page = render_path(&landing(), Some("LandingApp"), &meta()).expect("landing.gr renders");
    let mut dom = HtmlDom::parse(&page.html).expect("parse");
    let mut session = HtmlSession::open_with(
        &source,
        Some(&landing()),
        Some("LandingApp"),
        &RenderOptions::new(meta()),
    )
    .expect("session");

    assert!(
        !dom.keys().iter().any(|key| key.ends_with("/artifact")),
        "static SSR has no live artifact ID before Init runs"
    );

    let init_patches = session
        .invoke_if_present("Init", None)
        .expect("Init runs both live examples");
    assert!(
        !init_patches.is_empty(),
        "Init should patch live run panels"
    );
    dom.apply(&init_patches).expect("apply Init patches");

    let artifact_keys: Vec<String> = dom
        .keys()
        .into_iter()
        .filter(|key| key.ends_with("/artifact"))
        .collect();
    assert_eq!(
        artifact_keys.len(),
        2,
        "both hero and refusal panels should display live artifact IDs: {artifact_keys:?}\npatches={init_patches:?}"
    );
    for key in &artifact_keys {
        let text = dom.text(key).unwrap_or_default();
        assert!(
            text.starts_with("artifact gph-"),
            "expected live gph- artifact id at {key}, got '{text}'"
        );
    }

    let hero_meta_key = dom
        .keys()
        .into_iter()
        .find(|key| key.contains("section_release") && key.ends_with("/meta"))
        .expect("hero meta key");
    let hero_meta = dom.text(&hero_meta_key).unwrap_or_default();
    assert!(
        hero_meta.contains("15 steps") && hero_meta.contains("ms"),
        "hero meta should include live step count and elapsed ms: '{hero_meta}'"
    );

    let rerun = dom
        .event_by_target("click", "RunHero")
        .expect("hero run again button binds RunHero");
    let patches = session.dispatch(&rerun).expect("rerun hero");
    dom.apply(&patches).expect("apply rerun patches");
}

#[test]
fn landing_page_scrolls_to_footer_on_native() {
    use grapheme_ui::testing::Harness;

    let source = std::fs::read_to_string(landing()).expect("read landing.gr");
    let viewport = rndr_core::Viewport::new(520.0, 640.0);
    let mut ui = Harness::mount_in(&source, Some("LandingApp"), viewport).expect("mount");
    ui.settle().unwrap();

    let (scroll_entity, footer_before) = ui
        .with_surface(|surface, world| {
            let nodes = surface.projected_nodes(world);
            let scroll = nodes
                .iter()
                .find(|node| world.has::<rndr_core::Scroll>(node.entity))
                .expect("landing page mounts a native Scroll port")
                .entity;
            let footer = nodes
                .iter()
                .find(|node| node.key.ends_with("/footer"))
                .expect("footer entity")
                .entity;
            let rect = *world.get::<rndr_core::Rect>(footer).expect("footer rect");
            (scroll, rect)
        })
        .unwrap();
    assert!(
        footer_before.y + footer_before.h > viewport.height,
        "footer starts below the 640px desktop window: {footer_before:?}"
    );

    ui.with_surface(|_, world| {
        if let Some(input) = world.resource_mut::<rndr_core::Input>() {
            input.pointer.position = [viewport.width * 0.5, viewport.height * 0.5];
            input.scroll = [0.0, -10_000.0];
        }
    })
    .unwrap();
    ui.settle().unwrap();

    let (offset_y, footer_after) = ui
        .with_surface(|surface, world| {
            let offset_y = world
                .get::<rndr_core::Scroll>(scroll_entity)
                .map(|scroll| scroll.offset[1])
                .unwrap_or(0.0);
            let footer = surface
                .projected_nodes(world)
                .into_iter()
                .find(|node| node.key.ends_with("/footer"))
                .expect("footer entity")
                .entity;
            let rect = *world.get::<rndr_core::Rect>(footer).expect("footer rect");
            (offset_y, rect)
        })
        .unwrap();
    assert!(
        offset_y < 0.0,
        "wheel input should scroll the Scroll port downward"
    );
    assert!(
        footer_after.y < footer_before.y
            && footer_after.y + footer_after.h <= viewport.height + 1.0,
        "scrolling brings the footer into the 640px window: before={footer_before:?} after={footer_after:?} offset_y={offset_y}"
    );
}

#[test]
fn site_build_loads_ibm_plex() {
    let script = include_str!("../../../scripts/site-build.sh");
    let gr_workflow = include_str!("../../../scripts/site-build/build.gr");
    let builder_rs = include_str!("../../../capabilities/serve/ssr/src/site_build.rs");

    assert!(
        !script.contains("python3"),
        "site-build.sh must not depend on python3"
    );
    assert!(script.contains("site-build"));
    assert!(script.contains("hydrate-web"));

    assert!(gr_workflow.contains("serve_ssr.site_build_init"));
    assert!(gr_workflow.contains("serve_ssr.site_build_step"));
    assert!(gr_workflow.contains("compiler.eval_store"));
    assert!(gr_workflow.contains("fs.read_file"));
    assert!(gr_workflow.contains("fs.write_file"));

    assert!(builder_rs.contains("fonts.googleapis.com"));
    assert!(builder_rs.contains("fonts.gstatic.com"));
    assert!(builder_rs.contains("IBM+Plex+Sans:wght@400;500;600"));
    assert!(builder_rs.contains("IBM+Plex+Mono:wght@400;500"));
    assert!(builder_rs.contains("favicon.svg"));
    assert!(builder_rs.contains("og_image_width: Some(1200)"));
    assert!(builder_rs.contains("og_image_height: Some(630)"));
    assert!(builder_rs.contains("summary_large_image"));
    assert!(builder_rs.contains("\"#1f3528\""));
    assert!(builder_rs.contains("\"#141a16\""));
    assert!(builder_rs.contains(r#"id="gr-program""#));
    assert!(builder_rs.contains("hydrate_web.js"));
    assert!(builder_rs.contains("<noscript>"));
}
