//! Element adapters registered on a surface, and the catalog they compile with.
//!
//! Built-in layout widgets and [`rndr_view::adapters`] share one table. A later
//! registration of the same name replaces the earlier adapter and its catalog
//! entry, so the document passed to `element_catalog` has one element per name.

use std::collections::HashMap;
use std::sync::OnceLock;

use rndr_core::World;
use rndr_view::{
    AdapterSet, CatalogElement, CatalogProp, ElementAdapter, ElementCatalog, EventRoute, PropType,
    RoutedEvent,
};
use serde_json::{Value as JsonValue, json};

use crate::catalog::V1;

/// Adapters a surface can project, in registration order.
///
/// Re-registering a name keeps its position and replaces the adapter. That is
/// how rndr-view v0 `Text` and `Button` replace grapheme-ui's v1 entries
/// without leaving a second name.
pub(crate) struct AdapterRegistry {
    adapters: Vec<ElementAdapter>,
    index: HashMap<String, usize>,
}

impl Clone for AdapterRegistry {
    fn clone(&self) -> Self {
        let mut registry = Self::new();
        for adapter in &self.adapters {
            registry.register(clone_adapter(adapter));
        }
        registry
    }
}

impl AdapterRegistry {
    pub(crate) fn new() -> Self {
        Self {
            adapters: Vec::new(),
            index: HashMap::new(),
        }
    }

    /// Layout builtins, then the rndr_view v0 bundle.
    ///
    /// `Text` and `Button` keep grapheme-ui's projectors (so existing screens
    /// do not move) and rndr-view v0's catalog entries (`role`, `variant`,
    /// and a leaf `Button`). Every other v0 element is the rndr_view adapter.
    pub(crate) fn standard() -> &'static Self {
        static REGISTRY: OnceLock<AdapterRegistry> = OnceLock::new();
        REGISTRY.get_or_init(Self::build_standard)
    }

    fn build_standard() -> Self {
        let mut registry = Self::new();
        // v0 first, then the built-ins. Text and Button in the built-in list
        // carry the v0 catalog entry and grapheme-ui's projector, so the
        // replacement keeps one name and the pixels of the existing widgets.
        // A host that calls `register_all` again replaces those projectors.
        registry.register_all(rndr_view::adapters());
        for adapter in crate::project::builtin_adapters() {
            registry.register(adapter);
        }
        registry
    }

    /// Insert `adapter`, replacing an adapter of the same name.
    pub(crate) fn register(&mut self, adapter: ElementAdapter) {
        let name = adapter.catalog.name.clone();
        if let Some(&index) = self.index.get(&name) {
            self.adapters[index] = adapter;
        } else {
            self.index.insert(name, self.adapters.len());
            self.adapters.push(adapter);
        }
    }

    /// Register every adapter in `set`. Same-name entries are replaced.
    pub(crate) fn register_all(&mut self, set: &AdapterSet) {
        for adapter in set.iter() {
            self.register(clone_adapter(adapter));
        }
    }

    pub(crate) fn get(&self, name: &str) -> Option<&ElementAdapter> {
        self.index.get(name).map(|&index| &self.adapters[index])
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &ElementAdapter> {
        self.adapters.iter()
    }

    /// One catalog document for the compiler. `$catalog` stays `grapheme-ui/v1`.
    pub(crate) fn catalog_json(&self) -> String {
        let elements: Vec<JsonValue> = self
            .adapters
            .iter()
            .map(|adapter| element_json(&adapter.catalog))
            .collect();
        json!({
            "$catalog": "grapheme-ui/v1",
            "elements": elements,
        })
        .to_string()
    }

    /// Events currently queued for every registered route.
    ///
    /// Action intents are read, not consumed. The surface takes the ones it owns.
    pub(crate) fn drain_events(&self, world: &World) -> Vec<RoutedEvent> {
        let mut events = Vec::new();
        for adapter in &self.adapters {
            for route in &adapter.events {
                events.extend((route.drain)(world));
            }
        }
        events
    }
}

pub(crate) fn clone_adapter(adapter: &ElementAdapter) -> ElementAdapter {
    ElementAdapter {
        catalog: adapter.catalog.clone(),
        project: adapter.project,
        update: adapter.update,
        events: adapter.events.clone(),
        on_evict: adapter.on_evict,
    }
}

/// Catalog entry from `catalog/v1.json`.
pub(crate) fn v1_element(name: &str) -> CatalogElement {
    ElementCatalog::parse(V1)
        .unwrap_or_else(|err| panic!("catalog/v1.json is valid: {err}"))
        .element(name)
        .unwrap_or_else(|| panic!("catalog/v1.json is missing {name}"))
        .clone()
}

/// `Text` or `Button` from rndr-view v0. These replace the v1 entries.
pub(crate) fn v0_element(name: &str) -> CatalogElement {
    rndr_view::adapters()
        .get(name)
        .unwrap_or_else(|| panic!("rndr_view v0 is missing {name}"))
        .catalog
        .clone()
}

pub(crate) fn divider_element() -> CatalogElement {
    CatalogElement {
        name: "Divider".into(),
        role: "separator".into(),
        content: false,
        children: false,
        props: vec![CatalogProp {
            name: "label".into(),
            ty: PropType::String,
        }],
        events: Vec::new(),
    }
}

pub(crate) fn route(
    source: &'static str,
    event: &'static str,
    drain: fn(&World) -> Vec<RoutedEvent>,
) -> EventRoute {
    EventRoute {
        source,
        event,
        drain,
    }
}

fn element_json(element: &CatalogElement) -> JsonValue {
    json!({
        "name": element.name,
        "role": element.role,
        "content": element.content,
        "children": element.children,
        "props": element.props.iter().map(|prop| json!({
            "name": prop.name,
            "type": prop.ty.as_str(),
        })).collect::<Vec<_>>(),
        "events": element.events.iter().map(|event| json!({
            "name": event.name,
            "payload": event.payload.iter().map(|param| json!({
                "name": param.name,
                "type": param.ty,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

/// Append a fix for a prop or child list that v0 dropped when it replaced v1.
///
/// v0 did not rename `content`, `label`, or `enabled`. It added `Text.role`
/// and `Button.variant`, and `Button` no longer accepts child elements.
pub(crate) fn clarify_catalog_diagnostic(message: &str) -> String {
    const NOTE: &str = " Text and Button are the rndr-view/v0 entries, which replaced grapheme-ui v1. No v1 prop was renamed: Text still takes `content` and an optional typography `role` (`reading`, `title`, `heading`, `label`, `emphasis`, `secondary`, `caption`, `overline`, `code`). Button still takes `label` and `enabled`, plus an optional `variant` (`primary`, `secondary`, `quiet`, `destructive`), and no longer accepts child elements.";
    let replaced = message.contains("'Text'") || message.contains("'Button'");
    let about_props = message.contains("has no prop '") || message.contains("cannot have children");
    if replaced && about_props {
        format!("{message}.{NOTE}")
    } else {
        message.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v0_text_and_button_replace_v1_and_keep_one_name() {
        let registry = AdapterRegistry::standard();
        let doc: JsonValue = serde_json::from_str(&registry.catalog_json()).unwrap();
        assert_eq!(doc["$catalog"], "grapheme-ui/v1");
        let elements = doc["elements"].as_array().unwrap();
        let count = |name: &str| {
            elements
                .iter()
                .filter(|element| element["name"] == name)
                .count()
        };
        assert_eq!(count("Text"), 1);
        assert_eq!(count("Button"), 1);
        assert_eq!(count("Card"), 1);
        assert_eq!(count("Switch"), 1);
        assert_eq!(count("Slider"), 1);
        assert_eq!(count("Column"), 1);

        let button = elements
            .iter()
            .find(|element| element["name"] == "Button")
            .unwrap();
        assert_eq!(button["children"], false);
        let props: Vec<_> = button["props"]
            .as_array()
            .unwrap()
            .iter()
            .map(|prop| prop["name"].as_str().unwrap())
            .collect();
        assert_eq!(props, ["label", "variant", "enabled"]);

        let text = elements
            .iter()
            .find(|element| element["name"] == "Text")
            .unwrap();
        let text_props: Vec<_> = text["props"]
            .as_array()
            .unwrap()
            .iter()
            .map(|prop| prop["name"].as_str().unwrap())
            .collect();
        assert_eq!(text_props, ["content", "role"]);

        // grapheme-ui's projectors stay on the eight built-ins. Card is rndr_view's.
        let text_adapter = registry.get("Text").unwrap();
        let card = registry.get("Card").unwrap();
        assert!(!std::ptr::fn_addr_eq(text_adapter.project, card.project));
        assert!(registry.get("Divider").is_some());
    }

    #[test]
    fn routes_cover_switch_slider_checkbox_button_and_text_field() {
        let registry = AdapterRegistry::standard();
        let sources: Vec<_> = registry
            .iter()
            .flat_map(|adapter| adapter.events.iter().map(|route| route.source))
            .collect();
        assert!(sources.contains(&"SwitchChanged"));
        assert!(sources.contains(&"SelectionChange"));
        assert!(sources.contains(&"SliderChange"));
        assert!(sources.contains(&"ActionIntent"));
        assert!(sources.contains(&"TextChanged"));
    }

    #[test]
    fn removed_button_child_and_unknown_prop_name_the_replacement() {
        let child = clarify_catalog_diagnostic(
            "view 'V', element 'go': 'Button' cannot have children in catalog 'grapheme-ui/v1'",
        );
        assert!(
            child.contains("no longer accepts child elements"),
            "{child}"
        );
        assert!(child.contains("label"), "{child}");
        assert!(child.contains("variant"), "{child}");

        let prop = clarify_catalog_diagnostic(
            "view 'V', element 'go': 'Button' has no prop 'text'; its props are: label, variant, enabled in catalog 'grapheme-ui/v1'",
        );
        assert!(prop.contains("No v1 prop was renamed"), "{prop}");
        assert!(prop.contains("`label`"), "{prop}");
    }
}
