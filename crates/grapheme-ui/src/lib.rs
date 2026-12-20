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

mod bridge;
pub mod browser;
mod catalog;
mod content;
#[cfg(feature = "desktop")]
pub mod desktop;
mod drive;
mod engine;
mod error;
mod eval_view;
mod expand;
mod grid;
pub mod guest;
#[cfg(feature = "html")]
pub mod html;
mod load;
mod media;
mod program;
mod project;
mod registry;
mod schedule;
pub mod shell;
mod style;
mod surface;
mod syntax;
pub mod testing;
mod theme;
mod type_scale;
#[cfg(all(not(target_arch = "wasm32"), any(test, feature = "desktop")))]
mod watch;

pub use drive::drain_driven;
pub use engine::{
    CapabilityCall, CapabilityHost, HostCallError, ModuleRegistry, PolicyGuard, SurfaceBuilder,
};
pub use error::GraphemeUiError;
pub use load::{Diagnostic, LoadError, LoadedProgram, format_diagnostic, load_path, load_str};
pub use rndr_view::{AdapterSet, ElementAdapter};
#[allow(deprecated)]
pub use surface::drain_installed;
pub use surface::{
    DrainStatus, ERROR_OVERLAY_KEY, GraphemeNode, GraphemeSurface, ProjectedNode, install,
    with_driven_surface,
};
