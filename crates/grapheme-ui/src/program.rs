//! Compile a program and prepare the artifact the session evaluates.
//!
//! View parameters and slots are inlined here. The theme book is read from
//! the artifact before that rewrite; the rewrite does not change themes.

use grapheme_artifact::ArtifactEnvelope;
#[cfg(feature = "compiler")]
use grapheme_sdk::{GraphemeEngine, GraphemeSdkError, GraphemeStoreSession};

use crate::expand;
use crate::theme::ThemeBook;

/// A compiled program whose views the session can evaluate, plus its themes.
#[cfg(feature = "compiler")]
pub(crate) struct PreparedProgram {
    pub artifact: ArtifactEnvelope,
    pub themes: ThemeBook,
}

/// Compile `source` with `engine` and inline view parameters and slots.
#[cfg(feature = "compiler")]
pub(crate) fn prepare(
    engine: &GraphemeEngine,
    source: &str,
) -> Result<PreparedProgram, GraphemeSdkError> {
    let mut artifact = engine.compile_artifact(source)?;
    let themes = prepare_artifact(&mut artifact);
    Ok(PreparedProgram { artifact, themes })
}

/// [`prepare`] and open the store session on the rewritten artifact.
#[cfg(feature = "compiler")]
pub(crate) fn open_session(
    engine: &GraphemeEngine,
    source: &str,
) -> Result<(GraphemeStoreSession, ThemeBook), GraphemeSdkError> {
    let prepared = prepare(engine, source)?;
    let session = engine.store_session_for_artifact(prepared.artifact)?;
    Ok((session, prepared.themes))
}

/// Inline parameters and slots on an artifact a caller already compiled.
///
/// Guest checks run on the compiler's artifact. The session sees this copy.
/// Re-seals `integrity_hash` after the in-place MIR rewrite so tasks invoked
/// through the runtime interpreter pass integrity verification.
pub(crate) fn prepare_artifact(artifact: &mut ArtifactEnvelope) -> ThemeBook {
    let themes = ThemeBook::from_mir(&artifact.payload.mir);
    expand::expand_views(&mut artifact.payload.mir);
    if let Ok(rebuilt) = grapheme_artifact::build_artifact_from_mir(
        &artifact.payload.mir,
        Some(&artifact.entrypoint),
    ) {
        artifact.integrity_hash = rebuilt.integrity_hash;
    }
    themes
}
