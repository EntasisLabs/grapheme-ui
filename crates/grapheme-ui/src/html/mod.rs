//! Static HTML for a Grapheme view tree.
//!
//! [`render_str`] compiles a program with the same catalog the rndr surface
//! uses, walks the evaluated tree, and returns one HTML document. The
//! document has real text, real form controls, and a stylesheet that maps
//! `style { }` onto flexbox and CSS variables. Light and dark come from
//! `prefers-color-scheme`. Hover, pressed, focused, and disabled blocks
//! become `:hover`, `:active`, `:focus-visible`, and `:disabled`.
//!
//! [`hydrate`] keeps a live session for that same program and patches the
//! document in place. A browser runtime finds each node by
//! [`data-gr-key`](ElementCx::key) and dispatches `data-gr-on-{event}`.
//! The id attribute is `gr-` plus the key, with `/` and other separators
//! turned into `-`. Static render does not attach listeners itself.
//!
//! # Hydration attributes
//!
//! | Attribute | Meaning |
//! | --- | --- |
//! | `data-gr-key` | View key. This is the stable identity. |
//! | `data-gr-element` | Catalog element name (`Button`, `Text`, …). |
//! | `data-gr-role` | Catalog role (`button`, `text`, `group`, …). |
//! | `data-gr-events` | Bound event names, separated by spaces. |
//! | `data-gr-on-{event}` | Action id from this snapshot (`key#event@epoch`). The epoch changes when the binding is rebuilt. |
//! | `data-gr-target-{event}` | Mutation or task name. |
//! | `data-gr-payload-{event}` | Payload parameter names, separated by spaces. |
//! | `data-gr-control` | The interactive control inside a labeled widget (`input`, `progress`, `ring`). |
//! | `data-gr-hydrate` | `pending` on the page root until a runtime attaches, then `done`. |
//! | `data-gr-unmapped` | `true` when this crate has no emitter for that element. Children are still rendered. |
//!
//! # Hydration
//!
//! [`HtmlSession`] mounts the program and returns [`DomPatch`] values.
//! [`HtmlDom`] applies them to a parsed page, which is how tests and the
//! headless wasm check run a click. The browser entry in `examples/hydrate`
//! applies the same patches to the live document and sets `data-gr-hydrate`
//! to `done`. Listeners are delegated from the page root. The action id is
//! `data-gr-on-{event}`. `data-gr-target-{event}` is the mutation or task.
//! One `data-gr-payload-{event}` name is filled from the control. A task
//! finishes on the calling thread before the patches are built.
//!
//! # Adding an element
//!
//! `Scroll`, `Link`, `Grid`, `Markdown`, `CodeBlock`, and `Image` are rows in
//! `STANDARD`. Add a function in `elements` and a row in that table to map
//! another name. A host can replace a row without editing this crate.
//! The built-in `Link` writes the label as text when it has no children, and
//! as `aria-label` when it does. `Grid` writes `grid-template-columns` from
//! its `columns` prop.
//!
//! ```rust
//! use grapheme_ui::html::{ElementCx, HtmlCatalog, HtmlError, RenderOptions, ThemeBook, render_tree_with};
//!
//! fn emit_link(cx: &mut ElementCx) -> Result<(), HtmlError> {
//!     let href = cx.prop_str("href").unwrap_or("").to_string();
//!     let label = cx.prop_text("label").unwrap_or_default();
//!     cx.attr("href", &href);
//!     let rich = cx.child_count() > 0;
//!     if rich && !label.is_empty() {
//!         cx.attr("aria-label", &label);
//!     }
//!     cx.open("a")?;
//!     if rich {
//!         cx.children()?;
//!     } else if !label.is_empty() {
//!         cx.text(&label)?;
//!     }
//!     cx.close()
//! }
//!
//! let mut catalog = HtmlCatalog::standard();
//! catalog.register("Link", emit_link);
//! let _options = RenderOptions {
//!     catalog,
//!     themes: ThemeBook::default(),
//!     ..RenderOptions::default()
//! };
//! let _render = render_tree_with;
//! ```
//!
//! The example does not compile a program. `register` replaces the built-in
//! `Link` emitter for that table.

mod document;
mod dom;
mod elements;
mod emit;
mod format;
mod image_size;
mod live;
mod markdown;
mod paint;
mod session;
mod style_css;

use std::path::Path;

pub use crate::theme::ThemeBook;
pub use dom::{
    ControlReading, DomEvent, DomPatch, DomStep, HtmlDom, diff_fragments, payload_from_control,
};
pub use emit::ElementCx;
use grapheme_runtime::EvalTree;
pub use live::HtmlSession;

/// Page `<title>`, description, canonical URL, Open Graph and Twitter tags,
/// and extra `<head>` links.
///
/// Absent description, canonical, image, and site name are omitted. `og:title`
/// defaults to the document title, `og:description` to the description,
/// `og:url` to the canonical URL, and `og:type` to `website`. `og:image:width`,
/// `og:image:height`, and `og:image:alt` are omitted until set, and only when
/// an image is set. A `twitter:card` emits title, description, and image,
/// defaulting to those Open Graph values. `theme-color` is omitted until set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageMeta {
    /// Document title. The glyph name is used when this is absent.
    pub title: Option<String>,
    /// `meta name="description"`, and the default `og:description`.
    pub description: Option<String>,
    /// `link rel="canonical"`, and the default `og:url`.
    pub canonical: Option<String>,
    /// `lang` on `<html>`. Default `en`.
    pub lang: Option<String>,
    /// `og:title`. Defaults to [`Self::title`].
    pub og_title: Option<String>,
    /// `og:description`. Defaults to [`Self::description`].
    pub og_description: Option<String>,
    /// `og:image`. Omitted when absent.
    pub og_image: Option<String>,
    /// `og:image:width`, in pixels. Emitted only with [`Self::og_image`].
    pub og_image_width: Option<u32>,
    /// `og:image:height`, in pixels. Emitted only with [`Self::og_image`].
    pub og_image_height: Option<u32>,
    /// `og:image:alt`. Emitted only with [`Self::og_image`].
    pub og_image_alt: Option<String>,
    /// `og:url`. Defaults to [`Self::canonical`].
    pub og_url: Option<String>,
    /// `og:type`. Default `website`.
    pub og_type: Option<String>,
    /// `og:site_name`. Omitted when absent.
    pub site_name: Option<String>,
    /// `twitter:card` (`summary`, `summary_large_image`, `app`, or `player`).
    ///
    /// When set, `twitter:title` defaults to the Open Graph title,
    /// `twitter:description` to the description, and `twitter:image` to
    /// `og:image`.
    pub twitter_card: Option<String>,
    /// `twitter:title`. Defaults to the Open Graph title when [`Self::twitter_card`] is set.
    pub twitter_title: Option<String>,
    /// `twitter:description`. Defaults to the Open Graph description.
    pub twitter_description: Option<String>,
    /// `twitter:image`. Defaults to [`Self::og_image`].
    pub twitter_image: Option<String>,
    /// `meta name="theme-color"`. A `#rgb` or `#rrggbb` colour.
    pub theme_color: Option<String>,
    /// `theme-color` under `prefers-color-scheme: dark`.
    pub theme_color_dark: Option<String>,
    /// `link rel="icon"`. An `http`/`https` URL or a relative path.
    pub favicon: Option<String>,
    /// `<link>` elements written into `<head>` before the stylesheet, in order.
    ///
    /// Each entry is one void `<link>` with an `http` or `https` `href`
    /// (`stylesheet`, `preconnect`, `preload`, or `dns-prefetch`). This is how
    /// a site build loads a webfont. `font` in `style { }` only sets
    /// `font-family`; the renderer does not fetch a face. A script or any tag
    /// other than `<link>` is rejected.
    pub head: Vec<String>,
}

/// Glyph name and element table for one render.
#[derive(Clone, Debug)]
pub struct RenderOptions {
    /// Title and social tags.
    pub meta: PageMeta,
    /// Element emitters. [`HtmlCatalog::standard`] when built with [`Default`].
    pub catalog: HtmlCatalog,
    /// `data-gr-glyph` on the page root. [`render_str`] fills this from the mount.
    pub glyph: Option<String>,
    /// Author themes. [`render_str`] fills this from the program. Empty when
    /// the tree was built without a theme block.
    pub themes: ThemeBook,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            meta: PageMeta::default(),
            catalog: HtmlCatalog::standard(),
            glyph: None,
            themes: ThemeBook::default(),
        }
    }
}

impl RenderOptions {
    /// Options that render with `meta` and the standard element table.
    pub fn new(meta: PageMeta) -> Self {
        Self {
            meta,
            ..Self::default()
        }
    }
}

/// One rendered document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HtmlPage {
    /// The full HTML document, including the stylesheet.
    pub html: String,
    /// Unmapped elements and prop fallbacks. The document is still complete.
    pub warnings: Vec<HtmlWarning>,
    /// Glyph the session mounted, when the source was a program.
    pub glyph: Option<String>,
}

impl HtmlPage {
    /// Write the document, creating parent directories when needed.
    ///
    /// # Errors
    ///
    /// Returns [`HtmlError::Io`] when the directory or file cannot be written.
    pub fn write(&self, path: &Path) -> Result<(), HtmlError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(HtmlError::Io)?;
        }
        std::fs::write(path, &self.html).map_err(HtmlError::Io)
    }
}

/// A prop fallback or an element this crate does not map yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HtmlWarning {
    /// View key of the node.
    pub key: String,
    /// Catalog element name.
    pub element: String,
    /// What was assumed instead.
    pub message: String,
}

/// Compile, style, or file failure while rendering HTML.
#[derive(Debug)]
pub enum HtmlError {
    /// The program did not compile, or the glyph could not be mounted.
    Load(crate::load::LoadError),
    /// The tree or a `style` block cannot be expressed.
    Render(String),
    /// Writing the document failed.
    Io(std::io::Error),
    /// The live session rejected a mount or an event.
    Session(String),
}

impl HtmlError {
    /// A style or tree error.
    pub fn render(message: impl Into<String>) -> Self {
        Self::Render(message.into())
    }
}

impl std::fmt::Display for HtmlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Load(err) => write!(f, "{err}"),
            Self::Render(message) | Self::Session(message) => write!(f, "{message}"),
            Self::Io(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for HtmlError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Load(err) => Some(err),
            Self::Io(err) => Some(err),
            Self::Render(_) | Self::Session(_) => None,
        }
    }
}

/// Function an emitter table calls for one element name.
pub type ElementEmit = fn(&mut ElementCx<'_>) -> Result<(), HtmlError>;

/// Element name → HTML emitter. The first matching name wins.
#[derive(Clone)]
pub struct HtmlCatalog {
    entries: Vec<(String, ElementEmit)>,
}

impl std::fmt::Debug for HtmlCatalog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.entries.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("HtmlCatalog")
            .field("elements", &names)
            .finish()
    }
}

impl HtmlCatalog {
    /// Column, Row, Stack, Spacer, Text, Button, TextField, Divider, and the
    /// rndr-view v0 widgets this crate already projects.
    pub fn standard() -> Self {
        Self {
            entries: elements::STANDARD
                .iter()
                .map(|(name, emit)| ((*name).to_string(), *emit))
                .collect(),
        }
    }

    /// Map `name` to `emit`, replacing a built-in of the same name.
    ///
    /// A name that is not in the table is consulted before the built-ins.
    pub fn register(&mut self, name: impl Into<String>, emit: ElementEmit) {
        let name = name.into();
        if let Some(slot) = self.entries.iter_mut().find(|(entry, _)| *entry == name) {
            slot.1 = emit;
        } else {
            self.entries.insert(0, (name, emit));
        }
    }

    /// Whether `name` has an emitter, including one added with [`Self::register`].
    pub fn contains(&self, name: &str) -> bool {
        self.entries.iter().any(|(entry, _)| entry == name)
    }
}

/// Read `path`, render the mounted glyph, and return the document.
///
/// # Errors
///
/// A missing file, compile error, or rejected `style` block.
#[cfg(feature = "compiler")]
pub fn render_path(
    path: &Path,
    glyph: Option<&str>,
    meta: &PageMeta,
) -> Result<HtmlPage, HtmlError> {
    let source = std::fs::read_to_string(path).map_err(|err| {
        HtmlError::Load(crate::load::LoadError {
            diagnostics: vec![crate::load::Diagnostic {
                message: format!("failed to read {}: {err}", path.display()),
                file: Some(path.display().to_string()),
                line: None,
                column: None,
            }],
        })
    })?;
    render_str(&source, Some(path), glyph, meta)
}

/// Compile `source` and render the mounted glyph.
///
/// `path` is recorded on diagnostics and is not read. With `glyph` absent,
/// the file must contain exactly one UI glyph.
///
/// # Errors
///
/// A compile error, an ambiguous glyph, or a rejected `style` block.
#[cfg(feature = "compiler")]
pub fn render_str(
    source: &str,
    path: Option<&Path>,
    glyph: Option<&str>,
    meta: &PageMeta,
) -> Result<HtmlPage, HtmlError> {
    render_str_with(source, path, glyph, &RenderOptions::new(meta.clone()))
}

/// [`render_str`] with a caller-supplied element table.
///
/// # Errors
///
/// A compile error, an ambiguous glyph, or a rejected `style` block.
#[cfg(feature = "compiler")]
pub fn render_str_with(
    source: &str,
    path: Option<&Path>,
    glyph: Option<&str>,
    options: &RenderOptions,
) -> Result<HtmlPage, HtmlError> {
    let mounted = session::open_session(source, path, glyph).map_err(HtmlError::Load)?;
    let mut options = options.clone();
    options.glyph = Some(mounted.snapshot.glyph.clone());
    options.themes = mounted.themes;
    let mut page = render_tree_with(&mounted.snapshot.tree, &options)?;
    page.glyph = Some(mounted.snapshot.glyph);
    Ok(page)
}

/// Render an evaluated tree. The caller supplies the glyph name on `meta`'s
/// companion [`RenderOptions`] when it wants `data-gr-glyph`.
///
/// # Errors
///
/// An unevaluated tree, a missing key, or a rejected `style` block.
pub fn render_tree(tree: &EvalTree, meta: &PageMeta) -> Result<HtmlPage, HtmlError> {
    render_tree_with(tree, &RenderOptions::new(meta.clone()))
}

/// [`render_tree`] with a caller-supplied element table and glyph name.
///
/// # Errors
///
/// An unevaluated tree, a missing key, or a rejected `style` block.
pub fn render_tree_with(tree: &EvalTree, options: &RenderOptions) -> Result<HtmlPage, HtmlError> {
    let (body, rules, warnings) = emit::render(
        tree,
        options.catalog.clone(),
        &options.themes,
        options.meta.canonical.as_deref(),
    )?;
    let html = document::document(&options.meta, options.glyph.as_deref(), &body, &rules)?;
    Ok(HtmlPage {
        html,
        warnings,
        glyph: options.glyph.clone(),
    })
}
