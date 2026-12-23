//! A subagent's pending permission request as the main conversation draws it
//! (OpenSpec change `agents-breadcrumb-menus`, decision 4): the request's
//! block, titled with the subagent's name, with its tool call's detail
//! inside it as the subagent's own conversation would show it, and the
//! texts its copy buttons copy. Built once when the main transcript's asks
//! are absorbed, outside the lock, so drawing builds nothing (`process
//! R14`).
//!
//! A whole pure module (`fcis R1`–`R3`): plain values in and out.

use std::sync::Arc;

use brindle_ui::{Inline, RichBlock};
use gpui::SharedString;

use crate::agent::markdown;
use crate::agent::tool::{self, DetailPart};
use crate::agent::transcript::{Ask, Child, Entry, EntryId, ThreadId, ToolItem, ToolKind};

use super::list::blocks::{Block, BlockBody, Inset, Rich, ShownPart, buttons, permission_description};

/// What a request's detail says when its call's entry isn't held any more
/// (the subagent's log was trimmed, or the call was too large): it names
/// the call, so the person knows to look in the subagent's conversation.
pub const CALL_GONE: &str = "The call's details aren't held here. Open the subagent's conversation to see them.";

/// One subagent request, as the main conversation draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskRow {
    pub thread: ThreadId,
    /// The request's entry in the subagent's log; with the thread, its
    /// identity (`types R3`).
    pub entry: EntryId,
    /// The subagent's name.
    pub name: String,
    /// The request as a block of the main conversation: a pending
    /// `BlockBody::Permission`, whose parts' entry is the request's.
    pub block: Block,
    /// What each copy button of the detail copies, by item.
    pub copies: Vec<(usize, String)>,
    /// How many times the block changed while the request waited, so a
    /// list that drew it before draws it again.
    pub rev: u32,
}

impl AskRow {
    /// The row's key and revision, which the list's tail holds.
    pub fn key(&self) -> (ThreadId, EntryId, u32) {
        (self.thread, self.entry, self.rev)
    }

    /// The text a copy button of detail item `item` copies.
    pub fn copy_text(&self, item: usize) -> Option<&str> {
        self.copies.iter().find(|(own, _)| *own == item).map(|(_, text)| text.as_str())
    }
}

/// The request's title (decision 4): the subagent named, then what it asks:
/// `Explore asks to run npm test` for a command, `Plan asks: Edit src/a.rs`
/// for anything else.
pub fn ask_title(name: &str, title: &str, kind: Option<ToolKind>) -> String {
    let title = title.trim();
    match kind {
        Some(ToolKind::Execute) if !title.is_empty() => format!("{name} asks to run {title}"),
        Some(_) | None if !title.is_empty() => format!("{name} asks: {title}"),
        Some(_) | None => format!("{name} asks permission"),
    }
}

/// The rows for `asks`, oldest first, the subagents named from `children`
/// (a subagent the session no longer holds is `Subagent`); `before`, the
/// rows drawn before, give each one that stays its revision, one more when
/// its block changed.
pub fn ask_rows(children: &[Child], asks: &[Ask], before: &[AskRow]) -> Vec<AskRow> {
    asks.iter()
        .filter_map(|ask| {
            let Entry::Permission { title, options, outcome: None, description, .. } = &ask.request else { return None };
            let name = children.iter().find(|child| child.thread == ask.thread).map_or("Subagent", |child| child.name.as_str());
            let call = ask.call.as_ref();
            let kind = match call {
                Some(Entry::Tool { kind, .. }) => Some(*kind),
                Some(_) | None => None,
            };
            let review = call.is_some_and(|call| tool::review(call).is_some());
            let summary = call.and_then(|call| tool::review(call).as_ref().map(tool::review_words).or_else(|| tool::summary(call)));
            let mut detail: Vec<ShownPart> = call.map(|call| shown(ask.entry, call)).unwrap_or_default();
            // A request that names a call whose entry isn't held says so,
            // rather than show nothing.
            if call.is_none() && request_names_call(&ask.request) {
                detail.push(ShownPart {
                    entry: ask.entry,
                    part: DetailPart::Mark { text: SharedString::from(CALL_GONE) },
                    text: Arc::from([]),
                });
            }
            let copies = call.map(copies).unwrap_or_default();
            let block = Block {
                entry: ask.entry,
                part: 0,
                start: 0,
                last: true,
                body: BlockBody::Permission {
                    title: ask_title(name, title, kind).into(),
                    description: permission_description(description.as_deref(), summary.as_ref()),
                    options: buttons(options),
                    outcome: None,
                    detail: detail.into(),
                    shows: None,
                    call: kind.map(|kind| (kind, review)),
                },
                inset: Inset::None,
            };
            let rev = match before.iter().find(|row| row.thread == ask.thread && row.entry == ask.entry) {
                Some(old) if old.block == block => old.rev,
                Some(old) => old.rev.wrapping_add(1),
                None => 0,
            };
            Some(AskRow { thread: ask.thread, entry: ask.entry, name: name.to_string(), block, copies, rev })
        })
        .collect()
}

/// Whether the request names a tool call.
fn request_names_call(request: &Entry) -> bool {
    match request {
        Entry::Permission { call, .. } => call.is_some(),
        Entry::User { .. }
        | Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Tool { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_)
        | Entry::Compaction { .. } => false,
    }
}

/// `call`'s detail parts as a pending request shows them, its text items
/// rendered, each part's entry the request's `id`.
fn shown(id: EntryId, call: &Entry) -> Vec<ShownPart> {
    let items: &[ToolItem] = match call {
        Entry::Tool { content, .. } => content,
        Entry::User { .. }
        | Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_)
        | Entry::Compaction { .. } => &[],
    };
    tool::detail(call)
        .into_iter()
        .map(|part| {
            let text: Rich = match &part {
                DetailPart::Text { item } => match items.get(*item) {
                    Some(ToolItem::Text { text, .. }) => render(text),
                    Some(ToolItem::Diff(_) | ToolItem::Output(_)) | None => Arc::from([]),
                },
                DetailPart::Title { .. }
                | DetailPart::Report { .. }
                | DetailPart::Diff { .. }
                | DetailPart::Output { .. }
                | DetailPart::Locations { .. }
                | DetailPart::Raw { .. }
                | DetailPart::Mark { .. } => Arc::from([]),
            };
            ShownPart { entry: id, part, text }
        })
        .collect()
}

/// A text item's Markdown, rendered whole; plain if the renderer panics, as
/// the zone's own tool texts are.
fn render(source: &str) -> Rich {
    match std::panic::catch_unwind(|| markdown::render_whole(source)) {
        Ok(parts) => parts.into_iter().map(|part| part.block).collect(),
        Err(_) => Arc::from([Arc::new(RichBlock::Paragraph(Inline::plain(source.to_string())))]),
    }
}

/// What the call's items copy: a diff as a unified diff, an output as its
/// text, a text item as its source.
fn copies(call: &Entry) -> Vec<(usize, String)> {
    match call {
        Entry::Tool { content, .. } => content.iter().enumerate().map(|(item, content)| (item, tool::copy_text(content))).collect(),
        Entry::User { .. }
        | Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_)
        | Entry::Compaction { .. } => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::{ChildState, PermissionKind, PermissionOption, ToolStatus};

    fn child(thread: u32, name: &str) -> Child {
        Child { thread: ThreadId(thread), parent: None, name: name.into(), task: String::new(), call: None, state: ChildState::Blocked }
    }

    fn request(call: Option<&str>) -> Entry {
        Entry::Permission {
            call: call.map(str::to_string),
            title: "npm test".into(),
            options: vec![
                PermissionOption { id: "allow".into(), name: "Allow once".into(), kind: PermissionKind::AllowOnce },
                PermissionOption { id: "reject".into(), name: "Deny".into(), kind: PermissionKind::RejectOnce },
            ],
            outcome: None,
            description: None,
        }
    }

    fn tool_call(call: &str, kind: ToolKind, title: &str) -> Entry {
        Entry::Tool {
            call: call.into(),
            title: title.into(),
            kind,
            status: ToolStatus::Pending,
            content: Vec::new(),
            more: 0,
            locations: Vec::new(),
            input: None,
            result: None,
            hint: None,
            backgrounded: false,
        }
    }

    fn ask(thread: u32, entry: u64, call: Option<Entry>) -> Ask {
        Ask { thread: ThreadId(thread), entry: EntryId(entry), request: request(Some("c1")), call }
    }

    fn permission(row: &AskRow) -> (&str, usize, usize) {
        let BlockBody::Permission { title, options, detail, .. } = &row.block.body else { panic!("{:?}", row.block) };
        (title, options.len(), detail.len())
    }

    /// The title names the subagent and what it asks: a command by its
    /// words, anything else after a colon.
    #[test]
    fn the_title_names_the_subagent_and_what_it_asks() {
        assert_eq!(ask_title("Explore", "npm test", Some(ToolKind::Execute)), "Explore asks to run npm test");
        assert_eq!(ask_title("Plan", "Edit src/a.rs", Some(ToolKind::Edit)), "Plan asks: Edit src/a.rs");
        assert_eq!(ask_title("Plan", "Edit src/a.rs", None), "Plan asks: Edit src/a.rs");
        assert_eq!(ask_title("Plan", "  ", None), "Plan asks permission");
    }

    /// Two subagents asking give two rows, oldest first, each a pending
    /// request naming its subagent, both options; the same entry number in
    /// two subagents' logs stays two rows.
    #[test]
    fn two_subagents_asking_are_two_rows_in_order() {
        let children = [child(1, "Explore"), child(2, "Plan")];
        let call = tool_call("c1", ToolKind::Execute, "npm test");
        let rows = ask_rows(&children, &[ask(2, 4, None), ask(1, 4, Some(call))], &[]);
        assert_eq!(rows.iter().map(|row| (row.thread.0, row.entry.0)).collect::<Vec<_>>(), [(2, 4), (1, 4)]);
        assert_eq!(permission(&rows[0]).0, "Plan asks: npm test", "no call held: the request's title alone");
        assert_eq!(permission(&rows[1]).0, "Explore asks to run npm test");
        assert_eq!(permission(&rows[1]).1, 2);
    }

    /// A request that names a call whose entry isn't held says so in its
    /// detail, rather than show nothing.
    #[test]
    fn a_call_that_is_gone_is_said() {
        let rows = ask_rows(&[child(1, "Explore")], &[ask(1, 4, None)], &[]);
        let BlockBody::Permission { detail, .. } = &rows[0].block.body else { panic!() };
        assert!(matches!(detail.as_ref(), [ShownPart { part: DetailPart::Mark { text }, .. }] if text.as_ref() == CALL_GONE), "{detail:?}");
    }

    /// An answered request, and one whose subagent the session doesn't hold,
    /// draw as what they are.
    #[test]
    fn an_unheld_subagent_is_named_subagent_and_an_answered_request_has_no_row() {
        let rows = ask_rows(&[], &[ask(9, 4, None)], &[]);
        assert!(permission(&rows[0]).0.starts_with("Subagent asks"));
        let mut answered = ask(9, 4, None);
        if let Entry::Permission { outcome, .. } = &mut answered.request {
            *outcome = Some(crate::agent::transcript::PermissionOutcome::Cancelled);
        }
        assert!(ask_rows(&[], &[answered], &[]).is_empty());
    }

    /// A row that stays keeps its revision while its block is the same, and
    /// A diff in the request's call is shown inside the request, as for a
    /// request of the main conversation: the row's detail holds a diff part.
    #[test]
    fn a_diff_in_the_call_is_shown_inside_the_request() {
        use crate::agent::model::harness::diff_item;
        let mut call = tool_call("c1", ToolKind::Edit, "Edit src/a.rs");
        if let Entry::Tool { content, .. } = &mut call {
            content.push(diff_item("src/a.rs"));
        }
        let rows = ask_rows(&[child(1, "Plan")], &[ask(1, 4, Some(call))], &[]);
        let BlockBody::Permission { detail, .. } = &rows[0].block.body else { panic!("{:?}", rows[0].block) };
        assert!(detail.iter().any(|part| matches!(part.part, DetailPart::Diff { .. })), "{} parts", detail.len());
    }

    /// takes the next when the call changed under it.
    #[test]
    fn a_changed_call_moves_the_revision_and_the_same_one_doesnt() {
        let children = [child(1, "Explore")];
        let first = ask_rows(&children, &[ask(1, 4, Some(tool_call("c1", ToolKind::Execute, "npm test")))], &[]);
        assert_eq!(first[0].rev, 0);
        let same = ask_rows(&children, &[ask(1, 4, Some(tool_call("c1", ToolKind::Execute, "npm test")))], &first);
        assert_eq!(same[0].rev, 0);
        let changed = ask_rows(&children, &[ask(1, 4, Some(tool_call("c1", ToolKind::Edit, "npm test")))], &first);
        assert_eq!(changed[0].rev, 1);
        assert_eq!(changed[0].key(), (ThreadId(1), EntryId(4), 1));
    }
}
