//! The window's accessibility tree (OpenSpec change `ui-accessibility`,
//! tasks 3.1 to 3.5): what a screen reader reads of the tab strip, the
//! zones, a terminal, the find bar, the notice line, the palettes and
//! the confirmations, read through [`A11yTree`] once the tree is active.

use brindle_ui::a11y::Role;
use brindle_ui::{TabContextMenu, TabMenuVia};
use gpui::{Bounds, point, size};

use super::*;
use crate::test_support::a11y::{self, A11yTree};

impl Window {
    /// The window's tree, active from now on.
    fn tree(&mut self) -> A11yTree {
        a11y::activate(self.cx);
        A11yTree::read(self.cx)
    }

    /// Names the tab at `ix` as `Rename Tab` would.
    fn name_tab(&mut self, ix: usize, title: &str) {
        self.ws.update(self.cx, |ws, cx| {
            ws.tabs[ix].set_manual_title(title, cx);
            cx.notify();
        });
        self.settle();
    }
}

/// `The tab strip is a tab list`: three tabs, the second ringing its bell
/// in the background, read as a list named `Tabs` whose second tab is
/// named by its title, unselected, 2 of 3, with the bell as its
/// description; switching tabs selects the new one and renames the panel.
#[test]
fn the_tab_strip_reads_as_a_tab_list() {
    let mut w = Window::with_tabs(SHELL, 3);
    for (ix, title) in ["shell", "build", "logs"].into_iter().enumerate() {
        w.name_tab(ix, title);
    }
    w.ws.update(w.cx, |ws, cx| {
        ws.tabs[1].bell = true;
        cx.notify();
    });
    let tree = w.tree();
    let list = tree.find(Role::TabList, TABS);
    let tabs: Vec<_> = tree.descendants_of(list).into_iter().filter(|node| node.is(Role::Tab)).collect();
    assert_eq!(tabs.iter().map(|tab| tab.name()).collect::<Vec<_>>(), ["shell", "build", "logs"], "{}", tree.outline());
    let build = tabs[1];
    assert_eq!((build.selected, build.set(), build.description.as_deref()), (Some(false), Some((2, 3)), Some("bell")));
    assert_eq!(tabs[2].selected, Some(true), "the last tab opened is active");
    tree.find(Role::TabPanel, "logs");

    w.action("activate_tab_2");
    let tree = A11yTree::read(w.cx);
    assert_eq!(tree.find(Role::Tab, "build").selected, Some(true));
    assert_eq!(tree.find(Role::Tab, "logs").selected, Some(false));
    tree.find(Role::TabPanel, "build");
    assert!(tree.try_find(Role::TabPanel, "logs").is_none(), "one panel, the active tab's");
}

/// `Tab menu from a screen reader`: every tab offers the context-menu
/// action, and its request opens that tab's menu, not the active one's
/// (gpui 0.3.0 can't send the action to a test window, so the test asks
/// as the strip's handler does).
#[test]
fn a_screen_readers_menu_request_opens_that_tabs_menu() {
    let mut w = Window::with_tabs(SHELL, 3);
    let tree = w.tree();
    let tabs = tree.with_role(Role::Tab);
    assert_eq!(tabs.len(), 3);
    assert!(tabs.iter().all(|tab| tab.offers("ShowContextMenu")), "{}", tree.outline());

    let face = Bounds::new(point(px(0.), px(0.)), size(px(80.), px(32.)));
    let request = TabContextMenu { index: 0, via: TabMenuVia::Assistive(face) };
    w.ws.update_in(w.cx, |ws, window, cx| ws.tab_context_menu(&request, window, cx));
    w.settle();
    let (header, _) = w.block("menu").expect("the first tab's menu is open");
    assert!(header.starts_with("items=Rename Tab|[Move Tab Left]|Move Tab Right|"), "the first tab's, not the active third's: {header}");
    assert_eq!(w.focus(), "menu");
}
