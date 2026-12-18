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
    assert!(html.contains("lang=\"en\""));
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
}
