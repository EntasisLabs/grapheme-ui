//! Mount a pre-compiled artifact or `.gr` program into a `StoreSession`. No rndr world.

#[cfg(feature = "compiler")]
use std::path::Path;
use std::sync::Arc;

use grapheme_artifact::ArtifactEnvelope;
use grapheme_runtime::{AppSnapshot, RuntimeOptions, StoreSession};

#[cfg(feature = "compiler")]
use crate::browser::headless_effects;
use crate::browser::{BrowserEffects, register_artifact_client_modules, register_browser_module};
use crate::load::{Diagnostic, LoadError};
use crate::theme::ThemeBook;

pub(crate) struct Mounted {
    pub session: StoreSession,
    pub runtime_options: RuntimeOptions,
    pub effects: Arc<dyn BrowserEffects>,
    pub snapshot: AppSnapshot,
    pub themes: ThemeBook,
}

pub(crate) fn open_artifact_session(
    mut artifact: ArtifactEnvelope,
    glyph: Option<&str>,
    effects: Arc<dyn BrowserEffects>,
) -> Result<Mounted, LoadError> {
    let themes = crate::program::prepare_artifact(&mut artifact);
    let mut runtime_options = RuntimeOptions::default();
    register_browser_module(&mut runtime_options.module_registry);
    register_artifact_client_modules(&mut runtime_options.module_registry, &artifact);
    let mut session = StoreSession::new(artifact).map_err(|err| {
        one(Diagnostic {
            message: err.to_string(),
            file: None,
            line: None,
            column: None,
        })
    })?;
    session.set_export_ir(false);
    let snapshot = session.mount(glyph).map_err(|err| {
        one(Diagnostic {
            message: err.to_string(),
            file: None,
            line: None,
            column: None,
        })
    })?;
    Ok(Mounted {
        session,
        runtime_options,
        effects,
        snapshot,
        themes,
    })
}

#[cfg(feature = "compiler")]
pub(crate) fn open_session(
    source: &str,
    path: Option<&Path>,
    glyph: Option<&str>,
) -> Result<Mounted, LoadError> {
    open_session_with_effects(source, path, glyph, headless_effects())
}

#[cfg(feature = "compiler")]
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
    let engine = grapheme_sdk::GraphemeEngine::builder()
        .element_catalog(&catalog)
        .map_err(|err| one(from_sdk(&err, path)))?
        .build();
    let artifact = engine
        .compile_artifact(source)
        .map_err(|err| one(from_sdk(&err, path)))?;
    open_artifact_session(artifact, glyph, effects).map_err(|err| LoadError {
        diagnostics: err
            .diagnostics
            .into_iter()
            .map(|mut diag| {
                if diag.file.is_none() {
                    diag.file = path.map(|p| p.display().to_string());
                }
                diag.message = crate::registry::clarify_catalog_diagnostic(&diag.message);
                diag
            })
            .collect(),
    })
}

fn one(diagnostic: Diagnostic) -> LoadError {
    LoadError {
        diagnostics: vec![diagnostic],
    }
}

#[cfg(feature = "compiler")]
fn from_sdk(err: &grapheme_sdk::GraphemeSdkError, path: Option<&Path>) -> Diagnostic {
    let span = err.diagnostics().into_iter().find_map(|diag| diag.span);
    Diagnostic {
        message: crate::registry::clarify_catalog_diagnostic(&err.to_string()),
        file: path.map(|path| path.display().to_string()),
        line: span.as_ref().map(|span| span.line),
        column: span.as_ref().map(|span| span.column),
    }
}
