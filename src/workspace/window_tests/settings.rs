//! The settings dialog in the `Workspace` test window (OpenSpec change
//! `e2e-move-down`, design D6, tasks 7.2 and 7.3): the window's
//! `open_settings` hosts it in its modal slot, as Brindle does, over the
//! window's own config file (`Window::config_path`), so what the dialog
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
    /// field's or a button's label, `list`, `sections`, or `close`; `None`
    /// when focus is outside the dialog.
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
}

/// A window under `toml` with the dialog opened by its action.
fn opened(toml: &str) -> Window {
    let mut w = Window::new(toml);
    w.action("open_settings");
    w
}

/// The dialog opened and moved to the Theme section, the second (the e2e
/// cases' `open_theme`).
fn on_theme() -> Window {
    let mut w = opened(CONFIG);
    w.action("settings_section_next");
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
/// Command, Arguments, Directory, Environment, then Theme.
fn tab_to_theme(w: &mut Window) {
    for _ in 0..6 {
        w.action("settings_next_field");
    }
}

// ---- hosting the dialog (task 7.2) ----

/// Task 7.2: `open_settings` opens the dialog in the window, on Profiles
/// with the profile list focused, over the window's config file; tab walks
/// its stops (the list, the list's enabled buttons, the close `X`, then the
/// section list, and the list again; `FocusStops`) and shift-tab walks
/// them back; escape closes it with focus back on the terminal and the
/// file untouched.
#[test]
fn the_settings_dialog_opens_by_action_walks_its_stops_and_closes() {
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
    // are no stops; Close is the list's button, `close` the dialog's `X`.
    assert_eq!(forward, ["New", "Duplicate", "Edit", "Close", "close", "sections", "list"], "tab from the list");
    let mut backward = Vec::new();
    for _ in 0..forward.len() {
        w.keys("shift-tab");
        backward.push(w.stop().unwrap_or_else(|| panic!("shift-tab left the dialog: {}", w.dump())));
    }
    let mut reversed: Vec<String> = forward.iter().rev().skip(1).cloned().collect();
    reversed.push("list".into());
    assert_eq!(backward, reversed, "shift-tab from the list");

    w.keys("escape");
    assert_eq!(w.settings(), None, "escape left the dialog open");
    assert_eq!(w.focus(), "terminal", "focus after the dialog closed");
    assert_eq!(w.config_text(), CONFIG, "the dialog changed the config");
}

// ---- the dialog's sections, stops, and keys (task 7.3, e2e `settings-*`) ----

/// `settings-sections`: the dialog opens on Profiles with the profile list
/// focused, and nothing in its state names tmux; ctrl-tab, through the
/// keymap, shows Theme, then Fonts with focus on its first field, then
/// Clipboard with focus on its first switch, then wraps to Profiles.
#[test]
fn the_dialog_opens_on_profiles_and_ctrl_tab_steps_through_its_sections() {
    let mut w = opened(CONFIG);
    let shown = w.shown();
    assert!(
        shown.starts_with("section=Profiles mode=list selected=\"Shell\" default=\"Shell\" profiles=[\"Shell\"]"),
        "on open: {shown}"
    );
    assert!(!shown.contains("tmux"), "the dialog's state names tmux: {shown}");
    assert_eq!(w.stop().as_deref(), Some("list"), "focus on open");

    w.keys("ctrl-tab");
    let shown = w.shown();
    assert!(shown.starts_with("section=Theme mode=list selected=\"e2e\""), "after ctrl-tab: {shown}");
    w.keys("ctrl-tab");
    let shown = w.shown();
    assert!(shown.starts_with("section=Fonts mode=form"), "ctrl-tab twice: {shown}");
    assert_eq!(w.stop().as_deref(), Some("Terminal font"), "focus on Fonts");
    w.keys("ctrl-tab");
    let shown = w.shown();
    assert!(shown.starts_with("section=Clipboard mode=form"), "ctrl-tab three times: {shown}");
    assert_eq!(w.stop().as_deref(), Some("Copy on select"), "focus on Clipboard");
    w.keys("ctrl-tab");
    let shown = w.shown();
    assert!(shown.starts_with("section=Profiles mode=list"), "ctrl-tab four times: {shown}");
}

/// `settings-tab-wrap`: in the profile editor, shift-tab from the name
/// reaches the section list, the first stop, and a second wraps to the
/// close `X`, the last, focus still in the dialog; tab twice from there
/// comes back to the name, where down does nothing.
#[test]
fn shift_tab_from_the_profile_editor_wraps_to_the_close_button_and_tab_comes_back() {
    let mut w = editing_shell(CONFIG);
    w.action("settings_prev_field");
    assert_eq!(w.stop().as_deref(), Some("sections"), "after shift-tab from the name");
    w.action("settings_prev_field");
    let shown = w.shown();
    assert!(shown.contains("mode=editor name=\"Shell\" field=\"close\""), "after shift-tab twice: {shown}");
    assert_eq!(w.focus(), "settings stop=\"close\"", "focus after shift-tab twice");

    w.actions(&["settings_next_field", "settings_next_field", "settings_down"]);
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

/// A remote profile after `Shell`, which nothing connects to.
const REMOTE_PROFILE: &str = "\n[[profiles]]\nname = \"Remote\"\nremote = { type = \"ssh\", host = \"e2e-nonexistent.invalid\" }\n";

/// `settings-editor-connect-at-launch`: an ssh profile's editor has the
/// "Connect at launch" switch as the stop after its ssh fields (Name,
/// Remote, Host, User, Port, Identity file, ssh arguments, then it: seven
/// tabs), off as the config has it; space, through the keymap, turns it on
/// without writing the file; a local profile's editor has none.
#[test]
fn an_ssh_profiles_editor_has_a_connect_at_launch_switch_that_space_turns_on() {
    let config = format!("{CONFIG}{REMOTE_PROFILE}");
    let mut w = opened(&config);
    w.keys("end");
    w.action("settings_edit");
    for _ in 0..7 {
        w.action("settings_next_field");
    }
    let shown = w.shown();
    assert!(
        shown.contains("mode=editor name=\"Remote\" field=\"Connect at launch\"")
            && shown.contains("remote=ssh connect_at_launch=false"),
        "the ssh profile's editor: {shown}"
    );
    assert_eq!(w.stop().as_deref(), Some("Connect at launch"), "focus after seven tabs");

    w.keys("space");
    let shown = w.shown();
    assert!(
        shown.contains("field=\"Connect at launch\"") && shown.contains("remote=ssh connect_at_launch=true"),
        "after space: {shown}"
    );
    assert_eq!(w.config_text(), config, "turning the switch on changed the config");

    let mut w = editing_shell(CONFIG);
    let shown = w.shown();
    assert!(shown.contains("remote=none connect_at_launch=-"), "a local profile's editor: {shown}");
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

/// `settings-section-shortcuts`: ctrl-tab, ctrl-shift-tab, ctrl-pagedown,
/// and ctrl-pageup, through the keymap, switch sections (wrapping) from
/// every kind of stop, whose own key context could shadow them: the
/// profile list, a select, a text field, the theme list, a button, the
/// family combobox, the Size field, and two switches.
#[test]
fn the_section_keys_switch_sections_from_every_kind_of_stop() {
    // Fonts, the section before the last, with focus on its first field.
    const FONTS: [&str; 3] = ["open_settings", "settings_section_last", "settings_section_prev"];
    let cases: [(&str, &[&str], &str, &str, &str); 10] = [
        ("profile-list", &["open_settings"], "list", "ctrl-tab", "Theme"),
        ("select", &["open_settings", "settings_edit", "settings_next_field"], "Remote", "ctrl-tab", "Theme"),
        ("text-field", &["open_settings", "settings_edit"], "Name", "ctrl-pagedown", "Theme"),
        ("theme-list", &["open_settings", "settings_section_next"], "list", "ctrl-shift-tab", "Profiles"),
        ("theme-list-next", &["open_settings", "settings_section_next"], "list", "ctrl-pagedown", "Fonts"),
        ("button", &["open_settings", "settings_next_field"], "New", "ctrl-pageup", "Clipboard"),
        ("combobox", &FONTS, "Terminal font", "ctrl-tab", "Clipboard"),
        ("size-field", &[FONTS[0], FONTS[1], FONTS[2], "settings_next_field"], "Size", "ctrl-shift-tab", "Theme"),
        ("switch", &["open_settings", "settings_section_last"], "Copy on select", "ctrl-tab", "Profiles"),
        (
            "next-switch",
            &["open_settings", "settings_section_last", "settings_next_field"],
            "Right-click pastes",
            "ctrl-pageup",
            "Fonts",
        ),
    ];
    for (label, actions, stop, key, want) in cases {
        let mut w = Window::new(CONFIG);
        w.actions(actions);
        assert_eq!(w.stop().as_deref(), Some(stop), "the {label}'s stop before {key}");
        w.keys(key);
        assert_eq!(w.section(), want, "{key} from the {label}: {}", w.shown());
    }
}
