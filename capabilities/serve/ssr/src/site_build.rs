//! Pure-Rust static site builder steps for `grapheme-lang.org`.
//!
//! Driven by the Grapheme build workflow (`scripts/site-build/build.gr`):
//! this Wasm module performs zero I/O and returns the next policy-gated
//! `fs.*` or `compiler.eval_store` action for the `.gr` orchestrator to run.

use grapheme_ui::html::{HtmlSession, PageMeta, RenderOptions};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

const GH: &str = "https://github.com/EntasisLabs/grapheme";
const ORIGIN: &str = "https://grapheme-lang.org";

const HEAD_LINKS: [&str; 3] = [
    r#"<link rel="preconnect" href="https://fonts.googleapis.com">"#,
    r#"<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>"#,
    r#"<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;500&family=IBM+Plex+Sans:wght@400;500;600&display=swap">"#,
];

struct DocNavEntry {
    slug: &'static str,
    title: &'static str,
    section: &'static str,
    rel_file: &'static str,
}

const DOC_NAV: &[DocNavEntry] = &[
    DocNavEntry {
        slug: "why-grapheme",
        title: "Why Grapheme",
        section: "Start",
        rel_file: "why-grapheme.md",
    },
    DocNavEntry {
        slug: "quickstart",
        title: "Quickstart",
        section: "Start",
        rel_file: "quickstart.md",
    },
    DocNavEntry {
        slug: "hero-workflow",
        title: "Hero workflow",
        section: "Start",
        rel_file: "hero-workflow.md",
    },
    DocNavEntry {
        slug: "language-tour",
        title: "Language tour",
        section: "Language",
        rel_file: "language-tour.md",
    },
    DocNavEntry {
        slug: "capabilities",
        title: "Capabilities & packages",
        section: "Language",
        rel_file: "capabilities.md",
    },
    DocNavEntry {
        slug: "playbooks",
        title: "Playbooks",
        section: "Language",
        rel_file: "playbooks.md",
    },
    DocNavEntry {
        slug: "faq",
        title: "FAQ",
        section: "Language",
        rel_file: "faq.md",
    },
    DocNavEntry {
        slug: "tutorials",
        title: "Tutorials",
        section: "Learn",
        rel_file: "tutorials/README.md",
    },
    DocNavEntry {
        slug: "tutorials/01-first-value",
        title: "01 · First value",
        section: "Learn",
        rel_file: "tutorials/01-first-value.md",
    },
    DocNavEntry {
        slug: "tutorials/02-language-core",
        title: "02 · Language core",
        section: "Learn",
        rel_file: "tutorials/02-language-core.md",
    },
    DocNavEntry {
        slug: "tutorials/03-control-flow-and-state",
        title: "03 · Control flow",
        section: "Learn",
        rel_file: "tutorials/03-control-flow-and-state.md",
    },
    DocNavEntry {
        slug: "tutorials/04-integrations-and-policy",
        title: "04 · Integrations",
        section: "Learn",
        rel_file: "tutorials/04-integrations-and-policy.md",
    },
    DocNavEntry {
        slug: "tutorials/05-debugging-and-operations",
        title: "05 · Debugging",
        section: "Learn",
        rel_file: "tutorials/05-debugging-and-operations.md",
    },
    DocNavEntry {
        slug: "tutorials/06-realworld-scenarios",
        title: "06 · Real-world",
        section: "Learn",
        rel_file: "tutorials/06-realworld-scenarios.md",
    },
    DocNavEntry {
        slug: "tutorials/07-adoption-playbook",
        title: "07 · Adoption",
        section: "Learn",
        rel_file: "tutorials/07-adoption-playbook.md",
    },
    DocNavEntry {
        slug: "tutorials/08-weekly-kpi-build-along",
        title: "08 · Weekly KPI",
        section: "Learn",
        rel_file: "tutorials/08-weekly-kpi-build-along.md",
    },
    DocNavEntry {
        slug: "tutorials/09-support-triage-build-along",
        title: "09 · Support triage",
        section: "Learn",
        rel_file: "tutorials/09-support-triage-build-along.md",
    },
    DocNavEntry {
        slug: "tutorials/10-invoice-intake-build-along",
        title: "10 · Invoice intake",
        section: "Learn",
        rel_file: "tutorials/10-invoice-intake-build-along.md",
    },
];

const STATIC_ASSETS: &[&str] = &["favicon.svg", "og.png", "CNAME"];

struct TopPageSpec {
    src_file: &'static str,
    glyph: &'static str,
    out_rel: &'static str,
    title: &'static str,
    description: &'static str,
    canonical: &'static str,
    favicon: &'static str,
    include_social: bool,
}

const TOP_PAGES: &[TopPageSpec] = &[
    TopPageSpec {
        src_file: "landing.gr",
        glyph: "LandingApp",
        out_rel: "index.html",
        title: "Grapheme — a typed language for governed workflows, reactive UI, and full-stack apps",
        description: "Grapheme compiles .gr programs to a verified artifact with capability-gated side effects, renderer-free reactive UI, and mounted external capabilities like grapheme serve. Runs native, in WASI, or in your browser.",
        canonical: "https://grapheme-lang.org/",
        favicon: "favicon.svg",
        include_social: true,
    },
    TopPageSpec {
        src_file: "playground.gr",
        glyph: "PlaygroundApp",
        out_rel: "playground/index.html",
        title: "Playground · Grapheme",
        description: "Write and run Grapheme in your browser. The compiler and runtime execute in Wasm — no server.",
        canonical: "https://grapheme-lang.org/playground",
        favicon: "/favicon.svg",
        include_social: true,
    },
    TopPageSpec {
        src_file: "not_found.gr",
        glyph: "NotFoundApp",
        out_rel: "404.html",
        title: "Not found · Grapheme",
        description: "That route does not exist on grapheme-lang.org.",
        canonical: "https://grapheme-lang.org/404.html",
        favicon: "/favicon.svg",
        include_social: false,
    },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    CopyAssetRead,
    CopyAssetWrite,
    TopPageRead,
    TopPageCompile,
    TopPageWrite,
    DocsTemplateRead,
    DocRead,
    DocCompile,
    DocWrite,
    EmitStatic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BuildState {
    site_dir: String,
    out_dir: String,
    docs_dir: Option<String>,
    phase: Phase,
    index: usize,
    #[serde(default)]
    docs_template: Option<String>,
    #[serde(default)]
    pending_source: Option<String>,
    #[serde(default)]
    pending_desc: Option<String>,
    #[serde(default)]
    sitemap_urls: Vec<String>,
    #[serde(default)]
    pages_written: usize,
    #[serde(default)]
    assets_written: usize,
}

pub fn op_site_build_init(args: &JsonValue) -> Result<JsonValue, String> {
    let ctx = args.get("context").unwrap_or(args);
    let mut site_dir = "examples/site".to_string();
    let mut out_dir = "site-out".to_string();
    let mut docs_dir: Option<String> = None;

    if let Some(cfg) = ctx.get("config").and_then(JsonValue::as_object) {
        if let Some(s) = cfg.get("site_dir").and_then(JsonValue::as_str) {
            site_dir = s.to_string();
        }
        if let Some(s) = cfg.get("out_dir").and_then(JsonValue::as_str) {
            out_dir = s.to_string();
        }
        if let Some(s) = cfg
            .get("docs_dir")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
        {
            docs_dir = Some(s.to_string());
        }
    }

    if let Some(cli_args) = ctx.get("cli_args").and_then(JsonValue::as_array) {
        let strs: Vec<&str> = cli_args.iter().filter_map(JsonValue::as_str).collect();
        let mut i = 0;
        while i < strs.len() {
            match strs[i] {
                "--site-dir" => {
                    let val = strs
                        .get(i + 1)
                        .ok_or("--site-dir requires a directory path")?;
                    site_dir = (*val).to_string();
                    i += 2;
                }
                "--out" => {
                    let val = strs.get(i + 1).ok_or("--out requires a directory path")?;
                    out_dir = (*val).to_string();
                    i += 2;
                }
                "--docs-dir" => {
                    let val = strs
                        .get(i + 1)
                        .ok_or("--docs-dir requires a directory path")?;
                    if !val.is_empty() {
                        docs_dir = Some((*val).to_string());
                    }
                    i += 2;
                }
                other => {
                    return Err(format!(
                        "unknown argument '{other}' for `grapheme site-build` (supported: --site-dir, --out, --docs-dir)"
                    ));
                }
            }
        }
    }

    let state = BuildState {
        site_dir: site_dir.trim_end_matches('/').to_string(),
        out_dir: out_dir.trim_end_matches('/').to_string(),
        docs_dir: docs_dir.map(|d| d.trim_end_matches('/').to_string()),
        phase: Phase::CopyAssetRead,
        index: 0,
        docs_template: None,
        pending_source: None,
        pending_desc: None,
        sitemap_urls: vec![format!("{ORIGIN}/"), format!("{ORIGIN}/playground")],
        pages_written: 0,
        assets_written: 0,
    };

    let first_asset = STATIC_ASSETS[0];
    let path = format!("{}/{}", state.site_dir, first_asset);
    Ok(json!({
        "action": "read_base64",
        "path": path,
        "build_state": state,
    }))
}

pub fn op_site_build_step(args: &JsonValue) -> Result<JsonValue, String> {
    let raw_state = args
        .get("state")
        .ok_or("site_build_step requires 'state'")?;
    let result = args
        .get("result")
        .ok_or("site_build_step requires 'result'")?;
    let mut state: BuildState = serde_json::from_value(raw_state.clone())
        .map_err(|e| format!("decode build_state: {e}"))?;

    match state.phase {
        Phase::CopyAssetRead => {
            let b64 = result
                .get("content_base64")
                .and_then(JsonValue::as_str)
                .ok_or("expected content_base64 from fs.read_base64")?;
            let asset = STATIC_ASSETS[state.index];
            let dest = format!("{}/{}", state.out_dir, asset);
            state.phase = Phase::CopyAssetWrite;
            Ok(json!({
                "action": "write_base64",
                "path": dest,
                "content_base64": b64,
                "build_state": state,
            }))
        }
        Phase::CopyAssetWrite => {
            state.assets_written += 1;
            state.index += 1;
            if state.index < STATIC_ASSETS.len() {
                let asset = STATIC_ASSETS[state.index];
                let src = format!("{}/{}", state.site_dir, asset);
                state.phase = Phase::CopyAssetRead;
                return Ok(json!({
                    "action": "read_base64",
                    "path": src,
                    "build_state": state,
                }));
            }
            // Start top-level pages.
            state.phase = Phase::TopPageRead;
            state.index = 0;
            let page = &TOP_PAGES[0];
            Ok(json!({
                "action": "read_file",
                "path": format!("{}/{}", state.site_dir, page.src_file),
                "build_state": state,
            }))
        }
        Phase::TopPageRead => {
            let source = result
                .get("content")
                .and_then(JsonValue::as_str)
                .ok_or("expected content from fs.read_file")?
                .to_string();
            let page = &TOP_PAGES[state.index];
            state.pending_source = Some(source.clone());
            state.phase = Phase::TopPageCompile;
            Ok(json!({
                "action": "compile_store",
                "source": source,
                "glyph": page.glyph,
                "build_state": state,
            }))
        }
        Phase::TopPageCompile => {
            ensure_compile_ok(result, TOP_PAGES[state.index].src_file)?;
            let page = &TOP_PAGES[state.index];
            let source = state
                .pending_source
                .take()
                .ok_or("missing pending_source for top page")?;
            let meta = top_page_meta(page);
            let html = render_and_inject(
                result,
                Some(page.glyph),
                &meta,
                &source,
                page.src_file == "landing.gr",
            )?;
            let dest = format!("{}/{}", state.out_dir, page.out_rel);
            state.phase = Phase::TopPageWrite;
            Ok(json!({
                "action": "write_file",
                "path": dest,
                "content": html,
                "build_state": state,
            }))
        }
        Phase::TopPageWrite => {
            state.pages_written += 1;
            state.index += 1;
            if state.index < TOP_PAGES.len() {
                let page = &TOP_PAGES[state.index];
                state.phase = Phase::TopPageRead;
                return Ok(json!({
                    "action": "read_file",
                    "path": format!("{}/{}", state.site_dir, page.src_file),
                    "build_state": state,
                }));
            }
            if state.docs_dir.is_some() {
                state.phase = Phase::DocsTemplateRead;
                state.index = 0;
                return Ok(json!({
                    "action": "read_file",
                    "path": format!("{}/docs.gr", state.site_dir),
                    "build_state": state,
                }));
            }
            start_emit_static(state)
        }
        Phase::DocsTemplateRead => {
            let template = result
                .get("content")
                .and_then(JsonValue::as_str)
                .ok_or("expected content from docs.gr read")?
                .to_string();
            state.docs_template = Some(template);
            state.phase = Phase::DocRead;
            state.index = 0;
            let docs_dir = state
                .docs_dir
                .as_deref()
                .ok_or("missing docs_dir during docs build")?;
            let entry = &DOC_NAV[0];
            Ok(json!({
                "action": "read_file",
                "path": format!("{docs_dir}/{}", entry.rel_file),
                "build_state": state,
            }))
        }
        Phase::DocRead => {
            let raw_md = result
                .get("content")
                .and_then(JsonValue::as_str)
                .ok_or("expected markdown content from fs.read_file")?;
            let template = state
                .docs_template
                .as_deref()
                .ok_or("missing docs_template")?;
            let idx = state.index;
            let entry = &DOC_NAV[idx];
            let body_md = strip_leading_h1(&rewrite_doc_links(raw_md));
            let desc = first_paragraph(&body_md);

            let (prev_title, prev_href) = if idx > 0 {
                let p = &DOC_NAV[idx - 1];
                (p.title.to_string(), format!("/docs/{}", p.slug))
            } else {
                (String::new(), String::new())
            };
            let (next_title, next_href) = if idx + 1 < DOC_NAV.len() {
                let n = &DOC_NAV[idx + 1];
                (n.title.to_string(), format!("/docs/{}", n.slug))
            } else {
                (String::new(), String::new())
            };
            let edit_href = format!("{GH}/blob/main/docs/{}", entry.rel_file);

            let stamped = stamp_doc_template(
                template,
                &[
                    ("DOC_SLUG", entry.slug),
                    ("DOC_SECTION", entry.section),
                    ("DOC_TITLE", entry.title),
                    ("DOC_PREV_TITLE", &prev_title),
                    ("DOC_PREV_HREF", &prev_href),
                    ("DOC_NEXT_TITLE", &next_title),
                    ("DOC_NEXT_HREF", &next_href),
                    ("DOC_EDIT_HREF", &edit_href),
                ],
                &body_md,
            );
            state.pending_source = Some(stamped.clone());
            state.pending_desc = Some(desc);
            state.phase = Phase::DocCompile;
            Ok(json!({
                "action": "compile_store",
                "source": stamped,
                "glyph": "DocsApp",
                "build_state": state,
            }))
        }
        Phase::DocCompile => {
            let entry = &DOC_NAV[state.index];
            ensure_compile_ok(result, entry.rel_file)?;
            let stamped = state
                .pending_source
                .take()
                .ok_or("missing pending_source for doc page")?;
            let desc = state
                .pending_desc
                .take()
                .unwrap_or_else(|| "Grapheme documentation.".to_string());
            let canonical = format!("{ORIGIN}/docs/{}", entry.slug);
            let meta = doc_page_meta(entry.title, &desc, &canonical);
            let html = render_and_inject(result, Some("DocsApp"), &meta, &stamped, false)?;
            state.sitemap_urls.push(canonical);
            state.phase = Phase::DocWrite;
            let dest = format!("{}/docs/{}/index.html", state.out_dir, entry.slug);
            Ok(json!({
                "action": "write_file",
                "path": dest,
                "content": html,
                "build_state": state,
            }))
        }
        Phase::DocWrite => {
            state.pages_written += 1;
            state.index += 1;
            if state.index < DOC_NAV.len() {
                let docs_dir = state
                    .docs_dir
                    .as_deref()
                    .ok_or("missing docs_dir during docs build")?;
                let entry = &DOC_NAV[state.index];
                state.phase = Phase::DocRead;
                return Ok(json!({
                    "action": "read_file",
                    "path": format!("{docs_dir}/{}", entry.rel_file),
                    "build_state": state,
                }));
            }
            state.docs_template = None;
            start_emit_static(state)
        }
        Phase::EmitStatic => {
            state.assets_written += 1;
            state.index += 1;
            emit_static_step(state)
        }
    }
}

fn start_emit_static(mut state: BuildState) -> Result<JsonValue, String> {
    state.phase = Phase::EmitStatic;
    state.index = 0;
    emit_static_step(state)
}

fn emit_static_step(state: BuildState) -> Result<JsonValue, String> {
    match state.index {
        0 => {
            let dest = format!("{}/.nojekyll", state.out_dir);
            Ok(json!({
                "action": "write_file",
                "path": dest,
                "content": "",
                "build_state": state,
            }))
        }
        1 => {
            let dest = format!("{}/docs/index.html", state.out_dir);
            let redirect_html = r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8">
    <meta http-equiv="refresh" content="0; url=/docs/why-grapheme">
    <link rel="canonical" href="https://grapheme-lang.org/docs/why-grapheme">
    <title>Docs · Grapheme</title>
    <script>window.location.replace("/docs/why-grapheme");</script>
  </head>
  <body>
    <p>Redirecting to <a href="/docs/why-grapheme">/docs/why-grapheme</a>…</p>
  </body>
</html>
"#;
            Ok(json!({
                "action": "write_file",
                "path": dest,
                "content": redirect_html,
                "build_state": state,
            }))
        }
        2 => {
            let dest = format!("{}/robots.txt", state.out_dir);
            let robots = format!("User-agent: *\nAllow: /\nSitemap: {ORIGIN}/sitemap.xml\n");
            Ok(json!({
                "action": "write_file",
                "path": dest,
                "content": robots,
                "build_state": state,
            }))
        }
        3 => {
            let dest = format!("{}/sitemap.xml", state.out_dir);
            let items: Vec<String> = state
                .sitemap_urls
                .iter()
                .map(|u| format!("  <url><loc>{u}</loc></url>"))
                .collect();
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n{}\n</urlset>\n",
                items.join("\n")
            );
            Ok(json!({
                "action": "write_file",
                "path": dest,
                "content": xml,
                "build_state": state,
            }))
        }
        _ => {
            let msg = format!(
                "Built {} HTML pages and {} static files in {}/ via Grapheme build workflow",
                state.pages_written, state.assets_written, state.out_dir
            );
            Ok(json!({
                "action": "done",
                "pages_written": state.pages_written,
                "assets_written": state.assets_written,
                "message": msg,
            }))
        }
    }
}

fn ensure_compile_ok(result: &JsonValue, label: &str) -> Result<(), String> {
    if result.get("ok").and_then(JsonValue::as_bool) == Some(true) {
        return Ok(());
    }
    let diag = result
        .get("diagnostic")
        .and_then(JsonValue::as_str)
        .unwrap_or("compile_store failed");
    Err(format!("compile '{label}' failed: {diag}"))
}

fn common_head() -> Vec<String> {
    HEAD_LINKS.iter().map(|s| (*s).to_string()).collect()
}

fn top_page_meta(spec: &TopPageSpec) -> PageMeta {
    let mut meta = PageMeta {
        title: Some(spec.title.to_string()),
        description: Some(spec.description.to_string()),
        canonical: Some(spec.canonical.to_string()),
        lang: Some("en".to_string()),
        favicon: Some(spec.favicon.to_string()),
        site_name: Some("Grapheme".to_string()),
        theme_color: Some("#1f3528".to_string()),
        theme_color_dark: Some("#141a16".to_string()),
        head: common_head(),
        ..PageMeta::default()
    };
    if spec.include_social {
        meta.og_title = Some(spec.title.to_string());
        meta.og_description = Some(spec.description.to_string());
        meta.og_image = Some(format!("{ORIGIN}/og.png"));
        meta.og_image_width = Some(1200);
        meta.og_image_height = Some(630);
        meta.og_image_alt = Some(spec.title.to_string());
        meta.og_url = Some(spec.canonical.to_string());
        meta.og_type = Some("website".to_string());
        meta.twitter_card = Some("summary_large_image".to_string());
    }
    meta
}

fn doc_page_meta(title: &str, desc: &str, canonical: &str) -> PageMeta {
    let page_title = format!("{title} · Grapheme Docs");
    PageMeta {
        title: Some(page_title.clone()),
        description: Some(desc.to_string()),
        canonical: Some(canonical.to_string()),
        lang: Some("en".to_string()),
        og_title: Some(page_title.clone()),
        og_description: Some(desc.to_string()),
        og_image: Some(format!("{ORIGIN}/og.png")),
        og_image_width: Some(1200),
        og_image_height: Some(630),
        og_image_alt: Some(page_title),
        og_url: Some(canonical.to_string()),
        og_type: Some("article".to_string()),
        site_name: Some("Grapheme".to_string()),
        twitter_card: Some("summary_large_image".to_string()),
        theme_color: Some("#1f3528".to_string()),
        theme_color_dark: Some("#141a16".to_string()),
        favicon: Some("/favicon.svg".to_string()),
        head: common_head(),
        ..PageMeta::default()
    }
}

fn render_and_inject(
    compile_result: &JsonValue,
    glyph: Option<&str>,
    meta: &PageMeta,
    source: &str,
    rndr: bool,
) -> Result<String, String> {
    let artifact_val = compile_result
        .get("artifact")
        .filter(|v| v.is_object())
        .ok_or("compile_store result missing 'artifact'")?;
    let artifact: grapheme_artifact::ArtifactEnvelope =
        serde_json::from_value(artifact_val.clone())
            .map_err(|e| format!("decode artifact: {e}"))?;
    let options = RenderOptions::new(meta.clone());
    let session =
        HtmlSession::open_artifact(artifact, glyph, &options).map_err(|e| format!("mount: {e}"))?;
    let page = session
        .render_document(meta)
        .map_err(|e| format!("render html: {e}"))?;
    inject_site_hydration(&page.html, source, rndr)
}

/// Add the program and the script that runs it to a rendered page. With `rndr`,
/// `/rndr/site.js` is asked to draw the page before the HTML is hydrated.
pub fn inject_site_hydration(page: &str, source: &str, rndr: bool) -> Result<String, String> {
    if source.to_ascii_lowercase().contains("</script>") {
        return Err("embedded .gr source contains </script>".to_string());
    }
    if !page.contains("</head>") || !page.contains("</body>") {
        return Err("rendered HTML is missing </head> or </body>".to_string());
    }

    const HEAD_FALLBACK: &str = r#"    <style data-gr-fallback>
      @media (max-width: 720px) {
        #gr-root[data-gr-error] [data-gr-target-click="ToggleMenu"] { display: none !important; }
        #gr-root[data-gr-error] header nav.gr-row { display: flex !important; flex-wrap: wrap; }
      }
      @media (max-width: 860px) {
        #gr-root[data-gr-error] [data-gr-target-click="ToggleDocsNav"] { display: none !important; }
      }
    </style>
    <noscript>
      <style>
        @media (max-width: 720px) {
          [data-gr-target-click="ToggleMenu"] { display: none !important; }
          header nav.gr-row { display: flex !important; flex-wrap: wrap; }
        }
        @media (max-width: 860px) {
          [data-gr-target-click="ToggleDocsNav"] { display: none !important; }
        }
      </style>
    </noscript>
"#;

    // rndr draws the page when it can. The hydration bundle is only fetched
    // for the HTML, which a click before rndr is ready also settles for.
    let takeover = if rndr {
        r#"      const drawn = await import("/rndr/site.js").then((site) => {
        site.hooks.html = hydrateHtml;
        return site.start(() => pending.length > 0);
      }).catch(() => false);
      if (!drawn) hydrateHtml();
"#
    } else {
        "      hydrateHtml();\n"
    };
    let snippet = format!(
        r#"    <script type="text/grapheme" id="gr-program">
{source}</script>
    <script type="module">
      const source = document.getElementById("gr-program").textContent;
      const root = document.getElementById("gr-root");
      const pending = [];
      const capture = (event) => {{
        const target = event.target instanceof Element ? event.target.closest("[data-gr-events]") : null;
        if (target) pending.push(target);
      }};
      if (root) root.addEventListener("click", capture);
      const hydrateHtml = () => import("/pkg/hydrate_web.js").then(async ({{ default: init, hydrate }}) => {{
        await init();
        if (root) root.removeEventListener("click", capture);
        hydrate(source);
        for (const el of pending.splice(0)) el.click();
      }}).catch((err) => {{
        if (root) {{
          root.removeEventListener("click", capture);
          root.setAttribute("data-gr-error", String(err));
        }}
      }});
{takeover}    </script>
"#
    );

    let mut html = page.to_string();
    if !html.contains("data-gr-fallback") {
        html = html.replacen("  </head>", &format!("{HEAD_FALLBACK}  </head>"), 1);
    }
    if !html.contains(r#"id="gr-program""#) {
        html = html.replacen("  </body>", &format!("{snippet}  </body>"), 1);
    }
    Ok(html)
}

pub fn rewrite_doc_links(source: &str) -> String {
    let mut s = source.to_string();
    // 1. Backtick-quoted tutorial filenames (`01-first-value.md` -> [First value](/docs/tutorials/01-first-value)).
    for entry in DOC_NAV {
        if let Some(name) = entry.slug.strip_prefix("tutorials/") {
            let clean_title = entry
                .title
                .split_once(" · ")
                .map(|(_, rest)| rest)
                .unwrap_or(entry.title);
            let needle = format!("`{name}.md`");
            let repl = format!("[{clean_title}](/docs/tutorials/{name})");
            s = s.replace(&needle, &repl);
        }
    }

    // 2. Repo-relative directory prefixes inside markdown links.
    s = s.replace("](../examples/", &format!("]({GH}/tree/main/examples/"));
    s = s.replace("](examples/", &format!("]({GH}/tree/main/examples/"));
    s = s.replace(
        "](docs/internal/",
        &format!("]({GH}/tree/main/docs/internal/"),
    );
    s = s.replace(
        "](../docs/internal/",
        &format!("]({GH}/tree/main/docs/internal/"),
    );

    // 3. Rewrite markdown `](target)` links pointing to CHANGELOG.md or local `.md` docs.
    let mut out = String::with_capacity(s.len());
    let mut cursor = 0;
    while let Some(rel) = s[cursor..].find("](") {
        let open = cursor + rel;
        out.push_str(&s[cursor..open + 2]);
        let target_start = open + 2;
        let Some(close_rel) = s[target_start..].find(')') else {
            out.push_str(&s[target_start..]);
            cursor = s.len();
            break;
        };
        let target_end = target_start + close_rel;
        let target = &s[target_start..target_end];
        out.push_str(&rewrite_single_link_target(target));
        out.push(')');
        cursor = target_end + 1;
    }
    if cursor < s.len() {
        out.push_str(&s[cursor..]);
    }
    out
}

fn rewrite_single_link_target(target: &str) -> String {
    let (path_part, anchor) = match target.find('#') {
        Some(idx) => (&target[..idx], &target[idx..]),
        None => (target, ""),
    };
    if path_part == "../CHANGELOG.md" {
        return format!("{GH}/blob/main/CHANGELOG.md{anchor}");
    }
    if let Some(stem) = path_part
        .strip_prefix("docs/")
        .and_then(|p| p.strip_suffix(".md"))
        && !stem.is_empty()
    {
        return format!("/docs/{stem}{anchor}");
    }
    if let Some(stem) = path_part
        .strip_prefix("./")
        .and_then(|p| p.strip_suffix(".md"))
        && !stem.is_empty()
    {
        return format!("/docs/{stem}{anchor}");
    }
    if let Some(stem) = path_part.strip_suffix(".md")
        && !stem.is_empty()
        && !stem.contains('/')
        && !stem.contains(':')
    {
        return format!("/docs/{stem}{anchor}");
    }
    target.to_string()
}

pub fn strip_leading_h1(md: &str) -> String {
    let lines: Vec<&str> = md.lines().collect();
    let mut i = 0;
    while i < lines.len() && lines[i].trim().is_empty() {
        i += 1;
    }
    if i < lines.len()
        && let Some(rest) = lines[i].strip_prefix('#')
        && rest.starts_with(|c: char| c.is_whitespace())
    {
        i += 1;
        while i < lines.len() && lines[i].trim().is_empty() {
            i += 1;
        }
    }
    lines[i..].join("\n")
}

pub fn first_paragraph(md: &str) -> String {
    let mut blocks: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in md.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                blocks.push(current.join("\n"));
                current.clear();
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        blocks.push(current.join("\n"));
    }

    for block in blocks {
        let text = block.trim();
        if text.is_empty()
            || text.starts_with('#')
            || text.starts_with("```")
            || text.starts_with('|')
            || text.starts_with('>')
            || text.starts_with('-')
            || text.starts_with('*')
            || text.starts_with("1.")
        {
            continue;
        }
        let unlinked = strip_markdown_links(text);
        let stripped: String = unlinked
            .chars()
            .filter(|c| !matches!(c, '`' | '*' | '_'))
            .collect();
        let clean = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
        if !clean.is_empty() {
            if clean.chars().count() > 200 {
                let prefix: String = clean.chars().take(197).collect();
                return format!("{prefix}...");
            }
            return clean;
        }
    }
    "Grapheme documentation.".to_string()
}

fn strip_markdown_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'['
            && let Some(close_bracket) = text[i + 1..].find(']')
        {
            let label_start = i + 1;
            let label_end = label_start + close_bracket;
            if text.as_bytes().get(label_end + 1) == Some(&b'(')
                && let Some(close_paren) = text[label_end + 2..].find(')')
            {
                out.push_str(&text[label_start..label_end]);
                i = label_end + 2 + close_paren + 1;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn gr_string_expr(text: &str) -> String {
    let parts: Vec<&str> = text.split("{$").collect();
    if parts.len() == 1 {
        return serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string());
    }
    let mut chunks = Vec::with_capacity(parts.len());
    chunks.push(
        serde_json::to_string(&format!("{}{{", parts[0])).unwrap_or_else(|_| "\"\"".to_string()),
    );
    for piece in &parts[1..parts.len() - 1] {
        chunks.push(
            serde_json::to_string(&format!("${piece}{{")).unwrap_or_else(|_| "\"\"".to_string()),
        );
    }
    chunks.push(
        serde_json::to_string(&format!("${}", parts[parts.len() - 1]))
            .unwrap_or_else(|_| "\"\"".to_string()),
    );
    chunks.join(" + ")
}

pub fn stamp_doc_template(template: &str, fields: &[(&str, &str)], body_md: &str) -> String {
    let mut out_lines = Vec::new();
    for line in template.lines() {
        let mut matched = false;
        for (tag, val) in fields {
            let marker = format!("// @{tag}");
            if line.contains(&marker)
                && let Some((prefix, _)) = line.split_once('=')
            {
                let encoded = serde_json::to_string(val).unwrap_or_else(|_| "\"\"".to_string());
                out_lines.push(format!("{prefix}= {encoded} {marker}"));
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        if line.contains("// @DOC_BODY") {
            let indent_len = line.len() - line.trim_start().len();
            let indent = &line[..indent_len];
            out_lines.push(format!(
                "{indent}content: {} // @DOC_BODY",
                gr_string_expr(body_md)
            ));
            continue;
        }
        out_lines.push(line.to_string());
    }
    out_lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_all_doc_link_forms() {
        let input = "\
Start with `01-first-value.md` and `04-integrations-and-policy.md`.
See [changelog](../CHANGELOG.md#v0140), [ex1](../examples/hello.gr), [ex2](examples/hi.gr),
[rfc](docs/internal/rfc/0007.md), [arch](../docs/internal/architecture.md),
[cap](docs/capabilities.md#install), [tour](./language-tour.md#types),
[qs](quickstart.md), and [ext](https://example.com/a.md).";
        let out = rewrite_doc_links(input);
        assert!(
            out.contains("[First value](/docs/tutorials/01-first-value)"),
            "{out}"
        );
        assert!(
            out.contains("[Integrations](/docs/tutorials/04-integrations-and-policy)"),
            "{out}"
        );
        assert!(
            out.contains(
                "[changelog](https://github.com/EntasisLabs/grapheme/blob/main/CHANGELOG.md#v0140)"
            ),
            "{out}"
        );
        assert!(
            out.contains(
                "[ex1](https://github.com/EntasisLabs/grapheme/tree/main/examples/hello.gr)"
            ),
            "{out}"
        );
        assert!(
            out.contains("[ex2](https://github.com/EntasisLabs/grapheme/tree/main/examples/hi.gr)"),
            "{out}"
        );
        assert!(
            out.contains(
                "[rfc](https://github.com/EntasisLabs/grapheme/tree/main/docs/internal/rfc/0007.md)"
            ),
            "{out}"
        );
        assert!(
            out.contains("[arch](https://github.com/EntasisLabs/grapheme/tree/main/docs/internal/architecture.md)"),
            "{out}"
        );
        assert!(out.contains("[cap](/docs/capabilities#install)"), "{out}");
        assert!(out.contains("[tour](/docs/language-tour#types)"), "{out}");
        assert!(out.contains("[qs](/docs/quickstart)"), "{out}");
        assert!(out.contains("[ext](https://example.com/a.md)"), "{out}");
    }

    #[test]
    fn strips_h1_and_extracts_first_paragraph() {
        let md = "\n# Capabilities & packages\n\n> note\n\nUse [`grapheme install`](/docs/capabilities) for **mounted** capabilities.\n\nSecond paragraph.\n";
        let body = strip_leading_h1(md);
        assert!(body.starts_with("> note"), "{body}");
        assert_eq!(
            first_paragraph(&body),
            "Use grapheme install for mounted capabilities."
        );
    }

    #[test]
    fn encodes_interpolation_safely() {
        assert_eq!(gr_string_expr("hello"), "\"hello\"");
        assert_eq!(gr_string_expr("hi {$name}!"), "\"hi {\" + \"$name}!\"");
    }

    #[test]
    fn stamps_doc_template_markers() {
        let tpl = "  current_slug: String = \"a\" // @DOC_SLUG\n  body: Markdown(\n    content: \"\" // @DOC_BODY\n  )\n";
        let stamped = stamp_doc_template(tpl, &[("DOC_SLUG", "capabilities")], "Hello {$x}");
        assert!(stamped.contains("current_slug: String = \"capabilities\" // @DOC_SLUG"));
        assert!(stamped.contains("    content: \"Hello {\" + \"$x}\" // @DOC_BODY"));
    }

    #[test]
    fn injects_hydration_and_rejects_closing_script() {
        let page = "<html>\n  <head>\n  </head>\n  <body>\n    <div id=\"gr-root\"></div>\n  </body>\n</html>";
        let html = inject_site_hydration(page, "query Main {}", false).expect("inject");
        assert!(html.contains("data-gr-fallback"));
        assert!(html.contains("<noscript>"));
        assert!(html.contains(r#"id="gr-program""#));
        assert!(html.contains("/pkg/hydrate_web.js"));
        assert!(!html.contains("/rndr/site.js"));
        let drawn = inject_site_hydration(page, "query Main {}", true).expect("inject");
        assert!(drawn.contains("/rndr/site.js"));
        assert!(drawn.contains("/pkg/hydrate_web.js"));
        assert!(inject_site_hydration(page, "a </SCRIPT> b", false).is_err());
    }
}
