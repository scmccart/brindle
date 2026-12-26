//! Cutting one entry to a byte bound (OpenSpec change
//! `agents-breadcrumb-menus`, design decision 5): a subagent's log always
//! keeps its newest entry, and when that entry alone is larger than the
//! log's trim mark it is cut to the mark instead of going.
//!
//! What a kind keeps is what is worth reading at a conversation's end:
//!
//! | Entry | Kept | Lost |
//! | --- | --- | --- |
//! | A message, a thought, a relayed text | its end, with the citations and the places of attachments in it | its start; a prompt's attachments and point when they are large |
//! | A tool call | its id, title, kind, state, and the end of its last output | its other content, locations, input, and result; `more` says so |
//! | A permission request | its options' ids, and the start of its other texts, ending in `…`; what it asked, its command marked `cut` | the ends of those texts |
//! | A notice, a failure, a compaction | the start of its fields, ending in `…`, and the end of a compaction's summary | the rest |
//! | Sent files | every file's name, size, and why it isn't shown, and the start of the caption and of each path given, ending in `…` | the real paths; files not looked at yet never are |
//! | A subagent's start, a message to one | the subagent, and the start of the message's task, ending in `…` | the rest of the task |
//!
//! A cut never changes whether a request was answered, or how:
//! [`Entry::is_cut_of`], which the fold checks.

use crate::event::counted;
use crate::{
    Asked, AskedCommand, AskedDir, AskedRun, Citation, CompactionStatus, CompactionTrigger, Entry, Failure, Form,
    NotShown, Original, Output, PermissionOption, QuestionOutcome, SentFile, SentFiles, SentPath, SentState, ToolItem,
    escaped_len,
};

/// What `asks` says within `room` more encoded bytes than its marks take:
/// a command that lost its end is `cut`, and a directory or a raw input
/// that did ends in `…`, as the producer keeps one past its bound.
fn asked_within(asks: &Asked, room: usize) -> Asked {
    let run = asks.run.as_ref().map(|run| match run {
        AskedRun::Command(command) => {
            let text = id_within(&command.text, room / 2);
            AskedRun::Command(AskedCommand {
                cut: command.cut || text.len() < command.text.len(),
                text,
                cwd: command.cwd.as_ref().map(|cwd| AskedDir {
                    path: start_within(&cwd.path, room / 8),
                    session: cwd.session,
                }),
            })
        }
        AskedRun::Unread => AskedRun::Unread,
        AskedRun::Missing => AskedRun::Missing,
        AskedRun::Garbled => AskedRun::Garbled,
    });
    Asked {
        run,
        input: asks.input.as_deref().map(|input| start_within(input, room / 4)),
        // Bounded by what makes it: a word and, at most, a field's name.
        by_hand: asks.by_hand.clone(),
    }
}

/// The smallest bound any entry a producer makes can be cut to: a
/// permission request keeps its options' ids whole, since an answer sends
/// them back, and sixteen of them at a KiB each, escaped, are 32 KiB.
pub const LEAST_CUT: usize = 48 * 1024;

impl Entry {
    /// This entry cut to measure at most `limit` bytes in a log's encoded
    /// length (its encoding and [`ENTRY_FRAMING`](crate::ENTRY_FRAMING)),
    /// as the module says for its kind; itself when it already does. A
    /// `limit` under [`LEAST_CUT`] is taken as that.
    pub fn cut_to(&self, limit: usize) -> Entry {
        self.cut_within(limit.max(LEAST_CUT))
    }

    /// Whether this entry can stand in place of `held` as a cut of it: of
    /// the same kind, and, for a request, answered as `held` is, so no cut
    /// ever answers one.
    pub fn is_cut_of(&self, held: &Entry) -> bool {
        match (held, self) {
            (Self::Permission { outcome: held, .. }, Self::Permission { outcome, .. }) => held == outcome,
            (Self::Question { outcome: held, .. }, Self::Question { outcome, .. }) => {
                held.is_some() == outcome.is_some()
            }
            (held, cut) => held.kind() == cut.kind(),
        }
    }

    /// [`Entry::cut_to`] for any `limit`: one too small for what the kind
    /// keeps whole gives that alone.
    pub(crate) fn cut_within(&self, limit: usize) -> Entry {
        if self.measure() <= limit {
            return self.clone();
        }
        // The shares of the bound the fields beside an entry's main text
        // get, so together they leave most of it: at `LEAST_CUT`, 4 KiB
        // for a text and 2 KiB for an id.
        let text_share = limit / 12;
        let id_share = limit / 24;
        match self {
            Self::User {
                text,
                attachments,
                point,
                steered,
            } => {
                let attachments = if counted(attachments) <= limit / 4 { attachments.clone() } else { Vec::new() };
                let point = point.clone().filter(|point| counted(point) <= limit / 4);
                let bare = Self::User {
                    text: String::new(),
                    attachments: attachments.clone(),
                    point: point.clone(),
                    steered: *steered,
                };
                let end = end_within(text, limit.saturating_sub(bare.measure()));
                let gone = (text.len() - end.len()) as u64;
                // Each placed attachment moves with the text it stands in;
                // one whose place went is kept with none.
                let attachments = attachments
                    .into_iter()
                    .map(|attachment| {
                        let at = attachment.at().and_then(|at| at.checked_sub(gone));
                        attachment.placed(at)
                    })
                    .collect();
                Self::User {
                    text: end.to_owned(),
                    attachments,
                    point,
                    steered: *steered,
                }
            }
            Self::Agent { text, citations, phase } => {
                // The newest citations within half the bound, each moved
                // with the text it follows.
                let mut size = 0usize;
                let kept = citations
                    .iter()
                    .rev()
                    .take_while(|citation| {
                        size = size.saturating_add(counted(*citation)).saturating_add(1);
                        size <= limit / 2
                    })
                    .count();
                let newest = citations.get(citations.len() - kept..).unwrap_or_default();
                let bare = Self::Agent {
                    text: String::new(),
                    citations: newest.to_vec(),
                    phase: *phase,
                };
                let end = end_within(text, limit.saturating_sub(bare.measure()));
                let gone = (text.len() - end.len()) as u64;
                let citations = newest
                    .iter()
                    .filter(|citation| gone == 0 || citation.at > gone)
                    .map(|citation| Citation {
                        at: citation.at - gone,
                        ..citation.clone()
                    })
                    .collect();
                Self::Agent {
                    text: end.to_owned(),
                    citations,
                    phase: *phase,
                }
            }
            Self::Thought { text } => ended(text, limit, |text| Self::Thought { text }),
            Self::Relayed { text } => ended(text, limit, |text| Self::Relayed { text }),
            Self::Tool {
                call,
                title,
                kind,
                status,
                content,
                more,
                locations,
                input,
                result,
                hint,
                backgrounded,
            } => {
                let hint_kept = hint.clone().filter(|hint| counted(hint) <= text_share);
                let fields_lost =
                    !locations.is_empty() || input.is_some() || result.is_some() || hint_kept.is_none() != hint.is_none();
                let with = |content: Vec<ToolItem>, left_out: usize| Self::Tool {
                    call: id_within(call, id_share),
                    title: start_within(title, text_share),
                    kind: *kind,
                    status: *status,
                    content,
                    more: more.saturating_add(u32::try_from(left_out).unwrap_or(u32::MAX)),
                    locations: Vec::new(),
                    input: None,
                    result: None,
                    hint: hint_kept.clone(),
                    backgrounded: *backgrounded,
                };
                // Said at least once when only fields went.
                let left_out = |items: usize| if fields_lost { items.max(1) } else { items };
                match kept_item(content).and_then(|at| content.get(at)) {
                    Some(ToolItem::Output(output)) => {
                        let left_out = left_out(content.len() - 1);
                        let mut kept = Output {
                            command: output.command.as_deref().map(|command| start_within(command, text_share)),
                            cwd: output.cwd.clone().filter(|cwd| escaped_len(cwd) <= text_share),
                            ..output.clone()
                        };
                        // Measured with the most its own marks can take.
                        let bare = Output {
                            text: "".into(),
                            omitted: u64::MAX,
                            partial: true,
                            ..kept.clone()
                        };
                        let bare = with(vec![ToolItem::Output(bare)], left_out);
                        kept.keep_end(limit.saturating_sub(bare.measure()));
                        with(vec![ToolItem::Output(kept)], left_out)
                    }
                    Some(ToolItem::Text { text, cut }) => {
                        // The item's own start is content left out too.
                        let left_out = left_out(content.len());
                        let bare = with(vec![ToolItem::Text { text: String::new(), cut: *cut }], left_out);
                        let end = end_within(text, limit.saturating_sub(bare.measure()));
                        let left_out = if end.len() == text.len() { left_out - 1 } else { left_out };
                        let left_out = if fields_lost { left_out.max(1) } else { left_out };
                        with(vec![ToolItem::Text { text: end.to_owned(), cut: *cut }], left_out)
                    }
                    Some(ToolItem::Diff(_)) | None => with(Vec::new(), left_out(content.len())),
                }
            }
            Self::Permission {
                call,
                title,
                description,
                asks,
                options,
                outcome,
            } => {
                let with = |options: Vec<PermissionOption>, asks: Option<Asked>| Self::Permission {
                    call: call.as_deref().map(|call| id_within(call, id_share)),
                    title: start_within(title, text_share),
                    description: description.as_deref().map(|text| start_within(text, text_share)),
                    asks,
                    options,
                    outcome: outcome.clone(),
                };
                // What is left of what was asked says what was cut from it,
                // so its marks alone always fit.
                let least = asks.as_ref().map(|asks| asked_within(asks, 0));
                let mut room = limit.saturating_sub(with(Vec::new(), least).measure());
                // An id is kept whole or its option isn't offered: leaving
                // an option out never approves anything.
                let kept = options
                    .iter()
                    .map(|option| PermissionOption {
                        name: start_within(&option.name, limit / 384),
                        cut: option.cut || escaped_len(&option.name) > limit / 384,
                        ..option.clone()
                    })
                    .take_while(|option| {
                        let size = counted(option) + 1;
                        let fits = size <= room;
                        room = room.saturating_sub(size);
                        fits
                    })
                    .collect();
                with(kept, asks.as_ref().map(|asks| asked_within(asks, room)))
            }
            // No subagent's log holds one: the agent's forms are the main
            // conversation's. A form can't be cut and still be answered, so
            // it goes, and the message says what was asked.
            Self::Question { call, message, outcome, .. } => Self::Question {
                call: call.as_deref().map(|call| id_within(call, id_share)),
                message: start_within(message, text_share),
                form: Form {
                    title: None,
                    description: None,
                    fields: Vec::new(),
                },
                outcome: outcome.as_ref().map(|outcome| match outcome {
                    QuestionOutcome::Answered { .. } => QuestionOutcome::Answered { values: Default::default() },
                    QuestionOutcome::Skipped => QuestionOutcome::Skipped,
                    QuestionOutcome::Cancelled => QuestionOutcome::Cancelled,
                    QuestionOutcome::Withdrawn => QuestionOutcome::Withdrawn,
                }),
            },
            Self::Notice { level, weight, text } => {
                let with = |text: String| Self::Notice {
                    level: *level,
                    weight: *weight,
                    text,
                };
                with(start_within(text, limit.saturating_sub(with(String::new()).measure())))
            }
            Self::Failure(failure) => Self::Failure(Failure {
                incident: id_within(&failure.incident, id_share),
                title: start_within(&failure.title, text_share),
                details: failure.details.as_deref().map(|text| start_within(text, text_share)),
                reason: failure.reason.as_deref().map(|text| start_within(text, text_share)),
                ..failure.clone()
            }),
            Self::Compaction {
                compaction,
                status,
                facts,
                error,
                summary,
            } => {
                let mut facts = facts.clone();
                facts.trigger = facts.trigger.map(|trigger| match trigger {
                    CompactionTrigger::Other { name } => CompactionTrigger::Other {
                        name: id_within(&name, id_share),
                    },
                    named @ (CompactionTrigger::Manual | CompactionTrigger::Automatic | CompactionTrigger::Idle) => named,
                });
                let status = match status {
                    CompactionStatus::Other { name } => CompactionStatus::Other {
                        name: id_within(name, id_share),
                    },
                    named @ (CompactionStatus::InProgress
                    | CompactionStatus::Completed
                    | CompactionStatus::Failed
                    | CompactionStatus::Cancelled) => named.clone(),
                };
                ended(summary, limit, |summary| Self::Compaction {
                    compaction: id_within(compaction, id_share),
                    status: status.clone(),
                    facts: facts.clone(),
                    error: error.as_deref().map(|error| start_within(error, text_share)),
                    summary,
                })
            }
            // Every file stays listed by its name with what was found of it.
            // A real path that was cut would name another file, so it goes.
            Self::Sent { caption, files } => {
                let path_share = limit / 2 / files.len().max(1);
                let cut = |file: SentPath, state: SentState| SentFile {
                    path: start_within(&file.path, path_share),
                    ..SentFile::new(file, state)
                };
                let files = match files {
                    // A path that was cut can't be looked at, so nothing is.
                    SentFiles::Looking { files } => files
                        .iter()
                        .map(|file| cut(file.clone(), SentState::NotShown { why: NotShown::TooSlow }))
                        .collect(),
                    SentFiles::Looked { files } => files
                        .iter()
                        .map(|file| {
                            let state = match &file.state {
                                SentState::There { original, copy } => SentState::There {
                                    original: Original { path: None, ..original.clone() },
                                    copy: copy.clone(),
                                },
                                SentState::NotShown { why } => SentState::NotShown { why: *why },
                            };
                            cut(SentPath { name: file.name.clone(), path: file.path.clone() }, state)
                        })
                        .collect(),
                };
                Self::Sent {
                    caption: caption.as_deref().map(|caption| start_within(caption, text_share)),
                    files: SentFiles::Looked { files },
                }
            }
            Self::Subagent { thread } => Self::Subagent { thread: *thread },
            Self::SubagentMessage { thread, task } => Self::SubagentMessage {
                thread: *thread,
                task: task.as_deref().map(|task| start_within(task, text_share)),
            },
        }
    }
}

/// Which item of a tool call's `content` a cut keeps the end of: its last
/// output, or, with none, its last text; none when it holds neither.
/// Public for the producer, whose open outputs name items by their place.
pub fn kept_item(content: &[ToolItem]) -> Option<usize> {
    content
        .iter()
        .rposition(|item| matches!(item, ToolItem::Output(_)))
        .or_else(|| content.iter().rposition(|item| matches!(item, ToolItem::Text { .. })))
}

/// The entry `entry` makes of the end of `text`, measuring at most `limit`.
fn ended(text: &str, limit: usize, entry: impl Fn(String) -> Entry) -> Entry {
    let room = limit.saturating_sub(entry(String::new()).measure());
    entry(end_within(text, room).to_owned())
}

/// The longest end of `text` that takes at most `limit` bytes inside a JSON
/// string, cut at a character boundary.
pub(crate) fn end_within(text: &str, limit: usize) -> &str {
    let mut size = 0usize;
    let mut from = text.len();
    for (at, char) in text.char_indices().rev() {
        size = size.saturating_add(escaped_len(char.encode_utf8(&mut [0; 4])));
        if size > limit {
            break;
        }
        from = at;
    }
    text.get(from..).unwrap_or_default()
}

/// `text` whole when it takes at most `limit` bytes inside a JSON string,
/// else its longest start that does.
fn id_within(text: &str, limit: usize) -> String {
    let mut size = 0usize;
    for (at, char) in text.char_indices() {
        size = size.saturating_add(escaped_len(char.encode_utf8(&mut [0; 4])));
        if size > limit {
            return text.get(..at).unwrap_or_default().to_owned();
        }
    }
    text.to_owned()
}

/// [`id_within`] for a text a person reads: one that was cut ends in `…`,
/// within `limit` too.
fn start_within(text: &str, limit: usize) -> String {
    if escaped_len(text) <= limit {
        return text.to_owned();
    }
    let mut start = id_within(text, limit.saturating_sub('…'.len_utf8()));
    start.push('…');
    start
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fuzz::{XorShift, sent_state, tool_item};
    use crate::*;

    /// `len` bytes of `"`, which escapes to twice its bytes.
    fn quotes(len: usize) -> String {
        "\"".repeat(len)
    }

    fn output(text: &str) -> ToolItem {
        ToolItem::Output(Output {
            text: text.into(),
            ..Output::default()
        })
    }

    fn tool(content: Vec<ToolItem>) -> Entry {
        Entry::Tool {
            call: "c1".into(),
            title: "Run the tests".into(),
            kind: ToolKind::Execute,
            status: ToolStatus::Completed,
            content,
            more: 0,
            locations: Vec::new(),
            input: None,
            result: None,
            hint: None,
            backgrounded: false,
        }
    }

    #[test]
    fn an_entry_within_the_bound_is_left_as_it_is() {
        let entry = tool(vec![output("ok\n")]);
        assert_eq!(entry.cut_to(LEAST_CUT), entry);
        // A smaller bound is the least one.
        assert_eq!(entry.cut_to(0), entry);
    }

    /// OpenSpec change `agents-prompt-paste-attachment`, task 1.3: a cut
    /// prompt's placed attachments move with the text they stand in, one
    /// whose place went is kept with none, and an unplaced one stays so.
    #[test]
    fn a_cut_prompts_attachments_keep_their_places() {
        let text = format!("{}look at  and fix it", "é".repeat(100_000));
        let look = text.len() as u64 - 11;
        let link = |at| Attachment::Link { path: "a.rs".into(), name: "a.rs".into(), at };
        let entry = Entry::User {
            text: text.clone(),
            attachments: vec![link(Some(2)), link(Some(look)), link(None), link(Some(text.len() as u64))],
            point: None,
            steered: false,
        };
        let Entry::User { text: end, attachments, .. } = entry.cut_to(LEAST_CUT) else {
            panic!("another kind");
        };
        let places: Vec<Option<u64>> = attachments.iter().map(Attachment::at).collect();
        let len = end.len() as u64;
        assert_eq!(places, [None, Some(len - 11), None, Some(len)]);
        assert!(end.ends_with("look at  and fix it") && end[..len as usize - 11].ends_with("look at "));
    }

    #[test]
    fn a_text_keeps_its_end_on_a_character_boundary() {
        let text = format!("{}the end", "é".repeat(100_000));
        let cuts = [
            Entry::user(text.clone()),
            Entry::agent(text.clone()),
            Entry::Thought { text: text.clone() },
            Entry::Relayed { text: text.clone() },
        ];
        for entry in cuts {
            let cut = entry.cut_to(LEAST_CUT);
            assert!(cut.measure() <= LEAST_CUT && cut.measure() > LEAST_CUT - 4, "{}", cut.measure());
            let (Entry::User { text: end, .. }
            | Entry::Agent { text: end, .. }
            | Entry::Thought { text: end }
            | Entry::Relayed { text: end }) = &cut
            else {
                panic!("{cut:?}");
            };
            assert!(text.ends_with(end.as_str()) && end.ends_with("the end"));
            assert!(cut.is_cut_of(&entry));
        }
    }

    #[test]
    fn a_cut_message_keeps_the_citations_of_the_text_it_keeps() {
        let citation = |at: u64, name: &str| Citation {
            at,
            uri: "https://example.com".into(),
            name: name.into(),
            title: None,
            description: None,
        };
        let text = "x".repeat(200_000);
        let entry = Entry::Agent {
            text: text.clone(),
            citations: vec![citation(10, "early"), citation(199_990, "late"), citation(200_000, "last")],
            phase: Some(MessagePhase::FinalAnswer),
        };
        let cut = entry.cut_to(LEAST_CUT);
        let Entry::Agent { text: end, citations, phase } = &cut else {
            panic!("{cut:?}");
        };
        let len = end.len() as u64;
        assert_eq!(
            citations.iter().map(|citation| (citation.at, citation.name.as_str())).collect::<Vec<_>>(),
            [(len - 10, "late"), (len, "last")]
        );
        assert_eq!(*phase, Some(MessagePhase::FinalAnswer));
        // The cut message rebuilds from its replay, as any does.
        let mut log = Transcript::new();
        log.apply(&Event::Added { id: EntryId(1), entry }).unwrap();
        log.apply(&Event::Cut { id: EntryId(1), entry: cut }).unwrap();
        let mut copy = Transcript::new();
        for event in log.replay() {
            copy.apply(&event).unwrap();
        }
        assert_eq!(copy, log);
    }

    #[test]
    fn a_tool_call_keeps_the_end_of_its_last_output_and_says_what_went() {
        let lines: String = (0..20_000).map(|n| format!("line {n}\n")).collect();
        let entry = Entry::Tool {
            call: "c1".into(),
            title: "Run the tests".into(),
            kind: ToolKind::Execute,
            status: ToolStatus::Failed,
            content: vec![
                ToolItem::Text { text: "before".into(), cut: false },
                output(&lines),
                ToolItem::Text { text: "after".into(), cut: false },
            ],
            more: 1,
            locations: vec![Location { path: "/w/a.rs".into(), line: None }],
            input: Some("{}".into()),
            result: Some("{}".into()),
            hint: Some(ToolHint::Subagent),
            backgrounded: true,
        };
        assert_eq!(kept_item(&[output("a"), ToolItem::Text { text: "b".into(), cut: false }]), Some(0));
        let cut = entry.cut_to(LEAST_CUT);
        assert!(cut.measure() <= LEAST_CUT, "{}", cut.measure());
        let Entry::Tool { call, title, kind, status, content, more, locations, input, result, hint, backgrounded } = cut
        else {
            panic!("not a tool");
        };
        assert_eq!(
            (call.as_str(), title.as_str(), kind, status),
            ("c1", "Run the tests", ToolKind::Execute, ToolStatus::Failed)
        );
        assert_eq!((more, locations.len(), input, result), (3, 0, None, None), "two items and the one before");
        assert_eq!((hint, backgrounded), (Some(ToolHint::Subagent), true));
        let [ToolItem::Output(kept)] = content.as_slice() else {
            panic!("{content:?}");
        };
        assert!(kept.text.starts_with("line ") && kept.text.ends_with("line 19999\n"));
        assert!(!kept.partial, "cut at a line's start");
        assert_eq!(kept.omitted as usize + kept.text.len(), lines.len());
    }

    #[test]
    fn a_tool_call_with_no_output_keeps_its_last_texts_end_and_one_of_diffs_none() {
        let text = format!("{}the end", "a".repeat(100_000));
        let cut = tool(vec![ToolItem::Text { text: text.clone(), cut: false }]).cut_to(LEAST_CUT);
        let Entry::Tool { content, more, .. } = &cut else {
            panic!("{cut:?}");
        };
        assert!(matches!(content.as_slice(), [ToolItem::Text { text, cut: false }] if text.ends_with("the end")));
        assert_eq!(*more, 1, "its start was left out");

        let line = DiffLine::Added("a".repeat(200));
        let diff = ToolItem::Diff(FileChange {
            op: FileOp::Modify,
            path: "/w/a.rs".into(),
            hunks: vec![Hunk { old_start: 1, new_start: 1, lines: vec![line; 1000] }],
            omitted: 0,
        });
        let cut = tool(vec![diff]).cut_to(LEAST_CUT);
        let Entry::Tool { content, more, title, .. } = &cut else {
            panic!("{cut:?}");
        };
        assert_eq!((content.len(), *more, title.as_str()), (0, 1, "Run the tests"));
        // One whose fields alone are too large says so too.
        let mut fields = tool(Vec::new());
        if let Entry::Tool { locations, .. } = &mut fields {
            *locations = vec![Location { path: "p".repeat(MAX_PATH), line: None }; MAX_LOCATIONS];
        }
        let cut = fields.cut_to(LEAST_CUT);
        assert!(matches!(cut, Entry::Tool { more: 1, .. }), "{cut:?}");
    }

    #[test]
    fn a_cut_output_takes_later_text_as_one_that_was_never_cut_would() {
        let lines: String = (0..9_000).map(|n| format!("{n}\n")).collect();
        let cut = tool(vec![output(&lines)]).cut_to(LEAST_CUT);
        let mut log = Transcript::new();
        log.apply(&Event::Added { id: EntryId(1), entry: tool(vec![output(&lines)]) }).unwrap();
        log.apply(&Event::Cut { id: EntryId(1), entry: cut }).unwrap();
        log.apply(&Event::ToolOutput { id: EntryId(1), item: 0, text: "more\n".into(), exit: None }).unwrap();
        let Some(Entry::Tool { content, .. }) = log.entry(EntryId(1)) else {
            panic!("no tool");
        };
        assert!(matches!(content.as_slice(), [ToolItem::Output(kept)] if kept.text.ends_with("8999\nmore\n")));
    }

    #[test]
    fn a_permission_request_keeps_every_options_id_and_stays_as_answered() {
        let option = |n: usize| PermissionOption {
            id: format!("{n:02}{}", quotes(1022)),
            name: quotes(4 * 1024),
            kind: PermissionKind::AllowOnce,
            cut: false,
        };
        for outcome in [
            None,
            Some(PermissionOutcome::Cancelled),
            Some(PermissionOutcome::Selected { option: quotes(1024) }),
        ] {
            let options: Vec<PermissionOption> = (0..16).map(option).collect();
            let entry = Entry::Permission {
                call: Some(quotes(TEXT_CHUNK)),
                title: format!("rm {}", quotes(TEXT_CHUNK)),
                description: Some(quotes(TEXT_CHUNK)),
                asks: Some(Asked {
                    run: Some(AskedRun::Command(AskedCommand {
                        text: format!("rm {}", quotes(TEXT_CHUNK - 3)),
                        cwd: Some(AskedDir { path: quotes(MAX_PATH), session: false }),
                        cut: false,
                    })),
                    input: Some(quotes(RAW_LIMIT)),
                    by_hand: Some(ByHand::UnknownField { name: quotes(400) }),
                }),
                options: options.clone(),
                outcome: outcome.clone(),
            };
            let cut = entry.cut_to(LEAST_CUT);
            assert!(cut.measure() <= LEAST_CUT, "{}", cut.measure());
            assert!(cut.is_cut_of(&entry));
            let Entry::Permission { title, options: kept, outcome: own, asks: Some(asks), .. } = &cut else {
                panic!("{cut:?}");
            };
            // What it asked says that it was cut.
            let Asked { run: Some(AskedRun::Command(command)), input: Some(input), by_hand: Some(_) } = asks else { panic!("{asks:?}") };
            assert!(command.cut && command.text.starts_with("rm ") && input.ends_with('…'), "{asks:?}");
            assert!(command.cwd.as_ref().is_some_and(|cwd| cwd.path.ends_with('…')), "{asks:?}");
            assert!(title.starts_with("rm ") && title.ends_with('…'));
            assert_eq!(*own, outcome);
            let ids = |options: &[PermissionOption]| options.iter().map(|option| option.id.clone()).collect::<Vec<_>>();
            assert_eq!(ids(kept), ids(&options));
        }
    }

    #[test]
    fn a_notice_a_failure_a_compaction_and_a_question_are_cut_to_the_bound() {
        let big = quotes(TEXT_CHUNK);
        let entries = [
            Entry::Notice { level: NoticeLevel::Warning, weight: NoticeWeight::Normal, text: big.clone() },
            Entry::Failure(Failure {
                incident: big.clone(),
                revision: 3,
                category: FailureCategory::Limit,
                severity: Severity::Error,
                title: big.clone(),
                details: Some(big.clone()),
                reason: Some(big.clone()),
                actions: vec![FailureAction::Retry],
            }),
            Entry::Compaction {
                compaction: big.clone(),
                status: CompactionStatus::Other { name: big.clone() },
                facts: CompactionFacts {
                    trigger: Some(CompactionTrigger::Other { name: big.clone() }),
                    ..CompactionFacts::default()
                },
                error: Some(big.clone()),
                summary: big.clone(),
            },
            Entry::Question {
                call: Some(big.clone()),
                message: big.clone(),
                form: Form { title: Some(big.clone()), description: None, fields: Vec::new() },
                outcome: None,
            },
        ];
        for entry in entries {
            let cut = entry.cut_to(LEAST_CUT);
            assert!(cut.measure() <= LEAST_CUT, "{}: {}", cut.kind(), cut.measure());
            assert!(cut.is_cut_of(&entry), "{}", cut.kind());
        }
    }

    /// `agents-mcp-server`, decision 9: the largest sent-files entry a
    /// subagent's short log can end in keeps every name and what was found.
    #[test]
    fn sent_files_keep_every_name_and_lose_the_real_paths() {
        let given: Vec<String> = (0..MAX_SENT_FILES).map(|n| format!("/{}/{n}{}.png", quotes(3_000), quotes(250))).collect();
        let paths = SentPath::all(&given).unwrap();
        let state = |n: usize| match n % 2 {
            0 => SentState::There {
                original: Original { path: Some(quotes(MAX_PATH)), bytes: u64::MAX, modified: Some(i64::MIN) },
                copy: SentCopy::Kept {
                    store: StoreName::new("20261222-00ab34cd56ef7890").unwrap(),
                    id: SentId(u64::MAX),
                    picture: Picture::new(ImageType::Jpeg, 1, 50_000_000),
                },
            },
            _ => SentState::NotShown { why: NotShown::Unreadable },
        };
        let files: Vec<SentFile> = paths.iter().enumerate().map(|(n, path)| SentFile::new(path.clone(), state(n))).collect();
        let entry = Entry::Sent {
            caption: Some(quotes(MAX_SENT_CAPTION)),
            files: SentFiles::Looked { files: files.clone() },
        };
        let cut = entry.cut_to(LEAST_CUT);
        assert!(cut.measure() <= LEAST_CUT && cut.is_cut_of(&entry), "{}", cut.measure());
        let Entry::Sent { files: SentFiles::Looked { files: kept }, .. } = &cut else {
            panic!("{cut:?}");
        };
        assert_eq!(kept.len(), MAX_SENT_FILES);
        for (kept, held) in kept.iter().zip(&files) {
            assert_eq!((&kept.name, kept.is_there()), (&held.name, held.is_there()));
            assert_eq!(kept.kept(), held.kept(), "its copy can still be read");
            assert!(kept.path.ends_with('…') && kept.path.starts_with("/\""));
            assert!(!matches!(&kept.state, SentState::There { original: Original { path: Some(_), .. }, .. }));
        }
        // Files not looked at yet can't be any more: their paths were cut.
        let looking = Entry::Sent { caption: None, files: SentFiles::Looking { files: paths } };
        let Entry::Sent { files: SentFiles::Looked { files }, .. } = looking.cut_to(LEAST_CUT) else {
            panic!("still looking");
        };
        assert!(files.iter().all(|file| file.state == SentState::NotShown { why: NotShown::TooSlow }));
    }

    /// `agents-subagent-spawn-line` decision 10: as a producer keeps them,
    /// neither is ever cut; past that, a message keeps its subagent and the
    /// start of its task.
    #[test]
    fn a_subagents_entries_keep_the_subagent() {
        let start = Entry::Subagent { thread: ThreadId(7) };
        assert_eq!(start.cut_to(LEAST_CUT), start);
        let messaged = |task: String| Entry::SubagentMessage { thread: ThreadId(7), task: Some(task) };
        let kept = messaged(quotes(1024));
        assert_eq!(kept.cut_to(LEAST_CUT), kept);
        let large = messaged(quotes(TEXT_CHUNK));
        let cut = large.cut_to(LEAST_CUT);
        assert!(cut.measure() <= LEAST_CUT && cut.is_cut_of(&large), "{}", cut.measure());
        assert!(matches!(&cut, Entry::SubagentMessage { thread: ThreadId(7), task: Some(task) } if task.ends_with('…')), "{cut:?}");
        assert!(!cut.is_cut_of(&start));
        // A call cut to the bound still says whom it messaged, and what
        // (`agents-messaged-line-from-call`).
        let hint = Some(ToolHint::Message { thread: ThreadId(7), text: quotes(1024) });
        let mut call = Entry::tool("c1".into(), quotes(TEXT_CHUNK), ToolKind::Other, ToolStatus::Completed);
        if let Entry::Tool { hint: own, input, .. } = &mut call {
            (*own, *input) = (hint.clone(), Some(quotes(RAW_LIMIT)));
        }
        assert!(matches!(call.cut_to(LEAST_CUT), Entry::Tool { hint: kept, input: None, .. } if kept == hint));
    }

    /// Task 2.1's property: every kind of entry, with each field a random
    /// size up to its producer's bound and text that needs escaping, is cut
    /// within any bound from [`LEAST_CUT`] up, to an entry of its kind that
    /// a second cut leaves alone.
    #[test]
    fn any_entry_is_cut_within_any_bound() {
        let mut rng = XorShift::new(0xc07_0001);
        let mut cut_any = 0;
        for round in 0..600 {
            let entry = large(&mut rng, round);
            let limit = LEAST_CUT + rng.below(600 * 1024);
            let cut = entry.cut_to(limit);
            assert!(cut.measure() <= limit, "{}: {} of {limit}", cut.kind(), cut.measure());
            assert!(cut.is_cut_of(&entry), "{}", cut.kind());
            assert_eq!(cut.cut_to(limit), cut, "{}", cut.kind());
            cut_any += usize::from(cut != entry);
        }
        assert!(cut_any > 100, "{cut_any}");
    }

    fn sized(rng: &mut XorShift, most: usize) -> String {
        const CHARS: [&str; 6] = ["\"", "\\", "\n", "é", "a", "🦀"];
        let piece: String = (0..16).map(|_| CHARS[rng.below(CHARS.len())]).collect();
        let times = rng.below(most / piece.len() + 1);
        piece.repeat(times)
    }

    /// An entry of the kind `round` names, its fields up to their bounds.
    fn large(rng: &mut XorShift, round: usize) -> Entry {
        let field = TEXT_CHUNK;
        match round % 13 {
            11 => Entry::Subagent { thread: ThreadId(u32::MAX) },
            // Past what a producer keeps, so it is cut at all.
            12 => Entry::SubagentMessage {
                thread: ThreadId(u32::MAX),
                task: Some(sized(rng, field)),
            },
            10 => {
                let given: Vec<String> = (0..1 + rng.below(MAX_SENT_FILES)).map(|_| sized(rng, 2 * MAX_PATH)).collect();
                let files = SentPath::all(&given).unwrap_or_default();
                Entry::Sent {
                    caption: sent_caption(&sized(rng, 2 * MAX_SENT_CAPTION)),
                    files: if rng.below(3) == 0 {
                        SentFiles::Looking { files }
                    } else {
                        SentFiles::Looked { files: files.into_iter().map(|file| SentFile::new(file, sent_state(rng))).collect() }
                    },
                }
            }
            0 => Entry::User {
                text: sized(rng, 1024 * 1024),
                attachments: (0..rng.below(9))
                    .map(|_| Attachment::Link {
                        path: sized(rng, MAX_PATH),
                        name: sized(rng, 256),
                        at: (rng.below(2) == 0).then(|| rng.below(1024 * 1024) as u64),
                    })
                    .collect(),
                point: Some(Point { cursor: sized(rng, field), uses: PointUse::Fork }),
                steered: true,
            },
            1 => {
                let text = sized(rng, 1024 * 1024);
                let citations = (0..rng.below(65))
                    .map(|_| Citation {
                        at: text.len() as u64,
                        uri: sized(rng, MAX_PATH),
                        name: sized(rng, 1024),
                        title: Some(sized(rng, 1024)),
                        description: Some(sized(rng, 1024)),
                    })
                    .collect();
                Entry::Agent { text, citations, phase: None }
            }
            2 => Entry::Thought { text: sized(rng, 1024 * 1024) },
            3 => Entry::Relayed { text: sized(rng, 1024 * 1024) },
            4 | 5 => {
                let mut content: Vec<ToolItem> = (0..rng.below(8)).map(|_| tool_item(rng)).collect();
                content.insert(
                    rng.below(content.len() + 1),
                    if rng.below(2) == 0 {
                        output(&sized(rng, ITEM_LIMIT))
                    } else {
                        ToolItem::Text { text: sized(rng, ITEM_LIMIT), cut: false }
                    },
                );
                let mut entry = Entry::Tool {
                    call: sized(rng, field),
                    title: sized(rng, field),
                    kind: ToolKind::Execute,
                    status: ToolStatus::InProgress,
                    content,
                    more: 0,
                    locations: vec![Location { path: sized(rng, MAX_PATH), line: Some(1) }; rng.below(33)],
                    input: Some(sized(rng, RAW_LIMIT)),
                    result: Some(sized(rng, RAW_LIMIT)),
                    hint: Some(ToolHint::Mcp { server: sized(rng, field), tool: sized(rng, field) }),
                    backgrounded: false,
                };
                entry.bound_tool();
                entry
            }
            6 => Entry::Permission {
                call: Some(sized(rng, field)),
                title: sized(rng, field),
                description: Some(sized(rng, field)),
                asks: Some(Asked {
                    run: match rng.below(4) {
                        0 => None,
                        1 => Some(AskedRun::Unread),
                        _ => Some(AskedRun::Command(AskedCommand {
                            text: sized(rng, field),
                            cwd: Some(AskedDir { path: sized(rng, MAX_PATH), session: rng.below(2) == 0 }),
                            cut: false,
                        })),
                    },
                    input: Some(sized(rng, RAW_LIMIT)),
                    by_hand: None,
                }),
                options: (0..rng.below(17))
                    .map(|_| PermissionOption {
                        id: sized(rng, 1024),
                        name: sized(rng, 4 * 1024),
                        kind: PermissionKind::RejectAlways,
                        cut: false,
                    })
                    .collect(),
                outcome: (rng.below(2) == 0).then(|| PermissionOutcome::Selected { option: sized(rng, 1024) }),
            },
            7 => Entry::Notice {
                level: NoticeLevel::Info,
                weight: NoticeWeight::Detail,
                text: sized(rng, field),
            },
            8 => Entry::Failure(Failure {
                incident: sized(rng, field),
                revision: u64::MAX,
                category: FailureCategory::Connection,
                severity: Severity::Warning,
                title: sized(rng, field),
                details: Some(sized(rng, field)),
                reason: Some(sized(rng, field)),
                actions: vec![FailureAction::NewSession, FailureAction::Retry, FailureAction::Login],
            }),
            _ => Entry::Compaction {
                compaction: sized(rng, field),
                status: CompactionStatus::Other { name: sized(rng, field) },
                facts: CompactionFacts {
                    trigger: Some(CompactionTrigger::Other { name: sized(rng, field) }),
                    before: Some(u64::MAX),
                    after: Some(u64::MAX),
                    took_ms: Some(u64::MAX),
                },
                error: Some(sized(rng, field)),
                summary: sized(rng, 1024 * 1024),
            },
        }
    }
}
