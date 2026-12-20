//! A live session behind a static HTML page.
//!
//! [`HtmlSession`] mounts the same `.gr` program the static renderer
//! compiled, invokes the action id on `data-gr-on-{event}`, and returns
//! [`DomPatch`] values. The caller applies those patches to the document.
//! Nothing here opens a window or asks for WebGPU.

#[cfg(feature = "compiler")]
use std::path::Path;
use std::sync::Arc;

use grapheme_artifact::ArtifactEnvelope;
use grapheme_runtime::{AppSnapshot, RuntimeError, RuntimeOptions, StoreSession, ViewAction};
use serde_json::Value as JsonValue;

use super::dom::{DomEvent, DomPatch, HtmlDom, diff_fragments};
use super::emit;
use super::session::open_artifact_session;
#[cfg(feature = "compiler")]
use super::session::{open_session, open_session_with_effects};
use super::{HtmlCatalog, HtmlError, RenderOptions};
use crate::browser::{BrowserEffects, HtmlCapabilityHost, headless_effects};
use crate::theme::ThemeBook;

/// Headless session that keeps a mounted UI glyph and the HTML it last rendered.
///
/// The static page is the first paint. [`Self::reconcile`] is empty when that
/// page still matches the mount. [`Self::dispatch`] runs one event and returns
/// the edits that bring the document in line with the new tree.
pub struct HtmlSession {
    session: StoreSession,
    runtime_options: RuntimeOptions,
    effects: Arc<dyn BrowserEffects>,
    snapshot: AppSnapshot,
    catalog: HtmlCatalog,
    themes: ThemeBook,
    canonical: Option<String>,
    body: String,
    rules: String,
}

impl HtmlSession {
    /// Mount a pre-compiled [`ArtifactEnvelope`] without invoking the `.gr` compiler.
    ///
    /// # Errors
    ///
    /// A malformed artifact, an ambiguous glyph, or a rejected `style` block.
    pub fn open_artifact(
        artifact: ArtifactEnvelope,
        glyph: Option<&str>,
        options: &RenderOptions,
    ) -> Result<Self, HtmlError> {
        Self::open_artifact_with_effects(artifact, glyph, options, headless_effects())
    }

    /// [`Self::open_artifact`] backed by a host [`BrowserEffects`] implementation.
    ///
    /// # Errors
    ///
    /// A malformed artifact, an ambiguous glyph, or a rejected `style` block.
    pub fn open_artifact_with_effects(
        artifact: ArtifactEnvelope,
        glyph: Option<&str>,
        options: &RenderOptions,
        effects: Arc<dyn BrowserEffects>,
    ) -> Result<Self, HtmlError> {
        let mounted = open_artifact_session(artifact, glyph, effects).map_err(HtmlError::Load)?;
        Self::from_mounted(mounted, options)
    }

    /// Compile `source`, mount `glyph`, and render the first fragment.
    ///
    /// `glyph` `None` mounts the program's only UI glyph. `path` is recorded
    /// on diagnostics and is not read.
    ///
    /// # Errors
    ///
    /// A compile error, an ambiguous glyph, or a rejected `style` block.
    #[cfg(feature = "compiler")]
    pub fn open(source: &str, path: Option<&Path>, glyph: Option<&str>) -> Result<Self, HtmlError> {
        Self::open_with(source, path, glyph, &RenderOptions::default())
    }

    /// [`Self::open`] with a caller-supplied element table.
    ///
    /// # Errors
    ///
    /// A compile error, an ambiguous glyph, or a rejected `style` block.
    #[cfg(feature = "compiler")]
    pub fn open_with(
        source: &str,
        path: Option<&Path>,
        glyph: Option<&str>,
        options: &RenderOptions,
    ) -> Result<Self, HtmlError> {
        let mounted = open_session(source, path, glyph).map_err(HtmlError::Load)?;
        Self::from_mounted(mounted, options)
    }

    /// [`Self::open_with`] backed by a host [`BrowserEffects`] implementation.
    ///
    /// # Errors
    ///
    /// A compile error, an ambiguous glyph, or a rejected `style` block.
    #[cfg(feature = "compiler")]
    pub fn open_with_effects(
        source: &str,
        path: Option<&Path>,
        glyph: Option<&str>,
        options: &RenderOptions,
        effects: Arc<dyn BrowserEffects>,
    ) -> Result<Self, HtmlError> {
        let mounted =
            open_session_with_effects(source, path, glyph, effects).map_err(HtmlError::Load)?;
        Self::from_mounted(mounted, options)
    }

    fn from_mounted(
        mounted: super::session::Mounted,
        options: &RenderOptions,
    ) -> Result<Self, HtmlError> {
        let themes = mounted.themes;
        let (body, rules, _) = emit::render(
            &mounted.snapshot.tree,
            options.catalog.clone(),
            &themes,
            options.meta.canonical.as_deref(),
        )?;
        Ok(Self {
            session: mounted.session,
            runtime_options: mounted.runtime_options,
            effects: mounted.effects,
            snapshot: mounted.snapshot,
            catalog: options.catalog.clone(),
            themes,
            canonical: options.meta.canonical.clone(),
            body,
            rules,
        })
    }

    /// Glyph the session mounted.
    pub fn glyph(&self) -> &str {
        &self.snapshot.glyph
    }

    /// Body markup inside `#gr-root` for the current tree.
    pub fn body(&self) -> &str {
        &self.body
    }

    /// Authored CSS for the current tree.
    pub fn rules(&self) -> &str {
        &self.rules
    }

    /// Action ids from the current snapshot.
    pub fn actions(&self) -> &[ViewAction] {
        &self.snapshot.actions
    }

    /// Snapshot the current store state as JSON (used to pass client state
    /// into typed server actions).
    ///
    /// # Errors
    ///
    /// Returns [`HtmlError::Session`] if the store snapshot cannot be read.
    pub fn state_snapshot(&self) -> Result<JsonValue, HtmlError> {
        self.session
            .snapshot(&self.snapshot.store)
            .map_err(|err| HtmlError::Session(err.to_string()))
    }

    /// Render the session's current tree as a complete HTML document.
    ///
    /// Useful for server-side rendering after invoking a loader mutation or task.
    ///
    /// # Errors
    ///
    /// Returns [`HtmlError::Render`] when `meta` contains rejected head links or colors.
    pub fn render_document(&self, meta: &super::PageMeta) -> Result<super::HtmlPage, HtmlError> {
        let html =
            super::document::document(meta, Some(&self.snapshot.glyph), &self.body, &self.rules)?;
        Ok(super::HtmlPage {
            html,
            warnings: Vec::new(),
            glyph: Some(self.snapshot.glyph.clone()),
        })
    }

    /// Patches that make `dom` match this session.
    ///
    /// A page rendered from the same program and catalog produces an empty
    /// list. The page root's `data-gr-hydrate` attribute is left alone.
    ///
    /// # Errors
    ///
    /// `dom` is not markup this renderer can parse.
    pub fn reconcile(&self, dom: &HtmlDom) -> Result<Vec<DomPatch>, HtmlError> {
        // A Windows checkout rewrites the page to CRLF. The renderer writes
        // LF. Newlines are not part of the stylesheet, so they are not a patch.
        let body = normalize_newlines(dom.inner());
        let mut patches = diff_fragments(&body, "", self.body(), "")?;
        let expected = super::document::stylesheet(&self.rules);
        if normalize_newlines(dom.style_text()).trim() != expected.trim() {
            patches.push(DomPatch::SetRules { css: expected });
        }
        Ok(patches)
    }

    /// Invoke `event` and return the patches from the previous tree to the new one.
    ///
    /// The action id is `data-gr-on-{event}`. A stale id is retried once with
    /// the current binding for that key and event. A task runs to completion
    /// on this thread before the patches are built, so intermediate `apply`
    /// frames are not returned.
    ///
    /// # Errors
    ///
    /// The action is unknown, the payload is rejected, or the new tree cannot
    /// be rendered.
    pub fn dispatch(&mut self, event: &DomEvent) -> Result<Vec<DomPatch>, HtmlError> {
        self.invoke(event)?;
        self.refresh_patches()
    }

    /// Invoke a named store mutation or task and return the resulting DOM patches.
    ///
    /// # Errors
    ///
    /// The mutation or task does not exist, fails during execution, or the new
    /// tree cannot be rendered.
    pub fn invoke_named(
        &mut self,
        name: &str,
        payload: Option<JsonValue>,
    ) -> Result<Vec<DomPatch>, HtmlError> {
        let mut host = HtmlCapabilityHost {
            effects: Arc::clone(&self.effects),
        };
        self.session
            .invoke(name, payload, self.runtime_options.clone(), &mut host)
            .map_err(|err| HtmlError::Session(err.to_string()))?;
        self.refresh_patches()
    }

    /// Invoke a named store mutation or task when declared on the store, or
    /// return an empty patch list if the program does not declare `name`.
    ///
    /// Used by browser hydration to trigger an optional `task Init` on mount.
    ///
    /// # Errors
    ///
    /// Execution failed after `name` was found, or the new tree cannot be rendered.
    pub fn invoke_if_present(
        &mut self,
        name: &str,
        payload: Option<JsonValue>,
    ) -> Result<Vec<DomPatch>, HtmlError> {
        let mut host = HtmlCapabilityHost {
            effects: Arc::clone(&self.effects),
        };
        match self
            .session
            .invoke(name, payload, self.runtime_options.clone(), &mut host)
        {
            Ok(_) => self.refresh_patches(),
            Err(err) if is_undeclared_target(&err, name) => Ok(Vec::new()),
            Err(err) => Err(HtmlError::Session(err.to_string())),
        }
    }

    fn refresh_patches(&mut self) -> Result<Vec<DomPatch>, HtmlError> {
        self.snapshot = self
            .session
            .app_snapshot()
            .map_err(|err| HtmlError::Session(err.to_string()))?;
        let (body, rules, _) = emit::render(
            &self.snapshot.tree,
            self.catalog.clone(),
            &self.themes,
            self.canonical.as_deref(),
        )?;
        let patches = diff_fragments(&self.body, &self.rules, &body, &rules)?;
        self.body = body;
        self.rules = rules;
        Ok(patches)
    }

    fn invoke(&mut self, event: &DomEvent) -> Result<(), HtmlError> {
        let id = self.resolve(event)?;
        let mut host = HtmlCapabilityHost {
            effects: Arc::clone(&self.effects),
        };
        match self.session.invoke_action(
            &id,
            event.payload.clone(),
            self.runtime_options.clone(),
            &mut host,
        ) {
            Ok(_) => Ok(()),
            Err(err) if is_stale(&err) => {
                let fresh = self.binding_id(&event.key, &event.name).ok_or_else(|| {
                    HtmlError::Session(format!(
                        "stale action '{id}' and no current {} binding for '{}'",
                        event.name, event.key
                    ))
                })?;
                self.session
                    .invoke_action(
                        &fresh,
                        event.payload.clone(),
                        self.runtime_options.clone(),
                        &mut host,
                    )
                    .map_err(|err| HtmlError::Session(err.to_string()))?;
                Ok(())
            }
            Err(err) => Err(HtmlError::Session(err.to_string())),
        }
    }

    fn resolve(&self, event: &DomEvent) -> Result<String, HtmlError> {
        if !event.action_id.is_empty() {
            return Ok(event.action_id.clone());
        }
        if let Some(id) = self.binding_id(&event.key, &event.name) {
            return Ok(id);
        }
        let matches: Vec<&ViewAction> = self
            .snapshot
            .actions
            .iter()
            .filter(|action| action.event == event.name && action.target == event.target)
            .collect();
        if matches.len() == 1 {
            return Ok(matches[0].id.clone());
        }
        Err(HtmlError::Session(format!(
            "no {} action for key '{}' target '{}'",
            event.name, event.key, event.target
        )))
    }

    fn binding_id(&self, key: &str, event: &str) -> Option<String> {
        self.snapshot
            .actions
            .iter()
            .find(|action| action.key == key && action.event == event)
            .map(|action| action.id.clone())
    }
}

fn is_stale(err: &RuntimeError) -> bool {
    err.to_string().contains("stale_action")
}

fn is_undeclared_target(err: &RuntimeError, name: &str) -> bool {
    err.to_string()
        .contains(&format!("'{name}' is not declared on a state store"))
}

fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}
