//! Bundled layout catalog. The compiler receives the merge of this document's
//! layout elements with the registered adapters (`Text` and `Button` are the
//! rndr-view v0 entries). Widgets are dispatched by name from that registry.

/// `catalog/v1.json`. Layout primitives plus the replaced `Text` and `Button`
/// entries. The surface merges rndr_view v0 on top of the adapters parsed
/// from this file.
pub(crate) const V1: &str = include_str!("../catalog/v1.json");
