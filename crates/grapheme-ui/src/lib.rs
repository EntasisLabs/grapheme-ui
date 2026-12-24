//! GraphemeUI — the only crate that knows both Grapheme and rndr.
//!
//! # Dependency model (A)
//!
//! ```text
//! grapheme  (language, View IR, headless session)  — no UI deps
//!    ▲
//! grapheme-ui  ──►  rndr_core / rndr_ui            — this crate
//!    ▲
//! host app  (full Grapheme runner OR rndr app that opts in)
//! ```
//!
//! - Grapheme never depends on this crate or on rndr.
//! - rndr never depends on Grapheme or this crate.
//! - Host applications that want Grapheme UI add `grapheme-ui` directly
//!   (model A). A later optional rndr facade re-export is model B.
//!
//! The `desktop` feature adds the rndr window loop (`desktop::run`).
//! Headless tests do not enable it. The `capture` feature turns on
//! offscreen PNG snapshots in [`testing`] (`rndr_render::capture`).
//! The `html` feature (on by default) renders a view tree to static HTML
//! and CSS, and can hydrate that document from a live session. It does not
//! open a window and it does not use WebGPU.
//!
//! [`testing::Harness`] mounts a `.gr` file without a window and drives it
//! the way a click or keypress would. [`testing::Harness::settle`] is where
//! a later worker-thread session waits for the next snapshot.
//!
//! # Surfaces
//!
//! [`GraphemeSurface`] mounts a UI glyph (`glyph Name on Store { … }`) under
//! an rndr parent entity, projects View IR into widgets, and routes activations
//! back through [`grapheme_sdk::GraphemeStoreSession::invoke_action`]. Widget
//! events are routed by entity through [`rndr_view::EventRoute`].
//!
//! [`guest`] mounts an untrusted, interpreted program under a host-owned
//! entity. The host passes a manifest (components, ops, data, capabilities,
//! budgets). grapheme-ui returns structured diagnostics; it does not talk to
//! an agent.

#![deny(missing_docs)]

#[cfg(feature = "compiler")]
mod bridge;
pub mod browser;
#[cfg(feature = "compiler")]
mod catalog;
#[cfg(feature = "compiler")]
mod code_editor;
#[cfg(feature = "compiler")]
mod content;
#[cfg(feature = "desktop")]
pub mod desktop;
#[cfg(feature = "compiler")]
mod drive;
#[cfg(feature = "compiler")]
mod engine;
#[cfg(feature = "compiler")]
mod error;
#[cfg(feature = "compiler")]
mod eval_view;
mod expand;
mod grid;
#[cfg(feature = "compiler")]
pub mod guest;
#[cfg(feature = "html")]
pub mod html;
mod load;
mod media;
mod program;
#[cfg(feature = "compiler")]
mod project;
#[cfg(feature = "compiler")]
mod registry;
#[cfg(feature = "compiler")]
mod schedule;
#[cfg(feature = "compiler")]
pub mod shell;
#[cfg(feature = "compiler")]
mod style;
#[cfg(feature = "compiler")]
mod surface;
mod syntax;
#[cfg(feature = "compiler")]
pub mod testing;
mod theme;
mod type_scale;
#[cfg(all(
    feature = "compiler",
    not(target_arch = "wasm32"),
    any(test, feature = "desktop")
))]
mod watch;

#[cfg(feature = "compiler")]
pub use drive::drain_driven;
#[cfg(feature = "compiler")]
pub use engine::{
    CapabilityCall, CapabilityHost, HostCallError, ModuleRegistry, PolicyGuard, SurfaceBuilder,
};
#[cfg(feature = "compiler")]
pub use error::GraphemeUiError;
pub use load::{Diagnostic, LoadError, LoadedProgram, format_diagnostic};
#[cfg(feature = "compiler")]
pub use load::{load_path, load_str};
pub use rndr_view::{AdapterSet, ElementAdapter};
#[cfg(feature = "compiler")]
#[allow(deprecated)]
pub use surface::drain_installed;
#[cfg(feature = "compiler")]
pub use surface::{
    DrainStatus, ERROR_OVERLAY_KEY, GraphemeNode, GraphemeSurface, ProjectedNode, install,
    with_driven_surface,
};

/// Complete merged `grapheme-ui/v2` element catalog JSON (combining `rndr_view`
/// standard widgets and `grapheme-ui`'s layout/reading elements).
#[cfg(feature = "compiler")]
pub fn standard_catalog_json() -> String {
    registry::AdapterRegistry::standard().catalog_json()
}
