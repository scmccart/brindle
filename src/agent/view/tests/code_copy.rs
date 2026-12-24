//! The copy button of every place the zone draws code (OpenSpec change
//! `agents-code-highlighting`, the user's answer of 2026-12-23): a reply's
//! fence, one nested in a list or a quote, a thought's, a tool call's text,
//! its diff, its output and raw values (in the sheet and in a permission
//! request), a plan's, and the opened attachment's. Each copies the code's
//! own text, whole: no colours, no line numbers, however much of it is
//! drawn or coloured, and while it streams.

use super::highlight::{conversation, edit, fixture, meter, open_tool_sheet};
use super::*;
use crate::agent::test_support::agent;
use crate::agent::transcript::{AttachmentId, ToolItem, ToolKind, ToolStatus};
use crate::server::agent::AttachmentChunk;

/// The text a press on the one copy button drawn (`code-block-copy`) writes.
fn copy_the_one(f: &mut Fixture) -> Option<String> {
    f.cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
    let button = f.cx.debug_bounds("code-block-copy").expect("a copy button is drawn");
    f.cx.simulate_click(button.center(), Modifiers::none());
    f.settle();
    f.cx.read_from_clipboard().and_then(|item| item.text())
}

/// The text a press on the named button writes.
fn copy_named(f: &mut Fixture, name: &str) -> Option<String> {
    f.cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
    f.press(name);
    f.cx.read_from_clipboard().and_then(|item| item.text())
}

/// A fence of 3,000 lines of JSON: more than the highlight covers.
fn long_json() -> String {
    let body: String = (0..3_000).map(|n| format!("  \"k{n}\": {n},\n")).collect();
    format!("{{\n{body}}}\n")
}

/// A reply's fence: copied exactly while it streams (the text so far),
/// again once more arrived, and whole when only part of it is coloured.
#[test]
fn a_replys_fence_copies_its_code_while_it_streams_and_when_only_part_is_coloured() {
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), working(), added(2, agent("Here:\n\n```rust\nfn a() {\n"))]);
    assert_eq!(copy_named(&mut f, "copy-code:2.1.0").as_deref(), Some("fn a() {\n"), "while it streams");
    f.feed(&[Event::Appended { id: EntryId(2), text: "    b();\n}\n```\n".into() }]);
    assert_eq!(copy_named(&mut f, "copy-code:2.1.0").as_deref(), Some("fn a() {\n    b();\n}\n"));
    let mut f = fixture();
    let json = long_json();
    conversation(&mut f, &format!("```json\n{json}```"));
    // The block is taller than the view, which follows the end: up to its header.
    for _ in 0..500 {
        if f.hit("copy-code:2.0.0").is_ok() {
            break;
        }
        page_up(&mut f);
    }
    assert_eq!(copy_named(&mut f, "copy-code:2.0.0").as_deref(), Some(json.as_str()), "3,000 lines, 2,000 coloured");
}

/// Fences nested in a list and in a quote each have their button.
#[test]
fn a_fence_in_a_list_or_a_quote_copies_its_code() {
    let mut f = fixture();
    conversation(&mut f, "- item\n\n  ```python\n  def b(): pass\n  ```\n\n> ```rust\n> fn q() {}\n> ```\n");
    let names: Vec<String> = f.hit_names().into_iter().filter(|name| name.starts_with("copy-code:2.")).collect();
    assert_eq!(names.len(), 2, "one button a fence: {names:?}");
    let copied: Vec<_> = names.iter().map(|name| copy_named(&mut f, name)).collect();
    assert_eq!(copied, [Some("def b(): pass\n".to_string()), Some("fn q() {}\n".to_string())]);
}

/// An open thought's fence.
#[test]
fn a_thoughts_fence_copies_its_code() {
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), added(2, Entry::Thought { text: "```python\ndef a(): pass\n```".into() })]);
    f.press("thought:2");
    assert_eq!(copy_named(&mut f, "copy-code:2.0.0").as_deref(), Some("def a(): pass\n"));
}

/// A tool call's text item with a fence, in the call's sheet.
#[test]
fn a_tool_texts_fence_copies_its_code_from_the_sheet() {
    let mut f = fixture();
    let text = ToolItem::Text { text: "```rust\nfn main() {}\n```".into(), cut: false };
    f.feed(&[ready(), added(1, user("go")), added(2, call_with("c1", "Plan", ToolKind::Think, ToolStatus::Completed, vec![text]))]);
    open_tool_sheet(&mut f);
    assert_eq!(copy_the_one(&mut f).as_deref(), Some("fn main() {}\n"));
}

/// A file change's diff: its header's button copies the change as unified
/// diff text, in the sheet and in the permission request, with no colour
/// and no line numbers.
#[test]
fn a_diff_copies_its_unified_text_from_the_sheet_and_the_request() {
    let want = "--- /p/main.rs\n+++ /p/main.rs\n@@ -1,1 +1,1 @@\n-let a = 1;\n+let a = 2;\n";
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), working(), added(2, edit("/p/main.rs", "let a = 1;", "let a = 2;"))]);
    open_tool_sheet(&mut f);
    assert_eq!(copy_the_one(&mut f).as_deref(), Some(want), "the sheet");
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), working(), added(2, edit("/p/main.rs", "let a = 1;", "let a = 2;"))]);
    f.feed(&[Event::Turn { state: TurnState::Blocked }, added(3, permission())]);
    assert_eq!(copy_the_one(&mut f).as_deref(), Some(want), "the request");
}

/// A command's output: the whole of it from its sheet, though a request
/// shows only its last lines (`Show all`), and the same from the request.
#[test]
fn a_commands_output_copies_all_of_it_from_the_sheet_and_the_request() {
    let output = lines_of(400);
    let call = |status| call_with("call_1", "Read log", ToolKind::Read, status, vec![cargo_output(&output)]);
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), added(2, call(ToolStatus::Completed))]);
    open_tool_sheet(&mut f);
    let whole = f.cx.debug_bounds("code-block-code").expect("the sheet's output").size.height;
    assert_eq!(copy_the_one(&mut f).as_deref(), Some(output.as_str()), "the sheet");
    let mut f = fixture();
    f.feed(&[ready(), added(1, user("go")), working(), added(2, call(ToolStatus::InProgress))]);
    f.feed(&[Event::Turn { state: TurnState::Blocked }, added(3, permission())]);
    let cut = f.cx.debug_bounds("code-block-code").expect("the request's output").size.height;
    assert!(cut < whole, "the request draws its last lines only: {cut:?} of {whole:?}");
    assert_eq!(copy_the_one(&mut f).as_deref(), Some(output.as_str()), "the request");
}

/// A call's raw input, shown when it has no content.
#[test]
fn a_raw_value_copies_its_text() {
    let mut f = fixture();
    let mut call = call_with("c1", "Patch", ToolKind::Edit, ToolStatus::Completed, Vec::new());
    if let Entry::Tool { input, .. } = &mut call {
        *input = Some("*** Begin Patch\n+fn a() {}\n*** End Patch".into());
    }
    f.feed(&[ready(), added(1, user("go")), added(2, call)]);
    open_tool_sheet(&mut f);
    assert_eq!(copy_the_one(&mut f).as_deref(), Some("*** Begin Patch\n+fn a() {}\n*** End Patch"));
}

/// A command that runs over several lines is drawn as code of its own
/// (a one-line title is the line's text, not code).
#[test]
fn a_multi_line_command_copies_the_whole_command() {
    let mut f = fixture();
    let call = call_with("call_1", "cd src\ncargo test --all", ToolKind::Execute, ToolStatus::InProgress, Vec::new());
    f.feed(&[ready(), added(1, user("go")), working(), added(2, call)]);
    f.feed(&[Event::Turn { state: TurnState::Blocked }, added(3, permission())]);
    assert_eq!(copy_the_one(&mut f).as_deref(), Some("cd src\ncargo test --all"));
}

/// Codex's Guardian review: its report (a text item) is drawn as code.
#[test]
fn a_reviews_report_copies_its_text() {
    let mut f = fixture();
    let report = ToolItem::Text { text: "Checked the patch.\nNo risk found.".into(), cut: false };
    let mut call = call_with("c1", "Review", ToolKind::Think, ToolStatus::Completed, vec![report]);
    if let Entry::Tool { input, .. } = &mut call {
        *input = Some(r#"{"review":{"status":"approved","riskLevel":"low"}}"#.into());
    }
    f.feed(&[ready(), added(1, user("go")), added(2, call)]);
    open_tool_sheet(&mut f);
    assert_eq!(copy_the_one(&mut f).as_deref(), Some("Checked the patch.\nNo risk found."));
}

/// A plan written as Markdown, with a fence in it.
#[test]
fn a_plans_fence_copies_its_code() {
    use crate::agent::transcript::{Plan, PlanBody};
    let mut f = fixture();
    let body = PlanBody::Markdown { text: "Steps:\n\n```rust\nfn plan() {}\n```\n".into(), path: None, cut: false };
    f.feed(&[ready(), Event::Plan { plan: Plan { id: String::new(), body } }]);
    let title = f.cx.debug_bounds("trace-title").expect("the plan's title");
    f.cx.simulate_click(title.center(), Modifiers::none());
    f.settle();
    assert_eq!(copy_the_one(&mut f).as_deref(), Some("fn plan() {}\n"));
    // It is drawn plain (the user's answer of 2026-12-23): nothing asks for it.
    assert!(meter(f.cx).0.is_empty());
}

/// The opened text attachment's sheet.
#[test]
fn an_opened_attachments_code_copies_its_text() {
    let mut f = fixture();
    let text = "def a():\n    return 1\n";
    let kept = Attachment::Text { id: AttachmentId(1), name: "main.py".into(), bytes: text.len() as u64, at: None };
    f.feed(&[ready(), added(1, Entry::User { text: "see".into(), attachments: vec![kept], point: None, steered: false })]);
    let row = f.cx.debug_bounds("agent-attached-text").expect("the attachment");
    f.cx.simulate_click(row.center(), Modifiers::none());
    f.settle();
    let request = f.zone.last_request();
    f.zone.sink.attachment(request, AttachmentChunk { id: 1, offset: 0, total: text.len() as u64, data: text.as_bytes().to_vec() });
    f.settle();
    assert_eq!(copy_the_one(&mut f).as_deref(), Some(text));
}
