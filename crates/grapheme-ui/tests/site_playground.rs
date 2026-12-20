//! End-to-end tests for the Grapheme-built `/playground` page.

use std::path::PathBuf;
use std::sync::Arc;

use grapheme_ui::browser::{BrowserEffects, HeadlessBrowserEffects, encode_share_payload};
use grapheme_ui::html::{DomEvent, HtmlDom, HtmlSession, PageMeta, RenderOptions, render_path};
use serde_json::json;

fn playground_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/site/playground.gr")
}

fn meta() -> PageMeta {
    PageMeta {
        title: Some("Playground · Grapheme".into()),
        description: Some("Write and run Grapheme in your browser.".into()),
        canonical: Some("https://grapheme-lang.org/playground".into()),
        lang: Some("en".into()),
        ..PageMeta::default()
    }
}

#[test]
fn playground_renders_code_editor_and_runs_examples() {
    let source = std::fs::read_to_string(playground_path()).expect("read playground.gr");
    let page = render_path(&playground_path(), Some("PlaygroundApp"), &meta())
        .expect("playground.gr renders");
    assert!(
        page.html.contains("data-gr-element=\"CodeEditor\""),
        "playground mounts CodeEditor"
    );
    assert!(
        page.html.contains("class=\"gr-editor-input\""),
        "CodeEditor emits editable textarea"
    );
    assert!(
        page.html.contains("class=\"gr-editor-hl\""),
        "CodeEditor emits syntax highlight overlay"
    );

    let fx = Arc::new(HeadlessBrowserEffects::with_url(
        "https://grapheme-lang.org/playground?example=csv",
    ));
    let mut dom = HtmlDom::parse(&page.html).expect("parse");
    let mut session = HtmlSession::open_with_effects(
        &source,
        Some(&playground_path()),
        Some("PlaygroundApp"),
        &RenderOptions::new(meta()),
        fx.clone(),
    )
    .expect("session");

    assert!(session.reconcile(&dom).expect("reconcile").is_empty());

    // Init should pick up `?example=csv` from browser.location().
    let patches = session.invoke_if_present("Init", None).expect("Init");
    dom.apply(&patches).expect("apply Init");
    assert!(
        session.body().contains("ActivePeople"),
        "Init loads csv example from ?example=csv"
    );

    // Run csv example.
    let run_btn = dom.event_by_target("click", "Run").expect("Run button");
    let patches = session.dispatch(&run_btn).expect("Run csv");
    dom.apply(&patches).expect("apply Run");
    assert!(
        session.body().contains("succeeded"),
        "csv run succeeded; body={}",
        session.body()
    );
    assert!(session.body().contains("Ada"), "csv output contains Ada");
    assert!(session.body().contains("Sam"), "csv output contains Sam");
    assert!(
        session.body().contains("Trace (4)"),
        "csv has 4 trace steps"
    );

    // Switch to Trace tab.
    let trace_tab = dom
        .event_by_target("click", "SetTabTrace")
        .expect("Trace tab");
    let patches = session.dispatch(&trace_tab).expect("Trace tab");
    dom.apply(&patches).expect("apply Trace");
    assert!(
        session.body().contains("csv.to_list"),
        "trace lists csv.to_list step"
    );

    // Switch to Raw tab.
    let raw_tab = dom.event_by_target("click", "SetTabRaw").expect("Raw tab");
    let patches = session.dispatch(&raw_tab).expect("Raw tab");
    dom.apply(&patches).expect("apply Raw");
    assert!(
        session.body().contains("artifact_id"),
        "raw JSON shows artifact_id"
    );

    // Load policy example and verify refusal.
    let patches = session
        .invoke_named("LoadExample", Some(json!({ "id": "policy" })))
        .expect("LoadExample policy");
    dom.apply(&patches).expect("apply policy");
    assert!(
        fx.location().search.contains("example=policy"),
        "LoadExample updates URL query"
    );
    let run_btn = dom.event_by_target("click", "Run").expect("Run button");
    let patches = session.dispatch(&run_btn).expect("Run policy");
    dom.apply(&patches).expect("apply Run policy");
    assert!(
        session.body().contains("outside the Wasm stdlib profile"),
        "policy fails closed with Wasm stdlib diagnostic"
    );

    // Edit source in CodeEditor and submit.
    let editor_key = dom
        .keys()
        .into_iter()
        .find(|key| key.ends_with("/code_editor"))
        .expect("code_editor key");
    let edited = "import core from \"grapheme/core\"\nquery Quick {\n  core.echo(message: \"from editor\")\n}\n";
    let patches = session
        .dispatch(&DomEvent {
            key: editor_key.clone(),
            name: "change".into(),
            action_id: String::new(),
            target: "SetSource".into(),
            payload: Some(json!({ "value": edited })),
        })
        .expect("edit source");
    dom.apply(&patches).expect("apply edit");

    let patches = session
        .dispatch(&DomEvent {
            key: editor_key,
            name: "submit".into(),
            action_id: String::new(),
            target: "Run".into(),
            payload: None,
        })
        .expect("submit Cmd+Enter");
    dom.apply(&patches).expect("apply submit");
    let state_tab = dom
        .event_by_target("click", "SetTabState")
        .expect("State tab");
    let patches = session.dispatch(&state_tab).expect("State tab");
    dom.apply(&patches).expect("apply State");
    assert!(
        session.body().contains("from editor"),
        "edited source ran and produced expected output"
    );

    // Click Share and verify URL hash + clipboard.
    let share_btn = dom.event_by_target("click", "Share").expect("Share button");
    let patches = session.dispatch(&share_btn).expect("Share");
    dom.apply(&patches).expect("apply Share");
    assert!(
        session.body().contains("Copied link"),
        "Share button confirms copy"
    );
    assert!(
        fx.location().hash.starts_with("#code="),
        "Share updates URL hash: {:?}",
        fx.location()
    );
    assert_eq!(fx.copied().len(), 1, "Share copies URL to clipboard");
}

#[test]
fn playground_init_decodes_shared_hash() {
    let source = std::fs::read_to_string(playground_path()).expect("read playground.gr");
    let shared_src = "import core from \"grapheme/core\"\nquery Shared($who: String = \"world\") {\n  core.echo(message: \"hi {$who}\")\n}\n";
    let shared_args = "{\"who\": \"wasm\"}";
    let hash = encode_share_payload(shared_src, shared_args);
    let url = format!("https://grapheme-lang.org/playground#code={hash}");

    let fx = Arc::new(HeadlessBrowserEffects::with_url(&url));
    let mut session = HtmlSession::open_with_effects(
        &source,
        Some(&playground_path()),
        Some("PlaygroundApp"),
        &RenderOptions::new(meta()),
        fx,
    )
    .expect("session");

    session.invoke_if_present("Init", None).expect("Init");
    assert!(
        session.body().contains("Shared"),
        "Init decoded shared source"
    );
    assert!(
        session.body().contains("args_editor"),
        "Init opened args editor when share included args"
    );

    session.invoke_named("Run", None).expect("Run shared");
    assert!(
        session.body().contains("hi wasm"),
        "shared program executed with decoded args"
    );
}

#[test]
fn playground_runs_all_eight_examples() {
    let source = std::fs::read_to_string(playground_path()).expect("read playground.gr");
    let mut session = HtmlSession::open_with(
        &source,
        Some(&playground_path()),
        Some("PlaygroundApp"),
        &RenderOptions::new(meta()),
    )
    .expect("session");

    let cases = [
        ("rollout", true, "checkout"),
        ("params", true, "hello grapheme"),
        ("tags", true, "after"),
        ("csv", true, "Ada"),
        ("totals", true, "49.75"),
        ("validate", true, "invalid"),
        ("yaml", true, "eu-west"),
        ("policy", false, "outside the Wasm stdlib profile"),
    ];
    for (id, should_succeed, expected) in cases {
        session
            .invoke_named("LoadExample", Some(json!({ "id": id })))
            .unwrap_or_else(|e| panic!("LoadExample({id}): {e}"));
        session
            .invoke_named("Run", None)
            .unwrap_or_else(|e| panic!("Run({id}): {e}"));
        let body = session.body();
        if should_succeed {
            assert!(body.contains("succeeded"), "{id} should succeed: {body}");
        } else {
            assert!(
                body.contains("fatal_failure"),
                "{id} should fail closed: {body}"
            );
        }
        assert!(
            body.contains(expected),
            "{id} output should contain '{expected}': {body}"
        );
    }
}

#[test]
fn docs_page_renders_and_toggles_contents_drawer() {
    let docs_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/site/docs.gr");
    let source = std::fs::read_to_string(&docs_path).expect("read docs.gr");
    let page = render_path(&docs_path, Some("DocsApp"), &meta()).expect("docs.gr renders");
    assert!(page.html.contains("data-gr-target-click=\"ToggleDocsNav\""));
    assert!(page.html.contains("data-gr-target-click=\"ToggleMenu\""));
    assert!(page.html.contains("Edit this page on GitHub"));

    let mut dom = HtmlDom::parse(&page.html).expect("parse");
    let mut session = HtmlSession::open_with(
        &source,
        Some(&docs_path),
        Some("DocsApp"),
        &RenderOptions::new(meta()),
    )
    .expect("session");
    assert!(session.reconcile(&dom).expect("reconcile").is_empty());
    assert!(!dom.keys().iter().any(|k| k.ends_with("/docs_drawer")));

    let open = dom
        .event_by_target("click", "ToggleDocsNav")
        .expect("Contents button");
    let patches = session.dispatch(&open).expect("open docs drawer");
    dom.apply(&patches).expect("apply open");
    assert!(dom.keys().iter().any(|k| k.ends_with("/docs_drawer")));
    assert_eq!(dom.text(&open.key).as_deref(), Some("Close"));

    let close = dom
        .event_by_target("click", "ToggleDocsNav")
        .expect("Close button");
    let patches = session.dispatch(&close).expect("close docs drawer");
    dom.apply(&patches).expect("apply close");
    assert!(!dom.keys().iter().any(|k| k.ends_with("/docs_drawer")));
}
