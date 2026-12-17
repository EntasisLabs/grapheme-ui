//! Compile a `.gr` program and mount its UI glyph. No rndr world.

use std::path::Path;

use grapheme_runtime::AppSnapshot;
use grapheme_sdk::GraphemeEngine;

use crate::load::{Diagnostic, LoadError};

pub(crate) struct Mounted {
    pub session: grapheme_sdk::GraphemeStoreSession,
    pub snapshot: AppSnapshot,
}

pub(crate) fn open_session(
    source: &str,
    path: Option<&Path>,
    glyph: Option<&str>,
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
        .build();
    let mut session = engine
        .store_session(source)
        .map_err(|err| one(from_sdk(&err, path)))?;
    session.set_export_ir(false);
    let snapshot = session
        .mount(glyph)
        .map_err(|err| one(from_sdk(&err, path)))?;
    Ok(Mounted { session, snapshot })
}

pub(crate) fn mount_source(
    source: &str,
    path: Option<&Path>,
    glyph: Option<&str>,
) -> Result<AppSnapshot, LoadError> {
    open_session(source, path, glyph).map(|mounted| mounted.snapshot)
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
