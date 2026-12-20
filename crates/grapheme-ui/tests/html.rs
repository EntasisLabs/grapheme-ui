//! Static HTML snapshots and the hydration attributes a later runtime binds to.

use std::path::{Path, PathBuf};

use grapheme_runtime::EvalTree;
use grapheme_ui::html::{
    ElementCx, HtmlCatalog, HtmlError, PageMeta, RenderOptions, render_str, render_tree_with,
};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read_example(name: &str) -> String {
    std::fs::read_to_string(root().join("../../examples").join(name)).unwrap()
}

fn assert_snapshot(name: &str, html: &str) {
    let path = root().join("tests/html_snapshots").join(name);
    let html = html.replace("\r\n", "\n");
    if std::env::var("UPDATE_HTML").ok().as_deref() == Some("1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &html).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|err| {
        panic!(
            "missing {} ({err}). Regenerate with UPDATE_HTML=1 cargo test -p grapheme-ui --test html",
            path.display()
        )
    });
    let expected = expected.replace("\r\n", "\n");
    if expected != html {
        let line = expected
            .lines()
            .zip(html.lines())
            .enumerate()
            .find(|(_, (left, right))| left != right);
        match line {
            Some((index, (left, right))) => panic!(
                "{name} differs at line {}:\nexpected: {left}\nactual:   {right}",
                index + 1
            ),
            None => panic!(
                "{name} differs in length: expected {} lines, got {}",
                expected.lines().count(),
                html.lines().count()
            ),
        }
    }
}

fn meta_home() -> PageMeta {
    PageMeta {
        title: Some("Grapheme".into()),
        description: Some("A language for verified interfaces.".into()),
        canonical: Some("https://grapheme-lang.org/".into()),
        lang: Some("en".into()),
        og_image: Some("https://grapheme-lang.org/og.png".into()),
        site_name: Some("Grapheme".into()),
        ..PageMeta::default()
    }
}

const WIDGETS: &str = r##"
state Demo {
  on: Bool = true
  level: Float = 40.0
  agreed: Bool = false
  name: String = "Ada & Bo"
}

mutation SetOn($value: Bool) on Demo { apply { on: $value } }
mutation SetLevel($value: Float) on Demo { apply { level: $value } }
mutation SetAgreed($value: Bool) on Demo { apply { agreed: $value } }
mutation SetName($value: String) on Demo { apply { name: $value } }
mutation Go on Demo { apply { on: $on } }

view DemoView on Demo {
  Column(gap: 12) {
    style { width: fill, padding: 24, gap: 12, fill: bg }
    title: Text(content: "Grapheme", role: "title")
    heading: Text(content: "Build a page", role: "heading")
    body: Text(content: "A verified view is a document.", role: "reading")
    code: Text(content: "view Main on Site", role: "code")
    label: Text(content: "Name", role: "label")
    em: Text(content: "Fast", role: "emphasis")
    secondary: Text(content: "Secondary", role: "secondary")
    caption: Text(content: "Caption", role: "caption")
    over: Text(content: "OVERLINE", role: "overline")
    field: TextField(value: $name, placeholder: "Your name", label: "Name") {
      on change: SetName
    }
    go: Button(label: "Primary", variant: "primary") {
      on click: Go
      style {
        fill: accent
        hover { fill: hover }
        pressed { fill: pressed }
        focused { fill: selection }
        disabled { fill: disabled }
      }
    }
    quiet: Button(label: "Quiet", variant: "quiet") { on click: Go }
    stop: Button(label: "Delete", variant: "destructive", enabled: false) { on click: Go }
    rule: Divider(label: "Section")
    bare: Divider
    row: Row(gap: 8) {
      style { width: fill, align: center }
      who: Text(content: "Ada", role: "label")
      gap: Spacer
      save: Button(label: "Save") { on click: Go }
    }
    card: Card(title: "Glass", surface: "glass", elevation: 8.0) {
      power: Switch(label: "Power", value: $on) { on change: SetOn }
      level: Slider(label: "Level", value: $level, min: 0.0, max: 100.0) { on change: SetLevel }
      agree: Checkbox(label: "Agree", value: $agreed) { on change: SetAgreed }
    }
    note: Callout(title: "Heads up", tone: "info") {
      Text(content: "Static HTML, hydrated later.", role: "reading")
    }
    badge: Badge(label: "New", tone: "accent")
    bar: ProgressBar(label: "Upload", value: 0.4)
    ring: ProgressRing(label: "Sync", value: 0.75, size: 36.0)
    busy: ProgressBar(label: "Working", busy: true)
    spin: Spinner(label: "Loading", size: 16.0)
    face: Avatar(name: "Ada Lovelace", size: 40.0, status: "online")
    glow: Glow(color: "#345db3", radius: 24.0, intensity: 0.7) {
      Text(content: "Glow", role: "label")
    }
    plate: Surface(surface: "raised", elevation: 4.0) {
      Text(content: "Raised", role: "label")
    }
    stack: Stack {
      style { width: 160, height: 36 }
      base: Column { style { width: fill, height: fill, fill: selection } }
      cap: Text(content: "Preview", role: "caption")
    }
  }
}

glyph DemoApp on Demo { DemoView }
"##;

#[test]
fn counter_is_a_document_with_stable_keys() {
    let page = render_str(
        &read_example("counter/counter.gr"),
        Some(Path::new("examples/counter/counter.gr")),
        None,
        &PageMeta {
            title: Some("Counter".into()),
            ..PageMeta::default()
        },
    )
    .unwrap();
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    assert_eq!(page.glyph.as_deref(), Some("CounterApp"));
    let html = &page.html;
    assert!(html.starts_with("<!DOCTYPE html>\n"));
    assert!(html.contains("<title>Counter</title>"));
    assert!(html.contains("data-gr-glyph=\"CounterApp\""));
    assert!(html.contains("data-gr-hydrate=\"pending\""));
    assert!(html.contains("data-gr-key=\"CounterView/actions/increment\""));
    assert!(html.contains("id=\"gr-CounterView-actions-increment\""));
    assert!(html.contains("data-gr-element=\"Button\""));
    assert!(html.contains("data-gr-target-click=\"Increment\""));
    assert!(html.contains(">Increment</button>"));
    assert!(html.contains(">Add 5</button>"));
    assert!(html.contains("Count: 0 (doubled: 0)"));
    assert!(html.contains("user-select: text"));
    assert!(!html.contains("user-select: none"));
    assert!(html.contains("@media (prefers-color-scheme: dark)"));
    assert!(html.contains("#f4f5f7"));
    assert!(html.contains("#17191d"));
    assert_snapshot("counter.html", html);
}

#[test]
fn settings_maps_style_states_and_theme_roles() {
    let source = std::fs::read_to_string(root().join("tests/support/settings.gr")).unwrap();
    let page = render_str(&source, None, Some("SettingsApp"), &meta_home()).unwrap();
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    let html = &page.html;
    assert!(html.contains("<title>Grapheme</title>"));
    assert!(html.contains("name=\"description\""));
    assert!(html.contains("rel=\"canonical\" href=\"https://grapheme-lang.org/\""));
    assert!(html.contains("property=\"og:title\" content=\"Grapheme\""));
    assert!(html.contains("property=\"og:description\""));
    assert!(html.contains("property=\"og:url\" content=\"https://grapheme-lang.org/\""));
    assert!(html.contains("property=\"og:type\" content=\"website\""));
    assert!(html.contains("property=\"og:image\""));
    assert!(html.contains("property=\"og:site_name\" content=\"Grapheme\""));
    assert!(html.contains("padding: 20px 24px"));
    assert!(html.contains(":hover"));
    assert!(html.contains(":active"));
    assert!(html.contains(":focus-visible"));
    assert!(html.contains("data-gr-disabled=\"true\""));
    assert!(html.contains("var(--gr-bg)"));
    assert!(html.contains("var(--gr-accent)"));
    assert!(html.contains("var(--gr-text-secondary)"));
    assert!(html.contains(">Settings</"));
    assert_snapshot("settings.html", html);
}

#[test]
fn widgets_are_semantic_html() {
    let page = render_str(WIDGETS, None, Some("DemoApp"), &meta_home()).unwrap();
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    let html = &page.html;
    assert!(html.contains("<h1 "), "{html}");
    assert!(html.contains(">Grapheme</h1>"));
    assert!(html.contains("<h2 "));
    assert!(html.contains(">Build a page</h2>"));
    assert!(html.contains("<p "));
    assert!(html.contains("<code "));
    assert!(html.contains("<strong "));
    assert!(html.contains("Ada &amp; Bo"));
    assert!(html.contains("placeholder=\"Your name\""));
    assert!(html.contains("type=\"range\""));
    assert!(html.contains("role=\"switch\""));
    assert!(html.contains("type=\"checkbox\""));
    assert!(html.contains("<progress "));
    assert!(html.contains("aria-busy=\"true\""));
    assert!(html.contains("role=\"img\""));
    assert!(html.contains("aria-label=\"Ada Lovelace\""));
    assert!(html.contains(">AL<"));
    assert!(html.contains("data-gr-status=\"online\""));
    assert!(html.contains("<section "));
    assert!(html.contains("gr-surface-glass"));
    assert!(html.contains("disabled"));
    assert!(html.contains(">Delete</button>"));
    assert!(html.contains("role=\"separator\""));
    assert!(html.contains("<hr "));
    assert!(html.contains("gr-stack-layer"));
    assert!(html.contains("data-gr-payload-change=\"value\""));
    assert!(!html.contains("<a "));
    assert_snapshot("widgets.html", html);
}

#[test]
fn feed_initial_state_is_text_not_the_loaded_posts() {
    let page = render_str(
        &read_example("feed-view.gr"),
        None,
        Some("FeedApp"),
        &PageMeta::default(),
    )
    .unwrap();
    let html = &page.html;
    assert!(html.contains("Feed (0 likes)"));
    assert!(html.contains(">Load feed</button>"));
    assert!(html.contains("placeholder=\"Search posts\""));
    assert!(!html.contains("Hello Grapheme"));
    assert_eq!(page.glyph.as_deref(), Some("FeedApp"));
}

#[test]
fn glass_panel_renders_card_switch_and_slider() {
    let page = render_str(
        &read_example("glass-panel.gr"),
        None,
        None,
        &PageMeta::default(),
    )
    .unwrap();
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    let html = &page.html;
    assert!(html.contains("data-gr-element=\"Card\""));
    assert!(html.contains("data-gr-element=\"Switch\""));
    assert!(html.contains("data-gr-element=\"Slider\""));
    assert!(html.contains(">Glass</h2>"));
    assert!(html.contains("value=\"40\""));
}

#[test]
fn a_bad_style_role_fails_the_render() {
    let source = r#"
state S { n: Int = 0 }
view V on S { Text("a") { style { width: bg } } }
glyph App on S { V }
"#;
    let err = render_str(source, None, Some("App"), &PageMeta::default()).unwrap_err();
    let message = err.to_string();
    assert!(message.contains("theme role 'bg'"), "{message}");

    let source = r#"
state S { n: Int = 0 }
mutation Go on S { apply { n: $n } }
view V on S {
  Button(label: "Go") {
    on click: Go
    style { hover { gap: 4 } }
  }
}
glyph App on S { V }
"#;
    let page = render_str(source, None, Some("App"), &PageMeta::default()).unwrap();
    assert!(
        page.html.contains(":hover") && page.html.contains("gap: 4px"),
        "a hover block may set layout, not only paint\n{}",
        page.html
    );
}

#[test]
fn an_unmapped_element_keeps_its_children_and_key() {
    let tree = EvalTree::from_json(&serde_json::json!({
        "$ir": "grapheme-ui/1",
        "root": {
            "$prim": "Portal",
            "key": "page",
            "role": "group",
            "children": [{
                "$prim": "Text",
                "key": "page/body",
                "props": { "content": "Hello <world>" },
                "role": "text"
            }]
        }
    }))
    .unwrap();
    let page = render_tree_with(
        &tree,
        &RenderOptions {
            meta: PageMeta {
                title: Some("Scroll".into()),
                ..PageMeta::default()
            },
            ..RenderOptions::default()
        },
    )
    .unwrap();
    assert!(page.html.contains("data-gr-element=\"Portal\""));
    assert!(page.html.contains("data-gr-unmapped=\"true\""));
    assert!(page.html.contains("data-gr-key=\"page/body\""));
    assert!(page.html.contains("Hello &lt;world&gt;"));
    assert!(
        page.warnings
            .iter()
            .any(|warning| warning.element == "Portal"),
        "{:?}",
        page.warnings
    );
}

fn emit_link(cx: &mut ElementCx) -> Result<(), HtmlError> {
    let href = cx.prop_str("href").unwrap_or("").to_string();
    let label = cx.prop_text("label").unwrap_or_default();
    cx.attr("href", &href);
    cx.open("a")?;
    if !label.is_empty() {
        cx.text(&label)?;
    }
    cx.children()?;
    cx.close()
}

#[test]
fn a_registered_emitter_writes_a_real_anchor() {
    let tree = EvalTree::from_json(&serde_json::json!({
        "$ir": "grapheme-ui/1",
        "root": {
            "$prim": "Link",
            "key": "home",
            "role": "link",
            "props": {
                "href": "https://grapheme-lang.org/",
                "label": "Home"
            }
        }
    }))
    .unwrap();
    let mut catalog = HtmlCatalog::standard();
    catalog.register("Link", emit_link);
    assert!(catalog.contains("Link"));
    let page = render_tree_with(
        &tree,
        &RenderOptions {
            meta: PageMeta {
                title: Some("Home".into()),
                ..PageMeta::default()
            },
            catalog,
            glyph: Some("Site".into()),
            ..RenderOptions::default()
        },
    )
    .unwrap();
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    assert!(page.html.contains("<a "));
    assert!(page.html.contains("href=\"https://grapheme-lang.org/\""));
    assert!(page.html.contains(">Home</a>"));
    assert!(page.html.contains("data-gr-element=\"Link\""));
    assert!(page.html.contains("data-gr-glyph=\"Site\""));
}

fn render_reading(body: &str) -> grapheme_ui::html::HtmlPage {
    let source = format!(
        "state Page {{ n: Int = 0 }}\nmutation Keep on Page {{ apply {{ n: $n }} }}\nview PageView on Page {{\n{body}\n}}\nglyph PageApp on Page {{ PageView }}\n"
    );
    render_str(
        &source,
        None,
        Some("PageApp"),
        &PageMeta {
            title: Some("Grapheme".into()),
            ..PageMeta::default()
        },
    )
    .unwrap()
}

#[test]
fn scroll_is_an_overflow_container() {
    let page = render_reading(
        r#"  page: Scroll {
    body: Text(content: "Scrolled", role: "reading")
  }"#,
    );
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    let html = &page.html;
    assert!(html.contains("data-gr-element=\"Scroll\""));
    assert!(html.contains("class=\"gr-node gr-scroll\""));
    assert!(html.contains("overflow: auto"));
    assert!(html.contains(">Scrolled</"));
    assert!(!html.contains("data-gr-unmapped"));
    assert!(html.contains("data-gr-key=\"PageView\" data-gr-element=\"Scroll\""));
    assert!(html.contains("data-gr-key=\"PageView/body\""));
    assert_snapshot("scroll.html", html);
}

#[test]
fn link_is_an_anchor_with_the_scheme_allowlist() {
    let page = render_reading(
        r#"  Column {
    web: Link(label: "Docs", href: "https://grapheme-lang.org/docs")
    mail: Link(label: "Mail", href: "mailto:docs@grapheme-lang.org")
    bad: Link(label: "Bad", href: "javascript:alert(1)")
  }"#,
    );
    let html = &page.html;
    assert!(html.contains("href=\"https://grapheme-lang.org/docs\""));
    assert!(html.contains("rel=\"noopener\""));
    assert!(html.contains("href=\"mailto:docs@grapheme-lang.org\""));
    assert!(html.contains(">Docs</a>"));
    assert!(html.contains(">Mail</a>"));
    assert!(html.contains(">Bad</a>"));
    assert!(!html.contains("javascript:"));
    assert!(html.contains("data-gr-element=\"Link\""));
    assert!(html.contains("data-gr-key=\"PageView/web\""));
    assert!(
        page.warnings
            .iter()
            .any(|warning| warning.element == "Link"),
        "{:?}",
        page.warnings
    );
    let mail_at = html.find("href=\"mailto:").unwrap();
    let mail_tag_end = html[mail_at..].find('>').unwrap() + mail_at;
    assert!(!html[mail_at..mail_tag_end].contains("noopener"));
    assert_snapshot("link.html", html);
}

#[test]
fn markdown_is_semantic_html_without_raw_markup() {
    let page = render_reading(
        r##"  copy: Markdown("# Hello

A *typed* **workflow** with `code`.

- one
- two

1. first

See [docs](https://grapheme-lang.org/docs) and [local](/docs).

```gr
view Page on Store {}
```

<script>alert(1)</script>

[nope](javascript:alert(1))
")"##,
    );
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    let html = &page.html;
    assert!(html.contains("<h1>Hello</h1>"));
    assert!(html.contains("<p>"));
    assert!(html.contains("<em>typed</em>"));
    assert!(html.contains("<strong>workflow</strong>"));
    assert!(html.contains("<code>code</code>"));
    assert!(html.contains("<ul>"));
    assert!(html.contains("<li>one</li>"));
    assert!(html.contains("<ol>"));
    assert!(html.contains("href=\"https://grapheme-lang.org/docs\""));
    assert!(html.contains("rel=\"noopener\""));
    assert!(html.contains("href=\"/docs\""));
    assert!(html.contains("language-gr"));
    assert!(html.contains("gr-tok-keyword\">view</span>"));
    assert!(html.contains("&lt;script&gt;"));
    assert!(!html.contains("<script>"));
    assert!(!html.contains("javascript:"));
    assert!(html.contains("data-gr-key=\"PageView\" data-gr-element=\"Markdown\""));
    assert_snapshot("markdown.html", html);
}

#[test]
fn code_block_is_a_figure_with_token_spans() {
    let page = render_reading(
        r#"  Column {
    sample: CodeBlock(title: "page.gr", language: "gr", code: "view Page on Store {\n  // note\n  Text(content: $heading)\n}")
    bare: CodeBlock(code: "fn main() {}", language: "rust")
  }"#,
    );
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    let html = &page.html;
    assert!(html.contains("<figure "));
    assert!(html.contains("<figcaption class=\"gr-code-title\">page.gr</figcaption>"));
    assert!(html.contains("data-gr-language=\"gr\""));
    assert!(html.contains("class=\"language-gr\""));
    assert!(html.contains("gr-tok-keyword\">view</span>"));
    assert!(html.contains("gr-tok-comment\">// note</span>"));
    assert!(html.contains("gr-tok-meta\">$heading</span>"));
    assert!(html.contains("gr-tok-function\">Text</span>"));
    assert!(html.contains("--gr-code-keyword"));
    assert!(html.contains("gr-tok-keyword\">fn</span>"));
    assert!(html.contains("data-gr-element=\"CodeBlock\""));
    assert!(html.contains("data-gr-key=\"PageView/sample\""));
    assert!(!html.contains("<figcaption class=\"gr-code-title\"></figcaption>"));
    assert_snapshot("codeblock.html", html);
}

#[test]
fn image_is_a_lazy_img_and_keeps_a_url() {
    let page = render_reading(
        r#"  mark: Image(src: "https://grapheme-lang.org/mark.png", alt: "Grapheme mark")"#,
    );
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    let html = &page.html;
    assert!(html.contains("<img "));
    assert!(html.contains("src=\"https://grapheme-lang.org/mark.png\""));
    assert!(html.contains("alt=\"Grapheme mark\""));
    assert!(html.contains("loading=\"lazy\""));
    assert!(html.contains("data-gr-key=\"PageView\" data-gr-element=\"Image\""));
    let img = html.find("<img ").unwrap();
    let tag_end = html[img..].find('>').unwrap() + img;
    let tag = &html[img..=tag_end];
    assert!(!tag.contains("width="), "{tag}");
    assert!(!tag.contains("height="), "{tag}");
    assert_snapshot("image.html", html);
}

#[test]
fn a_local_image_reports_its_pixel_size() {
    let dir = std::env::temp_dir().join(format!("grapheme-ui-img-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("dot.png");
    let mut bytes = vec![0u8; 24];
    bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    bytes[12..16].copy_from_slice(b"IHDR");
    bytes[16..20].copy_from_slice(&8u32.to_be_bytes());
    bytes[20..24].copy_from_slice(&5u32.to_be_bytes());
    std::fs::write(&path, bytes).unwrap();
    let src = path
        .display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let page = render_reading(&format!(r#"  mark: Image(src: "{src}", alt: "dot")"#));
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    assert!(page.html.contains("width=\"8\""));
    assert!(page.html.contains("height=\"5\""));
    assert!(page.html.contains("loading=\"lazy\""));
    assert!(page.html.contains("alt=\"dot\""));
}

#[test]
fn content_page_renders_the_reading_surface() {
    let page = render_str(
        &read_example("content-page.gr"),
        Some(Path::new("examples/content-page.gr")),
        Some("PageApp"),
        &PageMeta {
            title: Some("Grapheme".into()),
            ..PageMeta::default()
        },
    )
    .unwrap();
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    assert_eq!(page.glyph.as_deref(), Some("PageApp"));
    let html = &page.html;
    assert!(html.contains("data-gr-element=\"Scroll\""));
    assert!(html.contains("data-gr-element=\"Link\""));
    assert!(html.contains("data-gr-element=\"Markdown\""));
    assert!(html.contains("data-gr-element=\"CodeBlock\""));
    assert!(html.contains("data-gr-element=\"Image\""));
    assert!(!html.contains("data-gr-unmapped"));
    assert!(html.contains("href=\"https://grapheme-lang.org/docs/quickstart\""));
    assert!(html.contains("rel=\"noopener\""));
    assert!(html.contains("<h1>Hello</h1>"));
    assert!(html.contains(">release.gr</figcaption>"));
    assert!(html.contains("src=\"mark.png\""));
    assert!(html.contains("alt=\"Grapheme mark\""));
    assert!(html.contains("loading=\"lazy\""));
    assert!(html.contains("data-gr-hydrate=\"pending\""));
    assert_snapshot("content-page.html", html);
}

#[test]
fn link_children_are_one_anchor_and_the_label_is_the_accessible_name() {
    let page = render_reading(
        r#"  Column {
    short: Link(label: "Docs", href: "https://grapheme-lang.org/docs")
    brand: Link(href: "https://grapheme-lang.org/", label: "grapheme home") {
      row: Row {
        mark: Text(content: "|>", role: "code")
        name: Text(content: "grapheme", role: "label")
      }
    }
    bad: Link(href: "javascript:alert(1)", label: "Bad") {
      Text(content: "nope")
    }
  }"#,
    );
    let html = &page.html;
    assert!(html.contains("href=\"https://grapheme-lang.org/docs\""));
    assert!(html.contains(">Docs</a>"));
    assert!(!html.contains("aria-label=\"Docs\""));
    let brand = html.find("data-gr-key=\"PageView/brand\"").unwrap();
    let open = html[..brand].rfind("<a ").unwrap();
    let brand_end = html[brand..].find("</a>").unwrap() + brand;
    let anchor = &html[open..brand_end];
    assert!(anchor.contains("aria-label=\"grapheme home\""));
    assert!(anchor.contains("href=\"https://grapheme-lang.org/\""));
    assert!(anchor.contains("rel=\"noopener\""));
    assert!(anchor.contains("class=\"gr-node gr-link gr-link-rich\""));
    assert!(anchor.contains("|&gt;"));
    assert!(anchor.contains("grapheme"));
    assert!(!anchor.contains(">grapheme home<"));
    assert_eq!(html.matches("<a ").count(), 3);
    assert!(!html.contains("javascript:"));
    assert!(
        page.warnings
            .iter()
            .any(|warning| warning.element == "Link" && warning.message.contains("javascript")),
        "{:?}",
        page.warnings
    );
    assert_snapshot("link-rich.html", html);
}

#[test]
fn grid_lays_out_fr_tracks_and_keeps_gap_padding_and_width() {
    let page = render_reading(
        r#"  cols: Grid(columns: [1.4, 1, 1, 1]) {
    style { width: fill, gap: 32, padding: { x: 32 } }
    brand: Text(content: "grapheme")
    learn: Text(content: "LEARN")
    tools: Text(content: "USE")
    design: Text(content: "DESIGN")
  }"#,
    );
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    let html = &page.html;
    assert!(html.contains("data-gr-element=\"Grid\""));
    assert!(html.contains("class=\"gr-node gr-grid\""));
    assert!(html.contains("display: grid"));
    assert!(html.contains("grid-template-columns: 1.4fr 1fr 1fr 1fr"));
    assert!(html.contains("gap: 32px"));
    assert!(html.contains("padding: 0px 32px"));
    assert!(html.contains("width: 100%"));
    assert!(html.contains(">grapheme</"));
    assert!(html.contains(">LEARN</"));
    let grid = html.find("data-gr-element=\"Grid\"").unwrap();
    let open = html[..grid].rfind('<').unwrap();
    let grid_tag_end = html[grid..].find('>').unwrap() + grid;
    let tag = &html[open..=grid_tag_end];
    assert!(tag.starts_with("<div "), "{tag}");
    assert!(tag.contains("data-gr-key=\"PageView\""), "{tag}");
    assert!(tag.contains("role=\"group\""), "{tag}");
    assert_snapshot("grid.html", html);
}

#[test]
fn grid_rejects_a_non_positive_column_weight_at_render() {
    let page = render_reading(
        r#"  cols: Grid(columns: [-1, 1]) {
    Text(content: "A")
  }"#,
    );
    assert!(
        page.warnings
            .iter()
            .any(|warning| { warning.element == "Grid" && warning.message.contains("columns[0]") }),
        "{:?}",
        page.warnings
    );
    assert!(page.html.contains("grid-template-columns: 1fr"));
    assert!(!page.html.contains("-1fr"));
    assert!(page.html.contains(">A</"));
}

#[test]
fn fluid_lengths_emit_css_units_functions_and_calc() {
    let page = render_reading(
        r#"  box: Column {
    style {
      width: fill
      min: { height: 100vh - 3.5rem - 5rem }
      max: { width: min(76rem, 100vw - 2rem) }
      padding: { x: clamp(1rem, 4vw, 3rem), top: 2.5rem, bottom: 2rem }
      gap: max(1rem, 2vw)
    }
    heading: Text(content: "Fluid", role: "title") {
      style {
        size: clamp(1.75rem, 3vw, 2.5rem)
        max: { width: 24ch }
      }
    }
  }"#,
    );
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    let html = &page.html;
    assert!(
        html.contains("min-height: calc(100vh - 3.5rem - 5rem);"),
        "{html}"
    );
    assert!(
        html.contains("max-width: min(76rem, 100vw - 2rem);"),
        "{html}"
    );
    assert!(
        html.contains("padding: 2.5rem clamp(1rem, 4vw, 3rem) 2rem clamp(1rem, 4vw, 3rem);"),
        "{html}"
    );
    assert!(html.contains("gap: max(1rem, 2vw);"), "{html}");
    assert!(
        html.contains("font-size: clamp(1.75rem, 3vw, 2.5rem);"),
        "{html}"
    );
    assert!(html.contains("max-width: 24ch;"), "{html}");
}

#[test]
fn responsive_visible_toggles_display_across_breakpoints() {
    let page = render_reading(
        r#"  bar: Row {
    menu: Button(label: "Menu") {
      style {
        visible: false
        below(720) { visible: true }
      }
    }
    nav: Row {
      style {
        below(720) { visible: false }
      }
      Text(content: "Docs")
    }
  }"#,
    );
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    let html = &page.html;
    assert!(html.contains("display: none;"), "{html}");
    assert!(html.contains("@media (max-width: 720px)"), "{html}");
    assert!(html.contains("display: inline-flex;"), "{html}");
}
