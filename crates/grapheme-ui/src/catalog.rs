//! Bundled layout catalog. The compiler receives the merge of this document's
//! layout elements with the registered adapters (`Text` and `Button` are the
//! rndr-view v0 entries). Widgets are dispatched by name from that registry.
//!
//! The merged document's `$catalog` is [`CATALOG_ID`] (`grapheme-ui/v2`).
//! `grapheme-ui/v1` is retired: Button no longer accepts child elements.

/// `catalog/v2.json`. Layout primitives (`Grid` included), the reading
/// elements (`Scroll`, `Link`, `Markdown`, `CodeBlock`, `Image`), plus the
/// replaced `Text` and `Button` entries. `Link` accepts children. The surface
/// merges rndr_view v0 on top of the adapters parsed from this file.
pub(crate) const V2: &str = include_str!("../catalog/v2.json");

/// `$catalog` of the document passed to the compiler.
pub(crate) const CATALOG_ID: &str = "grapheme-ui/v2";

/// Previous catalog id. Naming it is a diagnostic, not a silent alias.
pub(crate) const RETIRED_CATALOG_ID: &str = "grapheme-ui/v1";
