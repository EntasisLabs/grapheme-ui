//! Hydrate the static counter page.
//!
//! `grapheme-ui html` writes `index.html`. The wasm build finds `#gr-root`,
//! mounts the same `.gr` program, and patches that DOM when a control fires.
//! It does not create a canvas and it does not ask for WebGPU.
//!
//! ```text
//! cargo test -p hydrate-web
//! scripts/hydrate-build.sh
//! python3 -m http.server -d examples/hydrate 8000
//! ```

#[cfg(feature = "compiler")]
mod host;

#[cfg(target_arch = "wasm32")]
mod browser;

#[cfg(feature = "compiler")]
pub use host::label_after_hydrated_click;

/// Headless wasm entry. Node calls this; it does not need a document.
#[cfg(all(target_arch = "wasm32", feature = "compiler"))]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn hydrated_counter_label() -> String {
    label_after_hydrated_click()
}

/// Browser entry. Pass the `.gr` source, or an empty string to read `#gr-artifact` / `#gr-program`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn hydrate(source: &str) -> Result<(), wasm_bindgen::JsValue> {
    browser::hydrate(source)
}

/// Same attach as [`hydrate`], against a document the caller already holds.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn hydrate_in(document: &web_sys::Document, source: &str) -> Result<(), wasm_bindgen::JsValue> {
    browser::hydrate_in(document, source)
}

#[cfg(all(test, feature = "compiler"))]
mod tests {
    use grapheme_ui::html::{HtmlDom, HtmlSession};

    #[test]
    fn hydrated_click_updates_the_label() {
        assert_eq!(super::label_after_hydrated_click(), "Count: 1 (doubled: 2)");
    }

    #[test]
    fn checked_in_page_is_the_static_counter() {
        let html = include_str!("../index.html");
        let source = include_str!("../../counter/counter.gr");
        let marker = "<script type=\"text/grapheme\" id=\"gr-program\">";
        let rest = html.split_once(marker).expect("gr-program").1;
        let embedded = rest.split_once("</script>").expect("close").0;
        assert_eq!(lf(embedded).trim(), lf(source).trim());
        assert!(html.contains("data-gr-hydrate=\"pending\""));
        assert!(html.contains("data-gr-target-click=\"Increment\""));
        let dom = HtmlDom::parse(html).expect("parse");
        let session = HtmlSession::open(source, None, Some("CounterApp")).expect("session");
        let patches = session.reconcile(&dom).expect("reconcile");
        assert!(
            patches.is_empty(),
            "index.html drifted from the renderer: {patches:?}"
        );
    }

    fn lf(text: &str) -> String {
        text.replace("\r\n", "\n").replace('\r', "\n")
    }
}
