//! Lists in the prompt input (OpenSpec change `agents-prompt-list-editing`,
//! tasks 3.1 and 3.2): enter continues and ends a list, ctrl-enter always
//! sends, tab and shift-tab nest and outdent a list item and otherwise
//! move focus, as in an agent zone's prompt.

use super::*;

/// The draft `text` with the cursor at byte `cursor`, as a person who typed
/// it leaves it.
fn set_draft(f: &mut Fixture, text: &str, cursor: usize) {
    f.view.update(f.cx, |view, cx| view.prompt.update(cx, |prompt, cx| prompt.set_text_at(text, cursor, cx)));
    f.settle();
}

/// The text area's selection.
fn selection(f: &mut Fixture) -> std::ops::Range<usize> {
    f.view.read_with(f.cx, |view, cx| view.prompt.read(cx).area().read(cx).selection())
}

/// The spec's "A bullet", "An empty item" and "Then sending": enter on `- a`
/// continues the list, enter on the empty item ends it, enter on the line
/// then sends.
#[test]
fn enter_continues_a_list_ends_it_and_then_sends() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    f.cx.simulate_input("- a");
    f.cx.simulate_keystrokes("enter");
    assert_eq!((f.draft().as_str(), selection(&mut f)), ("- a\n- ", 6..6));
    assert!(f.calls().is_empty(), "nothing is sent");
    f.cx.simulate_keystrokes("enter");
    assert_eq!((f.draft().as_str(), selection(&mut f)), ("- a\n", 4..4));
    assert!(f.calls().is_empty(), "nothing is sent");
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Prompt("- a\n".into())]);
}

/// The spec's "An item inserted": an item added after `a` renumbers the
/// items after it.
#[test]
fn an_item_inserted_renumbers_the_list() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    set_draft(&mut f, "1. a\n2. b", 4);
    f.cx.simulate_keystrokes("enter");
    assert_eq!((f.draft().as_str(), selection(&mut f)), ("1. a\n2. \n3. b", 8..8));
    f.cx.simulate_input("new");
    assert_eq!(f.draft(), "1. a\n2. new\n3. b");
}

/// The spec's "Ctrl-enter on a list item": the text is sent as it is.
#[test]
fn ctrl_enter_on_a_list_item_sends_the_text_as_it_is() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    set_draft(&mut f, "Steps:\n- build\n- test", 21);
    f.cx.simulate_keystrokes("ctrl-enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Prompt("Steps:\n- build\n- test".into())]);
    f.zone.sink.reply(1, Ok(()));
    f.settle();
    assert_eq!(f.draft(), "", "the input is empty once the agent has it");
}

/// Design decision 1: ctrl-enter sends with the command list showing, and
/// the list closes as after any send.
#[test]
fn ctrl_enter_sends_with_the_command_list_showing_and_closes_it() {
    let mut f = Fixture::new();
    f.feed(&[ready(), super::two_commands()]);
    f.cx.simulate_input("/co");
    f.settle();
    assert!(super::completion_rows(&mut f).is_some(), "the list shows");
    f.cx.simulate_keystrokes("ctrl-enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Prompt("/co".into())], "sent as typed, not completed");
    f.zone.sink.reply(1, Ok(()));
    f.settle();
    assert_eq!(f.draft(), "", "the input is empty once the agent has it");
    assert_eq!(super::completion_rows(&mut f), None, "the list closed");
}

/// The spec's "In a list item's marker": enter with the cursor in the
/// marker or the indentation inserts a blank line above the item, adds no
/// marker and sends nothing.
#[test]
fn enter_in_a_marker_or_its_indentation_moves_the_item_down() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    set_draft(&mut f, "x\n- a", 3);
    f.cx.simulate_keystrokes("enter");
    assert_eq!((f.draft().as_str(), selection(&mut f)), ("x\n\n- a", 4..4));
    set_draft(&mut f, "x\n  - a", 3);
    f.cx.simulate_keystrokes("enter");
    assert_eq!((f.draft().as_str(), selection(&mut f)), ("x\n\n  - a", 4..4));
    assert!(f.calls().is_empty(), "nothing is sent");
}

/// The spec's "Past the largest number": enter on item 999999999 adds a plain
/// line break and sends nothing.
#[test]
fn enter_on_the_largest_number_is_a_line_break_and_sends_nothing() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    set_draft(&mut f, "999999999. a", 12);
    f.cx.simulate_keystrokes("enter");
    assert_eq!((f.draft().as_str(), selection(&mut f)), ("999999999. a\n", 13..13));
    assert!(f.calls().is_empty(), "nothing is sent");
}

/// The spec's "In a code block" and a line that isn't an item: enter sends.
#[test]
fn enter_sends_from_a_line_that_is_no_item() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    set_draft(&mut f, "```\n- not a list", 16);
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Prompt("```\n- not a list".into())]);
    f.zone.sink.reply(1, Ok(()));
    f.settle();
    set_draft(&mut f, "fix the build", 13);
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.calls(), [Call::Prompt("fix the build".into())]);
}

/// The spec's "Shift-enter in an item": a plain line break, no marker.
#[test]
fn shift_enter_in_an_item_adds_a_plain_line() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    set_draft(&mut f, "- milk", 6);
    f.cx.simulate_keystrokes("shift-enter");
    assert_eq!(f.draft(), "- milk\n");
}

/// The spec's "Nesting a bullet" and "Outdenting": tab on `- b` under `- a`
/// nests it and focus stays in the input; shift-tab brings it back.
#[test]
fn tab_nests_an_item_and_shift_tab_outdents_it() {
    let mut f = Fixture::new();
    f.feed(&[ready(), Event::Suggested { text: Some("Run the tests".into()) }]);
    let prompt = f.prompt_handle();
    set_draft(&mut f, "- a\n- b", 7);
    f.cx.simulate_keystrokes("tab");
    assert_eq!((f.draft().as_str(), selection(&mut f)), ("- a\n  - b", 9..9));
    assert_eq!(f.focused(), Some(prompt.clone()), "focus stays in the input");
    f.cx.simulate_keystrokes("shift-tab");
    assert_eq!((f.draft().as_str(), selection(&mut f)), ("- a\n- b", 7..7));
    assert_eq!(f.focused(), Some(prompt), "and stays");
    // A list's first item can't nest, and the key is still taken.
    set_draft(&mut f, "- a", 3);
    let prompt = f.prompt_handle();
    f.cx.simulate_keystrokes("tab");
    assert_eq!((f.draft().as_str(), f.focused()), ("- a", Some(prompt)));
    assert_eq!(selection(&mut f), 3..3);
}

/// The spec's "Nesting a numbered item": a list numbered in the outer and
/// the nested lists.
#[test]
fn tab_on_a_numbered_item_starts_a_nested_list() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    set_draft(&mut f, "1. a\n2. b\n3. c", 8);
    f.cx.simulate_keystrokes("tab");
    assert_eq!(f.draft(), "1. a\n   1. b\n2. c");
}

/// The spec's "Nesting an item with its children": tab on `2. b` takes the
/// lines nested under it along, and each nested list starts at 1.
#[test]
fn tab_moves_an_items_children_with_it() {
    let mut f = Fixture::new();
    f.feed(&[ready()]);
    set_draft(&mut f, "1. a\n2. b\n   1. x\n3. c", 8);
    f.cx.simulate_keystrokes("tab");
    assert_eq!((f.draft().as_str(), selection(&mut f)), ("1. a\n   1. b\n      1. x\n2. c", 11..11));
}

/// The spec's "Tab leaves from a line that isn't an item" and "Shift-tab
/// leaves from the top level": focus moves to the zone's next and previous
/// stop and the text is as it was; a prediction (ghost text) shows only
/// over an empty input, so it never takes the key from a draft.
#[test]
fn tab_and_shift_tab_leave_the_input_when_no_item_takes_them() {
    // The git row is the zone's other stop.
    let mut f = super::git::zone_with_a_git_row();
    f.feed(&[ready(), Event::Suggested { text: Some("Run the tests".into()) }]);
    let git = super::git::git_focus(&mut f);
    f.focus_prompt();
    set_draft(&mut f, "fix the build", 13);
    assert!(f.cx.debug_bounds("prompt-ghost").is_none(), "no ghost text over a draft");
    f.cx.simulate_keystrokes("tab");
    assert_eq!(f.draft(), "fix the build", "the prediction wasn't filled in");
    assert_eq!(f.focused(), Some(git.clone()), "tab moved on");
    f.focus_prompt();
    set_draft(&mut f, "- a", 3);
    f.cx.simulate_keystrokes("shift-tab");
    assert_eq!(f.draft(), "- a");
    assert_eq!(f.focused(), Some(git), "shift-tab moved back, round to it");
}

/// Spec "Leaving by keyboard" (`agents-prompt-ghost-text-send-now`): with
/// ghost text showing the first tab fills the input and the second moves
/// on to the zone's next stop; shift-tab leaves at once and fills nothing.
#[test]
fn a_second_tab_or_a_shift_tab_leaves_an_input_with_ghost_text() {
    let mut f = super::git::zone_with_a_git_row();
    f.feed(&[ready(), Event::Suggested { text: Some("Run the tests".into()) }]);
    let (git, prompt) = (super::git::git_focus(&mut f), f.prompt_handle());
    f.focus_prompt();
    assert!(f.cx.debug_bounds("prompt-ghost").is_some());
    f.cx.simulate_keystrokes("shift-tab");
    assert_eq!((f.draft().as_str(), f.focused()), ("", Some(git.clone())));
    f.focus_prompt();
    f.cx.simulate_keystrokes("tab");
    f.settle();
    assert_eq!((f.draft().as_str(), f.focused()), ("Run the tests", Some(prompt)), "filled, still there");
    f.cx.simulate_keystrokes("tab");
    assert_eq!((f.draft().as_str(), f.focused()), ("Run the tests", Some(git)));
}

/// The spec's "A command list": while the `/` command list shows, enter and
/// tab are the list's, and no marker is inserted.
#[test]
fn the_command_list_keeps_enter_and_tab_from_the_list_editing() {
    let mut f = Fixture::new();
    f.feed(&[ready(), super::two_commands()]);
    f.cx.simulate_input("/co");
    f.settle();
    assert!(super::completion_rows(&mut f).is_some(), "the list shows");
    f.cx.simulate_keystrokes("enter");
    f.settle();
    assert_eq!(f.draft(), "/compact ", "the highlighted command replaced `/co`");
    assert!(f.calls().is_empty());
    assert!(!f.draft().contains('-'), "no marker");

    // Tab is the list's too: it takes the command, and moves no focus.
    let mut f = Fixture::new();
    f.feed(&[ready(), super::two_commands()]);
    let prompt = f.prompt_handle();
    f.cx.simulate_input("/co");
    f.settle();
    assert!(super::completion_rows(&mut f).is_some(), "the list shows");
    f.cx.simulate_keystrokes("tab");
    f.settle();
    assert_eq!(f.draft(), "/compact ", "the highlighted command replaced `/co`");
    assert_eq!(f.focused(), Some(prompt), "focus stays in the input");
    assert!(f.calls().is_empty());
}
