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
fn landing_page_renders_with_meta_and_an_exposed_counter() {
    let page = render_path(&landing(), Some("LandingApp"), &meta()).expect("landing.gr renders");
    let html = &page.html;
    assert!(html.contains("data-gr-glyph=\"LandingApp\""), "{html}");
    assert!(html.contains("data-gr-hydrate=\"pending\""), "{html}");
    assert!(
        html.contains("A typed workflow language with capability-gated side effects."),
        "headline text"
    );
    assert!(html.contains("Count: 0 (doubled: 0)"), "counter label");
    assert!(
        html.contains("data-gr-target-click=\"Increment\""),
        "Increment is bound for a runtime"
    );
    assert!(html.contains("data-gr-element=\"Link\""), "nav uses Link");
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
}
