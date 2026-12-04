//! The layout Brindle keeps with each tab's terminal server sessions, while
//! it runs (`SET_LAYOUT`, client protocol 3, once a second when it changed)
//! and as it detaches them on quit, and how a launch's sweep puts sessions
//! back into their tabs from it (OpenSpec change `session-layout-in-server`).
//!
//! Every session of a tab is detached with the same blob: the tab's split
//! tree with session keys as leaves, its active zone, its manual title and
//! its place among the tabs of the Brindle that recorded it ([`record`]). The core keeps it in the
//! session's meta without reading it and lists it with the session while it
//! stays detached. A sweep groups the sessions it opens by the tab they name
//! ([`group`]), so a split comes back whichever Brindle sweeps it.
//!
//! `session.toml` still restores the instance's own tabs first; only the
//! sessions it doesn't take are grouped here.

use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::zone_tree::{SplitAxis, ZoneId, ZoneTree};
use brindle_remote_protocol::client::SessionInfo;

/// The blob format this build writes and reads; another is ignored.
pub const VERSION: u32 = 1;

/// One tab, as each of its sessions carries it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub v: u32,
    /// The id of the Brindle process that recorded it (its pid and start
    /// time, made once in `main.rs` by [`origin_id`]); with `index`, the tab.
    pub origin: String,
    /// The tab's place in the strip when recorded.
    pub index: u32,
    /// Its manual title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub zones: Node,
}

/// A zone split tree with session keys as leaves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Node {
    Split {
        split: SplitAxis,
        first: Box<Node>,
        second: Box<Node>,
    },
    Leaf {
        key: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        active: bool,
    },
}

impl Node {
    fn has_key(&self, wanted: &str) -> bool {
        match self {
            Node::Leaf { key, .. } => key == wanted,
            Node::Split { first, second, .. } => first.has_key(wanted) || second.has_key(wanted),
        }
    }
}

/// The id of a Brindle process, shared by the layouts of all its tabs: its
/// `pid` and the time it started, `since_epoch`, in hex nanoseconds. Unique
/// enough to keep two Brindles' tabs apart. `main.rs` makes it once.
pub fn origin_id(pid: u32, since_epoch: Duration) -> String {
    format!("{pid:x}-{:x}", since_epoch.as_nanos())
}

/// The layout a tab's sessions are detached with: `tree` with each zone's
/// session key from `keys`. A zone without one (a message, a session not
/// started yet) is left out, its split's sibling taking its place; the first
/// zone left is active when `active` was left out. `None` when no zone has a
/// session.
pub fn record(
    tree: &ZoneTree,
    active: ZoneId,
    keys: &HashMap<ZoneId, String>,
    origin: &str,
    index: usize,
    title: Option<&str>,
) -> Option<serde_json::Value> {
    fn node(tree: &ZoneTree, active: ZoneId, keys: &HashMap<ZoneId, String>) -> Option<Node> {
        match tree {
            ZoneTree::Leaf(id) => keys.get(id).map(|key| Node::Leaf {
                key: key.clone(),
                active: *id == active,
            }),
            ZoneTree::Split {
                axis,
                first,
                second,
            } => match (node(first, active, keys), node(second, active, keys)) {
                (Some(first), Some(second)) => Some(Node::Split {
                    split: *axis,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (one, other) => one.or(other),
            },
        }
    }
    let mut zones = node(tree, active, keys)?;
    if !node_has_active(&zones) {
        activate_first(&mut zones);
    }
    let layout = Layout {
        v: VERSION,
        origin: origin.to_string(),
        index: u32::try_from(index).unwrap_or(u32::MAX),
        title: title
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string),
        zones,
    };
    serde_json::to_value(layout).ok()
}

fn node_has_active(node: &Node) -> bool {
    match node {
        Node::Leaf { active, .. } => *active,
        Node::Split { first, second, .. } => node_has_active(first) || node_has_active(second),
    }
}

fn activate_first(node: &mut Node) {
    match node {
        Node::Leaf { active, .. } => *active = true,
        Node::Split { first, .. } => activate_first(first),
    }
}

/// A zone split tree with `T` at its leaves.
#[derive(Debug, Clone, PartialEq)]
pub enum Tree<T> {
    Leaf {
        item: T,
        active: bool,
    },
    Split {
        axis: SplitAxis,
        first: Box<Tree<T>>,
        second: Box<Tree<T>>,
    },
}

impl<T> Tree<T> {
    fn leaf(item: T) -> Self {
        Tree::Leaf { item, active: true }
    }

    /// The leaves in order.
    pub fn items(&self) -> Vec<&T> {
        match self {
            Tree::Leaf { item, .. } => vec![item],
            Tree::Split { first, second, .. } => {
                let mut items = first.items();
                items.extend(second.items());
                items
            }
        }
    }

    /// The active leaf, else the first.
    #[cfg(test)]
    pub fn active(&self) -> &T {
        fn find<T>(tree: &Tree<T>) -> Option<&T> {
            match tree {
                Tree::Leaf { item, active } => active.then_some(item),
                Tree::Split { first, second, .. } => find(first).or_else(|| find(second)),
            }
        }
        find(self).unwrap_or_else(|| self.items()[0])
    }

    fn has_active(&self) -> bool {
        match self {
            Tree::Leaf { active, .. } => *active,
            Tree::Split { first, second, .. } => first.has_active() || second.has_active(),
        }
    }

    fn activate_first(&mut self) {
        match self {
            Tree::Leaf { active, .. } => *active = true,
            Tree::Split { first, .. } => first.activate_first(),
        }
    }
}

impl<T> Tree<T> {
    /// The same tree with `f` of each leaf's item.
    pub fn map<U>(self, f: &impl Fn(T) -> U) -> Tree<U> {
        match self {
            Tree::Leaf { item, active } => Tree::Leaf {
                item: f(item),
                active,
            },
            Tree::Split {
                axis,
                first,
                second,
            } => Tree::Split {
                axis,
                first: Box::new(first.map(f)),
                second: Box::new(second.map(f)),
            },
        }
    }
}

/// A tab a sweep opens: one session, or several in their recorded split,
/// of either kind; `T` is a session, or a session with what was found for
/// it.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutTab<T = SessionInfo> {
    /// The recorded manual title.
    pub title: Option<String>,
    pub zones: Tree<T>,
}

impl<T> LayoutTab<T> {
    /// The active zone's session.
    #[cfg(test)]
    pub fn active(&self) -> &T {
        self.zones.active()
    }

    /// The tab with `f` of each zone's item, its title kept.
    pub fn map<U>(self, f: impl Fn(T) -> U) -> LayoutTab<U> {
        LayoutTab {
            title: self.title,
            zones: self.zones.map(&f),
        }
    }

    /// The tab's one session, or the tab back when it is split.
    #[allow(
        clippy::result_large_err,
        reason = "the `Err` hands the caller's own tab back unchanged, once per restored tab; a boxed copy would move it for nothing"
    )]
    pub fn into_single(self) -> Result<T, Self> {
        match self.zones {
            Tree::Leaf { item, .. } => Ok(item),
            zones => Err(Self { zones, ..self }),
        }
    }

    /// The split as a `ZoneTree` with ids from 1, each leaf's item, and the
    /// active zone's id.
    pub fn into_tree(self) -> (ZoneTree, Vec<(ZoneId, T)>, ZoneId) {
        fn build<T>(
            tree: Tree<T>,
            next: &mut u64,
            leaves: &mut Vec<(ZoneId, T)>,
            active_id: &mut Option<ZoneId>,
        ) -> ZoneTree {
            match tree {
                Tree::Leaf { item, active } => {
                    let id = ZoneId(*next);
                    *next += 1;
                    if active && active_id.is_none() {
                        *active_id = Some(id);
                    }
                    leaves.push((id, item));
                    ZoneTree::Leaf(id)
                }
                Tree::Split {
                    axis,
                    first,
                    second,
                } => ZoneTree::Split {
                    axis,
                    first: Box::new(build(*first, next, leaves, active_id)),
                    second: Box::new(build(*second, next, leaves, active_id)),
                },
            }
        }
        let (mut next, mut leaves, mut active) = (1, Vec::new(), None);
        let tree = build(self.zones, &mut next, &mut leaves, &mut active);
        (tree, leaves, active.unwrap_or(ZoneId(1)))
    }
}

/// `info`'s layout, when it is one this build reads and it names `info`
/// itself (a blob from another tab, or junk, places nothing).
fn layout_of(info: &SessionInfo) -> Option<Layout> {
    let layout: Layout = serde_json::from_value(info.layout.clone()?).ok()?;
    (layout.v == VERSION && !info.key.is_empty() && layout.zones.has_key(&info.key))
        .then_some(layout)
}

/// The tabs that `sessions` (those a sweep opens, detached and not taken by
/// a restored zone) open as. Sessions detached with one tab's layout are
/// that tab, its split tree pruned to the sessions here (a split's sibling
/// takes a missing zone's place; the first zone is active when the recorded
/// active one is missing). The rest are tabs of their own. A Brindle's tabs
/// keep their recorded order, together where the oldest session among them
/// sorts; a tab of its own sorts by its session; sessions sort by start time,
/// then id.
pub fn group(sessions: Vec<SessionInfo>) -> Vec<LayoutTab> {
    struct Group {
        /// `(origin, index)` for a recorded tab.
        tab: Option<(String, u32)>,
        layout: Option<Layout>,
        members: Vec<SessionInfo>,
    }
    let mut groups: Vec<Group> = Vec::new();
    for info in sessions {
        let Some(layout) = layout_of(&info) else {
            groups.push(Group {
                tab: None,
                layout: None,
                members: vec![info],
            });
            continue;
        };
        let tab = (layout.origin.clone(), layout.index);
        match groups.iter_mut().find(|g| g.tab.as_ref() == Some(&tab)) {
            Some(group) => group.members.push(info),
            None => groups.push(Group {
                tab: Some(tab),
                layout: Some(layout),
                members: vec![info],
            }),
        }
    }

    // Each tab with its sort key: where its origin (or its own session) sorts,
    // then its index.
    let mut tabs: Vec<((u64, u32, String, u32), LayoutTab)> = Vec::new();
    let flat = |info: SessionInfo, tabs: &mut Vec<_>| {
        let key = (info.started, info.session, String::new(), 0);
        tabs.push((
            key,
            LayoutTab {
                title: None,
                zones: Tree::leaf(info),
            },
        ));
    };
    for group in groups {
        let (Some((origin, index)), Some(layout)) = (group.tab, group.layout) else {
            group
                .members
                .into_iter()
                .for_each(|info| flat(info, &mut tabs));
            continue;
        };
        let mut members: HashMap<String, SessionInfo> = group
            .members
            .into_iter()
            .map(|info| (info.key.clone(), info))
            .collect();
        let Some(mut zones) = prune(layout.zones, &mut members) else {
            continue;
        };
        if !zones.has_active() {
            zones.activate_first();
        }
        // A tab holds zones of both kinds (OpenSpec change
        // `zones-mixed-tabs`, decision 9): every session the layout names
        // and this server has stays.
        let oldest = zones
            .items()
            .into_iter()
            .map(|s| (s.started, s.session))
            .min()
            .unwrap_or_default();
        let title = layout
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string);
        tabs.push((
            (oldest.0, oldest.1, origin, index),
            LayoutTab { title, zones },
        ));
        // Members its tree doesn't name (another detach of the same tab
        // can't make these; kept anyway) are tabs of their own.
        let mut left: Vec<SessionInfo> = members.into_values().collect();
        left.sort_by_key(|s| (s.started, s.session));
        left.into_iter().for_each(|info| flat(info, &mut tabs));
    }
    // An origin sorts by its oldest session over all its tabs.
    let mut anchors: HashMap<String, (u64, u32)> = HashMap::new();
    for ((started, session, origin, _), _) in &tabs {
        if !origin.is_empty() {
            let anchor = anchors
                .entry(origin.clone())
                .or_insert((*started, *session));
            *anchor = (*anchor).min((*started, *session));
        }
    }
    tabs.sort_by_key(|((started, session, origin, index), _)| {
        let anchor = anchors.get(origin).copied().unwrap_or((*started, *session));
        (anchor, origin.clone(), *index)
    });
    tabs.into_iter().map(|(_, tab)| tab).collect()
}

/// `node` with each leaf's session taken from `members`, without the leaves
/// it has none for; `None` when none is left.
fn prune(node: Node, members: &mut HashMap<String, SessionInfo>) -> Option<Tree<SessionInfo>> {
    match node {
        Node::Leaf { key, active } => members.remove(&key).map(|item| Tree::Leaf { item, active }),
        Node::Split {
            split,
            first,
            second,
        } => match (prune(*first, members), prune(*second, members)) {
            (Some(first), Some(second)) => Some(Tree::Split {
                axis: split,
                first: Box::new(first),
                second: Box::new(second),
            }),
            (one, other) => one.or(other),
        },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn split(axis: SplitAxis, first: ZoneTree, second: ZoneTree) -> ZoneTree {
        ZoneTree::Split {
            axis,
            first: Box::new(first),
            second: Box::new(second),
        }
    }

    /// The session keys of zones 1, 2 and 4, `k<id>`: zone 3 shows only a
    /// message.
    fn zone_keys() -> HashMap<ZoneId, String> {
        [1, 2, 4]
            .into_iter()
            .map(|id| (ZoneId(id), format!("k{id}")))
            .collect()
    }

    #[test]
    fn origin_ids_are_the_pid_and_nanoseconds_in_hex() {
        // 1 s and 42 ns is 1_000_000_042 ns, 0x3b9aca2a.
        assert_eq!(
            origin_id(0x4d2, std::time::Duration::new(1, 42)),
            "4d2-3b9aca2a"
        );
        assert_eq!(origin_id(7, std::time::Duration::ZERO), "7-0");
    }

    #[test]
    fn the_blob_has_the_documented_shape() {
        let keys = zone_keys();
        let tree = split(
            SplitAxis::Horizontal,
            ZoneTree::Leaf(ZoneId(1)),
            ZoneTree::Leaf(ZoneId(2)),
        );
        let recorded = record(&tree, ZoneId(2), &keys, "q1", 4, Some(" logs ")).unwrap();
        assert_eq!(
            recorded,
            json!({
                "v": 1,
                "origin": "q1",
                "index": 4,
                "title": "logs",
                "zones": {
                    "split": "horizontal",
                    "first": {"key": "k1"},
                    "second": {"key": "k2", "active": true},
                },
            })
        );
        let single = record(
            &ZoneTree::Leaf(ZoneId(1)),
            ZoneId(1),
            &keys,
            "q1",
            0,
            Some("  "),
        )
        .unwrap();
        assert_eq!(
            single,
            json!({"v": 1, "origin": "q1", "index": 0, "zones": {"key": "k1", "active": true}})
        );
    }

    #[test]
    fn recording_leaves_out_zones_without_a_session() {
        // ((1 | 3) / 2), active 3: zone 1 takes 3's place, and is active.
        let tree = split(
            SplitAxis::Vertical,
            split(
                SplitAxis::Horizontal,
                ZoneTree::Leaf(ZoneId(1)),
                ZoneTree::Leaf(ZoneId(3)),
            ),
            ZoneTree::Leaf(ZoneId(2)),
        );
        let keys = zone_keys();
        let recorded = record(&tree, ZoneId(3), &keys, "q", 0, None).unwrap();
        assert_eq!(
            recorded["zones"],
            json!({"split": "vertical", "first": {"key": "k1", "active": true}, "second": {"key": "k2"}})
        );
        assert_eq!(
            record(&ZoneTree::Leaf(ZoneId(3)), ZoneId(3), &keys, "q", 0, None),
            None
        );
        assert_eq!(
            record(&tree, ZoneId(1), &HashMap::new(), "q", 0, None),
            None
        );
    }

    fn info(session: u32, key: &str, started: u64) -> SessionInfo {
        SessionInfo {
            session,
            key: key.into(),
            started,
            ..Default::default()
        }
    }

    fn laid_out(session: u32, key: &str, started: u64, layout: serde_json::Value) -> SessionInfo {
        SessionInfo {
            layout: Some(layout),
            ..info(session, key, started)
        }
    }

    /// A tab of the keys `a` and `b` split, `b` active.
    fn pair(origin: &str, index: u32, a: &str, b: &str) -> serde_json::Value {
        json!({
            "v": 1, "origin": origin, "index": index, "title": "logs",
            "zones": {"split": "horizontal", "first": {"key": a}, "second": {"key": b, "active": true}},
        })
    }

    fn keys(tab: &LayoutTab) -> Vec<&str> {
        tab.zones
            .items()
            .into_iter()
            .map(|s| s.key.as_str())
            .collect()
    }

    #[test]
    fn a_recorded_split_comes_back_whole() {
        let tabs = group(vec![
            laid_out(1, "a", 10, pair("q", 0, "a", "b")),
            laid_out(2, "b", 11, pair("q", 0, "a", "b")),
        ]);
        assert_eq!(tabs.len(), 1);
        assert_eq!(keys(&tabs[0]), ["a", "b"]);
        assert_eq!(tabs[0].title.as_deref(), Some("logs"));
        assert_eq!(tabs[0].active().key, "b");
        let (tree, leaves, active) = tabs[0].clone().into_tree();
        assert_eq!(
            tree,
            split(
                SplitAxis::Horizontal,
                ZoneTree::Leaf(ZoneId(1)),
                ZoneTree::Leaf(ZoneId(2))
            )
        );
        assert_eq!(
            leaves
                .iter()
                .map(|(id, s)| (id.0, s.session))
                .collect::<Vec<_>>(),
            [(1, 1), (2, 2)]
        );
        assert_eq!(active, ZoneId(2));
        assert!(tabs[0].clone().into_single().is_err());
    }

    #[test]
    fn a_missing_zone_leaves_its_sibling_and_the_first_is_active() {
        // `b` ended, or was taken by a restored zone or another Brindle.
        let tabs = group(vec![laid_out(1, "a", 10, pair("q", 0, "a", "b"))]);
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].title.as_deref(), Some("logs"));
        let single = tabs[0].clone().into_single().unwrap();
        assert_eq!(single.key, "a");
        assert_eq!(
            tabs[0].zones,
            Tree::Leaf {
                item: single,
                active: true
            }
        );
    }

    #[test]
    fn unusable_layouts_open_flat() {
        let tabs = group(vec![
            // Names another session only.
            laid_out(1, "a", 10, pair("q", 0, "x", "y")),
            // Another format version.
            laid_out(
                2,
                "b",
                20,
                json!({"v": 2, "origin": "q", "index": 1, "zones": {"key": "b"}}),
            ),
            // Not a layout.
            laid_out(3, "c", 30, json!("junk")),
            // A core that predates keys.
            laid_out(
                4,
                "",
                40,
                json!({"v": 1, "origin": "q", "index": 2, "zones": {"key": ""}}),
            ),
            info(5, "e", 5),
        ]);
        let order: Vec<u32> = tabs.iter().map(|t| t.active().session).collect();
        assert_eq!(order, [5, 1, 2, 3, 4]);
        assert!(
            tabs.iter()
                .all(|t| t.title.is_none() && t.zones.items().len() == 1)
        );
    }

    #[test]
    fn a_brindles_tabs_keep_their_order_where_its_oldest_session_sorts() {
        let tabs = group(vec![
            // Brindle q: tab 1 (c alone) is older than tab 0 (a | b).
            laid_out(1, "a", 50, pair("q", 0, "a", "b")),
            laid_out(2, "b", 51, pair("q", 0, "a", "b")),
            laid_out(
                3,
                "c",
                20,
                json!({"v": 1, "origin": "q", "index": 1, "zones": {"key": "c", "active": true}}),
            ),
            // Brindle r: one tab, started between.
            laid_out(4, "d", 30, pair("r", 0, "d", "e")),
            laid_out(5, "e", 31, pair("r", 0, "d", "e")),
            // Flat sessions, before, between and after.
            info(6, "f", 10),
            info(7, "g", 25),
            info(8, "h", 60),
        ]);
        let order: Vec<Vec<&str>> = tabs.iter().map(keys).collect();
        assert_eq!(
            order,
            [
                vec!["f"],
                vec!["a", "b"],
                vec!["c"],
                vec!["g"],
                vec!["d", "e"],
                vec!["h"]
            ]
        );
    }

    fn agent(info: SessionInfo) -> SessionInfo {
        use brindle_remote_protocol::client::{AgentActivity, AgentInfo};
        SessionInfo {
            agent: Some(AgentInfo {
                activity: AgentActivity::Done,
                name: None,
                title: None,
                updated_at: None,
            }),
            ..info
        }
    }

    /// A layout of `a | (b / c)`, `active` the active key.
    fn three(active: &str) -> serde_json::Value {
        let leaf = |key: &str| json!({"key": key, "active": key == active});
        json!({
            "v": 1, "origin": "q", "index": 0,
            "zones": {"split": "horizontal", "first": leaf("a"),
                      "second": {"split": "vertical", "first": leaf("b"), "second": leaf("c")}},
        })
    }

    /// A tab holds both kinds (OpenSpec change `zones-mixed-tabs`,
    /// decision 9): a recorded layout of terminals and an agent comes back
    /// whole, whichever zone was active.
    #[test]
    fn a_layout_of_both_kinds_comes_back_as_one_tab() {
        let sessions = |active: &str| {
            vec![
                laid_out(1, "a", 10, three(active)),
                agent(laid_out(2, "b", 20, three(active))),
                laid_out(3, "c", 30, three(active)),
            ]
        };
        for active in ["a", "b", "c"] {
            let tabs = group(sessions(active));
            assert_eq!(
                tabs.iter().map(keys).collect::<Vec<_>>(),
                [vec!["a", "b", "c"]],
                "{active} active"
            );
            assert_eq!(tabs[0].active().key, active);
        }
        let tabs = group(sessions("b"));
        assert!(crate::reattach::session_kind(tabs[0].active()) == crate::TabKind::Agent);
    }

    /// A layout whose zones ran on two servers: each server's sweep sees
    /// only its own sessions, so each groups a tab of those, a split's
    /// sibling taking a zone of the other server's place.
    #[test]
    fn a_layout_over_two_servers_groups_each_servers_zones() {
        // `a` and `c` ran here, `b` on another server, `b` active.
        let here = group(vec![
            laid_out(1, "a", 10, three("b")),
            laid_out(3, "c", 30, three("b")),
        ]);
        assert_eq!(here.iter().map(keys).collect::<Vec<_>>(), [vec!["a", "c"]]);
        assert_eq!(
            here[0].zones,
            Tree::Split {
                axis: SplitAxis::Horizontal,
                first: Box::new(Tree::Leaf {
                    item: laid_out(1, "a", 10, three("b")),
                    active: true
                }),
                second: Box::new(Tree::Leaf {
                    item: laid_out(3, "c", 30, three("b")),
                    active: false
                }),
            },
            "the missing zone's sibling takes its place, the first zone active"
        );
        let there = group(vec![laid_out(2, "b", 20, three("b"))]);
        assert_eq!(there.iter().map(keys).collect::<Vec<_>>(), [vec!["b"]]);
    }

    #[test]
    fn titles_are_trimmed_and_blank_ones_dropped() {
        let titled = |title: &str| json!({"v": 1, "origin": "q", "index": 0, "title": title, "zones": {"key": "a"}});
        assert_eq!(
            group(vec![laid_out(1, "a", 1, titled("  build "))])[0]
                .title
                .as_deref(),
            Some("build")
        );
        assert_eq!(
            group(vec![laid_out(1, "a", 1, titled("   "))])[0].title,
            None
        );
    }

    #[test]
    fn a_recorded_layout_groups_back_into_its_tab() {
        let tree = split(
            SplitAxis::Vertical,
            ZoneTree::Leaf(ZoneId(1)),
            split(
                SplitAxis::Horizontal,
                ZoneTree::Leaf(ZoneId(2)),
                ZoneTree::Leaf(ZoneId(4)),
            ),
        );
        let layout = record(&tree, ZoneId(4), &zone_keys(), "q", 0, None).unwrap();
        let tabs = group(
            (1..=4)
                .filter(|n| *n != 3)
                .map(|n| laid_out(n, &format!("k{n}"), n.into(), layout.clone()))
                .collect(),
        );
        assert_eq!(tabs.len(), 1);
        let (rebuilt, leaves, active) = tabs[0].clone().into_tree();
        assert_eq!(
            rebuilt,
            split(
                SplitAxis::Vertical,
                ZoneTree::Leaf(ZoneId(1)),
                split(
                    SplitAxis::Horizontal,
                    ZoneTree::Leaf(ZoneId(2)),
                    ZoneTree::Leaf(ZoneId(3))
                ),
            )
        );
        assert_eq!(
            leaves.iter().map(|(_, s)| s.session).collect::<Vec<_>>(),
            [1, 2, 4]
        );
        assert_eq!(active, ZoneId(3));
    }
}
