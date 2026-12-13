//! Reads a GPUI test window's accessibility tree (OpenSpec change
//! `ui-accessibility`, design decision 9): activates the tree as a screen
//! reader connecting would (`VisualTestContext::simulate_accessibility_activation`),
//! then parses the last frame's update from gpui's
//! `Window::debug_a11y_tree_json` into a typed [`A11yTree`].
//!
//! The JSON is gpui's developer tooling, not a stable API, so it is read
//! here alone. In gpui 0.3.0 it is one object:
//!
//! ```json
//! { "root": "b", "gpui_focus": "a", "active_descendant_focus": null,
//!   "frame": { "frame_number": 2, "node_count": 2, ... },
//!   "nodes": {
//!     "a": { "accesskit_id": "7268498332995315595", "element_id": "Name(\"x\")",
//!            "view": "...", "source_location": "...", "synthetic": true,
//!            "children": ["c"],
//!            "aria": { "role": "Button", "on_action": ["Click", "Focus"], "label": "Save",
//!                      "description": "...", "value": "...", "placeholder": "...",
//!                      "selected": true, "expanded": false, "toggled": "True",
//!                      "orientation": "Vertical", "numeric_value": 40.0,
//!                      "min_numeric_value": 0.0, "max_numeric_value": 100.0,
//!                      "position_in_set": 2, "size_of_set": 3, "row_count": 3,
//!                      "column_count": 4, "row_index": 1, "column_index": 2 } },
//!     "b": { "accesskit_id": "0", "children": ["a"], "aria": { "role": "Window" } } } }
//! ```
//!
//! Node keys (`a`, `b`, …) are ephemeral, per frame; `accesskit_id` is the
//! node's identity across frames (its element's `GlobalElementId`), so a
//! test of a kept node compares [`Node::id`]. `element_id` and `synthetic`
//! are present in debug builds only, which tests are. A role is compared by
//! its AccessKit name (`Debug`), so [`A11yTree::find`] takes Brindle's
//! [`Role`] and [`A11yTree::find_raw`] a name Brindle doesn't use
//! (`Label`, `Window`).

/// The components' tree facts (tasks 2.x).
mod components;

use std::collections::HashMap;

use brindle_ui::a11y::Role;
use gpui::VisualTestContext;
use serde_json::Value as Json;

/// One node of the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Its key in this frame's tree.
    pub key: String,
    /// Its identity across frames.
    pub id: String,
    /// Its element's id, the leaf of its path (debug builds).
    pub element_id: Option<String>,
    /// A node of no element (`a11y_synthetic_children`).
    pub synthetic: bool,
    /// AccessKit's role name: `Button`, `Label`.
    pub role: String,
    pub label: Option<String>,
    pub description: Option<String>,
    pub value: Option<String>,
    pub placeholder: Option<String>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    /// `True` or `False` (or `Mixed`).
    pub toggled: Option<String>,
    /// `Horizontal` or `Vertical`.
    pub orientation: Option<String>,
    pub numeric_value: Option<f64>,
    pub min_numeric_value: Option<f64>,
    pub max_numeric_value: Option<f64>,
    pub position_in_set: Option<u64>,
    pub size_of_set: Option<u64>,
    /// A table's counts, and a row's or cell's place in it.
    pub row_count: Option<u64>,
    pub column_count: Option<u64>,
    pub row_index: Option<u64>,
    pub column_index: Option<u64>,
    /// The actions it offers: `Click`, `Focus`, `Expand`.
    pub actions: Vec<String>,
    /// Its children's keys, in order.
    pub children: Vec<String>,
}

impl Node {
    /// Its role is `role`.
    pub fn is(&self, role: Role) -> bool {
        self.role == role_name(role)
    }

    /// Its name, or `""`.
    pub fn name(&self) -> &str {
        self.label.as_deref().unwrap_or("")
    }

    /// It offers `action` (`Click`, `Expand`).
    pub fn offers(&self, action: &str) -> bool {
        self.actions.iter().any(|offered| offered == action)
    }

    /// `position of size`, when it carries both.
    pub fn set(&self) -> Option<(u64, u64)> {
        Some((self.position_in_set?, self.size_of_set?))
    }

    /// Its toggled state reads checked (pressed).
    pub fn checked(&self) -> Option<bool> {
        self.toggled.as_deref().map(|toggled| toggled == "True")
    }
}

/// A window's tree, as its last frame sent it.
#[derive(Clone, Debug)]
pub struct A11yTree {
    nodes: HashMap<String, Node>,
    root: Option<String>,
    focused: Option<String>,
    active_descendant: Option<String>,
    json: String,
}

/// AccessKit's name for one of Brindle's roles.
pub fn role_name(role: Role) -> String {
    format!("{:?}", role.accesskit())
}

/// Starts the window's tree, as a screen reader connecting does; the next
/// frame builds it.
pub fn activate(cx: &mut VisualTestContext) {
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
}

impl A11yTree {
    /// The window's tree after what is pending has run and the window has
    /// drawn. Panics if the tree isn't active ([`activate`]).
    pub fn read(cx: &mut VisualTestContext) -> Self {
        cx.run_until_parked();
        let json = cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("the accessibility tree is active (call `a11y::activate` first)");
        Self::parse(&json)
    }

    /// The tree a `debug_a11y_tree_json` string describes.
    pub fn parse(json: &str) -> Self {
        let doc: Json = serde_json::from_str(json).expect("the tree's JSON parses");
        let key = |field: &str| doc.get(field).and_then(Json::as_str).map(str::to_string);
        let mut nodes = HashMap::new();
        if let Some(map) = doc.get("nodes").and_then(Json::as_object) {
            for (node_key, node) in map {
                nodes.insert(node_key.clone(), parse_node(node_key, node));
            }
        }
        Self {
            nodes,
            root: key("root"),
            focused: key("gpui_focus"),
            active_descendant: key("active_descendant_focus"),
            json: json.to_string(),
        }
    }

    /// The window's node.
    pub fn root(&self) -> &Node {
        self.node(self.root.as_deref().expect("the tree has a root"))
    }

    /// The node at `key`.
    pub fn node(&self, key: &str) -> &Node {
        self.nodes.get(key).unwrap_or_else(|| panic!("no node {key} in {}", self.json))
    }

    /// Every node, in tree order (depth first from the root).
    pub fn all(&self) -> Vec<&Node> {
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            self.walk(root, &mut out);
        }
        out
    }

    fn walk<'a>(&'a self, key: &str, out: &mut Vec<&'a Node>) {
        if let Some(node) = self.nodes.get(key) {
            out.push(node);
            for child in &node.children {
                self.walk(child, out);
            }
        }
    }

    /// Every node of `role`, in tree order.
    pub fn with_role(&self, role: Role) -> Vec<&Node> {
        self.all().into_iter().filter(|node| node.is(role)).collect()
    }

    /// The node of `role` named `name`, if there is one.
    pub fn try_find(&self, role: Role, name: &str) -> Option<&Node> {
        self.try_find_raw(&role_name(role), name)
    }

    /// The node of `role` named `name`; panics, showing the tree, if there
    /// is none.
    pub fn find(&self, role: Role, name: &str) -> &Node {
        self.try_find(role, name).unwrap_or_else(|| panic!("no {role:?} named {name:?} in {}", self.outline()))
    }

    /// As [`Self::try_find`], for a role named by AccessKit's name.
    pub fn try_find_raw(&self, role: &str, name: &str) -> Option<&Node> {
        self.all().into_iter().find(|node| node.role == role && node.name() == name)
    }

    /// As [`Self::find`], for a role named by AccessKit's name.
    pub fn find_raw(&self, role: &str, name: &str) -> &Node {
        self.try_find_raw(role, name).unwrap_or_else(|| panic!("no {role} named {name:?} in {}", self.outline()))
    }

    /// The node holding keyboard focus.
    pub fn focused(&self) -> Option<&Node> {
        self.focused.as_deref().map(|key| self.node(key))
    }

    /// The node a focused list reports as its active descendant.
    pub fn active_descendant(&self) -> Option<&Node> {
        self.active_descendant.as_deref().map(|key| self.node(key))
    }

    /// `node`'s children, in order.
    pub fn children_of(&self, node: &Node) -> Vec<&Node> {
        node.children.iter().map(|key| self.node(key)).collect()
    }

    /// Every node under `node`, in tree order.
    pub fn descendants_of(&self, node: &Node) -> Vec<&Node> {
        let mut out = Vec::new();
        for child in &node.children {
            self.walk(child, &mut out);
        }
        out
    }

    /// The node whose children hold `node`.
    pub fn parent_of(&self, node: &Node) -> Option<&Node> {
        self.nodes.values().find(|parent| parent.children.contains(&node.key))
    }

    /// One line per node, indented by depth: `Role "name"`, for a
    /// failure's message.
    pub fn outline(&self) -> String {
        let mut out = String::new();
        if let Some(root) = &self.root {
            self.outline_into(root, 0, &mut out);
        }
        out
    }

    fn outline_into(&self, key: &str, depth: usize, out: &mut String) {
        if let Some(node) = self.nodes.get(key) {
            out.push_str(&format!("\n{}{} {:?}", "  ".repeat(depth), node.role, node.name()));
            for child in &node.children {
                self.outline_into(child, depth + 1, out);
            }
        }
    }
}

fn parse_node(key: &str, node: &Json) -> Node {
    let aria = node.get("aria").cloned().unwrap_or(Json::Null);
    let text = |field: &str| aria.get(field).and_then(Json::as_str).map(str::to_string);
    let flag = |field: &str| aria.get(field).and_then(Json::as_bool);
    let number = |field: &str| aria.get(field).and_then(Json::as_f64);
    let count = |field: &str| aria.get(field).and_then(Json::as_u64);
    let strings = |value: Option<&Json>| -> Vec<String> {
        value
            .and_then(Json::as_array)
            .map(|items| items.iter().filter_map(Json::as_str).map(str::to_string).collect())
            .unwrap_or_default()
    };
    Node {
        key: key.to_string(),
        id: node.get("accesskit_id").and_then(Json::as_str).unwrap_or_default().to_string(),
        element_id: node.get("element_id").and_then(Json::as_str).map(str::to_string),
        synthetic: node.get("synthetic").and_then(Json::as_bool).unwrap_or(false),
        role: text("role").unwrap_or_default(),
        label: text("label"),
        description: text("description"),
        value: text("value"),
        placeholder: text("placeholder"),
        selected: flag("selected"),
        expanded: flag("expanded"),
        toggled: text("toggled"),
        orientation: text("orientation"),
        numeric_value: number("numeric_value"),
        min_numeric_value: number("min_numeric_value"),
        max_numeric_value: number("max_numeric_value"),
        position_in_set: count("position_in_set"),
        size_of_set: count("size_of_set"),
        row_count: count("row_count"),
        column_count: count("column_count"),
        row_index: count("row_index"),
        column_index: count("column_index"),
        actions: strings(aria.get("on_action")),
        children: strings(node.get("children")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// gpui 0.3.0's JSON for a window holding a focused button `Save`
    /// (task 1.1's spike), with a tab added to show the set and states.
    const SAMPLE: &str = r#"{
      "root": "b",
      "gpui_focus": "a",
      "active_descendant_focus": "c",
      "frame": { "frame_number": 2, "node_count": 3 },
      "nodes": {
        "a": {
          "accesskit_id": "7268498332995315595",
          "element_id": "Name(\"x\")",
          "view": "brindle::test_support::a11y::spike::Root",
          "source_location": "src/test_support/a11y.rs:14:17",
          "aria": { "role": "Button", "on_action": ["Click", "Focus"], "label": "Save" }
        },
        "b": { "accesskit_id": "0", "children": ["a", "c"], "aria": { "role": "Window" } },
        "c": {
          "accesskit_id": "42",
          "synthetic": true,
          "aria": { "role": "Tab", "label": "build", "description": "bell", "selected": false,
                    "toggled": "True", "orientation": "Vertical", "numeric_value": 40.0,
                    "min_numeric_value": 0.0, "max_numeric_value": 100.0,
                    "position_in_set": 2, "size_of_set": 3 }
        }
      }
    }"#;

    #[test]
    fn the_sample_parses_into_its_nodes() {
        let tree = A11yTree::parse(SAMPLE);
        assert_eq!(tree.root().role, "Window");
        let save = tree.find(Role::Button, "Save");
        assert_eq!(save.id, "7268498332995315595");
        assert_eq!(save.element_id.as_deref(), Some("Name(\"x\")"));
        assert!(save.offers("Click") && save.offers("Focus") && !save.offers("Expand"));
        assert!(!save.synthetic);
        assert_eq!(tree.focused().map(|node| node.name()), Some("Save"));
        let tab = tree.active_descendant().expect("an active descendant");
        assert!(tab.is(Role::Tab) && tab.synthetic);
        assert_eq!(tab.description.as_deref(), Some("bell"));
        assert_eq!((tab.selected, tab.checked(), tab.set()), (Some(false), Some(true), Some((2, 3))));
        assert_eq!(tab.orientation.as_deref(), Some("Vertical"));
        assert_eq!((tab.numeric_value, tab.min_numeric_value, tab.max_numeric_value), (Some(40.), Some(0.), Some(100.)));
        assert_eq!(tree.children_of(tree.root()).iter().map(|node| node.key.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert_eq!(tree.parent_of(tab).map(|node| node.role.as_str()), Some("Window"));
        assert_eq!(tree.all().len(), 3);
        assert_eq!(tree.with_role(Role::Tab).len(), 1);
        assert!(tree.try_find(Role::Button, "Cancel").is_none());
        assert_eq!(tree.find_raw("Window", "").key, "b");
    }

    #[test]
    fn a_tree_without_focus_reports_none() {
        let tree = A11yTree::parse(r#"{"root":"a","gpui_focus":null,"active_descendant_focus":null,"nodes":{"a":{"accesskit_id":"0","aria":{"role":"Window"}}}}"#);
        assert!(tree.focused().is_none() && tree.active_descendant().is_none());
        assert!(tree.descendants_of(tree.root()).is_empty());
    }
}
