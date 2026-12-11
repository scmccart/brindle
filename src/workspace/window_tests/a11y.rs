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
    pub(super) fn tree(&mut self) -> A11yTree {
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

/// `Zones are named groups`: a tab split side by side into `vim` and
/// `bash` reads, in its panel, a group named `vim`, a vertical splitter
/// and a group named `bash`; the header's buttons are named by what they
/// do.
#[test]
fn a_side_by_side_split_reads_group_splitter_group() {
    use crate::zone_view::TestStarts;
    let starts = TestStarts::fed();
    let toml = SHELL;
    let default = Config::parse(toml).expect("the test config").config.default_profile_index();
    let mut w = Window::launched(toml, Launch::Request(LaunchRequest::profile(default)), starts.starts());
    w.action("split_zone_right");
    let mut sinks = starts.take_sinks();
    assert_eq!(sinks.len(), 2, "the tab's terminal and the split's");
    w.output(&mut sinks[0], b"\x1b]2;vim\x07");
    w.output(&mut sinks[1], b"\x1b]2;bash\x07");

    let tree = w.tree();
    let panel = tree.with_role(Role::TabPanel).into_iter().next().unwrap_or_else(|| panic!("a tab panel: {}", tree.outline()));
    let parts: Vec<String> = tree
        .descendants_of(panel)
        .into_iter()
        .filter(|node| node.is(Role::Group) || node.is(Role::Splitter))
        .map(|node| match node.orientation.as_deref() {
            Some(orientation) => format!("{} {orientation}", node.role),
            None => format!("{} {}", node.role, node.name()),
        })
        .collect();
    assert_eq!(parts, ["Group vim", "Splitter Vertical", "Group bash"], "{}", tree.outline());
    let vim = tree.find(Role::Group, "vim");
    let buttons: Vec<&str> = tree.descendants_of(vim).into_iter().filter(|node| node.is(Role::Button)).map(|node| node.name()).collect();
    for name in ["Split right", "Split down", "Close zone"] {
        assert!(buttons.contains(&name), "{name} among {buttons:?}");
    }
}

/// `A terminal is a focusable named region`: with focus in the terminal
/// of `build`, whose program is running, the focused node is the region
/// `Terminal build`, its description `running`.
#[test]
fn a_focused_terminal_is_the_focused_named_region() {
    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    w.output(&mut sink, b"\x1b]2;build\x07\x1b]7501;state=working:id=a:app=cargo\x1b\\");
    let tree = w.tree();
    let focused = tree.focused().unwrap_or_else(|| panic!("a focused node: {}", tree.outline()));
    assert!(focused.is(Role::Region), "{}", tree.outline());
    assert_eq!((focused.name(), focused.description.as_deref()), ("Terminal build", Some("running")));
}

/// `The find bar counts matches`: the bar is a search group named `Find`
/// holding a search input named `Find`, its named buttons, and a status
/// reading `3 of 12` on the third of twelve matches.
#[test]
fn the_find_bars_count_is_a_status() {
    let mut w = Window::new(SHELL);
    w.feed(b"\x1b[2J\x1b[H");
    for _ in 0..12 {
        w.feed(b"foo\r\n");
    }
    w.action("find");
    w.send("foo");
    w.cx.executor().advance_clock(std::time::Duration::from_millis(500));
    w.settle();
    let index = |w: &mut Window| {
        let find = w.line("find").expect("a find line");
        assert!(find.contains(" count=12 "), "{find}");
        find.split(' ').find_map(|field| field.strip_prefix("index=")).map(str::to_string).unwrap_or_default()
    };
    for _ in 0..12 {
        if index(&mut w) == "3" {
            break;
        }
        w.action("find_next");
    }
    assert_eq!(index(&mut w), "3");

    let tree = w.tree();
    let bar = tree.find(Role::Search, "Find");
    let inside = tree.descendants_of(bar);
    assert!(inside.iter().any(|node| node.is(Role::SearchInput) && node.name() == "Find"), "{}", tree.outline());
    for name in ["Match case", "Regular expression", "Next match", "Previous match", "Close find bar"] {
        assert!(inside.iter().any(|node| node.name() == name), "no {name}: {}", tree.outline());
    }
    let status: Vec<&str> = inside.iter().filter(|node| node.is(Role::Status)).map(|node| node.name()).collect();
    assert_eq!(status, ["3 of 12"]);
}

/// `A config error is shown`: a reload of a file with a finding shows the
/// notice line, a status whose text is the line's.
#[test]
fn a_failed_reloads_notice_is_a_status() {
    let mut w = Window::new(SHELL);
    let tree = w.tree();
    assert!(tree.with_role(Role::Status).is_empty(), "no notice yet: {}", tree.outline());
    w.rewrite_config(&format!("theme = \"tokyonight\"\n{SHELL}"));
    let line = w.cx.update(|_, cx| Settings::get(cx).config_line.clone()).expect("a config line");
    let tree = A11yTree::read(w.cx);
    tree.find(Role::Status, &line);
}

/// `The command palette opens`: a dialog named `Run a command…` holding a
/// combobox over a listbox whose highlighted row is the active
/// descendant.
#[test]
fn the_command_palette_is_a_named_dialog_with_a_combobox() {
    let mut w = Window::new(SHELL);
    w.action("open_command_palette");
    w.keys("down");
    let tree = w.tree();
    let dialog = tree.find(Role::Dialog, "Run a command…");
    let inside = tree.descendants_of(dialog);
    let combobox = inside.iter().find(|node| node.is(Role::ComboBox)).unwrap_or_else(|| panic!("a combobox: {}", tree.outline()));
    assert_eq!(combobox.name(), "Run a command…");
    let listbox = tree.descendants_of(combobox).into_iter().find(|node| node.is(Role::ListBox)).expect("a listbox in the combobox");
    let active = tree.active_descendant().unwrap_or_else(|| panic!("an active descendant: {}", tree.outline()));
    assert!(active.is(Role::ListBoxOption) && active.selected == Some(true), "{active:?}");
    assert!(tree.descendants_of(listbox).iter().any(|node| node.key == active.key), "the active row is the listbox's");
    assert_eq!(tree.focused().map(|node| node.key.as_str()), Some(combobox.key.as_str()), "focus is on the combobox");
}

/// The close confirmation is a dialog named by its title.
#[test]
fn the_close_confirmation_is_named_by_its_title() {
    use crate::agent::close::{AgentBusy, BusyAgent};
    let mut w = Window::new(SHELL);
    let busy = vec![BusyAgent { zone: crate::ids::ZoneId(1), name: "Claude".into(), busy: AgentBusy::Working }];
    w.ws.update_in(w.cx, |ws, window, cx| {
        let id = ws.tabs[0].id;
        ws.open_close_confirm(CloseTarget::Tab(id), busy, window, cx);
    });
    w.settle();
    let tree = w.tree();
    let dialog = tree.find(Role::Dialog, "Close a working agent?");
    let buttons: Vec<&str> = tree.descendants_of(dialog).into_iter().filter(|node| node.is(Role::Button)).map(|node| node.name()).collect();
    assert!(buttons.contains(&"Cancel") && buttons.iter().any(|name| name.starts_with("Close")), "{buttons:?}");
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
