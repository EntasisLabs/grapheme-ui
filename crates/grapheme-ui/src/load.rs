//! Load a `.gr` file, compile it, and choose the UI glyph to mount.
//!
//! Compile and mount failures come back as [`Diagnostic`]s. This module does
//! not panic on a bad program.

#[cfg(feature = "compiler")]
use std::fs;
#[cfg(feature = "compiler")]
use std::path::Path;

#[cfg(feature = "compiler")]
use grapheme_sdk::{GraphemeEngine, GraphemeSdkError};

/// One compile or load failure.
///
/// `line` and `column` come from the SDK's structured diagnostic span for
/// parse and type errors. They are absent for I/O failures and for errors
/// the compiler cannot locate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// Compiler or I/O message, unchanged.
    pub message: String,
    /// Path the host asked to load, when there was one.
    pub file: Option<String>,
    /// 1-based line, when the message includes one.
    pub line: Option<u32>,
    /// 1-based column, when the message includes one.
    pub column: Option<u32>,
}

/// A program that compiled and resolved to one UI glyph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedProgram {
    /// Source that compiled.
    pub source: String,
    /// Path passed to `load_path`, if any.
    pub path: Option<std::path::PathBuf>,
    /// Glyph `GraphemeSurface::mount` should open.
    pub glyph: String,
}

/// Compile or glyph-selection failure. Display prints one line per diagnostic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadError {
    /// One or more diagnostics. Empty only if a caller builds it that way.
    pub diagnostics: Vec<Diagnostic>,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, diagnostic) in self.diagnostics.iter().enumerate() {
            if index > 0 {
                writeln!(f)?;
            }
            write!(f, "{}", format_diagnostic(diagnostic))?;
        }
        Ok(())
    }
}

impl std::error::Error for LoadError {}

/// Read `path` and [`load_str`] it.
#[cfg(feature = "compiler")]
pub fn load_path(path: &Path, glyph: Option<&str>) -> Result<LoadedProgram, LoadError> {
    let source = fs::read_to_string(path).map_err(|err| {
        LoadError::one(Diagnostic {
            message: format!("failed to read {}: {err}", path.display()),
            file: Some(path.display().to_string()),
            line: None,
            column: None,
        })
    })?;
    let mut loaded = load_str(&source, Some(path), glyph)?;
    loaded.path = Some(path.to_path_buf());
    Ok(loaded)
}

/// Compile `source`, then mount the only UI glyph or `glyph` when named.
///
/// `path` is recorded on diagnostics and is not read. `Ok` returns the glyph
/// name the session actually mounted.
#[cfg(feature = "compiler")]
pub fn load_str(
    source: &str,
    path: Option<&Path>,
    glyph: Option<&str>,
) -> Result<LoadedProgram, LoadError> {
    if let Some((line, column)) = crate::registry::retired_catalog_in_source(source) {
        return Err(LoadError::one(Diagnostic {
            message: crate::registry::retired_catalog_diagnostic(),
            file: path.map(|path| path.display().to_string()),
            line: Some(line),
            column: Some(column),
        }));
    }
    let catalog = crate::registry::AdapterRegistry::standard().catalog_json();
    let engine = GraphemeEngine::builder()
        .element_catalog(&catalog)
        .map_err(|err| LoadError::one(from_sdk(&err, path)))?
        .build();
    let (mut session, _) = crate::program::open_session(&engine, source)
        .map_err(|err| LoadError::one(from_sdk(&err, path)))?;
    session.set_export_ir(false);
    let snapshot = session
        .mount(glyph)
        .map_err(|err| LoadError::one(from_sdk(&err, path)))?;
    Ok(LoadedProgram {
        source: source.to_string(),
        path: path.map(Path::to_path_buf),
        glyph: snapshot.glyph,
    })
}

/// `file:line:col: message` when a position is known, otherwise the message.
pub fn format_diagnostic(diagnostic: &Diagnostic) -> String {
    match (&diagnostic.file, diagnostic.line, diagnostic.column) {
        (Some(file), Some(line), Some(column)) => {
            format!("{file}:{line}:{column}: {}", diagnostic.message)
        }
        (Some(file), Some(line), None) => format!("{file}:{line}: {}", diagnostic.message),
        (Some(file), None, None) => format!("{file}: {}", diagnostic.message),
        (None, Some(line), Some(column)) => {
            format!("{line}:{column}: {}", diagnostic.message)
        }
        _ => diagnostic.message.clone(),
    }
}

#[cfg(feature = "compiler")]
impl LoadError {
    fn one(diagnostic: Diagnostic) -> Self {
        Self {
            diagnostics: vec![diagnostic],
        }
    }
}

#[cfg(feature = "compiler")]
fn from_sdk(err: &GraphemeSdkError, path: Option<&Path>) -> Diagnostic {
    let span = err.diagnostics().into_iter().find_map(|diag| diag.span);
    Diagnostic {
        message: crate::registry::clarify_catalog_diagnostic(&err.to_string()),
        file: path.map(|path| path.display().to_string()),
        line: span.as_ref().map(|span| span.line),
        column: span.as_ref().map(|span| span.column),
    }
}
