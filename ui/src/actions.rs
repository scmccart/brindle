//! The crate's actions and their default keybindings.

use gpui::{KeyBinding, actions};

actions!(
    brindle_ui,
    [
        // Text inputs.
        TextInputLeft,
        TextInputRight,
        TextInputWordLeft,
        TextInputWordRight,
        TextInputHome,
        TextInputEnd,
        TextInputSelectLeft,
        TextInputSelectRight,
        TextInputSelectWordLeft,
        TextInputSelectWordRight,
        TextInputSelectHome,
        TextInputSelectAll,
        TextInputSelectEnd,
        TextInputBackspace,
        TextInputDelete,
        TextInputDeleteWordBack,
        TextInputCopy,
        TextInputCut,
        TextInputPaste,
        // Overlays. `Dismiss` asks the view of the layer with focus to
        // close; it closes only when it agrees (by emitting `DismissEvent`).
        Dismiss,
        // The image view (G44): the previous and next image.
        ImagePrevious,
        ImageNext,
        // Focus scopes: Tab and shift-Tab among a view's listed stops.
        FocusNext,
        FocusPrev,
        // Lists: the highlight of a select's menu or a command list, and
        // confirming the highlighted option.
        ListUp,
        ListDown,
        ListFirst,
        ListLast,
        ListConfirm,
        // A command list's highlighted item's menu, in a list whose owner
        // takes item menus (G24).
        ListItemMenu,
        // Text areas: the shown line's keys and a line break; every other
        // edit is a `TextInput*` action, bound in the `TextArea` context too.
        TextAreaUp,
        TextAreaDown,
        TextAreaSelectUp,
        TextAreaSelectDown,
        TextAreaLineStart,
        TextAreaLineEnd,
        TextAreaSelectLineStart,
        TextAreaSelectLineEnd,
        TextAreaNewline,
        // Enter in a text area: kept from the owner while an input method
        // is composing, passed on to the owner's own enter otherwise.
        TextAreaEnter,
        // A prompt input: enter and ctrl-enter ask the owner to submit,
        // escape to stop
        // (each only when the input's status allows it).
        PromptSubmit,
        PromptStop,
        // A prompt input's owner's edit of the current line (G33): enter,
        // tab and shift-tab, before the keys they pass on to.
        PromptLineEnter,
        PromptLineIndent,
        PromptLineOutdent,
        // A prompt input's suggestions while they show: the keys the
        // owner's list takes before the text area's own.
        PromptSuggestionUp,
        PromptSuggestionDown,
        PromptSuggestionEnter,
        PromptSuggestionTab,
        PromptSuggestionEscape,
        // A prompt input's ghost text while it shows: tab fills the input
        // with it (OpenSpec change `agents-prompt-ghost-text-send-now`).
        PromptGhostAccept,
    ]
);

/// The editing keys a text input and a text area share, in `context`:
/// everything but home and end, which a text area gives to the shown line.
fn editing_bindings(context: Option<&str>) -> Vec<KeyBinding> {
    let i = context;
    vec![
        KeyBinding::new("left", TextInputLeft, i),
        KeyBinding::new("right", TextInputRight, i),
        KeyBinding::new("ctrl-left", TextInputWordLeft, i),
        KeyBinding::new("ctrl-right", TextInputWordRight, i),
        KeyBinding::new("shift-left", TextInputSelectLeft, i),
        KeyBinding::new("shift-right", TextInputSelectRight, i),
        KeyBinding::new("ctrl-shift-left", TextInputSelectWordLeft, i),
        KeyBinding::new("ctrl-shift-right", TextInputSelectWordRight, i),
        // Select all, as in desktop text boxes; ctrl-shift-a is also the
        // terminal's select-all key.
        KeyBinding::new("ctrl-a", TextInputSelectAll, i),
        KeyBinding::new("ctrl-shift-a", TextInputSelectAll, i),
        KeyBinding::new("backspace", TextInputBackspace, i),
        KeyBinding::new("shift-backspace", TextInputBackspace, i),
        KeyBinding::new("delete", TextInputDelete, i),
        KeyBinding::new("ctrl-backspace", TextInputDeleteWordBack, i),
        KeyBinding::new("ctrl-w", TextInputDeleteWordBack, i),
        KeyBinding::new("ctrl-insert", TextInputCopy, i),
        KeyBinding::new("ctrl-shift-c", TextInputCopy, i),
        KeyBinding::new("ctrl-c", TextInputCopy, i),
        KeyBinding::new("shift-delete", TextInputCut, i),
        KeyBinding::new("ctrl-x", TextInputCut, i),
        KeyBinding::new("shift-insert", TextInputPaste, i),
        KeyBinding::new("ctrl-shift-v", TextInputPaste, i),
        KeyBinding::new("ctrl-v", TextInputPaste, i),
    ]
}

/// The crate's default keybindings. The crate binds none itself: the app
/// chains these into its own defaults, so rebinding on a config reload
/// restores them.
pub fn default_bindings() -> Vec<KeyBinding> {
    let i = Some("TextInput");
    let a = Some("TextArea");
    let p = Some("PromptInput");
    let l = Some("UiLayer");
    let f = Some("UiFocusScope");
    let s = Some("UiList");
    let c = Some("UiCommand");
    let mut bindings = vec![
        // Escape asks the overlay to close. Bound in the layer around the
        // view, so an inner context that handles escape itself wins.
        KeyBinding::new("escape", Dismiss, l),
        // A command list takes escape itself and reports it as cancelled,
        // so one used inline (in no overlay) still sees it; a hosting view
        // turns that into its own dismissal. Being nearer the focus than the
        // layer's binding, it fires alone.
        KeyBinding::new("escape", Dismiss, c),
        // The highlighted item's menu (G24), the desktop's context-menu
        // key; a list without item menus passes it on.
        KeyBinding::new("shift-f10", ListItemMenu, c),
        // A sheet, drawn in its owner's tree rather than a layer, takes
        // escape itself: nearer the focus than the owner's own escape.
        KeyBinding::new("escape", Dismiss, Some(crate::components::SHEET_CONTEXT)),
        // The image view is drawn in its owner's tree too, and moves on the
        // arrows and on `<` and `>`.
        KeyBinding::new("escape", Dismiss, Some(crate::components::IMAGE_VIEW_CONTEXT)),
        KeyBinding::new("left", ImagePrevious, Some(crate::components::IMAGE_VIEW_CONTEXT)),
        KeyBinding::new("right", ImageNext, Some(crate::components::IMAGE_VIEW_CONTEXT)),
        KeyBinding::new("<", ImagePrevious, Some(crate::components::IMAGE_VIEW_CONTEXT)),
        KeyBinding::new(">", ImageNext, Some(crate::components::IMAGE_VIEW_CONTEXT)),
        // Tab cycles through the view's stops and never leaves it.
        KeyBinding::new("tab", FocusNext, f),
        KeyBinding::new("shift-tab", FocusPrev, f),
        // Lists: the highlight, and enter to confirm it. A text input
        // inside the list (a command list's filter) keeps home and end,
        // since its own bindings are nearer the focus.
        KeyBinding::new("up", ListUp, s),
        KeyBinding::new("down", ListDown, s),
        KeyBinding::new("ctrl-p", ListUp, s),
        KeyBinding::new("ctrl-n", ListDown, s),
        KeyBinding::new("home", ListFirst, s),
        KeyBinding::new("end", ListLast, s),
        KeyBinding::new("enter", ListConfirm, s),
        // Text inputs leave enter, escape, tab, up/down and ctrl-p/ctrl-n
        // to the palette or dialog around them.
        KeyBinding::new("home", TextInputHome, i),
        KeyBinding::new("end", TextInputEnd, i),
        KeyBinding::new("ctrl-e", TextInputEnd, i),
        KeyBinding::new("shift-home", TextInputSelectHome, i),
        KeyBinding::new("shift-end", TextInputSelectEnd, i),
        KeyBinding::new("ctrl-shift-e", TextInputSelectEnd, i),
        // Text areas: up and down by shown line (on the first or last row
        // they go on to the owner), home and end of the shown line, the
        // text's start and end with ctrl, and shift-enter for a line break.
        // Enter, escape, tab and shift-tab stay the owner's, and so does
        // ctrl-shift-e, a text input's select-to-end: an agent zone's
        // prompt is a text area, and the zone's Split Terminal Right must
        // reach it (OpenSpec change `zones-mixed-tabs`).
        KeyBinding::new("up", TextAreaUp, a),
        KeyBinding::new("down", TextAreaDown, a),
        KeyBinding::new("shift-up", TextAreaSelectUp, a),
        KeyBinding::new("shift-down", TextAreaSelectDown, a),
        KeyBinding::new("home", TextAreaLineStart, a),
        KeyBinding::new("end", TextAreaLineEnd, a),
        KeyBinding::new("ctrl-e", TextAreaLineEnd, a),
        KeyBinding::new("shift-home", TextAreaSelectLineStart, a),
        KeyBinding::new("shift-end", TextAreaSelectLineEnd, a),
        KeyBinding::new("ctrl-home", TextInputHome, a),
        KeyBinding::new("ctrl-end", TextInputEnd, a),
        KeyBinding::new("ctrl-shift-home", TextInputSelectHome, a),
        KeyBinding::new("ctrl-shift-end", TextInputSelectEnd, a),
        KeyBinding::new("shift-enter", TextAreaNewline, a),
        // Enter goes on to the owner's binding, unless an input method is
        // composing.
        KeyBinding::new("enter", TextAreaEnter, a),
        // Ctrl-enter always sends: it passes through the text area the same
        // way, and no owner's edit sits between.
        KeyBinding::new("ctrl-enter", TextAreaEnter, a),
        // Around a prompt input's text area: the enter it passed on, and
        // escape while a turn streams.
        KeyBinding::new("enter", PromptSubmit, p),
        KeyBinding::new("ctrl-enter", PromptSubmit, p),
        KeyBinding::new("escape", PromptStop, p),
    ];
    bindings.extend(editing_bindings(i));
    bindings.extend(editing_bindings(a));
    // The owner's edit of the current line, nearer the focus than the keys
    // it passes on to (the text area's enter, the prompt's, and the focus
    // scope's tab and shift-tab): bound after the text area's keys so that
    // it comes first at their depth, and before the suggestions' so that
    // the list's keys still win while it shows.
    let line = Some("PromptInput > TextArea");
    bindings.extend([
        KeyBinding::new("enter", PromptLineEnter, line),
        KeyBinding::new("tab", PromptLineIndent, line),
        KeyBinding::new("shift-tab", PromptLineOutdent, line),
    ]);
    // While a prompt input shows suggestions, its list takes up, down,
    // enter, tab and escape before the text area does: matched at the text
    // area's own depth and bound after its keys, these come first, and
    // enter goes on to the text area's while an input method composes.
    let suggesting = Some("PromptSuggesting > TextArea");
    bindings.extend([
        KeyBinding::new("up", PromptSuggestionUp, suggesting),
        KeyBinding::new("down", PromptSuggestionDown, suggesting),
        KeyBinding::new("enter", PromptSuggestionEnter, suggesting),
        KeyBinding::new("tab", PromptSuggestionTab, suggesting),
        KeyBinding::new("escape", PromptSuggestionEscape, suggesting),
    ]);
    // While a prompt input shows ghost text, tab fills the input with it,
    // before the owner's edit of the line and the focus scope's next stop.
    // Only tab: shift-tab is never taken, so the keyboard can always leave.
    // The input shows no ghost text while its list shows, so the two never
    // meet.
    bindings.push(KeyBinding::new("tab", PromptGhostAccept, Some("PromptGhost > TextArea")));
    bindings
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bindings in a context, as `(keystrokes, action name)`.
    fn in_context(bindings: &[KeyBinding], context: &str) -> Vec<(String, String)> {
        bindings
            .iter()
            .filter(|b| b.predicate().is_some_and(|p| p.to_string() == context))
            .map(|b| (format!("{:?}", b.keystrokes()), b.action().name().to_string()))
            .collect()
    }

    #[test]
    fn default_bindings_parse() {
        // KeyBinding::new panics on a keystroke it can't parse.
        let bindings = default_bindings();
        let text_input = in_context(&bindings, "TextInput");
        assert_eq!(text_input.len(), 29);
        assert!(text_input.iter().all(|(_, name)| name.starts_with("brindle_ui::TextInput")));
        let layer = in_context(&bindings, "UiLayer");
        assert_eq!(layer.len(), 1);
        assert_eq!(layer[0].1, "brindle_ui::Dismiss");
        // A command list binds escape to the same action, nearer the focus,
        // and shift-F10 to its item menu (G24).
        let command = in_context(&bindings, "UiCommand");
        assert_eq!(command.len(), 2);
        assert_eq!(command[0], layer[0]);
        assert_eq!(command[1].1, "brindle_ui::ListItemMenu");
        // And a sheet, drawn in its owner's tree.
        let sheet = in_context(&bindings, "UiSheet");
        assert_eq!(sheet.len(), 1);
        assert_eq!(sheet[0], layer[0]);
        // And the image view (G44), which also moves between images.
        let view: Vec<String> = in_context(&bindings, "UiImageView").into_iter().map(|(_, name)| name).collect();
        assert_eq!(
            view,
            [
                "brindle_ui::Dismiss",
                "brindle_ui::ImagePrevious",
                "brindle_ui::ImageNext",
                "brindle_ui::ImagePrevious",
                "brindle_ui::ImageNext"
            ]
        );
        let scope = in_context(&bindings, "UiFocusScope");
        let scope: Vec<&str> = scope.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!(scope, ["brindle_ui::FocusNext", "brindle_ui::FocusPrev"]);
        let list = in_context(&bindings, "UiList");
        assert_eq!(list.len(), 7);
        let list_actions: Vec<&str> = list.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!(
            list_actions,
            [
                "brindle_ui::ListUp",
                "brindle_ui::ListDown",
                "brindle_ui::ListUp",
                "brindle_ui::ListDown",
                "brindle_ui::ListFirst",
                "brindle_ui::ListLast",
                "brindle_ui::ListConfirm",
            ]
        );
        // A text area shares every editing key but home and end, which go
        // to the shown line, and adds the line keys and shift-enter; it
        // binds no escape, tab, shift-tab or ctrl-shift-e (an agent zone's
        // Split Terminal Right), and enter only to pass it on.
        let text_area = in_context(&bindings, "TextArea");
        assert_eq!(text_area.len(), 23 + 16);
        let named = |keys: &str| {
            bindings
                .iter()
                .filter(|b| b.predicate().is_some_and(|p| p.to_string() == "TextArea"))
                .find(|b| b.keystrokes().iter().map(|k| k.unparse(gpui::OperatingSystem::Linux)).eq([keys.to_string()]))
                .map(|b| b.action().name())
        };
        assert_eq!(named("home"), Some("brindle_ui::TextAreaLineStart"));
        assert_eq!(named("ctrl-home"), Some("brindle_ui::TextInputHome"));
        assert_eq!(named("shift-enter"), Some("brindle_ui::TextAreaNewline"));
        assert_eq!(named("down"), Some("brindle_ui::TextAreaDown"));
        assert_eq!(named("ctrl-v"), Some("brindle_ui::TextInputPaste"));
        assert_eq!(named("enter"), Some("brindle_ui::TextAreaEnter"));
        for owners in ["escape", "tab", "shift-tab", "ctrl-shift-e"] {
            assert_eq!(named(owners), None, "{owners}");
        }
        let prompt = in_context(&bindings, "PromptInput");
        let prompt: Vec<&str> = prompt.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!(prompt, ["brindle_ui::PromptSubmit", "brindle_ui::PromptSubmit", "brindle_ui::PromptStop"]);
        // The owner's edit of the line: enter, tab and shift-tab (G33).
        let line = in_context(&bindings, "PromptInput > TextArea");
        let line: Vec<&str> = line.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!(line, ["brindle_ui::PromptLineEnter", "brindle_ui::PromptLineIndent", "brindle_ui::PromptLineOutdent"]);
        let suggesting = in_context(&bindings, "PromptSuggesting > TextArea");
        assert_eq!(suggesting.len(), 5);
        // Ghost text takes tab alone.
        let ghost = in_context(&bindings, "PromptGhost > TextArea");
        assert_eq!(ghost.len(), 1);
        assert_eq!(ghost[0].1, "brindle_ui::PromptGhostAccept");
        // Every binding is in one of the crate's contexts.
        assert_eq!(
            bindings.len(),
            text_input.len()
                + text_area.len()
                + layer.len()
                + command.len()
                + sheet.len()
                + view.len()
                + scope.len()
                + list.len()
                + prompt.len()
                + line.len()
                + suggesting.len()
                + ghost.len()
        );
    }

    /// While a prompt input shows suggestions, its list's keys come before
    /// the text area's and the owner's; enter's next are the text area's
    /// and the prompt's, which a composing input method reaches by passing
    /// it on. Without suggestions the keys are as before.
    #[test]
    fn suggestions_take_their_keys_first() {
        use gpui::{KeyContext, Keymap, Keystroke};
        let keymap = Keymap::new(default_bindings());
        let stack = |suggesting: bool| -> Vec<KeyContext> {
            let mut prompt = KeyContext::parse("PromptInput").unwrap();
            if suggesting {
                prompt.add("PromptSuggesting");
            }
            let focus = KeyContext::parse("UiFocusScope").unwrap();
            vec![focus, prompt, KeyContext::parse("TextArea").unwrap()]
        };
        let names = |key: &'static str, suggesting: bool| -> Vec<String> {
            let press = Keystroke::parse(key).unwrap();
            let (bindings, _) = keymap.bindings_for_input(&[press], &stack(suggesting));
            bindings.iter().map(|b| b.action().name().to_string()).collect()
        };
        for (key, action) in [
            ("up", "PromptSuggestionUp"),
            ("down", "PromptSuggestionDown"),
            ("tab", "PromptSuggestionTab"),
            ("escape", "PromptSuggestionEscape"),
        ] {
            assert_eq!(names(key, true)[0], format!("brindle_ui::{action}"), "{key}");
        }
        // The owner's edit of the line comes after the suggestions' keys and
        // before the keys it passes on to (G33).
        assert_eq!(
            names("enter", true),
            [
                "brindle_ui::PromptSuggestionEnter",
                "brindle_ui::PromptLineEnter",
                "brindle_ui::TextAreaEnter",
                "brindle_ui::PromptSubmit"
            ]
        );
        assert_eq!(
            names("enter", false),
            ["brindle_ui::PromptLineEnter", "brindle_ui::TextAreaEnter", "brindle_ui::PromptSubmit"]
        );
        assert_eq!(names("tab", true), ["brindle_ui::PromptSuggestionTab", "brindle_ui::PromptLineIndent", "brindle_ui::FocusNext"]);
        assert_eq!(names("tab", false), ["brindle_ui::PromptLineIndent", "brindle_ui::FocusNext"]);
        assert_eq!(names("shift-tab", false), ["brindle_ui::PromptLineOutdent", "brindle_ui::FocusPrev"]);
        // Ctrl-enter sends with or without suggestions, past no owner's edit.
        for suggesting in [false, true] {
            assert_eq!(names("ctrl-enter", suggesting), ["brindle_ui::TextAreaEnter", "brindle_ui::PromptSubmit"]);
        }
        assert_eq!(names("up", false)[0], "brindle_ui::TextAreaUp");
        assert_eq!(names("escape", false)[0], "brindle_ui::PromptStop");
    }

    /// While a prompt input shows ghost text, tab is its fill, before the
    /// owner's edit of the line and the focus scope's next stop; shift-tab,
    /// enter and every other key are as without it.
    #[test]
    fn ghost_text_takes_tab_alone() {
        use gpui::{KeyContext, Keymap, Keystroke};
        let keymap = Keymap::new(default_bindings());
        let names = |key: &'static str, ghost: bool| -> Vec<String> {
            let mut prompt = KeyContext::parse("PromptInput").unwrap();
            if ghost {
                prompt.add("PromptGhost");
            }
            let stack = vec![KeyContext::parse("UiFocusScope").unwrap(), prompt, KeyContext::parse("TextArea").unwrap()];
            let press = Keystroke::parse(key).unwrap();
            let (bindings, _) = keymap.bindings_for_input(&[press], &stack);
            bindings.iter().map(|b| b.action().name().to_string()).collect()
        };
        assert_eq!(names("tab", true), ["brindle_ui::PromptGhostAccept", "brindle_ui::PromptLineIndent", "brindle_ui::FocusNext"]);
        assert_eq!(names("tab", false), ["brindle_ui::PromptLineIndent", "brindle_ui::FocusNext"]);
        for key in ["shift-tab", "enter", "ctrl-enter", "escape", "up", "down"] {
            assert_eq!(names(key, true), names(key, false), "{key}");
        }
    }
}
