//! The settings dialog in the `Workspace` test window (OpenSpec changes
//! `e2e-move-down`, design D6, and `settings-in-a-tab`): the window's
//! `open_settings` hosts it as the body of a tab of its own, as Brindle does,
//! over the window's own config file (`Window::config_path`), so what the dialog
//! reads and writes is the test's. A test opens it by its action, drives it
//! with the dialog's actions (`--action`) and keys through the keymap and
//! focus (`simulate_keystrokes`, as `--key` does), and reads the dump's
//! `--- settings` line (`SettingsDialog::describe`), the focused stop
//! (`--- focus settings stop=…`), and the file.

use super::*;

/// The e2e cases' config: the `Shell` profile, the default, and the global
/// theme `e2e`, one of two custom themes, listed after the built-ins as
/// `e2e` then `e2e-alt`.
const CONFIG: &str = "default_profile = \"Shell\"\ntheme = \"e2e\"\n\n[[profiles]]\nname = \"Shell\"\n\n\
                      [themes.e2e]\nforeground = \"#c0c0c0\"\nbackground = \"#101418\"\n\n\
                      [themes.e2e-alt]\nforeground = \"#a0a0a0\"\nbackground = \"#282020\"\n";

impl Window {
    /// The dump's `--- settings` line: the dialog's section, mode,
    /// selection and focused field; `None` while it is closed.
    fn settings(&mut self) -> Option<String> {
        self.line("settings")
    }

    /// The settings line, which the dialog must be showing.
    fn shown(&mut self) -> String {
        self.settings().unwrap_or_else(|| panic!("the settings dialog isn't open: {}", self.dump()))
    }

    /// The dialog's focused stop (`--- focus settings stop="…"`): a
    /// field's or a button's label, `list`, `section NAME`, `Toggle Sidebar`
    /// or `close`; `None` when focus is outside the dialog.
    fn stop(&mut self) -> Option<String> {
        let focus = self.focus();
        focus.strip_prefix("settings stop=").map(|stop| stop.trim_matches('"').to_string())
    }

    /// The section the settings line shows (`section=…`).
    fn section(&mut self) -> String {
        let shown = self.shown();
        shown.strip_prefix("section=").and_then(|s| s.split(' ').next()).unwrap_or_default().to_string()
    }

    /// `--action` steps, in order.
    fn actions(&mut self, names: &[&str]) {
        for name in names {
            self.action(name);
        }
    }

    /// The background of the theme the active tab's terminal view draws
    /// in (`Terminal::theme`, which a preview, its end, and a reload set
    /// through `Workspace::apply_tab_themes`), as `#rrggbb`.
    fn background(&mut self) -> String {
        self.terminal().read_with(self.cx, |t, _| t.theme.background.to_string())
    }

    /// The laid-out line height of the terminal tab's grid, in pixels. The
    /// settings tab is active, so the terminal tab behind it is shown for a
    /// frame (its dialog keeps its state) and the settings tab chosen again.
    fn line_height(&mut self) -> f32 {
        self.action("activate_tab_1");
        let height = f32::from(self.grid().expect("the terminal was painted").line_height);
        self.action("activate_tab_2");
        height
    }
}

/// [`CONFIG`]'s `e2e` background, the global theme's.
const BACKGROUND: &str = "#101418";
/// [`CONFIG`]'s `e2e-alt` background.
const ALT_BACKGROUND: &str = "#282020";

/// A window under `toml` with the dialog opened by its action.
fn opened(toml: &str) -> Window {
    let mut w = Window::new(toml);
    w.action("open_settings");
    w
}

/// The dialog opened and moved to the Theme section, the third (the e2e
/// cases' `open_theme`).
fn on_theme() -> Window {
    on_theme_of(CONFIG)
}

/// [`on_theme`] over the config `toml`.
fn on_theme_of(toml: &str) -> Window {
    let mut w = opened(toml);
    w.actions(&["settings_section_next", "settings_section_next", "settings_section_next"]);
    w
}

/// The dialog opened on the profile editor for the first profile, `Shell`,
/// selected as it opens, with focus on its name (the e2e cases'
/// `edit_shell`).
fn editing_shell(toml: &str) -> Window {
    let mut w = opened(toml);
    w.action("settings_edit");
    w
}

/// Tabs from the profile editor's name to its theme choice: Name, Remote,
/// Command, Arguments, Directory, Ask for directory, Add variable (the
/// Environment list has no rows), Add secret, then Theme.
fn tab_to_theme(w: &mut Window) {
    for _ in 0..8 {
        w.action("settings_next_field");
    }
}

// ---- hosting the dialog (task 7.2) ----

/// Task 7.2: `open_settings` opens the dialog in a tab of the window, on
/// Profiles with the profile list focused, over the window's config file;
/// tab walks its stops (the list, the list's enabled buttons, then the
/// section list, and the list again; `FocusStops`) and shift-tab walks them
/// back; escape leaves it open, and closing the tab returns focus to the
/// terminal with the file untouched.
#[test]
fn the_settings_dialog_opens_by_action_walks_its_stops_and_the_tab_closes() {
    let mut w = Window::new(CONFIG);
    assert_eq!(w.settings(), None, "the dialog is open before its action");
    w.action("open_settings");
    let shown = w.shown();
    assert!(shown.starts_with("section=Profiles mode=list selected=\"Shell\""), "on open: {shown}");
    assert_eq!(w.stop().as_deref(), Some("list"), "focus on open");

    let mut forward = Vec::new();
    for _ in 0..12 {
        w.keys("tab");
        let stop = w.stop().unwrap_or_else(|| panic!("tab left the dialog: {}", w.dump()));
        let back_on_list = stop == "list";
        forward.push(stop);
        if back_on_list {
            break;
        }
    }
    // The lone profile can't be deleted or moved, so Delete, Up and Down
    // are no stops. Each section's button is a stop of its own, then the
    // sidebar's trigger, then the list.
    assert_eq!(
        forward,
        [
            "New",
            "Duplicate",
            "Edit",
            "section Profiles",
            "section Remotes",
            "section Secrets",
            "section Theme",
            "section Fonts",
            "section Clipboard",
            "section Usage",
            "Toggle Sidebar",
            "list"
        ],
        "tab from the list"
    );
    let mut backward = Vec::new();
    for _ in 0..forward.len() {
        w.keys("shift-tab");
        backward.push(w.stop().unwrap_or_else(|| panic!("shift-tab left the dialog: {}", w.dump())));
    }
    let mut reversed: Vec<String> = forward.iter().rev().skip(1).cloned().collect();
    reversed.push("list".into());
    assert_eq!(backward, reversed, "shift-tab from the list");

    w.keys("escape");
    assert!(w.settings().is_some(), "escape closed the settings tab");
    assert_eq!(w.stop().as_deref(), Some("list"), "focus after escape");
    w.action("close_tab");
    assert_eq!(w.settings(), None, "closing the tab left the dialog open");
    assert_eq!(w.focus(), "terminal", "focus after the tab closed");
    assert_eq!(w.config_text(), CONFIG, "the dialog changed the config");
}

// ---- the settings as a tab (OpenSpec change `settings-in-a-tab`, task 4.1) ----

impl Window {
    /// The titles of the dump's `--- tab` lines, in strip order.
    fn tab_titles(&mut self) -> Vec<String> {
        self.dump()
            .lines()
            .filter_map(|line| line.strip_prefix("--- tab "))
            .map(|rest| rest.split('"').nth(1).unwrap_or_default().to_string())
            .collect()
    }

    /// How many windows the app has open: a window whose last tab closed
    /// is gone.
    fn windows_open(&mut self) -> usize {
        self.cx.cx.windows().len()
    }
}

/// `Open Settings` opens one tab named Settings after the active one, active,
/// with the dialog's first stop focused; opening it again, from the other tab
/// or from the settings, focuses that tab and opens no second.
#[test]
fn opening_the_settings_twice_focuses_the_one_tab() {
    let mut w = Window::with_tabs(CONFIG, 2);
    w.action("activate_tab_1");
    w.action("open_settings");
    assert_eq!(w.tabs(), (3, Some(1)), "the settings tab opens after the active one");
    assert_eq!(w.tab_titles(), ["Shell", "Settings", "Shell"].map(String::from));
    assert_eq!(w.stop().as_deref(), Some("list"), "focus on open");
    w.action("activate_tab_3");
    w.action("open_settings");
    assert_eq!(w.tabs(), (3, Some(1)), "the second open focuses the first tab");
    assert_eq!(w.stop().as_deref(), Some("list"), "focus after the second open");
    w.action("open_settings");
    assert_eq!(w.tabs().0, 3, "opening from the settings opens no second");
}

/// Apply and Save keep the tab open, and so does escape; only closing the
/// tab ends it.
#[test]
fn saving_applying_and_escaping_keep_the_settings_tab() {
    let mut w = editing_shell(CONFIG);
    w.action("text_input_select_home");
    w.send("work");
    w.action("settings_confirm");
    assert!(w.shown().contains("mode=list selected=\"work\""), "after Save: {}", w.shown());
    assert_eq!(w.tabs(), (2, Some(1)), "Save kept the tab");
    assert!(w.config_text().contains("name = \"work\""), "Save wrote");
    w.actions(&["settings_section_next", "settings_section_next", "settings_section_next"]);
    w.action("settings_down");
    w.action("settings_confirm");
    assert_eq!(w.tabs(), (2, Some(1)), "Apply kept the tab");
    w.keys("escape");
    assert_eq!(w.tabs(), (2, Some(1)), "escape kept the tab");
    w.action("close_tab");
    assert_eq!(w.tabs(), (1, Some(0)), "closing the tab ended it");
}

/// Closing the settings tab, while it is the active one, goes back to the
/// tab it was opened from, not the neighbour the strip would pick (closing
/// one that isn't active leaves the active tab alone: `Tabs`' test).
#[test]
fn closing_the_settings_returns_to_the_tab_they_opened_from() {
    let mut w = Window::with_tabs(CONFIG, 3);
    w.action("activate_tab_3");
    w.action("open_settings");
    assert_eq!(w.tabs(), (4, Some(3)));
    // The strip would pick the previous neighbour; the tab it came from
    // is the one before it here too, so go through another tab first.
    w.action("activate_tab_1");
    w.action("activate_tab_4");
    w.action("close_tab");
    assert_eq!(w.tabs(), (3, Some(2)), "back on the tab the settings opened from");

    let mut w = Window::with_tabs(CONFIG, 3);
    w.action("activate_tab_1");
    w.action("open_settings");
    assert_eq!(w.tab_titles(), ["Shell", "Settings", "Shell", "Shell"].map(String::from));
    w.action("activate_tab_4");
    w.action("activate_tab_2");
    w.action("close_tab");
    assert_eq!(w.tabs(), (3, Some(0)), "from the first tab, the first tab");

}

/// A palette opened over the settings tab leaves its state as it was: the
/// section, the previewed theme, and focus on the same stop afterwards;
/// so does going to another tab and back.
#[test]
fn a_palette_or_another_tab_over_the_settings_keeps_their_state() {
    let mut w = on_theme();
    w.action("settings_down");
    let before = w.shown();
    assert_eq!(w.background(), ALT_BACKGROUND, "the preview");
    w.keys("ctrl-shift-p");
    assert!(w.block("palette").is_some(), "no palette");
    w.keys("escape");
    assert_eq!(w.block("palette"), None);
    assert_eq!(w.shown(), before, "the dialog after the palette");
    assert_eq!(w.stop().as_deref(), Some("list"), "focus back in the dialog");
    assert_eq!(w.background(), ALT_BACKGROUND, "the preview after the palette");

    w.action("activate_tab_1");
    assert_eq!(w.line("settings"), None, "the settings line is the settings tab's alone");
    assert_eq!(w.background(), ALT_BACKGROUND, "the preview shows on the terminal tab");
    w.action("activate_tab_2");
    assert_eq!(w.shown(), before, "the dialog after another tab");
    assert_eq!(w.config_text(), CONFIG);
}

/// A new tab from the settings tab (ctrl-shift-t) opens a terminal tab in
/// the profile's directory or home, since the settings have none to follow,
/// and leaves the settings open behind it.
#[test]
fn a_new_tab_from_the_settings_opens_a_terminal_tab() {
    let mut w = opened(CONFIG);
    w.keys("ctrl-shift-t");
    assert_eq!(w.tabs(), (3, Some(2)), "a tab opened, active");
    assert_eq!(w.tab_titles()[1], "Settings");
    assert!(w.ws.read_with(w.cx, |ws, cx| ws.active_tab().and_then(|tab| tab.active_terminal(cx)).is_some()), "the new tab is a terminal");
}

/// Closing the terminal tabs leaves the settings as the window's only tab,
/// and closing that closes the window.
#[test]
fn the_window_stays_while_the_settings_are_its_last_tab_and_closes_with_them() {
    let mut w = opened(CONFIG);
    w.action("activate_tab_1");
    w.action("close_tab");
    assert_eq!(w.tabs(), (1, Some(0)), "the settings tab remains");
    assert_eq!(w.tab_titles(), ["Settings".to_string()]);
    assert!(w.line("settings").is_some());
    assert_eq!(w.windows_open(), 1);
    w.action("close_tab");
    assert_eq!(w.windows_open(), 0, "the window closed with its last tab");
}

/// Ctrl-tab from the settings tab goes to the next tab, wrapping, as it does
/// from any tab; ctrl-shift-tab goes to the previous one.
#[test]
fn ctrl_tab_from_the_settings_activates_the_next_tab() {
    let mut w = Window::with_tabs(CONFIG, 2);
    w.action("activate_tab_1");
    w.action("open_settings");
    assert_eq!(w.tabs(), (3, Some(1)));
    w.keys("ctrl-tab");
    assert_eq!(w.tabs(), (3, Some(2)), "ctrl-tab from the settings");
    assert_eq!(w.focus(), "terminal");
    w.action("activate_tab_2");
    w.keys("ctrl-shift-tab");
    assert_eq!(w.tabs(), (3, Some(0)), "ctrl-shift-tab from the settings");
}

/// The settings tab's face is the global theme's colours, as previewed: not
/// a profile's own theme, and the preview's while one shows.
#[test]
fn the_settings_face_follows_the_global_theme_and_its_preview() {
    let config = format!("{CONFIG}\n[[profiles]]\nname = \"Work\"\ntheme = \"gruvbox-dark\"\n");
    let mut w = on_theme_of(&config);
    let face = |w: &mut Window| -> Hsla {
        w.ws.read_with(w.cx, |ws, cx| {
            let tab = ws.tabs.iter().find(|tab| tab.settings_dialog().is_some()).expect("the settings tab");
            tab.face_colors(&ws.previews, cx).0
        })
    };
    let background = |theme: &str| -> Hsla { crate::theme::builtin_theme(theme).expect("a built-in theme").background.hsla() };
    let custom = |hex: &str| -> Hsla { crate::theme::Color::parse(hex).expect("a color").hsla() };
    assert_eq!(face(&mut w), custom(BACKGROUND), "the global theme, not the profile's");
    assert_ne!(face(&mut w), background("gruvbox-dark"));
    w.action("settings_down");
    assert_eq!(face(&mut w), custom(ALT_BACKGROUND), "the preview");
    w.action("settings_up");
    assert_eq!(face(&mut w), custom(BACKGROUND), "the preview ended");
}

/// Ctrl-shift-pageup on the settings tab moves it one place left.
#[test]
fn the_settings_tab_moves_like_any_tab() {
    let mut w = Window::with_tabs(CONFIG, 2);
    w.action("open_settings");
    assert_eq!(w.tab_titles(), ["Shell", "Shell", "Settings"].map(String::from));
    w.keys("ctrl-shift-pageup");
    assert_eq!(w.tab_titles(), ["Shell", "Settings", "Shell"].map(String::from));
    assert_eq!(w.tabs(), (3, Some(1)), "it stays the active tab");
}

/// A split does nothing while the settings tab is active, and neither does
/// Rename Tab, whose menu row is disabled.
#[test]
fn zone_and_rename_actions_do_nothing_on_the_settings_tab() {
    let mut w = opened(CONFIG);
    let before = w.shown();
    for action in ["split_terminal_right", "split_terminal_down", "rename_tab"] {
        w.action(action);
        assert_eq!(w.tabs(), (2, Some(1)), "{action}");
        assert_eq!(w.block("palette"), None, "{action} opened a prompt");
        assert_eq!(w.shown(), before, "{action} changed the dialog");
    }
    w.action("activate_tab_1");
    let zones = w.line("zones");
    assert!(zones.as_deref().is_none_or(|zones| zones.contains("count=1")), "a zone opened: {zones:?}");
    w.action("activate_tab_2");
    w.action("open_tab_menu");
    let header = w.block("menu").map(|(header, _)| header);
    assert_eq!(
        header.as_deref(),
        Some("items=[Rename Tab]|Move Tab Left|[Move Tab Right]|-|Close Tab highlighted=none"),
        "the settings tab's menu"
    );
}

/// A new tab from the settings tab asks for no directory of its own: the
/// profile's, else home, decides.
#[test]
fn a_new_tab_from_the_settings_asks_for_no_directory() {
    use crate::zone_view::TestStarts;
    let starts = TestStarts::fed();
    let mut w = Window::with_starts(CONFIG, starts.starts());
    w.action("open_settings");
    w.keys("ctrl-shift-t");
    let asked = starts.take_terminals();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].cwd.is_none(), "a directory followed from the settings tab: {:?}", asked[0].cwd);
}

// ---- the dialog's sections, stops, and keys (task 7.3, e2e `settings-*`) ----

/// `settings-sections`: the dialog opens on Profiles with the profile list
/// focused, and nothing in its state names tmux; the section-next action (down in the
/// section list) shows Remotes, then Secrets, then Theme, then Fonts with focus on its first field, then
/// Clipboard with focus on its first switch, then Usage with focus on its
/// period, then wraps to Profiles.
#[test]
fn the_dialog_opens_on_profiles_and_the_section_action_steps_through_its_sections() {
    let mut w = opened(CONFIG);
    let shown = w.shown();
    assert!(
        shown.starts_with("section=Profiles mode=list selected=\"Shell\" default=\"Shell\" profiles=[\"Shell\"]"),
        "on open: {shown}"
    );
    assert!(!shown.contains("tmux"), "the dialog's state names tmux: {shown}");
    assert_eq!(w.stop().as_deref(), Some("list"), "focus on open");

    w.action("settings_section_next");
    let shown = w.shown();
    assert!(shown.starts_with("section=Remotes mode=list selected=\"\" remotes=[]"), "after the first step: {shown}");
    assert_eq!(w.stop().as_deref(), Some("list"), "focus on Remotes");
    w.action("settings_section_next");
    let shown = w.shown();
    assert!(shown.starts_with("section=Secrets mode=list state="), "step twice: {shown}");
    assert_eq!(w.stop().as_deref(), Some("list"), "focus on Secrets");
    w.action("settings_section_next");
    let shown = w.shown();
    assert!(shown.starts_with("section=Theme mode=list selected=\"e2e\""), "step three times: {shown}");
    w.action("settings_section_next");
    let shown = w.shown();
    assert!(shown.starts_with("section=Fonts mode=form"), "step four times: {shown}");
    assert_eq!(w.stop().as_deref(), Some("Terminal font"), "focus on Fonts");
    w.action("settings_section_next");
    let shown = w.shown();
    assert!(shown.starts_with("section=Clipboard mode=form"), "step five times: {shown}");
    assert_eq!(w.stop().as_deref(), Some("Copy on select"), "focus on Clipboard");
    w.action("settings_section_next");
    let shown = w.shown();
    assert!(shown.starts_with("section=Usage mode=form period=\"7 days\""), "step six times: {shown}");
    assert_eq!(w.stop().as_deref(), Some("Period"), "focus on Usage");
    w.action("settings_section_next");
    let shown = w.shown();
    assert!(shown.starts_with("section=Profiles mode=list"), "step seven times: {shown}");
}

/// `settings-tab-wrap`: in the profile editor, shift-tab from the name
/// reaches the sidebar's trigger, then the section buttons from the last
/// to the first, and one more wraps to Save, the last stop (no close
/// button: the tab closes the settings), focus still in the dialog; tab
/// nine times from there comes back to the name (the first button, the
/// other six, the trigger, the name), where down does nothing.
#[test]
fn shift_tab_from_the_profile_editor_wraps_to_save_and_tab_comes_back() {
    let mut w = editing_shell(CONFIG);
    w.action("settings_prev_field");
    assert_eq!(w.stop().as_deref(), Some("Toggle Sidebar"), "after shift-tab from the name");
    w.action("settings_prev_field");
    assert_eq!(w.stop().as_deref(), Some("section Usage"), "after shift-tab twice");
    for _ in 0..6 {
        w.action("settings_prev_field");
    }
    assert_eq!(w.stop().as_deref(), Some("section Profiles"), "the first section's button");
    w.action("settings_prev_field");
    let shown = w.shown();
    assert!(shown.contains("mode=editor name=\"Shell\" field=\"Save\""), "after wrapping from the first stop: {shown}");
    assert_eq!(w.focus(), "settings stop=\"Save\"", "focus after wrapping");

    for _ in 0..9 {
        w.action("settings_next_field");
    }
    w.action("settings_down");
    let shown = w.shown();
    assert!(shown.contains("mode=editor name=\"Shell\" field=\"Name\""), "after tab from the last stop, then down: {shown}");
    assert_eq!(w.stop().as_deref(), Some("Name"), "focus after tab from the last stop, then down");
}

/// `settings-escape-menu`: with `Shell` renamed `work` (unsaved) and the
/// profile theme select's menu open, one escape closes only the menu (the
/// editor keeps the rename, the theme still follows the global one); a
/// second discards the editor back to the list; the file is unchanged.
#[test]
fn escape_closes_an_open_select_menu_before_the_profile_editor() {
    let open_menu = || {
        let mut w = editing_shell(CONFIG);
        w.action("text_input_select_home");
        w.send("work");
        tab_to_theme(&mut w);
        w.actions(&["list_down", "list_down"]);
        w
    };
    let mut w = open_menu();
    w.action("settings_cancel");
    let shown = w.shown();
    assert!(
        shown.contains("mode=editor name=\"work\" field=\"Theme\" theme=\"follow global\""),
        "after one escape: {shown}"
    );

    let mut w = open_menu();
    w.actions(&["settings_cancel", "settings_cancel"]);
    let shown = w.shown();
    assert!(shown.contains("mode=list selected=\"Shell\""), "after two escapes: {shown}");
    assert_eq!(w.config_text(), CONFIG, "escaping changed the config");
}

/// `settings-list-stop`'s moved share: on the theme list, end, home, and
/// down (keys, through the keymap) select `brindle-light`, the second
/// built-in, and tab goes on to New, the first button; with a second
/// profile, end on the profile list, focused as the dialog opens, selects
/// it, focus staying on the list. (The theme list's ring is
/// `settings-focus-rings`'.)
#[test]
fn a_lists_keys_move_its_selection_and_tab_leaves_it_for_the_first_button() {
    let mut w = on_theme();
    w.keys("end home down");
    let shown = w.shown();
    assert!(shown.contains("mode=list selected=\"brindle-light\""), "theme list after end, home, down: {shown}");
    assert_eq!(w.stop().as_deref(), Some("list"), "focus after the list's keys");
    w.keys("tab");
    assert_eq!(w.stop().as_deref(), Some("New"), "focus after tab from the list");

    let mut w = opened(&format!("{CONFIG}\n[[profiles]]\nname = \"Other\"\ncommand = \"sh\"\n"));
    w.keys("end");
    let shown = w.shown();
    assert!(shown.starts_with("section=Profiles mode=list selected=\"Other\""), "profile list after end: {shown}");
    assert_eq!(w.stop().as_deref(), Some("list"), "focus after end");
}

/// A remote and a profile on it, after `Shell`; nothing connects to it.
const REMOTE_PROFILE: &str = "\n[remotes.lab]\ntype = \"ssh\"\nhost = \"e2e-nonexistent.invalid\"\n\n\
                              [[profiles]]\nname = \"Remote\"\nremote = \"lab\"\n";

/// `remotes-named`: the Remotes editor has the "Connect at launch" switch
/// as the stop after an ssh remote's fields (Name, Type, Host, User, Port,
/// Identity file, ssh arguments, then it: seven tabs), off as the config
/// has it; space, through the keymap, turns it on without writing the
/// file. A profile's editor has none (the switch is the remote's).
#[test]
fn an_ssh_remotes_editor_has_a_connect_at_launch_switch_that_space_turns_on() {
    let config = format!("{CONFIG}{REMOTE_PROFILE}");
    let mut w = opened(&config);
    w.action("settings_section_next");
    let shown = w.shown();
    assert!(shown.starts_with("section=Remotes mode=list selected=\"lab\" remotes=[\"lab\"]"), "the list: {shown}");
    w.action("settings_edit");
    for _ in 0..7 {
        w.action("settings_next_field");
    }
    let shown = w.shown();
    assert!(
        shown.contains("mode=editor name=\"lab\" field=\"Connect at launch\"")
            && shown.contains("type=ssh connect_at_launch=false"),
        "the ssh remote's editor: {shown}"
    );
    assert_eq!(w.stop().as_deref(), Some("Connect at launch"), "focus after seven tabs");

    w.keys("space");
    let shown = w.shown();
    assert!(
        shown.contains("field=\"Connect at launch\"") && shown.contains("type=ssh connect_at_launch=true"),
        "after space: {shown}"
    );
    assert_eq!(w.config_text(), config, "turning the switch on changed the config");

    let mut w = editing_shell(CONFIG);
    let shown = w.shown();
    assert!(shown.contains("remote=none") && !shown.contains("connect_at_launch"), "a profile's editor: {shown}");
}

/// `remotes-default-directory` 3.2: the remote editor's Default directory
/// follows Attachments (ten stops from the name for an ssh remote); a
/// relative value blocks saving and writes nothing, an absolute one saved
/// with enter writes `cwd` on the remote's table, and clearing it removes
/// the key.
#[test]
fn the_remote_editors_default_directory_writes_cwd_and_a_relative_one_blocks_saving() {
    let config = format!("{CONFIG}{REMOTE_PROFILE}");
    let mut w = opened(&config);
    w.action("settings_section_next");
    w.action("settings_edit");
    for _ in 0..9 {
        w.action("settings_next_field");
    }
    let shown = w.shown();
    assert!(shown.contains("mode=editor name=\"lab\" field=\"Default directory\""), "after nine tabs: {shown}");
    assert_eq!(w.stop().as_deref(), Some("Default directory"));

    w.send("src");
    let shown = w.shown();
    assert!(shown.contains("can_save=false"), "a relative directory blocks Save: {shown}");
    w.keys("enter");
    assert_eq!(w.config_text(), config, "a blocked save wrote");

    w.action("text_input_select_all");
    w.send("/srv/app");
    assert!(w.shown().contains("can_save=true"), "{}", w.shown());
    w.keys("enter");
    let text = w.config_text();
    assert!(text.contains("[remotes.lab]\ntype = \"ssh\"") && text.contains("cwd = \"/srv/app\""), "{text}");

    // Reopened it shows what was saved; blank removes the key.
    w.action("settings_edit");
    for _ in 0..9 {
        w.action("settings_next_field");
    }
    w.action("text_input_select_all");
    w.keys("backspace");
    w.keys("enter");
    assert_eq!(w.config_text(), config, "a blank default directory writes no cwd");
}

/// `remotes-named`, the Remotes section end to end: New writes a remote
/// with its fields; deleting one a profile names is refused, naming the
/// profile, and writes nothing; renaming one warns first, writes nothing
/// until confirmed, then rewrites the profile that names it; the profile
/// editor's Remote choice shows it and Edit remote opens it in Remotes.
#[test]
fn the_remotes_section_makes_renames_and_refuses_to_delete_a_remote_in_use() {
    let config = format!("{CONFIG}{REMOTE_PROFILE}");
    let mut w = opened(&config);
    w.action("settings_section_next");

    // New: a name and a host, saved with enter.
    w.action("settings_new");
    let shown = w.shown();
    assert!(shown.contains("mode=editor name=\"\" field=\"Name\"") && shown.contains("can_save=false"), "{shown}");
    w.send("box");
    w.actions(&["settings_next_field", "settings_next_field"]);
    w.send("box.invalid");
    let shown = w.shown();
    assert!(shown.contains("field=\"Host\"") && shown.contains("can_save=true"), "the new remote: {shown}");
    w.keys("enter");
    let shown = w.shown();
    assert!(shown.starts_with("section=Remotes mode=list selected=\"box\" remotes=[\"box\", \"lab\"]"), "{shown}");
    assert!(w.config_text().contains("[remotes.box]\ntype = \"ssh\"\nhost = \"box.invalid\""), "{}", w.config_text());

    // A remote in use can't be deleted; one that isn't can.
    w.keys("end");
    let before = w.config_text();
    w.keys("d");
    let shown = w.shown();
    assert!(
        shown.contains("mode=list selected=\"lab\"") && shown.contains("is used by profile") && shown.contains("Remote"),
        "deleting a remote in use: {shown}"
    );
    assert_eq!(w.config_text(), before, "the refused delete wrote");
    w.keys("home d");
    assert!(w.shown().contains("mode=confirm-delete remote=\"box\""), "{}", w.shown());
    w.keys("enter");
    assert!(w.shown().contains("remotes=[\"lab\"]"), "{}", w.shown());
    assert!(!w.config_text().contains("[remotes.box]"), "{}", w.config_text());

    // Renaming warns first and writes only once confirmed.
    let before = w.config_text();
    w.action("settings_edit");
    w.action("text_input_select_all");
    w.send("lab2");
    w.keys("enter");
    let shown = w.shown();
    assert!(shown.contains("mode=confirm-rename") && shown.contains("rename=\"lab->lab2\""), "the warning: {shown}");
    assert_eq!(w.config_text(), before, "the warning wrote");
    w.keys("enter");
    let shown = w.shown();
    assert!(shown.starts_with("section=Remotes mode=list selected=\"lab2\" remotes=[\"lab2\"]"), "{shown}");
    let text = w.config_text();
    assert!(text.contains("[remotes.lab2]") && text.contains("remote = \"lab2\"") && !text.contains("\"lab\""), "{text}");

    // Cancelling a rename keeps the old name.
    w.action("settings_edit");
    w.action("text_input_select_all");
    w.send("other");
    w.keys("enter");
    assert!(w.shown().contains("mode=confirm-rename"), "{}", w.shown());
    w.keys("escape");
    let shown = w.shown();
    assert!(shown.contains("mode=editor name=\"other\"") && shown.contains("rename=\"-\""), "after cancel: {shown}");
    assert_eq!(w.config_text(), text, "cancelling a rename wrote");
    w.keys("escape");

    // The profile editor shows the remote and opens it.
    w.action("settings_section_first");
    w.keys("end");
    w.action("settings_edit");
    w.action("settings_next_field");
    let shown = w.shown();
    assert!(shown.contains("name=\"Remote\" field=\"Remote\"") && shown.contains("remote=lab2 "), "{shown}");
    w.action("settings_next_field");
    assert_eq!(w.stop().as_deref(), Some("Edit remote"), "Edit remote follows the choice");
    w.keys("enter");
    let shown = w.shown();
    assert!(shown.starts_with("section=Remotes mode=editor name=\"lab2\""), "Edit remote: {shown}");
}

/// `remotes-named` task 4.3 (G34) and the design's alerts: with no remotes
/// the section says so (`Empty`) and offers New; with some, the list is a
/// listbox of options in name order, each at its place, the selected one
/// selected and the badge's words in its description; a delete of a remote a
/// profile names shows a destructive in-use `Alert` naming the profile (Esc
/// takes it away without closing), and one of an unused remote asks in an
/// `Alert` first; a rename's warning is an `Alert` titled with both names.
#[test]
fn the_remotes_list_is_a_listbox_and_its_questions_and_refusals_are_alerts() {
    use brindle_ui::a11y::Role;
    let mut w = opened(CONFIG);
    w.action("settings_section_next");
    assert!(w.shown().starts_with("section=Remotes mode=list selected=\"\" remotes=[]"), "{}", w.shown());
    assert!(w.cx.debug_bounds("ui-empty-title").is_some(), "no remotes: the section says so");
    assert!(w.tree().try_find(Role::ListBox, "Remotes").is_none(), "an empty list draws no listbox");
    assert!(w.stop().is_some_and(|stop| stop == "list" || stop == "New"), "{:?}", w.stop());

    let config = format!("{CONFIG}{REMOTE_PROFILE}\n[remotes.box]\ntype = \"container\"\ncontainer = \"devbox\"\n");
    let mut w = opened(&config);
    w.action("settings_section_next");
    assert!(w.cx.debug_bounds("ui-empty-title").is_none(), "remotes: no empty state");
    let tree = w.tree();
    let list = tree.find(Role::ListBox, "Remotes");
    assert_eq!(list.orientation.as_deref(), Some("Vertical"));
    let options: Vec<_> = tree.descendants_of(list).into_iter().filter(|node| node.is(Role::ListBoxOption)).collect();
    let read: Vec<_> = options.iter().map(|o| (o.name(), o.selected, o.set(), o.description.as_deref())).collect();
    assert_eq!(
        read,
        [
            ("box", Some(true), Some((1, 2)), Some("container:devbox")),
            ("lab", Some(false), Some((2, 2)), Some("ssh:e2e-nonexistent.invalid, used by 1 profile")),
        ]
    );
    w.keys("end");
    let tree = w.tree();
    assert_eq!((tree.find(Role::ListBoxOption, "box").selected, tree.find(Role::ListBoxOption, "lab").selected), (Some(false), Some(true)));

    // In use: refused with an alert that names the profile, until Esc.
    let before = w.config_text();
    w.keys("d");
    w.tree().find(Role::Alert, "Remote in use");
    let shown = w.shown();
    assert!(shown.contains("refused=Some(\"\\\"lab\\\" is used by profile \\\"Remote\\\"\")"), "{shown}");
    assert_eq!(w.config_text(), before);
    w.keys("escape");
    assert!(w.tree().try_find(Role::Alert, "Remote in use").is_none(), "Esc takes the refusal away");
    assert_eq!(w.section(), "Remotes", "and doesn't close the dialog");

    // Unused: the question is an alert with Keep and Delete.
    w.keys("home d");
    assert!(w.shown().contains("mode=confirm-delete remote=\"box\""), "{}", w.shown());
    w.tree().find(Role::Alert, "Delete remote \"box\"?");
    w.keys("escape");
    assert!(w.tree().try_find(Role::Alert, "Delete remote \"box\"?").is_none(), "kept");
    assert_eq!(w.config_text(), before);

    // A rename's warning, titled with both names.
    w.keys("end");
    w.action("settings_edit");
    w.action("text_input_select_all");
    w.send("lab2");
    w.keys("enter");
    assert!(w.shown().contains("mode=confirm-rename"), "{}", w.shown());
    w.tree().find(Role::Alert, "Rename \"lab\" to \"lab2\"?");
}

/// `settings-builtin-theme`: the first theme is `brindle-dark`, built in;
/// `e` and `d` on it (keys, through the dialog's key handler) refuse,
/// naming New as the way to an editable copy and saying it can't be
/// deleted; the last theme is `e2e-alt`, custom, and `e` edits it.
#[test]
fn a_built_in_theme_refuses_edit_and_delete_and_a_custom_one_edits() {
    let mut w = on_theme();
    w.action("settings_first");
    let shown = w.shown();
    assert!(
        shown.contains("mode=list selected=\"brindle-dark\"") && shown.contains("origin=built-in"),
        "the first theme: {shown}"
    );
    w.keys("e");
    let shown = w.shown();
    assert!(shown.contains("mode=list selected=\"brindle-dark\""), "e on a built-in: {shown}");
    assert!(shown.contains("is built in") && shown.contains("New makes an editable copy"), "e's refusal: {shown}");

    let mut w = on_theme();
    w.action("settings_first");
    w.keys("d");
    let shown = w.shown();
    assert!(!shown.contains("mode=confirm-delete"), "d on a built-in asked to delete: {shown}");
    assert!(shown.contains("is built in and can't be deleted"), "d's refusal: {shown}");

    let mut w = on_theme();
    w.action("settings_last");
    let shown = w.shown();
    assert!(shown.contains("selected=\"e2e-alt\"") && shown.contains("origin=custom"), "the last theme: {shown}");
    w.keys("e");
    let shown = w.shown();
    assert!(shown.contains("mode=editor name=\"e2e-alt\""), "e on a custom theme: {shown}");
    assert_eq!(w.config_text(), CONFIG, "the theme list changed the config");
}

/// `settings-tab-keys`: ctrl-tab, ctrl-shift-tab, ctrl-pagedown and
/// ctrl-pageup, through the keymap, switch the window's tabs from every kind
/// of stop in the settings tab, whose own key context could shadow them (the
/// profile list, a select, a text field, the theme list, a button, the family
/// combobox, the Size field and two switches), and leave the section as it
/// was. The sections change with enter or space on a section's button.
#[test]
fn the_tab_keys_switch_tabs_from_every_kind_of_stop_in_the_settings() {
    // Fonts, two sections before the last, with focus on its first field;
    // Clipboard, the one before the last.
    const FONTS: [&str; 4] = ["open_settings", "settings_section_last", "settings_section_prev", "settings_section_prev"];
    const CLIPBOARD: [&str; 3] = ["open_settings", "settings_section_last", "settings_section_prev"];
    const THEME: [&str; 4] = ["open_settings", "settings_section_next", "settings_section_next", "settings_section_next"];
    let cases: [(&str, &[&str], &str, &str, &str); 11] = [
        ("profile-list", &["open_settings"], "list", "ctrl-tab", "Profiles"),
        ("select", &["open_settings", "settings_edit", "settings_next_field"], "Remote", "ctrl-tab", "Profiles"),
        ("text-field", &["open_settings", "settings_edit"], "Name", "ctrl-pagedown", "Profiles"),
        ("theme-list", &THEME, "list", "ctrl-shift-tab", "Theme"),
        ("theme-list-next", &THEME, "list", "ctrl-pagedown", "Theme"),
        ("button", &["open_settings", "settings_next_field"], "New", "ctrl-pageup", "Profiles"),
        ("combobox", &FONTS, "Terminal font", "ctrl-tab", "Fonts"),
        ("size-field", &[FONTS[0], FONTS[1], FONTS[2], FONTS[3], "settings_next_field"], "Size", "ctrl-shift-tab", "Fonts"),
        ("switch", &CLIPBOARD, "Copy on select", "ctrl-tab", "Clipboard"),
        (
            "next-switch",
            &[CLIPBOARD[0], CLIPBOARD[1], CLIPBOARD[2], "settings_next_field"],
            "Right-click pastes",
            "ctrl-pageup",
            "Clipboard",
        ),
        ("period", &["open_settings", "settings_section_last"], "Period", "ctrl-tab", "Usage"),
    ];
    for (label, actions, stop, key, section) in cases {
        // Three tabs, the settings last and active: next wraps to the first,
        // previous goes to the second.
        let mut w = Window::with_tabs(CONFIG, 2);
        w.action("activate_tab_2");
        w.actions(actions);
        assert_eq!(w.tabs(), (3, Some(2)), "the {label}: the settings tab after the second");
        assert_eq!(w.stop().as_deref(), Some(stop), "the {label}'s stop before {key}");
        w.keys(key);
        let want = if matches!(key, "ctrl-tab" | "ctrl-pagedown") { 0 } else { 1 };
        assert_eq!(w.tabs(), (3, Some(want)), "{key} from the {label}");
        w.action("activate_tab_3");
        assert_eq!(w.section(), section, "{key} from the {label} left the section: {}", w.shown());
        assert_eq!(w.stop().as_deref(), Some(stop), "{key} from the {label} left the stop");
    }
}

/// `Keyboard-only section change`, `Enter shows a section` and `Arrows
/// leave the section alone`: each section's button is a stop; enter shows
/// its section with focus staying on the button and its indicator; tab then
/// moves to the next button without showing it; up, down, home and end do
/// nothing there.
#[test]
fn a_section_button_shows_its_section_on_enter_and_the_arrows_do_nothing() {
    let mut w = opened(CONFIG);
    // From the profile list, shift-tab reaches the trigger, then the last
    // section's button.
    w.keys("shift-tab");
    assert_eq!(w.stop().as_deref(), Some("Toggle Sidebar"));
    w.keys("shift-tab");
    assert_eq!(w.stop().as_deref(), Some("section Usage"));
    w.keys("enter");
    assert_eq!(w.section(), "Usage", "enter on Usage's button");
    assert_eq!(w.stop().as_deref(), Some("section Usage"), "focus stays on the button");
    w.keys("tab");
    assert_eq!(w.stop().as_deref(), Some("Toggle Sidebar"), "tab from the last button reaches the trigger");
    assert_eq!(w.section(), "Usage");
    w.keys("tab");
    assert_eq!(w.stop().as_deref(), Some("Period"), "and the trigger the section's first stop");

    // Back to Profiles's button: arrows and home and end do nothing.
    w.action("settings_section_first");
    w.keys("shift-tab shift-tab");
    w.keys(&"shift-tab ".repeat(6));
    assert_eq!(w.stop().as_deref(), Some("section Profiles"));
    assert_eq!(w.section(), "Profiles");
    w.keys("down end home up");
    assert_eq!((w.section().as_str(), w.stop().as_deref()), ("Profiles", Some("section Profiles")), "arrows do nothing");

    // Tab to Remotes' button and press enter: shown, focus staying on it.
    w.keys("tab enter");
    assert_eq!((w.section().as_str(), w.stop().as_deref()), ("Remotes", Some("section Remotes")));
    w.keys("tab");
    assert_eq!(w.stop().as_deref(), Some("section Secrets"), "tab moves on without showing it");
    assert_eq!(w.section(), "Remotes");
    // Space shows it too.
    w.keys("space");
    assert_eq!((w.section().as_str(), w.stop().as_deref()), ("Secrets", Some("section Secrets")));
}

// ---- previews, cancel, and apply over the config file (task 7.4, e2e
// `settings-*` of group G) ----
//
// The tab's drawn colours are the terminal view's theme here; that a
// restyle repaints the tab is `reload-theme-attached`'s, in e2e (design D6).

/// The settings tab closed, as the tab's close does (`--action close_tab`).
impl Window {
    fn close_settings(&mut self) {
        self.action("close_tab");
    }
}

fn assert_closed(w: &mut Window, what: &str) {
    assert_eq!(w.settings(), None, "{what}: the dialog is still open");
    assert_eq!(w.focus(), "terminal", "{what}: focus");
}

/// `@tab-close:1` (`debug-pointer-hook`): a press on the settings tab's
/// close button, where the frame recorded it, closes the tab from a profile
/// editor with an unsaved rename, writing nothing; the dialog has no close
/// field of its own.
#[test]
fn a_press_on_the_settings_tabs_close_button_closes_it_from_an_editor() {
    let mut w = editing_shell(CONFIG);
    w.action("text_input_select_home");
    w.send("work");
    assert!(w.shown().contains("mode=editor"), "{}", w.shown());
    assert_eq!(w.hit("settings-field:close"), Err(pointer_hook::Miss::Absent), "the dialog has no close field");
    w.press("tab-close:1");
    assert_closed(&mut w, "@tab-close:1 in a profile editor");
    assert_eq!(w.config_text(), CONFIG, "the tab's close button in a profile editor changed the config");
}

/// `--double-click @settings-row:Shell` (task 4.3): a double click on the
/// profile list's `Shell` row opens its editor.
#[test]
fn a_double_click_on_a_profiles_row_opens_its_editor() {
    let mut w = opened(CONFIG);
    assert!(w.shown().contains("mode=list"), "{}", w.shown());
    w.double_click("settings-row:Shell");
    let shown = w.shown();
    assert!(shown.contains("mode=editor") && shown.contains("name=\"Shell\""), "after the double click: {shown}");
}

/// `settings-preview`: down in the Theme list selects `e2e-alt`, which the
/// tab's terminal shows at once while the global theme stays `e2e`, and
/// nothing is written.
#[test]
fn a_theme_selected_in_the_list_previews_on_the_tab_and_writes_nothing() {
    let mut w = on_theme();
    assert_eq!(w.background(), BACKGROUND, "before the preview");
    w.action("settings_down");
    let shown = w.shown();
    assert!(shown.contains("section=Theme mode=list selected=\"e2e-alt\" active=\"e2e\""), "after down: {shown}");
    assert_eq!(w.background(), ALT_BACKGROUND, "the previewed theme on the tab");
    assert_eq!(w.config_text(), CONFIG, "previewing changed the config");
}

/// `settings-cancel`: cancel after a preview puts the config's theme back
/// on the tab, writing nothing, and leaves the settings tab open; closing
/// the tab ends a preview as well; the settings opened over the command
/// palette replace it, and closing them leaves no overlay, focus on the
/// terminal.
#[test]
fn cancel_ends_the_preview_and_the_tab_stays_open() {
    let mut w = on_theme();
    w.action("settings_down");
    assert_eq!(w.background(), ALT_BACKGROUND, "the preview before cancel");
    w.action("settings_cancel");
    assert!(w.settings().is_some(), "cancel closed the settings tab");
    assert_eq!(w.background(), BACKGROUND, "the tab after cancel");
    assert_eq!(w.config_text(), CONFIG, "cancelling changed the config");

    let mut w = on_theme();
    w.action("settings_down");
    assert_eq!(w.background(), ALT_BACKGROUND, "the preview before closing");
    w.action("close_tab");
    assert_closed(&mut w, "after closing the tab");
    assert_eq!(w.background(), BACKGROUND, "the tab after closing");
    assert_eq!(w.config_text(), CONFIG, "closing the tab changed the config");

    let mut w = Window::new(CONFIG);
    w.actions(&["open_command_palette", "open_settings"]);
    assert_eq!(w.block("palette"), None, "the palette is open under the settings");
    w.action("close_tab");
    assert_closed(&mut w, "the settings that replaced the palette, closed");
    assert_eq!(w.block("palette"), None, "the palette didn't come back");
}

/// `settings-apply`: confirming `e2e-alt` writes the theme line alone and
/// leaves the settings tab open, and the reload the write asks for (the
/// app's reload worker reading the file) gives the tab the new theme.
#[test]
fn apply_writes_the_theme_line_alone_and_the_reload_shows_it_on_the_tab() {
    let mut w = on_theme();
    w.actions(&["settings_down", "settings_confirm"]);
    assert!(w.shown().contains("section=Theme mode=list selected=\"e2e-alt\" active=\"e2e-alt\""), "after apply: {}", w.shown());
    assert_eq!(w.config_text(), CONFIG.replacen("theme = \"e2e\"", "theme = \"e2e-alt\"", 1), "the config after apply");
    assert_eq!(w.background(), ALT_BACKGROUND, "the tab after the reload");
}

/// An applied theme is the config's, no longer a preview: when the config's
/// theme changes afterwards, the tabs that follow it show the new one.
#[test]
fn an_applied_theme_stops_being_a_preview() {
    let mut w = on_theme();
    w.actions(&["settings_down", "settings_confirm"]);
    assert_eq!(w.background(), ALT_BACKGROUND, "applied");
    assert!(w.ws.read_with(w.cx, |ws, _| ws.previews.theme.is_none()), "the applied theme is still a preview");
    let light = crate::theme::builtin_theme("brindle-light").expect("a built-in theme");
    w.rewrite_config(&CONFIG.replacen("theme = \"e2e\"", "theme = \"brindle-light\"", 1));
    assert_eq!(w.background(), light.background.to_string(), "the config's new theme");
}

/// Choosing a theme in the profile editor, a palette over the tab and back:
/// focus returns to the field it was on, not the editor's first.
#[test]
fn a_palette_over_an_editor_gives_focus_back_to_its_field() {
    let mut w = editing_shell(CONFIG);
    tab_to_theme(&mut w);
    let stop = w.stop();
    assert_eq!(stop.as_deref(), Some("Theme"));
    w.keys("ctrl-shift-p");
    assert!(w.block("palette").is_some());
    w.keys("escape");
    assert_eq!(w.stop(), stop, "focus after the palette");
    w.action("activate_tab_1");
    w.action("activate_tab_2");
    assert_eq!(w.stop(), stop, "focus after another tab");
}

/// Picks `e2e-alt` in the profile editor's theme select, which has focus:
/// down opens its menu on "follow global", end highlights the last theme,
/// `e2e-alt`, and enter picks it.
fn choose_alt_theme(w: &mut Window) {
    w.actions(&["list_down", "list_last", "list_confirm"]);
}

/// The profile editor on `Shell` with `e2e-alt` picked as its theme.
fn shell_with_alt_theme() -> Window {
    let mut w = editing_shell(CONFIG);
    tab_to_theme(&mut w);
    choose_alt_theme(&mut w);
    w
}

/// `settings-profile-preview`: `e2e-alt` picked as `Shell`'s theme in its
/// editor shows on the tab of that profile at once, writing nothing; a
/// cancel (the editor) puts the config's theme back, and a second changes
/// nothing, the settings tab staying open.
#[test]
fn a_profile_theme_previews_on_its_tab_until_the_editor_is_cancelled() {
    let mut w = shell_with_alt_theme();
    let shown = w.shown();
    assert!(
        shown.contains("section=Profiles mode=editor name=\"Shell\" field=\"Theme\" theme=\"e2e-alt\""),
        "after picking the theme: {shown}"
    );
    assert_eq!(w.background(), ALT_BACKGROUND, "the profile's previewed theme on its tab");
    assert_eq!(w.config_text(), CONFIG, "previewing changed the config");

    w.actions(&["settings_cancel", "settings_cancel"]);
    assert!(w.settings().is_some(), "two cancels closed the settings tab");
    assert_eq!(w.background(), BACKGROUND, "the tab after the cancels");
    assert_eq!(w.config_text(), CONFIG, "cancelling changed the config");
}

/// `settings-profile-save`: saving `Shell` with the theme `e2e-alt` goes
/// back to the list, writes `theme = "e2e-alt"` after the profile's last
/// key, and the reload keeps the theme on its tab.
#[test]
fn a_saved_profile_theme_is_written_after_its_last_key_and_stays_on_its_tab() {
    let mut w = shell_with_alt_theme();
    w.action("settings_confirm");
    let shown = w.shown();
    assert!(shown.contains("section=Profiles mode=list selected=\"Shell\""), "after the save: {shown}");
    let want = CONFIG.replacen("name = \"Shell\"\n", "name = \"Shell\"\ntheme = \"e2e-alt\"\n", 1);
    assert_eq!(w.config_text(), want, "the config after the save");
    assert_eq!(w.background(), ALT_BACKGROUND, "the tab after the reload");
}

/// `settings-profile-rename`: `Shell` renamed `work` and saved, then
/// `work` given the theme `e2e-alt` and saved: the list is on `work`, the
/// file names `work` as the default and the profile, and the open tab
/// shows the theme, which it can only once it has followed the rename.
#[test]
fn a_renamed_profiles_tab_follows_the_rename_and_takes_its_new_theme() {
    let mut w = editing_shell(CONFIG);
    w.action("text_input_select_home");
    w.send("work");
    w.actions(&["settings_confirm", "settings_edit"]);
    tab_to_theme(&mut w);
    choose_alt_theme(&mut w);
    w.action("settings_confirm");
    let shown = w.shown();
    assert!(shown.contains("section=Profiles mode=list selected=\"work\""), "after both saves: {shown}");
    let config = w.config_text();
    assert!(
        config.contains("default_profile = \"work\"") && config.contains("name = \"work\"\ntheme = \"e2e-alt\"\n"),
        "the config after both saves:\n{config}"
    );
    assert_eq!(w.background(), ALT_BACKGROUND, "the renamed profile's theme on its tab");
}

/// `settings-enter-on-button`: enter, through the keymap, presses the
/// focused button alone: Discard (ten shift-tabs from the edited name: the
/// trigger, the seven section buttons, Save, Discard) discards the rename
/// without writing; Cancel (ten shift-tabs from the theme list after a
/// preview: the same nine, then Apply, Cancel) ends the preview without
/// writing, and the settings tab stays open.
#[test]
fn enter_on_a_focused_button_presses_that_button() {
    let back = "shift-tab ".repeat(10);
    let mut w = editing_shell(CONFIG);
    w.action("text_input_select_home");
    w.send("work");
    w.keys(&back);
    assert_eq!(w.stop().as_deref(), Some("Discard"), "focus before enter");
    w.keys("enter");
    let shown = w.shown();
    assert!(shown.contains("mode=list selected=\"Shell\""), "after enter on Discard: {shown}");
    assert_eq!(w.config_text(), CONFIG, "enter on Discard changed the config");

    let mut w = on_theme();
    w.keys("down");
    w.keys(&back);
    assert_eq!(w.stop().as_deref(), Some("Cancel"), "focus before enter");
    assert_eq!(w.background(), ALT_BACKGROUND, "the preview before enter");
    w.keys("enter");
    assert!(w.shown().contains("section=Theme mode=list selected=\"e2e\""), "after enter on Cancel: {}", w.shown());
    assert_eq!(w.background(), BACKGROUND, "the tab after enter on Cancel");
    assert_eq!(w.config_text(), CONFIG, "enter on Cancel changed the config");
}

/// Closing the settings tab, from a theme editor with a retyped background
/// (ending its preview), from a profile editor with an unsaved rename, and
/// from the delete question, drops what was open: nothing is written and
/// `e2e-alt` is still there.
#[test]
fn closing_the_tab_drops_an_editor_and_the_delete_question_and_writes_nothing() {
    // The theme editor (New on `e2e`), its background retyped.
    let mut w = on_theme();
    w.actions(&["settings_new", "settings_next_field", "settings_next_field", "text_input_select_all"]);
    w.send("#123456");
    let shown = w.shown();
    assert!(shown.contains("mode=editor"), "the theme editor: {shown}");
    assert_eq!(w.background(), "#123456", "the edited theme's preview before closing");
    w.action("close_tab");
    assert_closed(&mut w, "closing the tab in a theme editor");
    assert_eq!(w.background(), BACKGROUND, "the tab after closing in a theme editor");
    assert_eq!(w.config_text(), CONFIG, "closing in a theme editor changed the config");

    // The profile editor with `Shell` renamed.
    let mut w = editing_shell(CONFIG);
    w.action("text_input_select_home");
    w.send("work");
    assert!(w.shown().contains("mode=editor"), "the profile editor: {}", w.shown());
    w.action("close_tab");
    assert_closed(&mut w, "closing the tab in a profile editor");
    assert_eq!(w.config_text(), CONFIG, "closing in a profile editor changed the config");

    // The delete question for `e2e-alt`.
    let mut w = on_theme();
    w.keys("down d");
    let shown = w.shown();
    assert!(shown.contains("mode=confirm-delete theme=\"e2e-alt\""), "the delete question: {shown}");
    w.action("close_tab");
    assert_closed(&mut w, "closing the tab on the delete question");
    assert_eq!(w.config_text(), CONFIG, "closing on the delete question changed the config");
}

/// Tabs until `stop` has focus, at most once round the dialog's stops.
fn tab_to(w: &mut Window, stop: &str) {
    for _ in 0..40 {
        if w.stop().as_deref() == Some(stop) {
            return;
        }
        w.keys("tab");
    }
    panic!("tab never reached {stop:?}: {}", w.focus());
}

/// `settings-section-list`'s moved share (its ring stays in e2e): the
/// section buttons are stops, keys through the keymap: tab to Theme's
/// button shows nothing, enter shows Theme with focus staying on the
/// button, and tab goes on to the next button and, past the trigger, into
/// the theme list; an editor with unsaved edits holds the section against
/// enter on another section's button and a click on it; leaving Theme ends
/// its preview without writing.
#[test]
fn a_section_button_switches_sections_unless_an_editor_holds_it() {
    let mut w = opened(CONFIG);
    tab_to(&mut w, "section Theme");
    assert_eq!(w.section(), "Profiles", "tab alone shows nothing");
    w.keys("enter");
    assert!(w.shown().starts_with("section=Theme mode=list selected=\"e2e\""), "after enter: {}", w.shown());
    assert_eq!(w.stop().as_deref(), Some("section Theme"), "enter on the button");
    tab_to(&mut w, "list");
    assert!(w.shown().starts_with("section=Theme mode=list selected=\"e2e\""), "after tab: {}", w.shown());

    // The editor holds the section by enter and by a click.
    let mut w = editing_shell(CONFIG);
    w.action("text_input_select_home");
    w.send("work");
    tab_to(&mut w, "section Theme");
    w.keys("enter");
    assert_eq!(w.stop().as_deref(), Some("section Theme"), "enter with unsaved edits");
    let shown = w.shown();
    assert!(
        shown.starts_with("section=Profiles mode=editor name=\"work\"") && shown.contains("Save or discard"),
        "the editor didn't hold the section: {shown}"
    );
    w.press("settings-section:Theme");
    let shown = w.shown();
    assert!(shown.starts_with("section=Profiles mode=editor name=\"work\""), "a click didn't hold the section: {shown}");

    // Leaving Theme drops its preview.
    let mut w = on_theme();
    w.keys("down");
    assert_eq!(w.background(), ALT_BACKGROUND, "the preview");
    tab_to(&mut w, "section Profiles");
    w.keys("enter");
    assert_eq!(w.section(), "Profiles", "enter on Profiles");
    assert_eq!(w.stop().as_deref(), Some("section Profiles"));
    assert_eq!(w.background(), BACKGROUND, "the tab after leaving Theme");
    assert_eq!(w.config_text(), CONFIG, "leaving Theme changed the config");
}

// ---- the sidebar and the Toggle Sidebar command (`ui-sidebar`, task 4.7) ----

impl Window {
    /// What the settings tab's sidebar draws now.
    fn sidebar(&mut self) -> brindle_ui::SidebarPresentation {
        self.ws.read_with(self.cx, |ws, cx| ws.settings_view().expect("the settings tab is open").read(cx).sidebar_presentation())
    }

    /// The tab stops, forward from the current one, until the list's first
    /// stop (`list`) comes round again.
    fn stops_round(&mut self) -> Vec<String> {
        let mut stops = Vec::new();
        for _ in 0..24 {
            self.keys("tab");
            let stop = self.stop().unwrap_or_else(|| panic!("tab left the dialog: {}", self.dump()));
            let done = stop == "list";
            stops.push(stop);
            if done {
                break;
            }
        }
        stops
    }

    /// Whether the open command palette lists Toggle Sidebar, closing it.
    fn palette_lists_toggle_sidebar(&mut self) -> bool {
        self.action("open_command_palette");
        let (_, rows) = self.block("palette").expect("the palette is open");
        self.action("picker_cancel");
        rows.iter().any(|row| label(row) == "Toggle Sidebar")
    }
}

/// `Collapse and reopen`, `A new settings tab starts expanded`, and `Header
/// names the section`: ctrl-shift-b collapses the list and again shows it
/// with the shown section still active; the header's breadcrumb and the main
/// region name the section; a settings tab opened after closing a collapsed
/// one starts expanded.
#[test]
fn ctrl_shift_b_collapses_and_reopens_the_list_and_a_new_tab_starts_expanded() {
    use brindle_ui::a11y::Role;
    use brindle_ui::{Collapse, SidebarPresentation};
    let mut w = opened(CONFIG);
    assert_eq!(w.sidebar(), SidebarPresentation::Expanded, "on open");
    w.keys("ctrl-shift-b");
    assert_eq!(w.sidebar(), SidebarPresentation::Collapsed(Collapse::Offcanvas), "after ctrl-shift-b");
    assert_eq!(w.stop().as_deref(), Some("list"), "focus stays where it was");
    w.keys("ctrl-shift-b");
    assert_eq!(w.sidebar(), SidebarPresentation::Expanded, "after ctrl-shift-b again");

    // The header names the shown section.
    w.actions(&["settings_section_last", "settings_section_prev"]);
    assert_eq!(w.section(), "Clipboard");
    let tree = w.tree();
    tree.find(Role::Navigation, "breadcrumb");
    tree.find(Role::Main, "Clipboard");
    assert_eq!(tree.find(Role::Button, "Clipboard").selected, Some(true));
    w.keys("ctrl-shift-b ctrl-shift-b");
    assert_eq!(w.section(), "Clipboard", "the section is the one shown before");
    assert_eq!(w.tree().find(Role::Button, "Clipboard").selected, Some(true), "and its button active");

    // Collapsed, closed, and opened again: expanded.
    w.keys("ctrl-shift-b");
    assert_eq!(w.sidebar(), SidebarPresentation::Collapsed(Collapse::Offcanvas));
    w.close_settings();
    w.action("open_settings");
    assert_eq!(w.sidebar(), SidebarPresentation::Expanded, "a new settings tab");
}

/// `Collapsed list is skipped by Tab`: with the list collapsed, tab from
/// the last footer button reaches the trigger, and the section buttons are
/// no stops.
#[test]
fn a_collapsed_list_is_skipped_by_tab() {
    let mut w = opened(CONFIG);
    w.keys("ctrl-shift-b");
    assert_eq!(w.stop().as_deref(), Some("list"));
    assert_eq!(w.stops_round(), ["New", "Duplicate", "Edit", "Toggle Sidebar", "list"]);
}

/// `From the palette` and `Not listed without a sidebar`: the settings tab's
/// palette lists Toggle Sidebar and running it collapses the list; a terminal
/// tab's palette doesn't list it, and its key does nothing.
#[test]
fn toggle_sidebar_runs_from_the_palette_and_is_listed_only_for_a_tab_with_one() {
    use brindle_ui::{Collapse, SidebarPresentation};
    let mut w = opened(CONFIG);
    assert!(w.palette_lists_toggle_sidebar(), "the settings tab's palette");
    w.action("open_command_palette");
    w.send("togsid");
    w.action("picker_confirm");
    assert_eq!(w.block("palette"), None, "the palette is still open");
    assert_eq!(w.sidebar(), SidebarPresentation::Collapsed(Collapse::Offcanvas), "after the command");

    w.action("activate_tab_1");
    assert!(!w.palette_lists_toggle_sidebar(), "a terminal tab's palette");
    w.keys("ctrl-shift-b");
    assert_eq!(w.sidebar(), SidebarPresentation::Collapsed(Collapse::Offcanvas), "the key does nothing in a terminal tab");
    // The key still reaches the program, as any key Brindle doesn't act on
    // does (`settings-dialog` "Key in a terminal tab").
    assert_eq!(w.written(), b"\x02", "the terminal got ctrl-shift-b as ^B");
    assert!(w.ws.read_with(w.cx, |ws, _| ws.tabs.iter().any(|tab| tab.content.has_sidebar())), "the settings tab has a sidebar");
    assert!(w.ws.read_with(w.cx, |ws, _| !ws.tabs[0].content.has_sidebar()), "a terminal tab has none");
}

/// `Ctrl-b stays the terminal's`: ctrl-b in the terminal tab reaches the
/// terminal and leaves the settings tab's list as it was.
#[test]
fn ctrl_b_in_a_terminal_tab_leaves_the_settings_list_alone() {
    use brindle_ui::SidebarPresentation;
    let mut w = opened(CONFIG);
    w.action("activate_tab_1");
    assert_eq!(w.focus(), "terminal");
    w.keys("ctrl-b");
    assert_eq!(w.written(), b"\x02", "the terminal got ctrl-b");
    w.action("activate_tab_2");
    assert_eq!(w.sidebar(), SidebarPresentation::Expanded, "the settings tab's list");
}

/// `Choose a section in the sheet`, in a window 600px wide: the list is a
/// sheet, closed; the trigger opens it with focus on its first button; tab
/// to Theme and enter show Theme with the sheet still open; escape closes
/// the sheet and focus is back on the trigger. ctrl-shift-b opens the sheet
/// and, with focus in it, closes it again.
#[test]
fn the_narrow_windows_sheet_opens_from_the_trigger_and_escape_gives_focus_back() {
    use brindle_ui::SidebarPresentation::Sheet;
    let mut w = opened(CONFIG);
    w.cx.simulate_resize(gpui::size(gpui::px(600.), gpui::px(600.)));
    w.settle();
    assert_eq!(w.sidebar(), Sheet { open: false }, "narrow, closed");
    // No section button is a stop while the sheet is closed.
    assert_eq!(w.stops_round(), ["New", "Duplicate", "Edit", "Toggle Sidebar", "list"]);
    tab_to(&mut w, "Toggle Sidebar");
    w.keys("enter");
    assert_eq!(w.sidebar(), Sheet { open: true }, "after the trigger");
    assert_eq!(w.stop().as_deref(), Some("section Profiles"), "focus in the sheet");
    w.keys("tab tab tab");
    assert_eq!(w.stop().as_deref(), Some("section Theme"));
    w.keys("enter");
    assert!(w.shown().starts_with("section=Theme mode=list"), "Theme shown behind the sheet: {}", w.shown());
    assert_eq!(w.sidebar(), Sheet { open: true }, "the sheet stays open");
    w.keys("escape");
    assert_eq!(w.sidebar(), Sheet { open: false }, "after escape");
    assert_eq!(w.stop().as_deref(), Some("Toggle Sidebar"), "focus back on the trigger");
    assert!(w.shown().starts_with("section=Theme mode=list"), "Theme is still shown: {}", w.shown());

    // The command opens the sheet and, from a button in it, closes it.
    w.keys("ctrl-shift-b");
    assert_eq!(w.sidebar(), Sheet { open: true }, "ctrl-shift-b opens the sheet");
    assert_eq!(w.stop().as_deref(), Some("section Profiles"));
    w.keys("ctrl-shift-b");
    assert_eq!(w.sidebar(), Sheet { open: false }, "ctrl-shift-b with focus in the sheet");
    assert_eq!(w.stop().as_deref(), Some("Toggle Sidebar"), "focus back on the trigger");
}

/// `A modal over the sheet` (`ui-components` "Sheets": a modal view is drawn
/// last in the window's tree): with the narrow-window sheet open, the command
/// palette opens over it, and a press on a palette row, where the row is over
/// the sheet's panel and where it is beside it, runs the row's command: the
/// press reaches the palette, not the sheet or its overlay.
#[test]
fn the_palette_is_over_the_narrow_windows_sheet_and_takes_its_presses() {
    use brindle_ui::SidebarPresentation::Sheet;
    let mut w = opened(CONFIG);
    w.cx.simulate_resize(gpui::size(gpui::px(600.), gpui::px(600.)));
    w.settle();
    for (place, row) in [("over the panel", "palette-row:0+0.1,0.5"), ("beside the panel", "palette-row:0+0.95,0.5")] {
        w.keys("ctrl-shift-b");
        assert_eq!(w.sidebar(), Sheet { open: true }, "the sheet, {place}");
        w.action("open_command_palette");
        w.send("togsid");
        assert!(w.block("palette").is_some(), "the palette opened over the sheet, {place}");
        let at = w.hit_or_panic(row);
        // The sheet's panel is 18rem (288px) wide.
        assert_eq!(at.x < gpui::px(288.), place == "over the panel", "the press is {place}: {at:?}");
        w.press(row);
        assert_eq!(w.block("palette"), None, "the press chose the palette's row, {place}");
        assert_eq!(w.sidebar(), Sheet { open: false }, "the row ran Toggle Sidebar, {place}");
    }
}

/// `ui-components` "Sheets" (it keeps focus inside while open) and
/// `settings-dialog` "a modal sheet": with the sheet open and focus on a
/// section button, the list's keys (n, e, c, d and delete) and the move keys
/// (alt-up, alt-down) change nothing behind it: the view shown, the config
/// file and the focus stay.
#[test]
fn the_lists_keys_do_nothing_behind_the_open_sheet() {
    use brindle_ui::SidebarPresentation::Sheet;
    let mut w = opened(CONFIG);
    w.cx.simulate_resize(gpui::size(gpui::px(600.), gpui::px(600.)));
    w.settle();
    w.keys("ctrl-shift-b");
    assert_eq!(w.sidebar(), Sheet { open: true });
    let (shown, stop) = (w.shown(), w.stop());
    assert_eq!(stop.as_deref(), Some("section Profiles"));
    for key in ["n", "e", "c", "d", "delete", "alt-down", "alt-up"] {
        w.keys(key);
        assert_eq!(w.shown(), shown, "{key} changed the view behind the sheet");
        assert_eq!(w.stop(), stop, "{key} moved focus out of the sheet");
        assert_eq!(w.sidebar(), Sheet { open: true }, "{key} closed the sheet");
        assert_eq!(w.config_text(), CONFIG, "{key} changed the config");
    }
}

/// [`CONFIG`] with the `[keybindings]` table `keys` (`"keys" = "action"`
/// lines).
fn with_keys(keys: &str) -> String {
    format!("{CONFIG}\n[keybindings]\n{keys}\n")
}

/// `configuration` "Keybinding overrides": a window-wide action's config key
/// acts in the settings tab, where a terminal's focus isn't (`new_tab`'s
/// ctrl-alt-n opens a tab; `Rebound`: ctrl-alt-s toggles the section list).
#[test]
fn a_window_wide_actions_config_key_acts_in_the_settings_tab() {
    use brindle_ui::{Collapse, SidebarPresentation};
    let mut w = opened(&with_keys("\"ctrl-alt-s\" = \"toggle_sidebar\"\n\"ctrl-alt-n\" = \"new_tab\""));
    w.keys("ctrl-alt-s");
    assert_eq!(w.sidebar(), SidebarPresentation::Collapsed(Collapse::Offcanvas), "the rebound key collapses the list");
    w.keys("ctrl-alt-s");
    assert_eq!(w.sidebar(), SidebarPresentation::Expanded, "and brings it back");
    let tabs = w.ws.read_with(w.cx, |ws, _| ws.tabs.len());
    w.keys("ctrl-alt-n");
    assert_eq!(w.ws.read_with(w.cx, |ws, _| ws.tabs.len()), tabs + 1, "ctrl-alt-n opened a tab from the settings tab");
}

/// `A window-wide key turned off`: `"ctrl-shift-b" = "none"` leaves the
/// settings tab's list as it was when ctrl-shift-b is pressed.
#[test]
fn a_none_on_a_window_key_frees_it_in_the_settings_tab() {
    use brindle_ui::SidebarPresentation;
    let mut w = opened(&with_keys("\"ctrl-shift-b\" = \"none\""));
    w.keys("ctrl-shift-b");
    assert_eq!(w.sidebar(), SidebarPresentation::Expanded, "ctrl-shift-b is freed");
}

/// `A key that types text`: `"b" = "toggle_sidebar"` is bound in a terminal
/// alone, so typing `b` in the profile editor's name field types it.
#[test]
fn a_key_that_types_text_is_not_a_window_command() {
    use brindle_ui::SidebarPresentation;
    let mut w = editing_shell(&with_keys("\"b\" = \"toggle_sidebar\""));
    w.action("text_input_select_home");
    w.send("b");
    assert_eq!(w.sidebar(), SidebarPresentation::Expanded, "no sidebar toggled");
    let shown = w.shown();
    // The name's text was selected, so the typed b replaced it.
    assert!(shown.contains("name=\"b\""), "the b was typed: {shown}");
}

/// `Widening the window`: a sheet left open when the window is widened is
/// gone for good: narrowing again finds it closed, and focus, which is on the
/// list behind it, is not taken into it.
#[test]
fn a_sheet_open_when_the_window_widens_is_closed_for_good() {
    use brindle_ui::SidebarPresentation::{Expanded, Sheet};
    let mut w = opened(CONFIG);
    w.cx.simulate_resize(gpui::size(gpui::px(600.), gpui::px(600.)));
    w.settle();
    w.keys("ctrl-shift-b");
    assert_eq!(w.sidebar(), Sheet { open: true });
    w.cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(600.)));
    w.settle();
    assert_eq!(w.sidebar(), Expanded, "widened");
    tab_to(&mut w, "list");
    w.cx.simulate_resize(gpui::size(gpui::px(600.), gpui::px(600.)));
    w.settle();
    assert_eq!(w.sidebar(), Sheet { open: false }, "narrowed again");
    assert_eq!(w.stop().as_deref(), Some("list"), "focus stays on the list");
}

/// A section button that goes out of sight with the list gives focus to the
/// trigger, whether the window narrowed or the command collapsed the list.
#[test]
fn focus_on_a_section_button_moves_to_the_trigger_when_the_list_goes_away() {
    use brindle_ui::SidebarPresentation::Sheet;
    let mut w = opened(CONFIG);
    tab_to(&mut w, "section Theme");
    w.cx.simulate_resize(gpui::size(gpui::px(600.), gpui::px(600.)));
    w.settle();
    assert_eq!(w.sidebar(), Sheet { open: false });
    assert_eq!(w.stop().as_deref(), Some("Toggle Sidebar"), "after a resize");

    let mut w = opened(CONFIG);
    tab_to(&mut w, "section Theme");
    w.keys("ctrl-shift-b");
    assert_eq!(w.stop().as_deref(), Some("Toggle Sidebar"), "after the command");
}

/// `A press outside closes the sheet`: a press on the overlay beside the
/// open sheet closes it and gives focus back to what had it.
#[test]
fn a_press_beside_the_open_sheet_closes_it_and_gives_focus_back() {
    use brindle_ui::SidebarPresentation::Sheet;
    let mut w = opened(CONFIG);
    w.cx.simulate_resize(gpui::size(gpui::px(600.), gpui::px(600.)));
    w.settle();
    tab_to(&mut w, "Toggle Sidebar");
    w.keys("enter");
    assert_eq!(w.sidebar(), Sheet { open: true });
    let beside = gpui::point(gpui::px(500.), gpui::px(300.));
    w.cx.simulate_mouse_down(beside, gpui::MouseButton::Left, gpui::Modifiers::none());
    w.cx.simulate_mouse_up(beside, gpui::MouseButton::Left, gpui::Modifiers::none());
    w.settle();
    assert_eq!(w.sidebar(), Sheet { open: false }, "after the press");
    assert_eq!(w.stop().as_deref(), Some("Toggle Sidebar"), "focus back on the trigger");
}

/// `settings-themes-not-a-table`: with a config file whose `themes` is not
/// a table, which loads as the defaults with its error, the Theme section
/// says so, naming the key and the file, and still lists the built-ins,
/// `brindle-dark` selected.
#[test]
fn a_config_whose_themes_isnt_a_table_says_so_in_the_theme_section() {
    let mut w = Window::new(CONFIG);
    w.rewrite_config("themes = 3\n");
    w.actions(&["open_settings", "settings_section_next", "settings_section_next", "settings_section_next"]);
    let shown = w.shown();
    assert!(shown.starts_with("section=Theme mode=list"), "the dialog: {shown}");
    // The dump quotes the error, so a Windows path's backslashes read doubled.
    let want = format!("{:?}", format!("themes in {} is not a table", w.config_path().display()));
    let want = &want[1..want.len() - 1];
    assert!(shown.contains(want), "the error line doesn't say {want:?}: {shown}");
    assert!(shown.contains("selected=\"brindle-dark\""), "the built-ins aren't listed: {shown}");
}

// ---- the Fonts section (e2e `settings-fonts`, task 7.4) ----

/// Opens the dialog on Fonts (the fourth section, focus on Terminal font),
/// tabs to Size and types 20 over it.
fn typed_size() -> Window {
    let mut w = opened(CONFIG);
    w.actions(&[
        "settings_section_next",
        "settings_section_next",
        "settings_section_next",
        "settings_section_next",
        "settings_next_field",
        "text_input_select_all",
    ]);
    w.send("20");
    w
}

/// The default size, 14, at the default line height, 1.25, rounded.
const LINE_HEIGHT: f32 = 18.0;
/// Size 20 at 1.25.
const LINE_HEIGHT_AT_20: f32 = 25.0;

/// `settings-fonts`: a size typed into Fonts previews at once, the tab's
/// grid laid out again at its line height with nothing written; cancel
/// puts the config's back; Apply writes `[font]`
/// with the size alone, and the reload keeps it.
#[test]
fn a_font_size_previews_on_the_grid_and_apply_writes_it_alone() {
    let mut w = typed_size();
    let shown = w.shown();
    assert!(shown.starts_with("section=Fonts mode=form ") && shown.contains(" size=\"20\" "), "the dialog: {shown}");
    assert!(shown.contains(" field=\"Size\" ") && shown.contains(" invalid=[] can_apply=true "), "the dialog: {shown}");
    assert_eq!(w.stop().as_deref(), Some("Size"), "focus");
    assert_eq!(w.line_height(), LINE_HEIGHT_AT_20, "previewing size 20");
    assert_eq!(w.config_text(), CONFIG, "previewing changed the config");

    let mut w = typed_size();
    w.action("settings_cancel");
    assert!(w.settings().is_some(), "cancel closed the settings tab");
    assert_eq!(w.line_height(), LINE_HEIGHT, "after cancel");
    assert_eq!(w.config_text(), CONFIG, "cancelling changed the config");

    let mut w = typed_size();
    w.action("settings_confirm");
    assert!(w.settings().is_some(), "apply closed the settings tab");
    assert_eq!(w.line_height(), LINE_HEIGHT_AT_20, "after apply and the reload");
    // The config has no `[font]`: Apply adds it with the size alone,
    // leaving the rest byte for byte.
    let config = w.config_text();
    assert!(
        config.starts_with(CONFIG) && config[CONFIG.len()..].trim() == "[font]\nsize = 20",
        "the config after apply:\n{config}"
    );
}

// ---- an agent profile, the Clipboard section, and a field's input (task
// 7.5, `agent-settings-profile-edit`, `-invalid`, e2e `settings-clipboard`,
// `input-settings-tab`) ----

/// An agent profile's table as a user writes it, comments and all; its
/// agent never runs.
const AGENT_TABLE: &str = r#"# my agent, kept as written
[[profiles]]
name = "Agent" # the menu's name
type = "agent"
command = "agent-acp"
args = ["--acp"] # its ACP mode
env = { AGENT_LOG = "debug" }
"#;

/// `agent-settings-profile-edit`: Edit opens an agent profile with its
/// type, an argument is appended, an option added and Run commands turned
/// off; the save writes those three and leaves the table's other lines and
/// comments byte for byte; saving another profile leaves the agent's table
/// as written, and Move Up puts it above `Shell`, whole.
#[test]
fn an_agent_profile_is_edited_in_the_dialog_and_saved_as_changed_only() {
    let config = format!("{CONFIG}\n{AGENT_TABLE}");
    let mut w = opened(&config);
    w.actions(&["settings_last", "settings_edit"]);
    let shown = w.shown();
    assert!(shown.contains("mode=editor name=\"Agent\"") && shown.contains("kind=agent terminals=on options=[]"), "{shown}");
    assert_eq!(w.config_text(), config, "opening wrote");
    // Name, Remote, Command, Arguments.
    for _ in 0..3 {
        w.action("settings_next_field");
    }
    assert_eq!(w.stop().as_deref(), Some("Arguments"));
    w.send(" --verbose");
    // Directory, Ask for directory, the Environment row's variable, value
    // and Remove, Add variable, Add secret, then the Starting options' Add
    // option.
    for _ in 0..8 {
        w.action("settings_next_field");
    }
    assert_eq!(w.stop().as_deref(), Some("Add option"));
    w.keys("enter");
    assert_eq!(w.stop().as_deref(), Some("option 1 key"), "the new row's key has focus");
    w.send("mode");
    w.action("settings_next_field");
    w.send("plan");
    assert!(w.shown().contains("options=[mode=plan]"), "{}", w.shown());
    // Remove, Add option, then the Run commands switch.
    for _ in 0..3 {
        w.action("settings_next_field");
    }
    assert_eq!(w.stop().as_deref(), Some("Run commands"));
    w.keys("space");
    assert!(w.shown().contains("terminals=off"), "{}", w.shown());
    w.action("settings_confirm");
    let written = w.config_text();
    let want = config
        .replace("args = [\"--acp\"] # its ACP mode", "args = [\"--acp\", \"--verbose\"] # its ACP mode")
        .replace(
            "env = { AGENT_LOG = \"debug\" }\n",
            "env = { AGENT_LOG = \"debug\" }\noptions = { mode = \"plan\" }\nterminals = false\n",
        );
    assert_eq!(written, want, "the saved config");

    let mut w = editing_shell(&format!("{CONFIG}\n{AGENT_TABLE}"));
    w.action("text_input_select_home");
    w.send("Login");
    w.action("settings_confirm");
    let shown = w.shown();
    assert!(shown.starts_with("section=Profiles mode=list selected=\"Login\""), "after the save: {shown}");
    let written = w.config_text();
    assert!(written.contains("name = \"Login\"") && !written.contains("name = \"Shell\""), "Shell wasn't saved:\n{written}");
    assert_eq!(written.matches(AGENT_TABLE).count(), 1, "the agent's table changed:\n{written}");

    let mut w = opened(&format!("{CONFIG}\n{AGENT_TABLE}"));
    w.actions(&["settings_last", "settings_move_up"]);
    let shown = w.shown();
    assert!(shown.starts_with("section=Profiles mode=list selected=\"Agent\""), "after the move: {shown}");
    let written = w.config_text();
    assert_eq!(written.matches(AGENT_TABLE).count(), 1, "the agent's table changed:\n{written}");
    let at = |name: &str| written.find(&format!("name = \"{name}\""));
    assert!(at("Shell").is_some() && at("Agent") < at("Shell"), "Agent isn't above Shell:\n{written}");
}

/// `agent-settings-profile-invalid`: a repeated key and a key without a
/// value are marked on their rows and Save is unavailable. (A profile the
/// config refuses opens marked: `profiles.rs`'s unit tests.)
#[test]
fn option_rows_with_problems_are_marked_and_block_save() {
    let config = format!("{CONFIG}\n{AGENT_TABLE}");
    let mut w = opened(&config);
    w.actions(&["settings_last", "settings_edit"]);
    // To Add option, past Ask for directory and the Environment and Secrets
    // lists (the Environment row's three controls, then each list's Add).
    for _ in 0..11 {
        w.action("settings_next_field");
    }
    for key in ["mode", "mode"] {
        w.keys("enter");
        w.send(key);
        w.action("settings_next_field");
        w.send("plan");
        // The remove button, then Add option again.
        w.action("settings_next_field");
        w.action("settings_next_field");
    }
    let shown = w.shown();
    assert!(shown.contains("options=[mode=plan, mode=plan] share=on invalid=[\"option 2 key\"] can_save=false"), "{shown}");
    w.keys("enter");
    w.send("fast");
    let shown = w.shown();
    assert!(shown.contains("invalid=[\"option 2 key\", \"option 3 value\"] can_save=false"), "{shown}");
    w.action("settings_confirm");
    assert_eq!(w.config_text(), config, "a refused save wrote");
}

// ---- presses by name (`debug-pointer-hook`, task 5.4) ----

/// One wheel over `over`, in a scrolling part of the window, that brings
/// the element recorded as `name` to `over`'s height (as far as the part
/// scrolls), from where the frame drawn now recorded it, in view or not.
fn wheel_to(w: &mut Window, name: &str, over: gpui::Point<gpui::Pixels>) {
    w.record_hits();
    let bounds = w.cx.update(|window, cx| {
        brindle_ui::hit_targets(window, cx).into_iter().find(|record| record.name.as_ref() == name).map(|record| record.bounds)
    });
    let bounds = bounds.unwrap_or_else(|| panic!("{name} isn't recorded: {:?}", w.hit_names()));
    let delta = gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), over.y - bounds.center().y));
    w.cx.simulate_mouse_move(over, None, gpui::Modifiers::none());
    w.cx.simulate_event(gpui::ScrollEvent { position: over, delta, ..Default::default() });
    w.settle();
}

/// An agent profile's controls by presses: on a new profile, a press on
/// the Type select opens its menu (down then enter choose the option
/// after the selected one, `agent`; on a closed select down would open it
/// with the highlight left on `terminal`); `@settings-field:Add option`
/// adds a row with its key focused, `@settings-field:option 1 remove`
/// removes it, and `@settings-field:Run commands` turns the switch off.
/// The editor scrolls: the agent's rows are below its view until a wheel
/// over it scrolls them in (a step presses only what the frame shows, and
/// `@settings-field:Add option` before the wheel misses as `hidden`).
/// Brought to the middle of the view, Add option's note runs past its
/// bottom: the press's focus once scrolled to the whole options row,
/// moving the button from under the pointer, and the release clicked
/// nothing.
#[test]
fn an_agent_profiles_type_options_and_run_commands_by_presses() {
    let mut w = opened(CONFIG);
    // A window short enough that the editor scrolls: the tab's body has the
    // window's height, where the dialog's modal frame once capped it.
    // (The sidebar's header takes 41px more of the height than the old
    // padding did, so the window is that much taller.)
    w.cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(481.)));
    w.settle();
    w.press("settings-field:New");
    assert!(w.shown().contains("mode=editor") && w.shown().contains("kind=terminal"), "{}", w.shown());
    w.press("settings-field:Type");
    assert_eq!(w.stop().as_deref(), Some("Type"));
    w.keys("down enter");
    let shown = w.shown();
    assert!(shown.contains("kind=agent terminals=on options=[]"), "after the Type select's menu: {shown}");

    assert_eq!(w.hit("settings-field:Add option"), Err(crate::pointer_hook::Miss::Hidden), "in view before the wheel");
    // A point in the editor's scrolling part, which a wheel there scrolls.
    let over = w.hit_or_panic("settings-field:Directory");
    wheel_to(&mut w, "settings-field:Add option", over);
    w.press("settings-field:Add option");
    assert_eq!(w.stop().as_deref(), Some("option 1 key"), "the new row's key has focus: {}", w.shown());
    w.send("mode");
    assert!(w.shown().contains("options=[mode=]"), "{}", w.shown());
    wheel_to(&mut w, "settings-field:option 1 remove", over);
    w.press("settings-field:option 1 remove");
    assert!(w.shown().contains("options=[]"), "the row is left: {}", w.shown());

    wheel_to(&mut w, "settings-field:Run commands", over);
    w.press("settings-field:Run commands");
    assert!(w.shown().contains("terminals=off"), "the switch: {}", w.shown());
    w.press("settings-field:Run commands");
    assert!(w.shown().contains("terminals=on"), "the switch again: {}", w.shown());
    assert_eq!(w.config_text(), CONFIG, "the presses wrote");
}

/// `agents-shared-process` 5.3: the agent editor's "Share agent process"
/// switch, beside "Run commands", toggles by a press and by space; a save
/// writes `share_process = false`, and turning it back on and saving
/// removes the key. A terminal profile's editor shows no such switch.
#[test]
fn the_share_agent_process_switch_toggles_and_saves() {
    let config = format!("{CONFIG}\n{AGENT_TABLE}");
    let mut w = opened(&config);
    w.actions(&["settings_last", "settings_edit"]);
    assert!(w.shown().contains("options=[] share=on"), "{}", w.shown());
    let over = w.hit_or_panic("settings-field:Directory");
    wheel_to(&mut w, "settings-field:Share agent process", over);
    w.press("settings-field:Share agent process");
    assert_eq!(w.stop().as_deref(), Some("Share agent process"));
    assert!(w.shown().contains("share=off"), "the press: {}", w.shown());
    w.keys("space");
    assert!(w.shown().contains("share=on"), "space: {}", w.shown());
    w.keys("space");
    w.action("settings_confirm");
    let written = w.config_text();
    let want = config.replace("env = { AGENT_LOG = \"debug\" }\n", "env = { AGENT_LOG = \"debug\" }\nshare_process = false\n");
    assert_eq!(written, want, "the saved config");

    w.action("settings_edit");
    assert!(w.shown().contains("share=off"), "reopened: {}", w.shown());
    // The same point of the editor's scrolling part as before.
    wheel_to(&mut w, "settings-field:Share agent process", over);
    w.press("settings-field:Share agent process");
    w.action("settings_confirm");
    assert_eq!(w.config_text(), config, "turned back on, the key goes");

    let mut w = editing_shell(&config);
    assert!(w.shown().contains("kind=terminal") && w.shown().contains("share=-"), "{}", w.shown());
    assert_eq!(w.hit("settings-field:Share agent process"), Err(crate::pointer_hook::Miss::Absent), "no switch for a terminal profile");
}

/// `agents-mcp-server` 5.2: the agent editor's "Brindle tools" switch is on
/// when the profile has no key, toggles by a press and by space, and a save
/// writes `brindle_tools = false`; turning it back on and saving removes the
/// key. A terminal profile's editor shows no such switch.
#[test]
fn the_brindle_tools_switch_toggles_and_saves() {
    let config = format!("{CONFIG}\n{AGENT_TABLE}");
    let mut w = opened(&config);
    w.actions(&["settings_last", "settings_edit"]);
    assert!(w.shown().contains(" tools=on"), "on by default: {}", w.shown());
    let over = w.hit_or_panic("settings-field:Directory");
    wheel_to(&mut w, "settings-field:Brindle tools", over);
    w.press("settings-field:Brindle tools");
    assert_eq!(w.stop().as_deref(), Some("Brindle tools"));
    assert!(w.shown().contains(" tools=off"), "the press: {}", w.shown());
    w.keys("space");
    assert!(w.shown().contains(" tools=on"), "space: {}", w.shown());
    w.keys("space");
    w.action("settings_confirm");
    let want = config.replace("env = { AGENT_LOG = \"debug\" }\n", "env = { AGENT_LOG = \"debug\" }\nbrindle_tools = false\n");
    assert_eq!(w.config_text(), want, "the saved config");

    w.action("settings_edit");
    assert!(w.shown().contains(" tools=off"), "reopened: {}", w.shown());
    wheel_to(&mut w, "settings-field:Brindle tools", over);
    w.press("settings-field:Brindle tools");
    w.action("settings_confirm");
    assert_eq!(w.config_text(), config, "turned back on, the key goes");

    let mut w = editing_shell(&config);
    assert!(w.shown().contains("kind=terminal") && w.shown().contains(" tools=-"), "{}", w.shown());
    assert_eq!(w.hit("settings-field:Brindle tools"), Err(crate::pointer_hook::Miss::Absent), "no switch for a terminal profile");
}

/// `profiles-ask-directory` 4.3: the editor's "Ask for directory" select
/// is the stop after Directory, read as a combo box of that name;
/// choosing `always` from its menu and saving writes `ask_cwd = true`,
/// and `default` from it removes the key. What its description says per
/// type is the model's (`ask_for_directory_writes_ask_cwd_or_removes_it`).
#[test]
fn ask_for_directory_is_chosen_from_its_menu_and_saved() {
    let config = format!("{CONFIG}\n{AGENT_TABLE}");
    let mut w = editing_shell(&config);
    w.tree().find(brindle_ui::a11y::Role::ComboBox, "Ask for directory");
    assert!(w.shown().contains(" ask=default billing="), "{}", w.shown());
    // Name, Remote, Command, Arguments, Directory, then Ask for directory.
    for _ in 0..5 {
        w.action("settings_next_field");
    }
    assert_eq!(w.stop().as_deref(), Some("Ask for directory"));
    let over = w.hit_or_panic("settings-field:Directory");
    wheel_to(&mut w, "settings-field:Ask for directory", over);
    w.press("settings-field:Ask for directory");
    w.keys("down enter");
    assert!(w.shown().contains(" ask=always billing="), "after the menu: {}", w.shown());
    w.action("settings_confirm");
    let want = config.replace("name = \"Shell\"\n", "name = \"Shell\"\nask_cwd = true\n");
    assert_eq!(w.config_text(), want, "the saved config");

    w.action("settings_edit");
    assert!(w.shown().contains(" ask=always billing="), "reopened: {}", w.shown());
    let over = w.hit_or_panic("settings-field:Directory");
    wheel_to(&mut w, "settings-field:Ask for directory", over);
    w.press("settings-field:Ask for directory");
    w.keys("up enter");
    w.action("settings_confirm");
    assert_eq!(w.config_text(), config, "back to default, the key goes");
}

/// `agents-billing-plan` 5.1: an agent profile's editor has a "Billing"
/// select, a combo box of that name after "Share agent process", showing
/// Automatic; choosing "API, billed per use" from its menu and saving
/// writes `billing = "api"` and nothing else of the table, choosing
/// "Automatic" removes the key (the table is as it was, byte for byte),
/// and a terminal profile's editor has no such choice.
#[test]
fn billing_is_chosen_from_its_menu_and_saved() {
    let config = format!("{CONFIG}\n{AGENT_TABLE}");
    let mut w = opened(&config);
    w.actions(&["settings_last", "settings_edit"]);
    w.tree().find(brindle_ui::a11y::Role::ComboBox, "Billing");
    assert!(w.shown().ends_with(" billing=auto tools=on"), "{}", w.shown());
    let over = w.hit_or_panic("settings-field:Directory");
    wheel_to(&mut w, "settings-field:Billing", over);
    w.press("settings-field:Billing");
    assert_eq!(w.stop().as_deref(), Some("Billing"));
    // Automatic, Subscription, then API.
    w.keys("down down enter");
    assert!(w.shown().ends_with(" billing=api tools=on"), "after the menu: {}", w.shown());
    w.action("settings_confirm");
    let written = w.config_text();
    let want = config.replace("env = { AGENT_LOG = \"debug\" }\n", "env = { AGENT_LOG = \"debug\" }\nbilling = \"api\"\n");
    assert_eq!(written, want, "the saved config");

    w.action("settings_edit");
    assert!(w.shown().ends_with(" billing=api tools=on"), "reopened: {}", w.shown());
    wheel_to(&mut w, "settings-field:Billing", over);
    w.press("settings-field:Billing");
    w.keys("up up enter");
    assert!(w.shown().ends_with(" billing=auto tools=on"), "{}", w.shown());
    w.action("settings_confirm");
    assert_eq!(w.config_text(), config, "automatic again, the key goes");

    let mut w = editing_shell(&config);
    assert!(w.shown().contains("kind=terminal") && w.shown().ends_with(" billing=- tools=-"), "{}", w.shown());
    assert_eq!(w.hit("settings-field:Billing"), Err(crate::pointer_hook::Miss::Absent), "no choice for a terminal profile");
}

/// `--double-click @settings-row:Agent`: a double click on an agent
/// profile's row opens its editor, with its type.
#[test]
fn a_double_click_on_an_agent_profiles_row_opens_its_editor() {
    let config = format!("{CONFIG}\n{AGENT_TABLE}");
    let mut w = opened(&config);
    w.double_click("settings-row:Agent");
    let shown = w.shown();
    assert!(shown.contains("mode=editor name=\"Agent\"") && shown.contains("kind=agent"), "after the double click: {shown}");
}

/// A comment of the user's in the config, which writes from the dialog
/// keep.
const COMMENT: &str = "# my clipboard settings\n";

/// `settings-clipboard`: the Clipboard section shows the config's values,
/// focus on its first switch; space flips the focused switch and tab goes
/// on to the next, writing nothing, and escape drops them and keeps the
/// settings tab; tab, space, and enter turn on Right-click pastes and apply it,
/// writing `right_click = "paste"` alone and keeping the comment, and after
/// the reload (and closing the settings tab) a right-click on the tab
/// pastes the clipboard.
#[test]
fn the_clipboard_section_writes_right_click_paste_and_the_tab_then_pastes() {
    let original = format!("{COMMENT}{CONFIG}");
    let open_section = || {
        let mut w = opened(&original);
        w.actions(&["settings_section_last", "settings_section_prev"]);
        w
    };
    let mut w = open_section();
    let shown = w.shown();
    assert!(
        shown.starts_with("section=Clipboard mode=form copy_on_select=false right_click=none field=\"Copy on select\""),
        "on the Clipboard section: {shown}"
    );
    assert_eq!(w.stop().as_deref(), Some("Copy on select"), "focus");
    w.keys("space tab space");
    let shown = w.shown();
    assert!(
        shown.contains("copy_on_select=true right_click=paste field=\"Right-click pastes\" can_apply=true"),
        "with both switches on: {shown}"
    );
    assert_eq!(w.config_text(), original, "turning the switches on changed the config");
    w.keys("escape");
    assert!(w.settings().is_some(), "escape closed the settings tab");
    assert_eq!(w.config_text(), original, "escape changed the config");

    let mut w = open_section();
    copy(&mut w, CLIP);
    w.keys("tab space enter");
    assert!(w.settings().is_some(), "apply closed the settings tab");
    w.close_settings();
    assert_closed(&mut w, "after closing the tab");
    let want = original.replacen("theme = \"e2e\"\n", "theme = \"e2e\"\nright_click = \"paste\"\n", 1);
    assert_eq!(w.config_text(), want, "the config after apply");
    right_click(&mut w);
    assert_eq!(String::from_utf8_lossy(&w.written()), CLIP, "what the right-click wrote");
    assert_eq!(w.feedback(), Some(FeedbackKind::Pasted));
}

/// `input-settings-tab`: in a new theme's editor, the next field,
/// Foreground, takes focus, and typed text goes into its input at the end
/// of the colour it holds, which is then invalid.
#[test]
fn text_typed_in_a_theme_editor_goes_into_the_focused_field() {
    let mut w = on_theme();
    w.actions(&["settings_new", "settings_next_field"]);
    w.send("zz");
    let shown = w.shown();
    assert!(shown.contains("mode=editor") && shown.contains("field=\"Foreground\""), "the dialog: {shown}");
    assert!(shown.contains("invalid=[\"Foreground\"]"), "the edited field isn't invalid: {shown}");
    assert_eq!(w.input().as_deref(), Some("text=\"#c0c0c0zz\" cursor=9 selection=9..9"), "the focused input");
    assert_eq!(w.written(), b"", "typed into the terminal");
}

// ---- the dialog's accessibility tree (`ui-accessibility`, task 3.7) ----

/// `Choosing a section`: the settings tab's panel is named `Settings`; its
/// sections are the buttons of a list, each at its place of the seven, the
/// shown one selected, and the content is the main region named by the
/// section; the sidebar trigger is a button named `Toggle Sidebar`.
/// Choosing Fonts selects its button and renames the region.
#[test]
fn choosing_a_section_selects_its_button_and_names_the_main_region() {
    use brindle_ui::a11y::Role;
    let mut w = opened(CONFIG);
    let tree = w.tree();
    let dialog = tree.find(Role::TabPanel, "Settings");
    let nodes = tree.descendants_of(dialog);
    let list = nodes.iter().find(|node| node.is(Role::List)).expect("the section list");
    let buttons: Vec<&str> = tree
        .descendants_of(list)
        .into_iter()
        .filter(|node| node.is(Role::Button))
        .map(|node| node.name())
        .collect();
    assert_eq!(buttons, ["Profiles", "Remotes", "Secrets", "Theme", "Fonts", "Clipboard", "Usage"]);
    let places: Vec<Option<(u64, u64)>> =
        tree.descendants_of(list).into_iter().filter(|node| node.is(Role::ListItem)).map(|node| node.set()).collect();
    assert_eq!(places, (1..=7).map(|place| Some((place, 7))).collect::<Vec<_>>());
    assert_eq!(tree.find(Role::Button, "Profiles").selected, Some(true));
    assert_eq!(tree.find(Role::Button, "Remotes").selected, None, "only the shown section reads selected");
    tree.find(Role::Main, "Profiles");
    tree.find(Role::Button, "Toggle Sidebar");

    w.actions(&["settings_section_next", "settings_section_next", "settings_section_next", "settings_section_next"]);
    assert_eq!(w.section(), "Fonts");
    let tree = crate::test_support::a11y::A11yTree::read(w.cx);
    assert_eq!(tree.find(Role::Button, "Fonts").selected, Some(true));
    assert_eq!(tree.find(Role::Button, "Profiles").selected, None);
    tree.find(Role::Main, "Fonts");

    // Moving through the sections: focus on the second button reads as the
    // second of seven, not selected.
    let mut w = opened(CONFIG);
    tab_to(&mut w, "section Remotes");
    let tree = w.tree();
    let focused = tree.focused().unwrap_or_else(|| panic!("a focused node: {}", tree.outline()));
    assert!(focused.is(Role::Button) && focused.name() == "Remotes" && focused.selected.is_none(), "{}", tree.outline());
}

/// `A field named by its label`: with focus on the Clipboard section's
/// `Copy on select` switch, the focused node is that switch, reading its
/// value; the other switch's note is its description.
#[test]
fn the_copy_on_select_switch_is_named_and_reads_its_value() {
    use brindle_ui::a11y::Role;
    let mut w = opened(CONFIG);
    w.actions(&["settings_section_last", "settings_section_prev"]);
    assert_eq!(w.stop().as_deref(), Some("Copy on select"), "focus on Clipboard");
    let tree = w.tree();
    let focused = tree.focused().unwrap_or_else(|| panic!("a focused node: {}", tree.outline()));
    assert!(focused.is(Role::Switch), "{}", tree.outline());
    assert_eq!((focused.name(), focused.checked()), ("Copy on select", Some(false)));
    let right_click = tree.with_role(Role::Switch).into_iter().find(|node| node.name() != "Copy on select").expect("the other switch");
    assert!(right_click.description.as_deref().is_some_and(|note| note.starts_with("Clears any selection")), "{right_click:?}");
}

// ---- the Usage section on a real core (`agents-usage-ledger`, task 6.3) ----

mod usage {
    use std::sync::mpsc;

    use super::*;
    use crate::config::RemoteTarget;
    use brindle_remote_protocol::client as wire;

    use crate::server::SessionSink;
    use crate::server::client::fake_core::FakeCore;
    use crate::server::client::real_core::{HEARD_LIMIT, OFFER, RealCore};
    use crate::server::hosts::{Hosts, LinkState};
    use crate::test_support::wait::until;

    /// An agent session's sink that says when it runs.
    struct Running(mpsc::Sender<()>);

    impl SessionSink for Running {
        fn output(&mut self, _: &[u8]) {}
        fn note(&mut self, _: &str) {}
        fn replay(&mut self, _: bool) {}
        fn exited(&mut self, _: Option<i32>) {}
        fn lost(&mut self, _: &str) {}
        fn failed(&mut self, error: &anyhow::Error) {
            panic!("the agent session failed: {error:#}");
        }
        fn broken(&mut self, _: &str) {}
        fn running(&mut self) {
            self.0.send(()).ok();
        }
    }

    /// A remote endpoint no test reaches.
    fn offline_host() -> Host {
        Host::named(
            "e2e-nonexistent",
            RemoteTarget::Ssh {
                host: "e2e-nonexistent.invalid".into(),
                user: None,
                port: None,
                identity_file: None,
                ssh_args: Vec::new(),
            },
        )
    }

    /// A real core whose ledger holds one turn the fake agent answered
    /// with its usage (1,200 input and 80 output tokens on model `m1`,
    /// under profile `Fake`), and a window on that core as this machine's
    /// server, under [`CONFIG`] (whose only profile is `Shell`).
    fn after_a_turn(tag: &str) -> Option<(RealCore, Window)> {
        after_a_turn_under(tag, |_| CONFIG.to_string())
    }

    /// As [`after_a_turn`], the window under the config `config` writes,
    /// given the core (whose work directory it may name).
    fn after_a_turn_under(tag: &str, config: impl FnOnce(&RealCore) -> String) -> Option<(RealCore, Window)> {
        let core = RealCore::new(tag)?;
        let lines = [
            "expect initialize",
            r#"respond {"protocolVersion":1,"agentInfo":{"name":"fake","version":"1.0"}}"#,
            "expect session/new",
            r#"respond {"sessionId":"s1"}"#,
            "expect session/prompt",
            r#"respond {"stopReason":"end_turn","usage":{"inputTokens":1200,"outputTokens":80},"_meta":{"quota":{"model_usage":[{"model":"m1","token_count":{"inputTokens":1200,"outputTokens":80}}]}}}"#,
        ];
        let script = core.agent_script(&lines.map(String::from));
        let connection = core.connect(&format!("usage-{tag}-{}", std::process::id()), OFFER);
        let (tx, running) = mpsc::channel();
        let session = core.spawn_agent(&connection, &script, Box::new(Running(tx)));
        until("the agent session running", HEARD_LIMIT, || running.try_recv().ok());
        session.prompt("hi").expect("the session runs");
        until("the ledger holds the turn", HEARD_LIMIT, || {
            connection.usage_within(None, Some(HEARD_LIMIT)).ok().filter(|ledger| !ledger.rows.is_empty())
        });
        let launch = Launch::Attach { session: 1, target: Box::new(Err("first".into())) };
        let w = Window::launched_on(&config(&core), launch, Starts::Server, core.local_server());
        Some((core, w))
    }

    /// OpenSpec change `agents-usage-antigravity`, task 5.2, the spec's "A
    /// failed read": the config's Antigravity profile runs a fake `agy`
    /// (a shell script, so a Linux case) that fails offline. Opening
    /// "Usage" names the profile in its `QUOTA_READ`, the core runs the
    /// fake, and the section shows the failure as an Alert in the
    /// profile's group, with Antigravity's own words and no read.
    #[cfg(unix)]
    #[test]
    fn the_usage_section_shows_a_failed_antigravity_read() {
        use std::os::unix::fs::PermissionsExt as _;

        use crate::settings_dialog::LimitsRead;
        use brindle_ui::a11y::Role;
        let Some((mut core, mut w)) = after_a_turn_under("usage-agy", |core| {
            let bin = core.work().join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            let agy = bin.join("agy");
            let script = "#!/bin/sh\necho 'Error: retrieving quota summary: offline' >&2\nexit 1\n";
            std::fs::write(&agy, script).unwrap();
            std::fs::set_permissions(&agy, std::fs::Permissions::from_mode(0o755)).unwrap();
            format!(
                "{CONFIG}\n[[profiles]]\nname = \"Antigravity\"\ntype = \"agent\"\ncommand = {:?}\nenv = {{ PATH = {:?} }}\n",
                agy.display().to_string(),
                format!("{}:/usr/bin:/bin", bin.display()),
            )
        }) else {
            return;
        };
        w.actions(&["open_settings", "settings_section_last"]);
        let limits = w.ws.read_with(w.cx, |ws, cx| ws.settings_view().expect("the settings tab is open").read(cx).usage_limits());
        let failed = limits.iter().find(|shown| shown.profile == "Antigravity");
        let Some(failed) = failed else { panic!("the profile's failure: {limits:?}\n{}", core.logs()) };
        assert_eq!(failed.read, LimitsRead::NoRead);
        assert_eq!(failed.failed.as_ref().map(|failed| failed.reason.as_str()), Some("retrieving quota summary: offline"));
        w.tree().find(Role::Alert, "Couldn't read Antigravity · agy's limits");
        drop(w);
        core.stop();
    }

    /// The spec's "No zone open": with no Antigravity zone open, the config's
    /// Antigravity profile runs a fake `agy` printing the captured `agy
    /// usage --json`; opening "Usage" shows its groups as the profile's
    /// pools, with no failure.
    #[cfg(unix)]
    #[test]
    fn the_usage_section_shows_antigravitys_groups_with_no_zone_open() {
        use std::os::unix::fs::PermissionsExt as _;

        use crate::settings_dialog::LimitsRead;
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("remote-agent/src/usage/agy/fixtures/usage-json.stdout.txt");
        let Some((mut core, mut w)) = after_a_turn_under("usage-agy-read", |core| {
            let bin = core.work().join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            let agy = bin.join("agy");
            std::fs::write(&agy, format!("#!/bin/sh\n/bin/cat '{}'\n", fixture.display())).unwrap();
            std::fs::set_permissions(&agy, std::fs::Permissions::from_mode(0o755)).unwrap();
            format!(
                "{CONFIG}\n[[profiles]]\nname = \"Antigravity\"\ntype = \"agent\"\ncommand = {:?}\nenv = {{ PATH = {:?} }}\n",
                agy.display().to_string(),
                format!("{}:/usr/bin:/bin", bin.display()),
            )
        }) else {
            return;
        };
        w.actions(&["open_settings", "settings_section_last"]);
        let limits = w.ws.read_with(w.cx, |ws, cx| ws.settings_view().expect("the settings tab is open").read(cx).usage_limits());
        let read = limits.iter().find(|shown| shown.profile == "Antigravity");
        let Some(read) = read else { panic!("the profile's read: {limits:?}\n{}", core.logs()) };
        let LimitsRead::Pools { pools } = &read.read else { panic!("not its pools: {read:?}") };
        let names: Vec<&str> = pools.iter().map(|pool| pool.pool.name.as_str()).collect();
        assert_eq!(names, ["Gemini Models", "Claude and GPT models"], "{read:?}");
        assert_eq!(read.failed, None);
        drop(w);
        core.stop();
    }

    /// Plays the fake agent through one turn of ACP session `session` for
    /// `profile`: it says how it is logged in (`status`, a notification's
    /// `params`, with `method` `_auth/status_update`) after its greeting,
    /// names the conversation `title`, and costs `amount` USD. The ledger
    /// tells conversations apart by agent name and session id, so each has
    /// its own. Gives the session, once the ledger holds the turn's cost.
    fn billed_turn(
        core: &RealCore,
        connection: &std::sync::Arc<crate::server::client::Connection>,
        profile: &str,
        session: &str,
        status: serde_json::Value,
        title: &str,
        amount: f64,
    ) -> crate::server::client::Session {
        let notify = |method: &str, params: serde_json::Value| {
            format!("send {}", serde_json::json!({"jsonrpc": "2.0", "method": method, "params": params}))
        };
        let update = |update: serde_json::Value| notify("session/update", serde_json::json!({"sessionId": session, "update": update}));
        let lines = [
            "expect initialize".to_string(),
            r#"respond {"protocolVersion":1,"agentInfo":{"name":"fake","version":"1.0"}}"#.to_string(),
            notify("_auth/status_update", serde_json::json!({"authStatus": status})),
            "expect session/new".to_string(),
            format!(r#"respond {{"sessionId":"{session}"}}"#),
            "expect session/prompt".to_string(),
            update(serde_json::json!({"sessionUpdate": "session_info_update", "title": title})),
            update(serde_json::json!({"sessionUpdate": "usage_update", "used": 1000, "size": 200_000, "cost": {"amount": amount, "currency": "USD"}})),
            r#"respond {"stopReason":"end_turn"}"#.to_string(),
        ];
        let script = core.agent_script(&lines);
        let request = crate::agent::spawn::AgentSpawnRequest { profile: profile.into(), ..core.agent_request(&script) };
        let (tx, running) = mpsc::channel();
        let session = core.spawn_agent_with(connection, request, Box::new(Running(tx)));
        until("the agent session running", HEARD_LIMIT, || running.try_recv().ok());
        session.prompt("hi").expect("the session runs");
        until("the ledger holds the turn's cost", HEARD_LIMIT, || {
            let ledger = connection.usage_within(None, Some(HEARD_LIMIT)).ok()?;
            ledger.rows.iter().any(|row| row.profile.as_deref() == Some(profile) && row.figures.turns.is_some()).then_some(())
        });
        session
    }

    /// `agents-billing-plan` 5.2, the settings-dialog delta's "Both
    /// kinds", "A conversation's row", "Reported" and "Set by the
    /// profile", the profile editor's "Billing" apart: two Claude profiles
    /// under a real core, one whose agent says it is on an API key (0.42
    /// USD) and one on a subscription (1.10 USD), a third that sets
    /// `billing` and runs nothing. The default period, "7 days", shows 0.42 USD billed on the
    /// first's row, 1.10 USD of list price on the second's and each kind
    /// summed alone, never 1.52 USD; the conversations are listed under
    /// them with their totals; each profile's plan shows with its limits
    /// entry, the third's as its setting; "Last month" holds none of it
    /// (the turns are today's).
    #[test]
    fn the_usage_section_keeps_billed_cost_apart_from_list_price_and_lists_conversations() {
        use crate::settings_dialog::{ConversationList, LimitsRead};
        let Some(mut core) = RealCore::new("usage-billing") else { return };
        let connection = core.connect(&format!("usage-billing-{}", std::process::id()), OFFER);
        let _api = billed_turn(
            &core,
            &connection,
            "Claude API",
            "s-api",
            serde_json::json!({"kind": "api_key", "label": "Anthropic API key"}),
            "Fix the parser",
            0.42,
        );
        let _max = billed_turn(
            &core,
            &connection,
            "Claude",
            "s-max",
            serde_json::json!({"kind": "account", "label": "Claude Max", "account": {"plan": "max"}}),
            "Write the docs",
            1.10,
        );
        let config = format!(
            "{CONFIG}\n[[profiles]]\nname = \"Claude API\"\ntype = \"agent\"\ncommand = \"claude\"\n\n\
             [[profiles]]\nname = \"Claude\"\ntype = \"agent\"\ncommand = \"claude\"\n\n\
             [[profiles]]\nname = \"Copilot\"\ntype = \"agent\"\ncommand = \"copilot\"\nbilling = \"subscription\"\n"
        );
        let launch = Launch::Attach { session: 1, target: Box::new(Err("first".into())) };
        let mut w = Window::launched_on(&config, launch, Starts::Server, core.local_server());
        w.action("open_settings");
        tab_to(&mut w, "section Usage");
        w.keys("enter");
        let shown = w.shown();
        assert!(shown.starts_with("section=Usage mode=form period=\"7 days\" hosts=[\"this machine=answered\"]"), "{shown}\n{}", core.logs());
        let row = |profile: &str| {
            let rows = shown.split("rows=[").nth(1).and_then(|rest| rest.split("] sum=").next()).unwrap_or_default();
            rows.split("\", \"").find(|row| row.trim_start_matches('"').starts_with(&format!("this machine {profile} fake "))).map(str::to_owned)
        };
        let (api, max) = (row("Claude API"), row("Claude"));
        assert!(api.as_deref().is_some_and(|row| row.contains("billed=$0.42") && !row.contains("list_price")), "{shown}");
        assert!(max.as_deref().is_some_and(|row| row.contains("list_price=$1.10") && !row.contains("billed")), "{shown}");
        let sum = shown.split("sum=[").nth(1).and_then(|rest| rest.split("] covered").next()).unwrap_or_default();
        assert!(sum.contains("billed=$0.42") && sum.contains("list_price=$1.10"), "each kind summed alone: {sum}");
        assert!(!shown.contains("$1.52"), "never the two together: {shown}");

        // The conversations, under the totals, with their whole totals.
        let model = w.ws.read_with(w.cx, |ws, cx| ws.settings_view().expect("the settings tab is open").read(cx).usage_model().clone());
        let lists = model.conversations(&["Claude API".into(), "Claude".into(), "Copilot".into()]);
        let (0, ConversationList::Listed { rows, more }) = &lists[0] else { panic!("{lists:?}") };
        assert_eq!(*more, 0);
        let titled = |title: &str| rows.iter().find(|row| row.title == title).unwrap_or_else(|| panic!("{title}: {rows:?}"));
        assert_eq!((titled("Fix the parser").profile.as_str(), titled("Fix the parser").figures.billed.as_str()), ("Claude API", "$0.42"));
        assert_eq!((titled("Write the docs").profile.as_str(), titled("Write the docs").figures.list_price.as_str()), ("Claude", "$1.10"));
        assert!(shown.contains("conversations=[\"this machine Fix the parser / Claude API / "), "{shown}");

        // Each profile's plan beside its limits, or alone; the setting's.
        let limits = w.ws.read_with(w.cx, |ws, cx| ws.settings_view().expect("the settings tab is open").read(cx).usage_limits());
        let plan = |profile: &str| limits.iter().find(|shown| shown.profile == profile).and_then(|shown| shown.plan.clone());
        assert_eq!(plan("Claude API").as_deref(), Some("Anthropic API key"), "{limits:?}");
        assert_eq!(plan("Claude").as_deref(), Some("Claude Max"), "{limits:?}");
        assert_eq!(plan("Copilot").as_deref(), Some("Subscription (set in the profile)"), "{limits:?}");
        assert!(limits.iter().all(|shown| shown.read == LimitsRead::NoRead), "no limits were reported: {limits:?}");

        // Last month holds none of it: the turns are today's.
        w.keys("tab tab");
        assert_eq!(w.stop().as_deref(), Some("Period"));
        // The first key opens the menu on "7 days", the second moves up.
        w.keys("up up enter");
        let shown = w.shown();
        assert!(shown.starts_with("section=Usage mode=form period=\"Last month\" hosts=[\"this machine=answered\"]"), "{shown}");
        assert!(shown.contains("rows=[] sum=[]"), "last month holds nothing: {shown}");
        assert!(shown.contains("conversations=[]"), "no conversations: {shown}");
        drop(w);
        core.stop();
    }

    /// A window on a stand-in core of this machine whose ledger answers
    /// with `ledger`, on the Usage section.
    fn on_a_ledger(tag: &str, ledger: impl Fn(&wire::Usage) -> wire::UsageLedger + Send + 'static) -> (FakeCore, Window) {
        let core = FakeCore::keeping(tag, ledger);
        let launch = Launch::Attach { session: 1, target: Box::new(Err("first".into())) };
        let mut w = Window::launched_on(CONFIG, launch, Starts::Server, core.local_server());
        w.action("open_settings");
        tab_to(&mut w, "section Usage");
        w.keys("enter");
        (core, w)
    }

    /// `agents-billing-plan`, decision 8: what an older core's answer draws.
    /// It lists no conversations, whatever the period, and for "Last month"
    /// it counted to today, so its totals are left out: the host says so,
    /// has no conversations card, and the sum covers no host and has no
    /// table.
    #[test]
    fn an_older_core_says_it_cant_total_last_month_and_the_sum_leaves_it_out() {
        use brindle_ui::a11y::Role;
        let (_core, mut w) = on_a_ledger("usage-older", |_| wire::UsageLedger {
            rows: vec![wire::UsageRow {
                profile: Some("Shell".into()),
                agent: "fake".into(),
                model: Some("m1".into()),
                figures: wire::UsageFigures { input: Some(1200), cost: [("USD".into(), 420_000_000)].into(), ..Default::default() },
                ..Default::default()
            }],
            conversations: 1,
            ..Default::default()
        });
        let covers = |w: &mut Window| {
            w.ws.read_with(w.cx, |ws, cx| ws.settings_view().expect("the settings tab is open").read(cx).usage_model().sum().covers())
        };
        let tree = w.tree();
        tree.find(Role::Table, "Usage by profile, agent and model");
        // Drawn `1.2k`, and read in full.
        tree.find(Role::Cell, "1,200");
        tree.find(Role::Alert, "Can't list its conversations");
        assert!(tree.try_find(Role::Alert, "Can't total a calendar month").is_none(), "{}", tree.outline());
        tree.find(Role::Table, "All hosts");
        assert_eq!(covers(&mut w), "The sum of 1 of the 1 host listed.");

        w.keys("tab tab");
        assert_eq!(w.stop().as_deref(), Some("Period"));
        // The first key opens the menu on "7 days", the second moves up.
        w.keys("up up enter");
        assert!(w.shown().contains("period=\"Last month\" hosts=[\"this machine=answered\"]"), "{}", w.shown());
        let tree = w.tree();
        tree.find(Role::Alert, "Can't total a calendar month");
        assert!(tree.try_find(Role::Alert, "Can't list its conversations").is_none(), "{}", tree.outline());
        assert!(tree.with_role(Role::Table).is_empty(), "no totals drawn as last month's: {}", tree.outline());
        assert_eq!(covers(&mut w), "The sum of 0 of the 1 host listed.");
    }

    /// How a profile is paid for shows in an item of its own when its limits
    /// report draws none to hold it (a quota with no pool); without a plan,
    /// such a report draws nothing. A period with no use has no sum table.
    #[test]
    fn a_plan_shows_beside_a_limits_report_with_nothing_in_it() {
        use crate::settings_dialog::LimitsRead;
        for plan in [Some("Claude Max"), None] {
            let (_core, mut w) = on_a_ledger("usage-plan-alone", move |_| wire::UsageLedger {
                limits: vec![wire::UsageLimits {
                    profile: Some("Shell".into()),
                    agent: "claude".into(),
                    source: "quota".into(),
                    reported_at: 1_797_120_000,
                    value: serde_json::json!({"source": "acp", "observed_at": 1_797_120_000, "pools": []}),
                    failed: None,
                }],
                plans: Vec::from_iter(plan.map(|label| wire::UsagePlan {
                    profile: Some("Shell".into()),
                    agent: "claude".into(),
                    billing: wire::UsageBilling::Subscription,
                    label: Some(label.into()),
                    plan: None,
                    reported_at: 1_797_120_000,
                })),
                listed: Some(Vec::new()),
                ..Default::default()
            });
            let limits = w.ws.read_with(w.cx, |ws, cx| ws.settings_view().expect("the settings tab is open").read(cx).usage_limits());
            assert_eq!(limits.len(), 1, "{limits:?}");
            assert_eq!((&limits[0].read, limits[0].plan.as_deref()), (&LimitsRead::Pools { pools: Vec::new() }, plan));
            assert_eq!(w.cx.debug_bounds("item-title").is_some(), plan.is_some(), "the item drawn for {plan:?}");
            let tree = w.tree();
            assert!(tree.with_role(brindle_ui::a11y::Role::Table).is_empty(), "no totals, no conversations, no sum: {}", tree.outline());
        }
    }

    /// The Usage section's host counts: how many it lists now.
    fn hosts_listed(w: &mut Window) -> usize {
        w.ws.read_with(w.cx, |ws, cx| ws.settings_view().expect("the settings tab is open").read(cx).usage_hosts_listed())
    }

    const TOTALS: &str = "rows=[\"this machine Fake (no current profile) fake m1 input=1,200 output=80 turns=1\"] \
                          sum=[input=1,200 output=80 turns=1]";

    /// The spec's "End reaches Usage" and "Usage section totals": enter on
    /// the last section's button shows Usage, focus staying on the button;
    /// the section asks this machine's core, which answers with the fake
    /// agent's turn under `Fake`, marked as no current profile, and the sum
    /// covers it; choosing "30 days" asks again and shows the same turn.
    #[test]
    fn the_usage_section_shows_this_machines_totals_and_asks_again_for_a_period() {
        let Some((mut core, mut w)) = after_a_turn("usage-view") else { return };
        w.action("open_settings");
        tab_to(&mut w, "section Usage");
        w.keys("enter");
        assert_eq!(w.stop().as_deref(), Some("section Usage"), "focus after enter");
        let shown = w.shown();
        assert!(shown.starts_with("section=Usage mode=form period=\"7 days\" hosts=[\"this machine=answered\"]"), "{shown}");
        assert!(shown.contains(&format!("{TOTALS} covered=1/1")), "the totals: {shown}\n{}", core.logs());

        w.keys("tab tab");
        assert_eq!(w.stop().as_deref(), Some("Period"), "tab past the trigger into the section");
        w.keys("down down enter");
        let shown = w.shown();
        assert!(shown.starts_with("section=Usage mode=form period=\"30 days\" hosts=[\"this machine=answered\"]"), "{shown}");
        assert!(shown.contains(TOTALS), "the totals over 30 days: {shown}");
        drop(w);
        core.stop();
    }

    /// The spec's "An offline host": a remote endpoint the process knows as
    /// offline is listed with why and not asked, and the sum covers this
    /// machine alone.
    #[test]
    fn an_offline_host_is_listed_and_left_out_of_the_sum() {
        let Some((mut core, mut w)) = after_a_turn("usage-offline") else { return };
        let offline = offline_host();
        w.cx.update(|_, cx| {
            cx.update_global::<Hosts, _>(|hosts, _| hosts.apply(&offline, 1, LinkState::Offline("ssh: no route".into())));
        });
        w.actions(&["open_settings", "settings_section_last"]);
        let shown = w.shown();
        assert!(
            shown.contains("hosts=[\"this machine=answered\", \"e2e-nonexistent.invalid=offline\"]"),
            "the hosts: {shown}"
        );
        assert!(shown.contains(&format!("{TOTALS} covered=1/2")), "the sum: {shown}");
        drop(w);
        core.stop();
    }

    /// OpenSpec change `agents-quota-status`, task 5.2, the spec's "A fresh
    /// read": the fake agent offers its quota and answers its greeting's
    /// ask at 16%, which the ledger keeps; the core is killed and a new one
    /// adopts the agent's process with nothing asked. Opening "Usage" reads
    /// the ledger's 16%, then asks for fresh limits: the new core asks the
    /// agent, which answers at 17%, and the section shows that report.
    #[test]
    fn the_usage_section_shows_every_pool_then_the_agents_fresh_quota() {
        use crate::settings_dialog::LimitsRead;
        let Some(mut core) = RealCore::new("usage-quota") else { return };
        let all = core.work().join("all.jsonl");
        let answer = |tenths: u32| {
            format!(
                r#"respond {{"pools":[{{"poolId":"plan","label":"Plan usage","state":"available","meters":[{{"meterId":"five_hour","usedPercent":{}.{},"window":"PT5H"}}]}},{{"poolId":"extra_usage","label":"Extra usage","state":"unavailable","description":"Disabled by your organization"}}]}}"#,
                tenths / 10,
                tenths % 10
            )
        };
        let lines = [
            format!("record-all {}", all.display()),
            "expect initialize".into(),
            r#"respond {"protocolVersion":1,"agentInfo":{"name":"fake","version":"1.0"},"agentCapabilities":{"quota":{}}}"#.into(),
            "expect session/new".into(),
            r#"respond {"sessionId":"s1"}"#.into(),
            "expect quota/status".into(),
            answer(160),
            "expect quota/status".into(),
            answer(170),
        ];
        let script = core.agent_script(&lines);
        let connection = core.connect(&format!("usage-quota-{}", std::process::id()), OFFER);
        let (tx, running) = mpsc::channel();
        let session = core.spawn_agent(&connection, &script, Box::new(Running(tx)));
        until("the agent session running", HEARD_LIMIT, || running.try_recv().ok());
        until("the ledger holds the quota", HEARD_LIMIT, || {
            connection.usage_within(None, Some(HEARD_LIMIT)).ok().filter(|ledger| !ledger.limits.is_empty())
        });
        drop((session, connection));

        let old = core.dial(&format!("usage-quota-probe-{}", std::process::id()), OFFER).welcome.pid;
        core.kill(old);
        // A dial once the killed core's socket is gone starts a core (or
        // finds the one the holder started), which adopts the agent's
        // process.
        let mut probes = 0;
        until("a new core", crate::server::client::real_core::RECONNECT_LIMIT, || {
            probes += 1;
            let token = format!("usage-quota-probe-{}-{probes}", std::process::id());
            core.try_dial(&token, OFFER).ok().filter(|connected| connected.welcome.pid != old)
        });
        let fresh = core.connect(&format!("usage-quota-again-{}", std::process::id()), OFFER);
        until("the agent's session adopted", HEARD_LIMIT, || fresh.list().ok().filter(|listed| !listed.is_empty()));
        drop(fresh);

        let launch = Launch::Attach { session: 1, target: Box::new(Err("first".into())) };
        let mut w = Window::launched_on(CONFIG, launch, Starts::Server, core.local_server());
        w.actions(&["open_settings", "settings_section_last"]);
        let limits = w.ws.read_with(w.cx, |ws, cx| ws.settings_view().expect("the settings tab is open").read(cx).usage_limits());
        assert_eq!(limits.len(), 1, "{limits:?}\n{}", core.logs());
        let LimitsRead::Pools { pools } = &limits[0].read else { panic!("{:?}", limits[0].read) };
        let five = pools[0].windows[0].window.used.map(|used| used.percent());
        assert_eq!(five, Some(17), "the fresh read, not the ledger's 16: {limits:?}\n{}", core.logs());
        assert_eq!((pools[1].pool.name.as_str(), pools[1].pool.state.as_deref()), ("Extra usage", Some("unavailable")));
        assert!(!limits[0].old);
        let asked = std::fs::read_to_string(&all).unwrap_or_default().lines().filter(|line| line.contains("\"quota/status\"")).count();
        assert_eq!(asked, 2, "asked at the greeting and for the section");
        drop(w);
        core.stop();
    }

    /// The spec's "Leave Usage while a host answers": Usage asks and is
    /// left for Profiles before the answer comes; the answer changes
    /// nothing (the section lists no host while it is away), and Usage
    /// shown again asks anew and shows the totals.
    #[test]
    fn leaving_usage_while_its_host_answers_drops_the_answer() {
        let Some((mut core, mut w)) = after_a_turn("usage-leave") else { return };
        w.action("open_settings");
        let (last, first) = (
            crate::actions::action_by_name("settings_section_last").expect("the action"),
            crate::actions::action_by_name("settings_section_first").expect("the action"),
        );
        // Both before the window runs the ask.
        w.cx.update(|window, cx| {
            window.dispatch_action(last, cx);
            window.dispatch_action(first, cx);
        });
        w.settle();
        assert!(w.shown().starts_with("section=Profiles mode=list"), "after leaving: {}", w.shown());
        assert_eq!(hosts_listed(&mut w), 0, "the late answer listed a host");

        w.action("settings_section_last");
        let shown = w.shown();
        assert!(shown.contains(&format!("{TOTALS} covered=1/1")), "shown again: {shown}");
        drop(w);
        core.stop();
    }
}

/// The Secrets section and the editors' Secrets fields (`env-secrets` 6.2
/// to 6.4), over the secrets' stand-in store.
mod secrets;
