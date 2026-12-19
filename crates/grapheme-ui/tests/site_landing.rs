//! The grapheme-lang.org port compiles and keeps the hooks a wasm runtime binds.

use std::path::PathBuf;

use grapheme_ui::html::{PageMeta, render_path};

fn landing() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/site/landing.gr")
}

fn meta() -> PageMeta {
    PageMeta {
        title: Some(
            "Grapheme — a typed workflow language with capability-gated side effects".into(),
        ),
        description: Some("Grapheme compiles .gr programs to a verified artifact.".into()),
        canonical: Some("https://grapheme-lang.org/".into()),
        lang: Some("en".into()),
        og_image: Some("https://grapheme-lang.org/og.png".into()),
        og_image_width: Some(1200),
        og_image_height: Some(630),
        og_image_alt: Some(
            "Grapheme — a typed workflow language with capability-gated side effects".into(),
        ),
        twitter_card: Some("summary_large_image".into()),
        theme_color: Some("#1f3528".into()),
        theme_color_dark: Some("#141a16".into()),
        favicon: Some("favicon.svg".into()),
        site_name: Some("Grapheme".into()),
        ..PageMeta::default()
    }
}

#[test]
fn landing_page_renders_the_production_sections() {
    let page = render_path(&landing(), Some("LandingApp"), &meta()).expect("landing.gr renders");
    let html = &page.html;
    assert!(html.contains("data-gr-glyph=\"LandingApp\""), "{html}");
    assert!(html.contains("data-gr-hydrate=\"pending\""), "{html}");
    assert!(
        html.contains("A typed workflow language with capability-gated side effects."),
        "headline text"
    );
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
    assert!(html.contains("<title>Grapheme — a typed workflow language"));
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
    assert!(
        !html[html.find("href=\"https://grapheme-lang.org/docs").unwrap()
            ..html.find("href=\"https://grapheme-lang.org/docs").unwrap() + 180]
            .contains("gr-ext"),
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
        css_default < css_authored,
        "the default link rule must come before authored rules"
    );
}

#[test]
fn site_build_loads_ibm_plex() {
    let script = include_str!("../../../scripts/site-build.sh");
    assert!(script.contains("fonts.googleapis.com"));
    assert!(script.contains("fonts.gstatic.com"));
    assert!(script.contains("IBM+Plex+Sans:wght@400;500;600"));
    assert!(script.contains("IBM+Plex+Mono:wght@400;500"));
    assert!(script.contains("--head"));
    assert!(script.contains("--favicon favicon.svg"));
    assert!(script.contains("--og-image-width 1200"));
    assert!(script.contains("--og-image-height 630"));
    assert!(script.contains("--og-image-alt"));
    assert!(script.contains("--twitter-card summary_large_image"));
    assert!(script.contains("--theme-color \"#1f3528\""));
    assert!(script.contains("--theme-color-dark \"#141a16\""));
    assert!(script.contains("favicon.svg"));
}
