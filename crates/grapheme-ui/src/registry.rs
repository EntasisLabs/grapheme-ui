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

use crate::catalog::{CATALOG_ID, RETIRED_CATALOG_ID, V2};

/// Adapters a surface can project, in registration order.
///
/// Re-registering a name keeps its position and replaces the adapter. That is
/// how rndr-view v0 `Text` and `Button` replace the earlier entries without
/// leaving a second name. Last registration wins.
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
    /// and a leaf `Button`). Those projectors will be removed once rndr_view's
    /// match that look. Every other v0 element is the rndr_view adapter.
    pub(crate) fn standard() -> &'static Self {
        static REGISTRY: OnceLock<AdapterRegistry> = OnceLock::new();
        REGISTRY.get_or_init(Self::build_standard)
    }

    fn build_standard() -> Self {
        let mut registry = Self::new();
        // v0 first, then the built-ins. Text and Button in the built-in list
        // carry the v0 catalog entry and grapheme-ui's projector, so the
        // replacement keeps one name and the pixels of the existing widgets.
        // Last registration wins: calling `register_all` again replaces those
        // projectors. They stay until rndr_view's projectors match this look.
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

    /// Drop adapters whose element name is not in `keep`. Order of the rest is unchanged.
    pub(crate) fn retain_names(&mut self, keep: &std::collections::HashSet<String>) {
        self.adapters
            .retain(|adapter| keep.contains(&adapter.catalog.name));
        self.index.clear();
        for (index, adapter) in self.adapters.iter().enumerate() {
            self.index.insert(adapter.catalog.name.clone(), index);
        }
    }

    /// One catalog document for the compiler. `$catalog` is [`CATALOG_ID`].
    pub(crate) fn catalog_json(&self) -> String {
        let elements: Vec<JsonValue> = self
            .adapters
            .iter()
            .map(|adapter| element_json(&adapter.catalog))
            .collect();
        json!({
            "$catalog": CATALOG_ID,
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

/// Catalog entry from `catalog/v2.json`.
///
/// rndr_view 0.9 stores only scalar prop types. grapheme 0.12 also accepts
/// `{ "list": <type> }`. Those props are `Text` on the adapter (it does not
/// type-check) and [`element_json`] writes the type from the file, so the
/// compiler still checks the list.
pub(crate) fn layout_element(name: &str) -> CatalogElement {
    ElementCatalog::parse(adapter_catalog_json())
        .unwrap_or_else(|err| panic!("catalog/v2.json is valid: {err}"))
        .element(name)
        .unwrap_or_else(|| panic!("catalog/v2.json is missing {name}"))
        .clone()
}

/// `catalog/v2.json` with non-scalar prop types rewritten to `Text`.
fn adapter_catalog_json() -> &'static str {
    static JSON: OnceLock<String> = OnceLock::new();
    JSON.get_or_init(sanitize_v2_for_adapter).as_str()
}

fn sanitize_v2_for_adapter() -> String {
    let mut doc: JsonValue = serde_json::from_str(V2).expect("catalog/v2.json is JSON");
    if let Some(elements) = doc.get_mut("elements").and_then(JsonValue::as_array_mut) {
        for element in elements {
            let Some(props) = element.get_mut("props").and_then(JsonValue::as_array_mut) else {
                continue;
            };
            for prop in props {
                if prop.get("type").is_some_and(|ty| !ty.is_string()) {
                    prop["type"] = JsonValue::from("Text");
                }
            }
        }
    }
    doc.to_string()
}

fn authored_prop_type(element: &str, prop: &str) -> Option<JsonValue> {
    static TYPES: OnceLock<HashMap<(String, String), JsonValue>> = OnceLock::new();
    TYPES
        .get_or_init(|| {
            let doc: JsonValue = serde_json::from_str(V2).expect("catalog/v2.json is JSON");
            let mut types = HashMap::new();
            let Some(elements) = doc.get("elements").and_then(JsonValue::as_array) else {
                return types;
            };
            for element in elements {
                let Some(name) = element.get("name").and_then(JsonValue::as_str) else {
                    continue;
                };
                let Some(props) = element.get("props").and_then(JsonValue::as_array) else {
                    continue;
                };
                for prop in props {
                    let Some(prop_name) = prop.get("name").and_then(JsonValue::as_str) else {
                        continue;
                    };
                    if let Some(ty) = prop.get("type") {
                        types.insert((name.to_string(), prop_name.to_string()), ty.clone());
                    }
                }
            }
            types
        })
        .get(&(element.to_string(), prop.to_string()))
        .cloned()
}

/// Why a host must not keep compiling against `grapheme-ui/v1`.
pub(crate) fn retired_catalog_diagnostic() -> String {
    format!(
        "catalog '{RETIRED_CATALOG_ID}' was renamed to '{CATALOG_ID}' because Button no longer accepts child elements. Use '{CATALOG_ID}'."
    )
}

/// `true` when `json` is a catalog document that still names v1.
pub(crate) fn catalog_id_retired(json: &str) -> bool {
    serde_json::from_str::<JsonValue>(json)
        .ok()
        .and_then(|value| {
            value
                .get("$catalog")
                .and_then(JsonValue::as_str)
                .map(str::to_string)
        })
        .is_some_and(|name| name == RETIRED_CATALOG_ID)
}

/// Line and column of `grapheme-ui/v1` in a `.gr` file, when the source names it.
pub(crate) fn retired_catalog_in_source(source: &str) -> Option<(u32, u32)> {
    let (offset, _) = source.match_indices(RETIRED_CATALOG_ID).next()?;
    let mut line = 1u32;
    let mut column = 1u32;
    for ch in source[..offset].chars() {
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    Some((line, column))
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

/// Keep catalog elements whose names are in `keep`. `$catalog` is unchanged.
pub(crate) fn filter_catalog_json(json: &str, keep: &std::collections::HashSet<String>) -> String {
    let Ok(mut value) = serde_json::from_str::<JsonValue>(json) else {
        return json.to_string();
    };
    if let Some(elements) = value.get_mut("elements").and_then(JsonValue::as_array_mut) {
        elements.retain(|element| {
            element
                .get("name")
                .and_then(JsonValue::as_str)
                .is_some_and(|name| keep.contains(name))
        });
    }
    value.to_string()
}

fn element_json(element: &CatalogElement) -> JsonValue {
    json!({
        "name": element.name,
        "role": element.role,
        "content": element.content,
        "children": element.children,
        "props": element.props.iter().map(|prop| json!({
            "name": prop.name,
            "type": authored_prop_type(&element.name, &prop.name)
                .unwrap_or_else(|| JsonValue::from(prop.ty.as_str())),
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
    const NOTE: &str = " Text and Button are the rndr-view/v0 entries in grapheme-ui/v2. No prop was renamed: Text still takes `content` and an optional typography `role` (`reading`, `title`, `heading`, `label`, `emphasis`, `secondary`, `caption`, `overline`, `code`). Button still takes `label` and `enabled`, plus an optional `variant` (`primary`, `secondary`, `quiet`, `destructive`), and no longer accepts child elements.";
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
        assert_eq!(doc["$catalog"], "grapheme-ui/v2");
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
        assert_eq!(count("Scroll"), 1);
        assert_eq!(count("Link"), 1);
        assert_eq!(count("Markdown"), 1);
        assert_eq!(count("CodeBlock"), 1);
        assert_eq!(count("Image"), 1);

        let link = elements
            .iter()
            .find(|element| element["name"] == "Link")
            .unwrap();
        let link_props: Vec<_> = link["props"]
            .as_array()
            .unwrap()
            .iter()
            .map(|prop| prop["name"].as_str().unwrap())
            .collect();
        assert_eq!(link_props, ["label", "href"]);
        assert_eq!(link["children"], true);

        let grid = elements
            .iter()
            .find(|element| element["name"] == "Grid")
            .unwrap();
        assert_eq!(grid["children"], true);
        assert_eq!(grid["role"], "group");
        assert_eq!(
            grid["props"][0],
            json!({ "name": "columns", "type": { "list": "Float" } })
        );
        assert_eq!(count("Grid"), 1);

        let code = elements
            .iter()
            .find(|element| element["name"] == "CodeBlock")
            .unwrap();
        let code_props: Vec<_> = code["props"]
            .as_array()
            .unwrap()
            .iter()
            .map(|prop| prop["name"].as_str().unwrap())
            .collect();
        assert_eq!(code_props, ["code", "title", "language"]);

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
            "view 'V', element 'go': 'Button' cannot have children in catalog 'grapheme-ui/v2'",
        );
        assert!(
            child.contains("no longer accepts child elements"),
            "{child}"
        );
        assert!(child.contains("label"), "{child}");
        assert!(child.contains("variant"), "{child}");

        let prop = clarify_catalog_diagnostic(
            "view 'V', element 'go': 'Button' has no prop 'text'; its props are: label, variant, enabled in catalog 'grapheme-ui/v2'",
        );
        assert!(prop.contains("No prop was renamed"), "{prop}");
        assert!(prop.contains("`label`"), "{prop}");
    }
}
