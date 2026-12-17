//! Hydration patches a static page in place. No window, no WebGPU.

use std::path::Path;

use grapheme_ui::html::{
    ControlReading, HtmlDom, HtmlSession, PageMeta, payload_from_control, render_str,
};

fn page(source: &str, title: &str) -> (String, String) {
    let html = render_str(
        source,
        Some(Path::new("hydrate.gr")),
        None,
        &PageMeta {
            title: Some(title.to_string()),
            ..PageMeta::default()
        },
    )
    .expect("render")
    .html;
    (source.to_string(), html)
}

#[test]
fn counter_click_patches_the_label() {
    let source = include_str!("../../../examples/counter/counter.gr");
    let (_source, html) = page(source, "Counter");
    let mut dom = HtmlDom::parse(&html).expect("parse");
    assert_eq!(dom.hydrate(), Some("pending"));
    assert_eq!(
        dom.text("CounterView/value").as_deref(),
        Some("Count: 0 (doubled: 0)")
    );

    let mut session = HtmlSession::open(source, None, Some("CounterApp")).expect("session");
    let patches = session.reconcile(&dom).expect("reconcile");
    assert!(
        patches.is_empty(),
        "a fresh static page should already match the session: {patches:?}"
    );

    let event = dom
        .event_by_target("click", "Increment")
        .expect("increment button");
    assert_eq!(event.key, "CounterView/actions/increment");
    assert!(event.action_id.contains("#click@"));
    assert!(event.payload.is_none());
    let patches = session.dispatch(&event).expect("dispatch");
    dom.apply(&patches).expect("apply");
    dom.set_hydrate("done");

    assert_eq!(
        dom.text("CounterView/value").as_deref(),
        Some("Count: 1 (doubled: 2)")
    );
    assert!(dom.has_key("CounterView/actions/increment"));
    assert_eq!(
        dom.attr("CounterView/actions/increment", "data-gr-target-click"),
        Some("Increment")
    );
    assert_eq!(dom.hydrate(), Some("done"));
    assert!(
        !patches
            .iter()
            .any(|patch| matches!(patch, grapheme_ui::html::DomPatch::Remove { key } if key.contains("increment"))),
        "the button stays: {patches:?}"
    );

    let event = dom
        .event_by_target("click", "Increment")
        .expect("increment still bound");
    let patches = session.dispatch(&event).expect("second click");
    dom.apply(&patches).expect("apply");
    assert_eq!(
        dom.text("CounterView/value").as_deref(),
        Some("Count: 2 (doubled: 4)")
    );
}

#[test]
fn conditional_text_is_inserted_and_removed() {
    let source = r#"
state Box {
  mode: String = "closed"
}

mutation Open on Box { apply { mode: "open" } }
mutation Close on Box { apply { mode: "closed" } }

view BoxView on Box {
  Column {
    value: Text($mode)
    open: Button(label: "Open") { on click: Open }
    close: Button(label: "Close") { on click: Close }
    if $mode == "open" {
      extra: Text("open")
    }
  }
}

glyph BoxApp on Box { BoxView }
"#;
    let html = render_str(source, None, None, &PageMeta::default())
        .expect("render")
        .html;
    let mut dom = HtmlDom::parse(&html).expect("parse");
    assert!(!dom.has_key("BoxView/extra"));
    let mut session = HtmlSession::open(source, None, None).expect("session");
    assert!(session.reconcile(&dom).expect("reconcile").is_empty());

    let event = dom.event_by_target("click", "Open").expect("open");
    dom.apply(&session.dispatch(&event).expect("open"))
        .expect("apply");
    assert_eq!(dom.text("BoxView/$if/extra").as_deref(), Some("open"));
    assert!(dom.has_key("BoxView/value"));

    let event = dom.event_by_target("click", "Close").expect("close");
    dom.apply(&session.dispatch(&event).expect("close"))
        .expect("apply");
    assert!(!dom.has_key("BoxView/$if/extra"));
    assert!(dom.has_key("BoxView/open"));
}

#[test]
fn switch_change_sets_the_checkbox() {
    let source = include_str!("../../../examples/glass-panel.gr");
    let html = render_str(source, None, None, &PageMeta::default())
        .expect("render")
        .html;
    let mut dom = HtmlDom::parse(&html).expect("parse");
    let mut session = HtmlSession::open(source, None, None).expect("session");
    assert!(session.reconcile(&dom).expect("reconcile").is_empty());
    assert!(!dom.control_flag("PanelView/card/power", "input", "checked"));

    let mut event = dom.event_by_target("change", "SetOn").expect("switch");
    event.payload = payload_from_control(
        "value",
        &ControlReading {
            input_type: "checkbox".into(),
            value: String::new(),
            checked: true,
        },
    )
    .expect("payload");
    dom.apply(&session.dispatch(&event).expect("change"))
        .expect("apply");
    assert!(dom.control_flag("PanelView/card/power", "input", "checked"));

    let mut event = dom
        .event_by_key("change", "PanelView/card/level")
        .expect("slider");
    event.payload = payload_from_control(
        "value",
        &ControlReading {
            input_type: "range".into(),
            value: "55".into(),
            checked: false,
        },
    )
    .expect("payload");
    dom.apply(&session.dispatch(&event).expect("slide"))
        .expect("apply");
    assert_eq!(
        dom.control_attr("PanelView/card/level", "input", "value"),
        Some("55")
    );
}

#[test]
fn a_crlf_page_does_not_rewrite_the_stylesheet() {
    let source = include_str!("../../../examples/counter/counter.gr");
    let html = render_str(
        source,
        Some(Path::new("examples/counter/counter.gr")),
        Some("CounterApp"),
        &PageMeta {
            title: Some("Counter".into()),
            ..PageMeta::default()
        },
    )
    .expect("render")
    .html
    .replace('\n', "\r\n");
    let dom = HtmlDom::parse(&html).expect("parse");
    let session = HtmlSession::open(source, None, Some("CounterApp")).expect("session");
    let patches = session.reconcile(&dom).expect("reconcile");
    assert!(
        patches.is_empty(),
        "CRLF line endings are not a stylesheet change: {patches:?}"
    );
}

#[test]
fn reading_surface_html_reconciles() {
    let source = include_str!("../../../examples/content-page.gr");
    let page = render_str(
        source,
        Some(Path::new("examples/content-page.gr")),
        Some("PageApp"),
        &PageMeta {
            title: Some("Grapheme".into()),
            ..PageMeta::default()
        },
    )
    .expect("render");
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    let dom = HtmlDom::parse(&page.html).expect("parse reading html");
    assert_eq!(
        dom.attr("PageView/body/docs", "href"),
        Some("https://grapheme-lang.org/docs/quickstart")
    );
    assert!(dom.has_key("PageView/body/copy"));
    assert!(dom.has_key("PageView/body/sample"));
    assert_eq!(dom.attr("PageView/body/mark", "alt"), Some("Grapheme mark"));
    assert_eq!(
        dom.attr("PageView/body/sample", "data-gr-element"),
        Some("CodeBlock")
    );
    let session = HtmlSession::open(source, None, Some("PageApp")).expect("session");
    let patches = session.reconcile(&dom).expect("reconcile");
    assert!(
        patches.is_empty(),
        "reading-surface HTML should match the session: {patches:?}"
    );
}

#[test]
fn rich_link_and_grid_hydrate_in_place() {
    let source = r#"
state Page {
  name: String = "grapheme"
}

mutation Rename on Page { apply { name: "mark" } }

view PageView on Page {
  Column {
    brand: Link(href: "https://grapheme-lang.org/", label: "grapheme home") {
      word: Text(content: $name, role: "label")
    }
    cols: Grid(columns: [1.4, 1]) {
      style { width: fill, gap: 16 }
      a: Text(content: "Learn")
      b: Text(content: "Use")
    }
    go: Button(label: "Rename") { on click: Rename }
  }
}

glyph PageApp on Page { PageView }
"#;
    let html = render_str(source, None, Some("PageApp"), &PageMeta::default())
        .expect("render")
        .html;
    let mut dom = HtmlDom::parse(&html).expect("parse");
    assert_eq!(
        dom.attr("PageView/brand", "aria-label"),
        Some("grapheme home")
    );
    assert_eq!(
        dom.attr("PageView/brand", "href"),
        Some("https://grapheme-lang.org/")
    );
    assert_eq!(dom.text("PageView/brand/word").as_deref(), Some("grapheme"));
    assert_eq!(dom.attr("PageView/cols", "data-gr-element"), Some("Grid"));
    assert!(html.contains("grid-template-columns: 1.4fr 1fr"));

    let mut session = HtmlSession::open(source, None, Some("PageApp")).expect("session");
    assert!(
        session.reconcile(&dom).expect("reconcile").is_empty(),
        "the static rich link and grid should match the session"
    );

    let event = dom.event_by_target("click", "Rename").expect("rename");
    dom.apply(&session.dispatch(&event).expect("rename"))
        .expect("apply");
    assert_eq!(dom.text("PageView/brand/word").as_deref(), Some("mark"));
    assert_eq!(
        dom.attr("PageView/brand", "aria-label"),
        Some("grapheme home")
    );
    assert_eq!(
        dom.attr("PageView/brand", "href"),
        Some("https://grapheme-lang.org/")
    );
    assert!(dom.has_key("PageView/cols/a"));
    assert!(dom.has_key("PageView/cols/b"));
}
