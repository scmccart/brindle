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

}

// ---- hosting the dialog (task 7.2) ----

/// Task 7.2: `open_settings` opens the dialog in the window, on Profiles
/// with the profile list focused, over the window's config file; tab walks
/// its stops (the list, the list's enabled buttons, the close `X`, then the
/// section list, and the list again; `FocusStops`) and shift-tab walks them back; escape
/// closes it with focus back on the terminal and the file untouched.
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
