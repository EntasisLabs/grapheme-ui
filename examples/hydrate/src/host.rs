//! The counter click, driven the way the browser hydration does it.
//!
//! Render the static page, parse it, reconcile, then dispatch the Increment
//! button's `data-gr-on-click`. No document and no GPU.

use grapheme_ui::html::{HtmlDom, HtmlSession, PageMeta, render_str};

/// Static HTML, then one hydrated Increment. The label is the text node.
pub fn label_after_hydrated_click() -> String {
    let source = include_str!("../../counter/counter.gr");
    let page = render_str(
        source,
        Some(std::path::Path::new("examples/counter/counter.gr")),
        Some("CounterApp"),
        &PageMeta {
            title: Some("Counter".into()),
            ..PageMeta::default()
        },
    )
    .expect("render counter");
    let mut dom = HtmlDom::parse(&page.html).expect("parse static page");
    assert_eq!(dom.hydrate(), Some("pending"));
    let mut session = HtmlSession::open(source, None, Some("CounterApp")).expect("mount");
    let patches = session.reconcile(&dom).expect("reconcile");
    dom.apply(&patches).expect("apply reconcile");
    let event = dom
        .event_by_target("click", "Increment")
        .expect("increment button");
    let patches = session.dispatch(&event).expect("hydrated click");
    dom.apply(&patches).expect("apply click");
    dom.set_hydrate("done");
    assert_eq!(dom.hydrate(), Some("done"));
    assert!(dom.has_key("CounterView/actions/increment"));
    dom.text("CounterView/value").expect("label")
}
