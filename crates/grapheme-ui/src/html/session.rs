//! Compile a `.gr` program and mount its UI glyph. No rndr world.

use std::path::Path;
use std::sync::Arc;

use grapheme_runtime::AppSnapshot;
use grapheme_sdk::GraphemeEngine;

use crate::browser::{
    BrowserEffects, dispatch_browser_call, headless_effects, register_browser_module,
};
use crate::load::{Diagnostic, LoadError};
use crate::theme::ThemeBook;

pub(crate) struct Mounted {
    pub session: grapheme_sdk::GraphemeStoreSession,
    pub snapshot: AppSnapshot,
    pub themes: ThemeBook,
}

pub(crate) fn open_session(
    source: &str,
    path: Option<&Path>,
    glyph: Option<&str>,
) -> Result<Mounted, LoadError> {
    open_session_with_effects(source, path, glyph, headless_effects())
}

pub(crate) fn open_session_with_effects(
    source: &str,
    path: Option<&Path>,
    glyph: Option<&str>,
    effects: Arc<dyn BrowserEffects>,
) -> Result<Mounted, LoadError> {
    if let Some((line, column)) = crate::registry::retired_catalog_in_source(source) {
        return Err(LoadError {
            diagnostics: vec![Diagnostic {
                message: crate::registry::retired_catalog_diagnostic(),
                file: path.map(|path| path.display().to_string()),
                line: Some(line),
                column: Some(column),
            }],
        });
    }
    let catalog = crate::registry::AdapterRegistry::standard().catalog_json();
    let engine = GraphemeEngine::builder()
        .element_catalog(&catalog)
        .map_err(|err| one(from_sdk(&err, path)))?
        .configure_module_registry(register_browser_module)
        .with_capability_interceptor(move |call| dispatch_browser_call(effects.as_ref(), call))
        .build();
    let (mut session, themes) =
        crate::program::open_session(&engine, source).map_err(|err| one(from_sdk(&err, path)))?;
    session.set_export_ir(false);
    let snapshot = session
        .mount(glyph)
        .map_err(|err| one(from_sdk(&err, path)))?;
    Ok(Mounted {
        session,
        snapshot,
        themes,
    })
}

fn one(diagnostic: Diagnostic) -> LoadError {
    LoadError {
        diagnostics: vec![diagnostic],
    }
}

fn from_sdk(err: &grapheme_sdk::GraphemeSdkError, path: Option<&Path>) -> Diagnostic {
    let span = err.diagnostics().into_iter().find_map(|diag| diag.span);
    Diagnostic {
        message: crate::registry::clarify_catalog_diagnostic(&err.to_string()),
        file: path.map(|path| path.display().to_string()),
        line: span.as_ref().map(|span| span.line),
        column: span.map(|span| span.column),
    }
}
