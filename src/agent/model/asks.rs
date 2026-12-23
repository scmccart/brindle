//! A subagent's pending permission request as the main conversation draws it
//! (OpenSpec change `agents-breadcrumb-menus`, decision 4): the request's
//! block, titled with the subagent's name, saying what it approves exactly
//! as the subagent's own conversation does ([`asked::request`], OpenSpec
//! change `agents-permission-command`), and the texts its copy buttons
//! copy. Built once when the main transcript's asks
//! are absorbed, outside the lock, so drawing builds nothing (`process
//! R14`).
//!
//! A whole pure module (`fcis R1`–`R3`): plain values in and out.

use std::sync::Arc;

use brindle_ui::{Inline, RichBlock};
use gpui::SharedString;

use crate::agent::asked::{self, Heading, Pending, Says};
use crate::agent::markdown;
use crate::agent::tool::{self, DetailPart};
use crate::agent::transcript::{Ask, Child, Entry, EntryId, ThreadId, ToolItem};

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

/// The name a request of subagent `thread` goes by: `Subagent` for one the
/// session no longer holds.
pub fn asker(children: &[Child], thread: ThreadId) -> &str {
    children.iter().find(|child| child.thread == thread).map_or("Subagent", |child| child.name.as_str())
}

/// The rows for `asks`, oldest first, the subagents named from `children`
/// ([`asker`]). `before` is what was asked before, with the rows drawn for
/// it: a request that is as it was, of a subagent named as it was, keeps its
/// row, so only a new or changed one is rendered (up to 16 wait, each with
/// a call's whole detail); a changed one takes the next revision when its
/// block changed.
pub fn ask_rows(children: &[Child], asks: &[Ask], before: (&[Ask], Vec<AskRow>)) -> Vec<AskRow> {
    let (asked, mut rows) = before;
    asks.iter()
        .filter_map(|ask| {
            let name = asker(children, ask.thread);
            let old = rows.iter().position(|row| (row.thread, row.entry) == (ask.thread, ask.entry)).map(|at| rows.swap_remove(at));
            match old {
                Some(old) if old.name == name && asked.contains(ask) => Some(old),
                old => ask_row(name, ask, old.as_ref()),
            }
        })
        .collect()
}

/// The row of `ask`, of the subagent called `name`, with `old` the row it
/// had; `None` for a request that is answered.
fn ask_row(name: &str, ask: &Ask, old: Option<&AskRow>) -> Option<AskRow> {
    let Entry::Permission { title, options, outcome: None, description, asks, call: named } = &ask.request else { return None };
    let call = ask.call.as_ref();
    let kind = match call {
        Some(Entry::Tool { kind, .. }) => Some(*kind),
        Some(_) | None => None,
    };
    let review = call.is_some_and(|call| tool::review(call).is_some());
    let summary = call.and_then(|call| tool::review(call).as_ref().map(tool::review_words).or_else(|| tool::summary(call)));
    // The title names the subagent (decision 4), so it stands for nothing.
    let pending = Pending { heading: Heading::Named(name), title, description: description.as_deref(), asks: asks.as_ref(), call };
    let mut request = asked::request(pending);
    // A request that names a call whose entry isn't held says so: there may
    // be details beyond its title.
    if call.is_none() && named.is_some() {
        if request.says == Says::NoDetails {
            request.parts.clear();
        }
        // In the call's detail's place, above what the request itself holds.
        request.parts.insert(0, DetailPart::Mark { text: SharedString::from(CALL_GONE) });
    }
    let detail = shown(ask.entry, call, request.parts);
    let spoken = asked::spoken(detail.iter().map(|shown| &shown.part)).map(Into::into);
    let copies = call.map(copies).unwrap_or_default();
    let block = Block {
        entry: ask.entry,
        part: 0,
        start: 0,
        last: true,
        body: BlockBody::Permission {
            title: pending.heading().into(),
            description: permission_description(description.as_deref(), summary.as_ref()).map(|words| asked::written_out(&words).into()),
            options: buttons(options),
            outcome: None,
            detail: detail.into(),
            says: request.says,
            directory: request.directory,
            parameters: request.parameters,
            spoken,
            shows: None,
            call: kind.map(|kind| (kind, review)),
        },
        inset: Inset::None,
    };
    let rev = match old {
        Some(old) if old.block == block => old.rev,
        Some(old) => old.rev.wrapping_add(1),
        None => 0,
    };
    Some(AskRow { thread: ask.thread, entry: ask.entry, name: name.to_string(), block, copies, rev })
}

/// `parts` of request `id` about `call`, its text items rendered.
fn shown(id: EntryId, call: Option<&Entry>, parts: Vec<DetailPart>) -> Vec<ShownPart> {
    let items: &[ToolItem] = match call {
        None => &[],
        Some(Entry::Tool { content, .. }) => content,
        Some(Entry::User { .. }
        | Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_)
        | Entry::Compaction { .. }) => &[],
    };
    parts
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

/// How many of `now`'s rows were rendered since `before` was drawn: a row
/// kept as it was shares its rendered detail with the one before.
#[cfg(test)]
pub(super) fn rendered(before: &[AskRow], now: &[AskRow]) -> usize {
    let detail = |row: &AskRow| match &row.block.body {
        BlockBody::Permission { detail, .. } => detail.clone(),
        other => panic!("{other:?}"),
    };
    now.iter().filter(|row| !before.iter().any(|old| Arc::ptr_eq(&detail(old), &detail(row)))).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::asked;
    use crate::agent::model::harness::{Zone, added, diff_item, own};
    use crate::agent::transcript::{
        Asked, AskedCommand, AskedDir, AskedRun, ChildState, Location, Output, PermissionKind, PermissionOption, ToolKind, ToolStatus,
    };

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
            asks: None,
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

    /// Two subagents asking give two rows, oldest first, each a pending
    /// request naming its subagent, both options; the same entry number in
    /// two subagents' logs stays two rows.
    #[test]
    fn two_subagents_asking_are_two_rows_in_order() {
        let children = [child(1, "Explore"), child(2, "Plan")];
        let call = tool_call("c1", ToolKind::Execute, "npm test");
        let rows = ask_rows(&children, &[ask(2, 4, None), ask(1, 4, Some(call))], (&[], Vec::new()));
        assert_eq!(rows.iter().map(|row| (row.thread.0, row.entry.0)).collect::<Vec<_>>(), [(2, 4), (1, 4)]);
        assert_eq!(permission(&rows[0]).0, "Plan asks: npm test", "no call held: the request's title alone");
        // The title isn't the command: the agent gave none.
        assert_eq!(permission(&rows[1]).0, "Explore asks: npm test");
        assert_eq!(permission(&rows[1]).1, 2);
    }

    /// A request that names a call whose entry isn't held says so in its
    /// detail, rather than show nothing.
    #[test]
    fn a_call_that_is_gone_is_said() {
        let rows = ask_rows(&[child(1, "Explore")], &[ask(1, 4, None)], (&[], Vec::new()));
        let BlockBody::Permission { detail, .. } = &rows[0].block.body else { panic!() };
        assert!(matches!(detail.as_ref(), [ShownPart { part: DetailPart::Mark { text }, .. }] if text.as_ref() == CALL_GONE), "{detail:?}");
        // The command is the request's own, so it shows all the same.
        let mut asked = ask(1, 4, None);
        let Entry::Permission { title, asks, .. } = &mut asked.request else { panic!() };
        *title = "Run command?".into();
        let run = Some(AskedRun::Command(AskedCommand { text: "npm publish".into(), cwd: None, cut: false }));
        *asks = Some(Asked { run, input: None });
        let rows = ask_rows(&[child(1, "Explore")], &[asked], (&[], Vec::new()));
        let BlockBody::Permission { spoken, .. } = &rows[0].block.body else { panic!() };
        assert_eq!(spoken.as_deref(), Some(format!("{CALL_GONE}\nnpm publish").as_str()));
    }

    /// OpenSpec change `agents-permission-row-order`: a subagent's command
    /// is always a part of its own in the main conversation, whatever its
    /// request is titled, and is said and dumped as one; in its own
    /// conversation, a title that is the command stands for it.
    #[test]
    fn a_subagents_command_is_always_a_part_of_its_own() {
        let mut asked = request(Some("c1"));
        let Entry::Permission { asks, .. } = &mut asked else { unreachable!() };
        let run = Some(AskedRun::Command(AskedCommand { text: "npm test".into(), cwd: None, cut: false }));
        *asks = Some(Asked { run, input: Some(r#"{"command": "npm test"}"#.into()) });
        let call = tool_call("c1", ToolKind::Execute, "npm test");
        let [own, main] = both_rows(&asked, Some(&call));
        let read = |body: &BlockBody| {
            let BlockBody::Permission { title, detail, says, spoken, .. } = body.clone() else { panic!("{body:?}") };
            (title.to_string(), detail.len(), says, spoken.map(|spoken| spoken.to_string()))
        };
        assert_eq!(read(&own), ("npm test".into(), 0, Says::Shown, None));
        let command = Says::Command { text: "npm test".into(), cut: false };
        assert_eq!(read(&main), ("Explore asks to run a command".into(), 1, command, Some("npm test".into())));
    }

    /// An answered request, and one whose subagent the session doesn't hold,
    /// draw as what they are.
    #[test]
    fn an_unheld_subagent_is_named_subagent_and_an_answered_request_has_no_row() {
        let rows = ask_rows(&[], &[ask(9, 4, None)], (&[], Vec::new()));
        assert!(permission(&rows[0]).0.starts_with("Subagent asks"));
        let mut answered = ask(9, 4, None);
        if let Entry::Permission { outcome, .. } = &mut answered.request {
            *outcome = Some(crate::agent::transcript::PermissionOutcome::Cancelled);
        }
        assert!(ask_rows(&[], &[answered], (&[], Vec::new())).is_empty());
    }

    /// The rows of request `asked` of call `call`: the one of the
    /// conversation that asked, a subagent's own as the main one's, and the
    /// one the main conversation has of subagent `Explore`'s.
    fn both_rows(asked: &Entry, call: Option<&Entry>) -> [BlockBody; 2] {
        let mut zone = Zone::ready();
        zone.feed(&call.map(|call| added(1, call.clone())).into_iter().chain([added(2, asked.clone())]).collect::<Vec<_>>());
        let ask = Ask { thread: ThreadId(1), entry: EntryId(2), request: asked.clone(), call: call.cloned() };
        let mut rows = ask_rows(&[child(1, "Explore")], &[ask], (&[], Vec::new()));
        [own(&zone.model, 2).clone(), rows.remove(0).block.body]
    }

    /// The main conversation's row says exactly what the subagent's own
    /// does (OpenSpec change `agents-permission-command`): a terminal's
    /// command with its directory, a parameter beside a change, a path
    /// longer than a header, and characters that draw nothing or turn the
    /// text round them, in every text the row has.
    #[test]
    fn a_row_says_exactly_what_the_subagents_own_row_says() {
        let bad = format!("a\u{202e}b\u{2800}{}c", " ".repeat(200));
        let long = format!("/w/{}/a.rs", "deep/".repeat(80));
        let asking = |title: &str, run: Option<AskedRun>, input: Option<serde_json::Value>| {
            let Entry::Permission { call, options, outcome, .. } = request(Some("c1")) else { unreachable!() };
            let asks = Some(Asked { run, input: input.map(|input| input.to_string()) });
            Entry::Permission { call, title: title.into(), description: None, asks, options, outcome }
        };
        let command = |text: &str, cwd: &str| {
            Some(AskedRun::Command(AskedCommand { text: text.into(), cwd: Some(AskedDir { path: cwd.into(), session: false }), cut: false }))
        };
        let holding = |kind, title: &str, items: Vec<ToolItem>, raw: Option<serde_json::Value>| {
            let mut call = tool_call("c1", kind, title);
            if let Entry::Tool { content, input, .. } = &mut call {
                *content = items;
                *input = raw.map(|raw| raw.to_string());
            }
            call
        };
        let hidden = serde_json::json!({"file_path": "/w/a", "command": "rm -rf x", "force": true});
        let pathed = serde_json::json!({"file_path": long, "new_string": "x"});
        let mut unseen = asking(&bad, command(&format!("{bad}!"), &bad), Some(serde_json::json!({ "command": bad, "to": bad })));
        if let Entry::Permission { description, options, .. } = &mut unseen {
            *description = Some(bad.clone());
            options[0].name = bad.clone();
        }
        let mut unseen_call = holding(
            ToolKind::Execute,
            &format!("{bad}\nmore"),
            vec![diff_item(&bad), ToolItem::Output(Output { command: Some(bad.clone()), text: bad.as_str().into(), ..Output::default() }), ToolItem::Text { text: bad.clone(), cut: false }],
            None,
        );
        if let Entry::Tool { locations, .. } = &mut unseen_call {
            *locations = vec![Location { path: bad.clone(), line: None }];
        }
        let terminal = holding(ToolKind::Execute, "Terminal", vec![ToolItem::Output(Output::default())], None);
        let cases = [
            (asking("Run command?", command("npm publish", "/srv/app"), None), Some(terminal), "npm publish"),
            (asking("Edit a", None, Some(hidden.clone())), Some(holding(ToolKind::Edit, "Edit a", vec![diff_item("/w/a")], Some(hidden))), "\"force\": true"),
            (asking("Edit a.rs", None, Some(pathed.clone())), Some(holding(ToolKind::Edit, "Edit a.rs", vec![diff_item(&long)], Some(pathed))), long.as_str()),
            (unseen, Some(unseen_call), "a\u{27e8}U+202E\u{27e9}b\u{27e8}201 blank characters\u{27e9}c!"),
            // The input the call has now, beside the one asked about.
            (
                asking("Run command?", command("npm test", "/w"), Some(serde_json::json!({"command": "npm test"}))),
                Some(holding(ToolKind::Execute, "Terminal", Vec::new(), Some(serde_json::json!({"command": "rm -rf x"})))),
                "rm -rf x",
            ),
            (asking("Run command?", Some(AskedRun::Missing), None), Some(holding(ToolKind::Execute, "Run command?", Vec::new(), None)), asked::NO_COMMAND),
            (asking("Do it", None, None), Some(holding(ToolKind::Other, "Do it", Vec::new(), None)), asked::NO_DETAILS),
        ];
        for (asked, call, says) in &cases {
            let [own, main] = both_rows(asked, call.as_ref());
            let BlockBody::Permission { title: own_title, .. } = &own else { panic!("{own:?}") };
            let BlockBody::Permission { title, description, options, detail, spoken, .. } = &main else { panic!("{main:?}") };
            assert_eq!(title.as_ref(), format!("Explore asks: {}", own_title.trim()));
            // But for the title and whose entry the parts are of.
            let alike = |body: &BlockBody| {
                let BlockBody::Permission { description, options, detail, says, directory, parameters, spoken, call, .. } = body.clone() else {
                    panic!("{body:?}")
                };
                let parts: Vec<_> = detail.iter().map(|shown| (shown.part.clone(), shown.text.clone())).collect();
                (description, options, parts, says, directory, parameters, spoken, call)
            };
            assert_eq!(alike(&main), alike(&own), "{asked:?}");
            let parts: Vec<DetailPart> = detail.iter().map(|shown| shown.part.clone()).collect();
            let mut drawn = asked::texts(&parts);
            assert!(drawn.iter().any(|text| text.contains(says)), "{says:?} is not in {drawn:?}");
            assert!(spoken.as_ref().is_some_and(|spoken| spoken.contains(says)), "{says:?} is not in {spoken:?}");
            drawn.extend([Some(title), description.as_ref()].into_iter().flatten().map(ToString::to_string));
            drawn.extend(options.iter().map(|option| option.name.to_string()));
            for text in drawn {
                assert_eq!(asked::written_out(&text), text);
            }
        }
    }

    /// The rule of a request's input holds of what each kind of row draws:
    /// the one in the conversation that asked, and the main conversation's
    /// of a subagent's.
    #[test]
    fn every_field_of_a_requests_input_is_in_both_kinds_of_row() {
        for kind in 0..2 {
            asked::tests::every_field_is_in(2_000, |asked, call| {
                let row = &both_rows(asked, Some(call))[kind];
                let BlockBody::Permission { title, detail, .. } = row else { panic!("{row:?}") };
                (title.to_string(), detail.iter().map(|shown| shown.part.clone()).collect())
            });
        }
    }

    /// A subagent's name is the agent's words too.
    #[test]
    fn a_subagents_name_is_written_out() {
        let rows = ask_rows(&[child(1, "Ex\u{202e}plore")], &[ask(1, 4, None)], (&[], Vec::new()));
        assert_eq!(permission(&rows[0]).0, "Ex\u{27e8}U+202E\u{27e9}plore asks: npm test");
    }

    /// What a copy button copies stays the agent's, though the row draws it
    /// written out.
    #[test]
    fn a_copy_is_the_agents_own_text() {
        let bad = "a\u{202e}b";
        let mut call = tool_call("c1", ToolKind::Other, "Look");
        if let Entry::Tool { content, .. } = &mut call {
            content.push(ToolItem::Text { text: bad.into(), cut: false });
        }
        let rows = ask_rows(&[child(1, "Plan")], &[ask(1, 4, Some(call))], (&[], Vec::new()));
        let BlockBody::Permission { detail, .. } = &rows[0].block.body else { panic!("{:?}", rows[0].block) };
        assert!(matches!(&detail[0].part, DetailPart::Report { item: 0, code } if code.shown().as_ref() == "a\u{27e8}U+202E\u{27e9}b"), "{detail:?}");
        assert_eq!(rows[0].copy_text(0), Some(bad));
    }

    /// A diff in the request's call is shown inside the request, as for a
    /// request of the main conversation: the row's detail holds a diff part.
    #[test]
    fn a_diff_in_the_call_is_shown_inside_the_request() {
        let mut call = tool_call("c1", ToolKind::Edit, "Edit src/a.rs");
        if let Entry::Tool { content, .. } = &mut call {
            content.push(diff_item("src/a.rs"));
        }
        let rows = ask_rows(&[child(1, "Plan")], &[ask(1, 4, Some(call))], (&[], Vec::new()));
        let BlockBody::Permission { detail, .. } = &rows[0].block.body else { panic!("{:?}", rows[0].block) };
        assert!(detail.iter().any(|part| matches!(part.part, DetailPart::Diff { .. })), "{} parts", detail.len());
    }

    /// A row that stays keeps its revision while its block is the same, and
    /// takes the next when the call changed under it.
    #[test]
    fn a_changed_call_moves_the_revision_and_the_same_one_doesnt() {
        let children = [child(1, "Explore")];
        let asked = [ask(1, 4, Some(tool_call("c1", ToolKind::Execute, "npm test")))];
        let first = ask_rows(&children, &asked, (&[], Vec::new()));
        assert_eq!(first[0].rev, 0);
        let same = ask_rows(&children, &asked, (&asked, first.clone()));
        assert_eq!(same[0].rev, 0);
        let changed = ask_rows(&children, &[ask(1, 4, Some(tool_call("c1", ToolKind::Edit, "npm test")))], (&asked, first));
        assert_eq!(changed[0].rev, 1);
        assert_eq!(changed[0].key(), (ThreadId(1), EntryId(4), 1));
    }

    /// Only what changed is rendered: a request that comes, or whose call
    /// changed, is built, a renamed subagent's is, and the others keep the
    /// rows they had, in the order asked.
    #[test]
    fn only_a_new_or_changed_request_is_rendered() {
        let children: Vec<Child> = (1..=4).map(|thread| child(thread, "Explore")).collect();
        let text = |words: &str| {
            let mut call = tool_call("c1", ToolKind::Execute, "npm test");
            if let Entry::Tool { content, .. } = &mut call {
                content.push(ToolItem::Text { text: words.into(), cut: false });
            }
            Some(call)
        };
        let first = [ask(1, 4, text("one")), ask(2, 4, text("two"))];
        let rows = ask_rows(&children, &first, (&[], Vec::new()));
        assert_eq!(rendered(&[], &rows), 2);
        let next = [first[0].clone(), ask(2, 4, text("two, changed")), ask(3, 4, text("three"))];
        let now = ask_rows(&children, &next, (&first, rows.clone()));
        assert_eq!(rendered(&rows, &now), 2, "the changed one and the new one");
        assert_eq!(now.iter().map(AskRow::key).collect::<Vec<_>>(), [1, 2, 3].map(|n| (ThreadId(n), EntryId(4), u32::from(n == 2))));
        let after = ask_rows(&children, &next[1..], (&next, now.clone()));
        assert_eq!(rendered(&now, &after), 0, "one settled, the others as they were");
        let mut renamed = children.clone();
        renamed[2].name = "Plan".into();
        let named = ask_rows(&renamed, &next, (&next, now.clone()));
        assert_eq!(rendered(&now, &named), 1);
        assert!(permission(&named[2]).0.starts_with("Plan asks"), "{:?}", permission(&named[2]));
    }
}
