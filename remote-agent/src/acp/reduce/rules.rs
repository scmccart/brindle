//! The user's permission rules in an agent session (OpenSpec change
//! `agents-permission-rules`, design decisions 3, 5, and 7 to 9): what the
//! agent said of a request as `brindle-rules` takes it, what the rules make of
//! it, and what the log says of them. The rules themselves are that crate's.
//!
//! - **An `allow` needs all of it.** A request is given to the rules as the
//!   agent sent it, before the log cuts or cleans any of it. What its tool
//!   call said before is read back from the log, and is used only where the
//!   log shows that it kept it whole ([`intact`]). Whatever is cut, cleaned,
//!   dropped, or not known makes the request [`Reading::LeftOut`], and then a
//!   person is asked.
//! - **What the log doesn't keep of a call** is held beside it
//!   ([`HeardCall`]): its MCP tool, that a line of it left a doubt, and that
//!   it was asked about before. A call whose entry is there and that isn't
//!   held (past [`MAX_HEARD_CALLS`], ended, or from before this) is in doubt.
//! - **Only the first moment counts.** A request is decided as it comes, or
//!   it waits for a person, and no rule looks at it again.
//! - **Rules are never fewer than they were by mistake.** Ones that the core
//!   couldn't keep, or that a list lost, leave lists broken, and then nothing
//!   is allowed.
//! - The session's rules aren't in its checkpoint: the core keeps them in its
//!   meta, and steps them in again before it reads anything of the agent's
//!   ([`RulesInput::Adopted`]). Which rules were named for a failure is held
//!   in memory alone, so a restart may name one once more.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use std::collections::VecDeque;

use brindle_remote_protocol::rules::{RuleDecision as Wire, RuleForm as WireRule, RuleListForm, RulesForm};
use brindle_remote_protocol::serde_json::{self, Value};
use brindle_rules::{
    Act, Asked, Decision, Facts,Fault, List, ListForm, McpTool, Offered, OptionKind, Reading, Request, Rule, RuleForm, RuleSet, TerminalCommand,
    ToolKind, Unclear, Verdict, decide, is_diff_of, suggest,
};
use brindle_transcript::{
    AgentTurn, ByHand, Entry, EntryId, Event, FileOp, MAX_LOCATIONS, MAX_PATH, NoticeLevel, NoticeWeight, PermissionKind, PermissionOutcome,
    RAW_LIMIT, RuleDecision, RuleList, RuleRef, RulesState, TEXT_CHUNK, Thread, ToolItem, ToolStatus, TurnState,
};

use crate::acp::forms::{self, InputCommand, McpWays, OutputForm, Patch, PermissionRequest, RequestedCall, Said, ToolDetail, ToolItemForm};
use crate::acp::limits::MAX_PERMISSION_OPTIONS;

use super::lifecycle::Phase;
use super::own_calls::Pinned;
use super::text::sendable_id;
use super::{Moment, Step};

/// The most calls held at once, a session. More of them open at a time cost
/// the oldest its rules, never more.
pub const MAX_HEARD_CALLS: usize = 32;

/// The longest id of a call that is held, and the longest names of its MCP
/// server and tool together.
pub const MAX_HEARD_ID: usize = 256;
pub const MAX_HEARD_MCP: usize = 256;

/// The longest line of the agent's that is looked at for a key given twice. A
/// request with more text than a rule may allow is a person's anyway.
pub(super) const MAX_LOOKED_AT: usize = 256 * 1024;

/// The most new rules a notice names.
const NAMED: usize = 5;

/// The most directories of Brindle's that a client may name, and the longest
/// of them and of a host's name.
const MAX_OWN: usize = 16;
const MAX_NAME: usize = 1024;

/// What the core's shell gives a session of its rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GivenRules {
    /// The rules, or `None` when there were some that aren't there any more.
    pub rules: Option<RulesForm>,
    /// The client's name for what started the session.
    pub profile: String,
    /// The server's own directories on this host.
    pub own: Vec<String>,
}

/// What became of a session's rules ([`super::Input::Rules`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RulesInput<'a> {
    /// The session starts with these.
    Started(&'a GivenRules, Paused),
    /// A new core has the session, with what the last one kept, or with
    /// `None` when it had none.
    Adopted(Option<(&'a GivenRules, Paused)>),
    /// The client replaced them all, for later requests.
    Replaced(&'a GivenRules),
    /// The client paused or resumed them.
    Paused(Paused),
}

/// Whether a session's rules decide.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Paused {
    #[default]
    No,
    Yes,
}

impl From<bool> for Paused {
    fn from(paused: bool) -> Self {
        if paused { Self::Yes } else { Self::No }
    }
}

/// The rules of a session, read once, and what a request is matched with.
#[derive(Debug, Clone, Default, PartialEq)]
pub(in crate::acp) struct SessionRules {
    set: RuleSet,
    paused: Paused,
    profile: String,
    host: String,
    own: Vec<String>,
    /// The rules that a notice named for failing, until they are replaced.
    named: Vec<(List, u32)>,
}

impl SessionRules {
    /// What a client shows of them; `None` for no rules.
    fn state(&self) -> Option<RulesState> {
        let count = |decision| u32::try_from(self.set.rules().iter().filter(|rule| rule.decision == decision).count()).unwrap_or(u32::MAX);
        let broken: Vec<RuleList> = self.set.broken().iter().copied().map(list_name).collect();
        (!self.set.rules().is_empty() || !broken.is_empty()).then(|| RulesState {
            allow: count(Decision::Allow),
            ask: count(Decision::Ask),
            deny: count(Decision::Deny),
            paused: self.paused == Paused::Yes,
            broken,
        })
    }
}

/// `given` read: the rules, and what is wrong with them. A request may be
/// allowed only by a set with no fault.
fn read(given: &GivenRules, paused: Paused) -> (SessionRules, Vec<Fault>) {
    let lost = || (ListForm::Broken(Vec::new()), ListForm::Broken(Vec::new()));
    let (host, own) = given.rules.as_ref().map_or((String::new(), Vec::new()), |rules| (rules.host.clone(), rules.own.clone()));
    let is_bounded = own.len() <= MAX_OWN && own.iter().chain([&host]).all(|name| name.len() <= MAX_NAME);
    let (global, profile) = match &given.rules {
        // The names of its own files are what keeps a rule off them.
        Some(rules) if is_bounded => (list_form(&rules.global), list_form(&rules.profile)),
        Some(_) | None => lost(),
    };
    let (set, faults) = RuleSet::compile(global, profile);
    let own = if is_bounded { own } else { Vec::new() };
    let own = own.into_iter().chain(given.own.iter().cloned()).collect();
    (SessionRules { set, paused, profile: given.profile.clone(), host, own, named: Vec::new() }, faults)
}

fn list_form(list: &RuleListForm) -> ListForm {
    let rule = |rule: &WireRule| RuleForm {
        number: rule.number,
        name: rule.name.clone(),
        decision: match rule.decision {
            Wire::Allow => Decision::Allow,
            Wire::Ask => Decision::Ask,
            Wire::Deny => Decision::Deny,
        },
        when: rule.when.clone(),
    };
    let rules = list.rules().iter().map(rule).collect();
    match list {
        RuleListForm::Ready { .. } => ListForm::Ready(rules),
        RuleListForm::Broken { .. } => ListForm::Broken(rules),
    }
}

fn list_name(list: List) -> RuleList {
    match list {
        List::Global => RuleList::Global,
        List::Profile => RuleList::Profile,
    }
}

/// How a notice names a rule: by its name, else by its number and its list.
fn shown(rule: &Rule) -> String {
    match &rule.name {
        Some(name) => format!("\"{name}\""),
        None => format!("rule {} ({})", rule.number, words_of(rule.list)),
    }
}

/// The same, where a sentence is about one rule.
fn called(rule: &Rule) -> String {
    match &rule.name {
        Some(_) => format!("rule {}", shown(rule)),
        None => shown(rule),
    }
}

fn words_of(list: List) -> &'static str {
    match list {
        List::Global => "global",
        List::Profile => "profile",
    }
}

/// What a notice says of lists with an error.
fn broken_words(broken: &[List]) -> Option<&'static str> {
    match broken {
        [] => None,
        [List::Global] => Some("The global list has an error, so nothing is allowed."),
        [List::Profile] => Some("The profile's list has an error, so nothing is allowed."),
        [_, ..] => Some("Both lists have an error, so nothing is allowed."),
    }
}

/// The notice of a change from `before` to `now` (decision 9): how many rules
/// there are, and which are new.
fn change_words(before: &RuleSet, now: &SessionRules) -> String {
    let is_new = |rule: &&Rule| {
        let same = |held: &Rule| (held.list, held.decision, &held.name, &held.filter) == (rule.list, rule.decision, &rule.name, &rule.filter);
        !before.rules().iter().any(same)
    };
    let new: Vec<&Rule> = now.set.rules().iter().filter(is_new).collect();
    let word = |decision| match decision {
        Decision::Allow => "allow",
        Decision::Ask => "ask",
        Decision::Deny => "deny",
    };
    let mut names: Vec<String> = new.iter().take(NAMED).map(|rule| format!("{} {}", word(rule.decision), shown(rule))).collect();
    if new.len() > NAMED {
        names.push(format!("and {} more", new.len() - NAMED));
    }
    let mut words = match new.len() {
        0 => "Permission rules changed.".to_owned(),
        count => format!("Permission rules changed: {count} new ({}).", names.join(", ")),
    };
    match now.state() {
        None => words.push_str(" There are none now, so every request is shown."),
        Some(state) => words.push_str(&format!(" Now {} allow, {} ask, {} deny.", state.allow, state.ask, state.deny)),
    }
    if let Some(broken) = broken_words(now.set.broken()) {
        words.push(' ');
        words.push_str(broken);
    }
    words
}

/// The notice of a rule that this server can't read, though its client could.
fn fault_words(fault: &Fault) -> String {
    let list = words_of(fault.list);
    match fault.number {
        Some(number) => format!("This server can't use permission rule {number} ({list}): {}.", fault.why),
        None => format!("This server can't use the {list} list of permission rules: {}.", fault.why),
    }
}

/// Why no rule may allow a request, in the log's words (decision 7). A new
/// reason of the crate's doesn't compile until it has one here.
fn by_hand(unclear: &Unclear) -> ByHand {
    match unclear {
        Unclear::NotReadWhole(_) | Unclear::NotRead | Unclear::NothingToGoBy => ByHand::Unread,
        Unclear::AskedAgain => ByHand::AskedAgain,
        Unclear::TooLarge => ByHand::TooLarge,
        Unclear::MoreThanOne => ByHand::MoreThanOne,
        Unclear::UnknownField(name) => ByHand::UnknownField { name: name.clone() },
        Unclear::NoPath | Unclear::PathInDoubt | Unclear::Move => ByHand::Paths,
        Unclear::Plan => ByHand::Plan,
        Unclear::OwnFiles => ByHand::OwnFiles,
        Unclear::OptionsShareAnId | Unclear::NoAllowOnce => ByHand::Options,
    }
}

/// What was heard of a call that the log doesn't keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeardCall {
    /// The conversation it is in, and its id there.
    pub(in crate::acp) thread: Thread,
    pub(in crate::acp) call: String,
    /// The MCP tool it is of, by its structured names.
    pub(in crate::acp) mcp: Option<(String, String)>,
    /// Its raw input is no object, so the text that the log keeps may be a
    /// text of the agent's own.
    pub(in crate::acp) loose: bool,
    /// Something of it was dropped, replaced, or not read, so what the log
    /// has of it isn't all that it said.
    pub(in crate::acp) doubt: bool,
    /// A request for it came.
    pub(in crate::acp) asked: bool,
}

/// The session's calls that are held, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeardCalls(pub(in crate::acp) VecDeque<HeardCall>);

impl HeardCalls {
    fn at(&self, thread: Thread, call: &str) -> Option<usize> {
        self.0.iter().position(|held| held.thread == thread && held.call == call)
    }

    fn get(&self, thread: Thread, call: &str) -> Option<&HeardCall> {
        self.0.get(self.at(thread, call)?)
    }

    fn hold(&mut self, call: HeardCall) {
        if self.0.len() >= MAX_HEARD_CALLS {
            self.0.pop_front();
        }
        self.0.push_back(call);
    }
}

/// Whether the log kept `text` as it came, from a bound of `limit`: it isn't
/// cut, and no character of it was replaced. An entry that was cut later says
/// so in its `more`.
fn intact(text: &str, limit: usize) -> bool {
    // A cut goes back to a character's start, and may leave a mark.
    text.len() + 2 * char::MAX.len_utf8() <= limit && !text.contains('\u{FFFD}')
}

/// What the call said of its MCP tool, and whether that leaves a doubt.
fn mcp_of(agent: &str, ways: &McpWays) -> (Option<McpTool>, bool) {
    let Some(pinned) = Pinned::of(agent) else {
        // Another agent's way of naming one isn't known.
        return (None, ways.marked);
    };
    match &pinned.way(ways).call {
        Said::Is(call) => {
            let doubt = (pinned == Pinned::Claude && ways.split_in_doubt) || call.server.is_empty() || call.tool.is_empty();
            (Some(McpTool { server: call.server.clone(), tool: call.tool.clone() }), doubt)
        }
        Said::Nothing | Said::Unreadable => (None, ways.marked),
    }
}

/// The files that content items change, and whether they say all of what is
/// changed.
fn changes_in(items: &[ToolItemForm], cwd: &str) -> (Vec<String>, bool) {
    let (mut changes, mut whole) = (Vec::new(), true);
    for item in items {
        match item {
            ToolItemForm::Content(forms::Content::Text(_)) | ToolItemForm::Terminal { .. } => {}
            ToolItemForm::RawDiff { path, .. } => changes.push(path.clone()),
            ToolItemForm::Patched { path, patch } => {
                whole &= is_diff_of(patch, std::slice::from_ref(path), cwd);
                changes.push(path.clone());
            }
            ToolItemForm::Unavailable { path } => {
                whole = false;
                changes.push(path.clone());
            }
            ToolItemForm::Content(forms::Content::Link { .. } | forms::Content::Other(_)) | ToolItemForm::Unknown { .. } => whole = false,
        }
    }
    (changes, whole)
}

fn json_of(input: &str) -> Option<Value> {
    serde_json::from_str(input).ok()
}

/// Whether `new`, a raw input as the log would keep it, leaves out a field
/// that `old` had, or `old` had none and is gone.
fn drops_a_field(old: &str, new: &str) -> bool {
    if old == new {
        return false;
    }
    let (Some(Value::Object(old)), Some(Value::Object(new))) = (json_of(old), json_of(new)) else {
        return true;
    };
    old.iter().any(|(name, value)| !value.is_null() && new.get(name).is_none_or(Value::is_null))
}

/// Whether both name one file: one text, or one place on a Windows drive with
/// either separator, as Antigravity writes a path one way and then the other.
fn is_same_path(a: &str, b: &str) -> bool {
    let has_drive = |path: &str| matches!(path.as_bytes(), [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic());
    a == b || (has_drive(a) && has_drive(b) && a.replace('\\', "/") == b.replace('\\', "/"))
}

/// What a request's call said before it.
#[derive(Default)]
struct Before {
    kind: Option<ToolKind>,
    title: Option<String>,
    input: Option<Value>,
    mcp: Option<McpTool>,
    locations: Vec<brindle_rules::Location>,
    changes: Vec<String>,
    /// The commands of its terminals.
    terminals: Vec<TerminalCommand>,
    /// The directories of its terminals whose command it didn't say.
    unnamed: Vec<Option<String>>,
    /// Not all that it said is here.
    doubt: bool,
    asked: bool,
}

/// What a terminal that a call shows runs, as far as that is known.
enum Shown {
    /// Exactly this.
    Runs(TerminalCommand),
    /// Its agent doesn't say, which Codex never does: only in which directory.
    Unnamed(Option<String>),
    /// This or something else.
    Doubt(Option<TerminalCommand>),
}

/// What the rules made of a request.
#[derive(Default)]
pub(super) struct Ruled {
    /// The option the rules answer it with, and what the log says of it.
    pub(super) answer: Option<(String, PermissionOutcome)>,
    /// Why no rule may allow it.
    pub(super) by_hand: Option<ByHand>,
    /// The rules that failed on it, with why, to be named.
    failed: Vec<(List, u32, String)>,
}

impl Step<'_> {
    /// What became of the session's rules.
    pub(super) fn rules(&mut self, input: RulesInput<'_>) {
        match input {
            // A restart of its agent says them again.
            RulesInput::Started(given, paused) => {
                let before = std::mem::take(&mut self.s.rules);
                let faults = self.take_rules(given, paused);
                if self.s.rules.set == before.set {
                    self.s.rules.named = before.named;
                } else {
                    self.say_faults(&faults);
                }
            }
            RulesInput::Adopted(Some((given, paused))) => {
                let known = self.s.transcript.rules().is_some_and(|state| state.broken.len() == 2);
                // Rules that are lost don't say for sure that they weren't
                // paused.
                let was_paused = given.rules.is_none() && self.was_paused();
                let faults = self.take_rules(given, if was_paused { Paused::Yes } else { paused });
                // Their faults were said when they came.
                if given.rules.is_none() && !known {
                    self.say_lost();
                } else if self.s.transcript.rules().is_none() {
                    self.say_faults(&faults);
                }
            }
            // The log says that there were some.
            RulesInput::Adopted(None) if self.s.transcript.rules().is_some() => {
                let given = GivenRules { rules: None, profile: String::new(), own: Vec::new() };
                self.take_rules(&given, Paused::from(self.was_paused()));
                self.say_lost();
            }
            RulesInput::Adopted(None) => {}
            RulesInput::Replaced(given) => {
                let before = std::mem::take(&mut self.s.rules);
                let faults = self.take_rules(given, before.paused);
                if self.s.rules.set == before.set {
                    self.s.rules.named = before.named;
                } else {
                    let words = change_words(&before.set, &self.s.rules);
                    self.notice(NoticeLevel::Info, NoticeWeight::Normal, words);
                    self.say_faults(&faults);
                    self.mark(Moment::Rules);
                }
            }
            RulesInput::Paused(paused) => self.s.rules.paused = paused,
        }
        self.show_rules();
    }

    /// Whether the log says that the rules are paused, which only a person
    /// ends.
    fn was_paused(&self) -> bool {
        self.s.transcript.rules().is_some_and(|state| state.paused)
    }

    fn take_rules(&mut self, given: &GivenRules, paused: Paused) -> Vec<Fault> {
        let (rules, faults) = read(given, paused);
        self.s.rules = rules;
        faults
    }

    /// Tells the clients of the rules when what they show changed.
    fn show_rules(&mut self) {
        let state = self.s.rules.state();
        if self.s.transcript.rules() != state.as_ref() {
            self.emit(Event::Rules { state });
        }
    }

    fn say_faults(&mut self, faults: &[Fault]) {
        for fault in faults.iter().take(NAMED) {
            self.notice(NoticeLevel::Warning, NoticeWeight::Normal, fault_words(fault));
        }
    }

    fn say_lost(&mut self) {
        let words = "The permission rules of this session couldn't be read after the terminal server restarted, so nothing is allowed until Brindle gives them again.";
        self.notice(NoticeLevel::Warning, NoticeWeight::Normal, words.to_owned());
    }

    /// A line about call `id` of `thread`'s log, whose id was written `raw`,
    /// before it changes the log: `opened` when it is the one that adds it.
    pub(super) fn hear_call(&mut self, thread: Thread, id: &str, raw: &str, opened: bool, kind: Option<brindle_transcript::ToolKind>, detail: &ToolDetail) {
        let (mcp, mcp_doubt) = mcp_of(&self.s.usage.agent, &detail.mcp);
        let items = match &detail.content {
            Patch::Set(items) => items.as_slice(),
            Patch::Keep | Patch::Clear => &[],
        };
        let (changes, whole) = changes_in(items, &self.s.cwd);
        let described = detail.outputs.iter().any(|form| matches!(form, OutputForm::Opened { .. }));
        let replaced = !opened && self.replaces(thread, id, kind, detail, &changes);
        let mcp = mcp.map(|tool| (tool.server, tool.tool));
        let too_long = id.len() > MAX_HEARD_ID || mcp.as_ref().is_some_and(|(server, tool)| server.len() + tool.len() > MAX_HEARD_MCP);
        // A terminal of the agent's own is described by the line that opens
        // it, and a later line would describe another.
        let odd = (described && !opened) || detail.unreadable > 0;
        let doubt = self.doubled || id != raw || mcp_doubt || !whole || replaced || too_long || odd;
        if opened {
            if too_long {
                return;
            }
            self.s.heard_calls.hold(HeardCall {
                thread,
                call: id.to_owned(),
                mcp,
                loose: matches!(detail.command, InputCommand::Unnamed),
                doubt,
                asked: false,
            });
            return;
        }
        let Some(held) = self.s.heard_calls.at(thread, id).and_then(|at| self.s.heard_calls.0.get_mut(at)) else {
            return;
        };
        held.doubt |= doubt;
        if detail.input.value().is_some() {
            held.loose = matches!(detail.command, InputCommand::Unnamed);
        }
        match (&held.mcp, mcp) {
            (_, None) => {}
            (None, Some(tool)) if !too_long => held.mcp = Some(tool),
            (Some(own), Some(tool)) if *own == tool => {}
            // Of two tools.
            (None | Some(_), Some(_)) => held.doubt = true,
        }
    }

    /// Whether a line replaces what the log has of call `id` with less than
    /// it, or with another kind.
    fn replaces(&self, thread: Thread, id: &str, kind: Option<brindle_transcript::ToolKind>, detail: &ToolDetail, changes: &[String]) -> bool {
        let Some(Entry::Tool { kind: held, content, locations, input, .. }) = self.tool(thread, id).and_then(|entry| self.entry_in(thread, entry))
        else {
            return false;
        };
        let another_kind = kind.is_some_and(|kind| kind != *held && *held != brindle_transcript::ToolKind::Other);
        let fewer_fields = match (input, detail.input.value()) {
            (Some(old), Some(new)) => drops_a_field(old, new),
            (Some(_) | None, _) => false,
        };
        let fewer_places = detail.locations.value().is_some_and(|new| locations.iter().any(|old| !new.iter().any(|new| is_same_path(&new.path, &old.path))));
        let shows_a_terminal = detail.content.value().is_some_and(|items| items.iter().any(|item| matches!(item, ToolItemForm::Terminal { .. })));
        let gone = |item: &ToolItem| match item {
            ToolItem::Diff(change) => !changes.iter().any(|new| is_same_path(new, &change.path)),
            ToolItem::Output(_) => !shows_a_terminal,
            ToolItem::Text { .. } => false,
        };
        let fewer_changes = detail.content.value().is_some() && content.iter().any(gone);
        another_kind || fewer_fields || fewer_places || fewer_changes
    }

    /// Forgets the calls that are over: that ended, or whose entry left the
    /// log.
    pub(super) fn settle_heard_calls(&mut self) {
        let mut held = std::mem::take(&mut self.s.heard_calls);
        held.0.retain(|call| {
            let entry = self.tool(call.thread, &call.call).and_then(|entry| self.entry_in(call.thread, entry));
            match entry {
                Some(Entry::Tool { status, .. }) => match status {
                    ToolStatus::Pending | ToolStatus::InProgress => true,
                    ToolStatus::Completed | ToolStatus::Failed => false,
                },
                Some(_) | None => false,
            }
        });
        self.s.heard_calls = held;
    }

    /// A request came for call `id` of `thread`'s log, which may have added
    /// the call. A second one is a person's.
    pub(super) fn heard_asked(&mut self, thread: Thread, id: &str) {
        match self.s.heard_calls.at(thread, id).and_then(|at| self.s.heard_calls.0.get_mut(at)) {
            Some(held) => held.asked = true,
            None if id.len() <= MAX_HEARD_ID => {
                self.s.heard_calls.hold(HeardCall { thread, call: id.to_owned(), mcp: None, loose: false, doubt: true, asked: true });
            }
            // Its entry is there and it isn't held, which is a doubt.
            None => {}
        }
    }

    /// What the terminal that item `item` of `entry` shows runs.
    fn terminal_of(&self, thread: Thread, entry: EntryId, item: usize, output: &brindle_transcript::Output) -> Shown {
        let named = output.command.as_ref().map(|text| TerminalCommand { text: text.clone(), directory: output.cwd.clone() });
        let open = self.log(thread).and_then(|log| {
            log.book.outputs.iter().find(|(_, open)| open.entry == entry && open.item as usize == item).map(|(id, _)| id.clone())
        });
        // An output that isn't appended to any more doesn't say whose it is.
        let Some(id) = open else {
            return Shown::Doubt(named);
        };
        if let Some(held) = self.s.terminals.live.get(&id) {
            let runs = TerminalCommand { text: held.command.clone(), directory: Some(held.cwd.clone()) };
            return if held.exact { Shown::Runs(runs) } else { Shown::Doubt(Some(runs)) };
        }
        // The agent's own, as its line said. One of Brindle's that isn't
        // there any more says nothing of what it ran.
        let is_ours = self.s.offers_terminals() && id.starts_with("brindle-");
        let is_there = output.cwd.as_ref().is_none_or(|cwd| intact(cwd, MAX_PATH));
        match named {
            named if is_ours || !is_there => Shown::Doubt(named),
            Some(named) if intact(&named.text, TEXT_CHUNK) => Shown::Runs(named),
            Some(named) => Shown::Doubt(Some(named)),
            None => Shown::Unnamed(output.cwd.clone()),
        }
    }

    /// What call `id` of `thread`'s log said before a request for it.
    fn before(&self, thread: Thread, id: &str) -> Before {
        let Some(entry) = self.tool(thread, id) else {
            return Before::default();
        };
        let Some(Entry::Tool { title, kind, content, more, locations, input, .. }) = self.entry_in(thread, entry) else {
            return Before { doubt: true, ..Before::default() };
        };
        let held = self.s.heard_calls.get(thread, id);
        let mut doubt = held.is_none_or(|held| held.doubt) || *more > 0 || !intact(title, TEXT_CHUNK);
        let input = input.as_ref().map(|input| {
            doubt |= !intact(input, RAW_LIMIT);
            let text = || Value::String(input.clone());
            match json_of(input) {
                Some(Value::Object(_)) if held.is_some_and(|held| held.loose) => text(),
                Some(read) => read,
                None => text(),
            }
        });
        doubt |= locations.len() >= MAX_LOCATIONS;
        let places = locations.iter().map(|place| {
            doubt |= !intact(&place.path, MAX_PATH);
            brindle_rules::Location { path: place.path.clone(), line: place.line.map(u64::from) }
        });
        let places = places.collect();
        let (mut changes, mut terminals, mut unnamed) = (Vec::new(), Vec::new(), Vec::new());
        for (item, shown) in content.iter().enumerate() {
            match shown {
                ToolItem::Text { .. } => {}
                ToolItem::Diff(change) => {
                    doubt |= !intact(&change.path, MAX_PATH)
                        || match change.op {
                            FileOp::Add | FileOp::Modify => false,
                            FileOp::Delete | FileOp::Move { .. } | FileOp::Copy { .. } | FileOp::Other { .. } => true,
                        };
                    changes.push(change.path.clone());
                }
                ToolItem::Output(output) => match self.terminal_of(thread, entry, item, output) {
                    Shown::Runs(command) => terminals.push(command),
                    Shown::Unnamed(directory) => unnamed.push(directory),
                    Shown::Doubt(command) => {
                        doubt = true;
                        terminals.extend(command);
                    }
                },
            }
        }
        Before {
            kind: Some(tool_kind(*kind)),
            title: Some(title.clone()),
            input,
            mcp: held.and_then(|held| held.mcp.clone()).map(|(server, tool)| McpTool { server, tool }),
            locations: places,
            changes,
            terminals,
            unnamed,
            doubt,
            asked: held.is_some_and(|held| held.asked),
        }
    }

    /// The request as the rules take it.
    fn request(&self, thread: Thread, request: &PermissionRequest) -> Request {
        let (mut facts, unnamed) = self.facts(thread, request);
        let Some(directory) = unnamed else {
            return Request::new(facts);
        };
        // A terminal whose agent doesn't say what it runs is there to show the
        // command that the request names, in the place it does say. Beside
        // anything else it is a doubt.
        match Request::new(facts.clone()).act() {
            Ok(Act::Command { text, .. }) => facts.terminal = Some(TerminalCommand { text: text.clone(), directory }),
            Ok(Act::Files | Act::Mcp(_) | Act::Fetch | Act::Search) => facts.reading = Reading::LeftOut,
            Err(_) => {}
        }
        Request::new(facts)
    }

    /// What a request says itself, as it was sent, and what its call said
    /// before. The second value is the directory of a terminal whose command
    /// its agent doesn't say.
    fn facts(&self, thread: Thread, request: &PermissionRequest) -> (Facts, Option<Option<String>>) {
        let option = |option: &forms::RequestedOption| Offered {
            kind: match &option.kind {
                forms::OptionKind::Known(PermissionKind::AllowOnce) => OptionKind::AllowOnce,
                forms::OptionKind::Known(PermissionKind::AllowAlways) => OptionKind::AllowAlways,
                forms::OptionKind::Known(PermissionKind::RejectOnce) => OptionKind::RejectOnce,
                forms::OptionKind::Known(PermissionKind::RejectAlways) => OptionKind::RejectAlways,
                forms::OptionKind::Unknown { name } => OptionKind::Unknown(name.clone()),
            },
            id: sendable_id(&option.id).then(|| option.id.clone()),
        };
        let mut facts = Facts {
            reading: Reading::NotDecoded,
            asked: Asked::ForTheFirstTime,
            title: String::new(),
            kind: ToolKind::Other,
            earlier_kind: None,
            raw_input: request.raw_input.clone(),
            earlier_input: None,
            terminal: None,
            locations: Vec::new(),
            changes: Vec::new(),
            mcp: None,
            earlier_mcp: None,
            options: request.options.iter().map(option).collect(),
            profile: self.s.rules.profile.clone(),
            cwd: self.s.cwd.clone(),
            host: self.s.rules.host.clone(),
            own: self.s.rules.own.clone(),
        };
        let RequestedCall::Read(call) = &request.call else {
            return (facts, None);
        };
        let id = super::text::bound(brindle_transcript::clean(&call.call));
        let before = self.before(thread, &id);
        let items = match &call.detail.content {
            Patch::Set(items) => items.as_slice(),
            Patch::Keep | Patch::Clear => &[],
        };
        let (changes, whole) = changes_in(items, &self.s.cwd);
        let (mcp, mcp_doubt) = mcp_of(&self.s.usage.agent, &call.detail.mcp);
        let mut left_out = !request.whole || !whole || mcp_doubt || before.doubt || id != call.call;
        left_out |= call.detail.unreadable > 0 || !call.detail.outputs.is_empty() || request.options.len() > MAX_PERMISSION_OPTIONS;
        let mut terminals = before.terminals;
        for item in items {
            let ToolItemForm::Terminal { terminal } = item else { continue };
            match self.s.terminals.live.get(terminal) {
                Some(held) => {
                    left_out |= !held.exact;
                    terminals.push(TerminalCommand { text: held.command.clone(), directory: Some(held.cwd.clone()) });
                }
                // The call's own, which is among those before, or one that
                // isn't known.
                None => left_out |= terminals.is_empty() && before.unnamed.is_empty(),
            }
        }
        terminals.dedup();
        left_out |= terminals.len() + before.unnamed.len() > 1;
        facts.reading = match (self.doubled, left_out) {
            (true, _) => Reading::KeyTwice,
            (false, true) => Reading::LeftOut,
            (false, false) => Reading::Whole,
        };
        facts.asked = if before.asked { Asked::Again } else { Asked::ForTheFirstTime };
        facts.title = call.title.value().cloned().or(before.title).unwrap_or_default();
        facts.kind = call.kind.value().copied().map(tool_kind).or(before.kind).unwrap_or(ToolKind::Other);
        facts.earlier_kind = before.kind;
        facts.earlier_input = before.input;
        facts.terminal = terminals.into_iter().next();
        let place = |place: &brindle_transcript::Location| brindle_rules::Location { path: place.path.clone(), line: place.line.map(u64::from) };
        facts.locations = call.detail.locations.value().into_iter().flatten().map(place).chain(before.locations).collect();
        facts.changes = changes.into_iter().chain(before.changes).collect();
        facts.mcp = mcp;
        facts.earlier_mcp = before.mcp;
        (facts, before.unnamed.into_iter().next())
    }

    /// Whether `request` is of a conversation that runs: `thread`'s own, of a
    /// ready agent, with nothing being cancelled. Any other is answered as it
    /// would be without rules, before one is asked.
    fn runs(&self, thread: Thread, request: &PermissionRequest) -> bool {
        let Phase::Ready { session } = &self.s.phase else {
            return false;
        };
        let its_own = match thread {
            Thread::Main => *session == request.session_id,
            Thread::Child(child) => self.child_of(&request.session_id) == Some(child) && !self.child_ended(child),
        };
        its_own && *self.s.transcript.turn() != TurnState::Cancelling && self.s.transcript.agent_turn() != AgentTurn::Stopping
    }

    /// What the rules make of `request`, which was just read.
    pub(super) fn ruled(&self, thread: Thread, request: &PermissionRequest) -> Ruled {
        if !self.runs(thread, request) {
            return Ruled::default();
        }
        let request = self.request(thread, request);
        let by_hand = match request.act() {
            Err(unclear) => Some(by_hand(unclear)),
            Ok(_) if suggest(&request).is_empty() => Some(ByHand::NothingToSuggest),
            Ok(_) => None,
        };
        let rules = &self.s.rules;
        if rules.paused == Paused::Yes || (rules.set.rules().is_empty() && rules.set.broken().is_empty()) {
            return Ruled { by_hand, ..Ruled::default() };
        }
        let decided = decide(&rules.set, &request);
        let answer = |rule: &Rule, option: &str, decision| {
            let rule = RuleRef { list: list_name(rule.list), number: rule.number, name: rule.name.clone(), decision };
            Some((option.to_owned(), PermissionOutcome::Ruled { option: option.to_owned(), rule }))
        };
        Ruled {
            answer: match decided.verdict {
                Verdict::Allow { rule, option } => answer(rule, option, RuleDecision::Allow),
                Verdict::Deny { rule, option } => answer(rule, option, RuleDecision::Deny),
                Verdict::Person(_) => None,
            },
            by_hand,
            failed: decided
                .failed
                .iter()
                .filter(|(rule, _)| !rules.named.contains(&(rule.list, rule.number)))
                .map(|(rule, failure)| (rule.list, rule.number, format!("Permission {} failed on a request: {failure}.", called(rule))))
                .collect(),
        }
    }

    /// Names each rule that failed on a request, once for each set of rules.
    pub(super) fn say_failed(&mut self, ruled: Ruled) {
        for (list, number, words) in ruled.failed {
            self.s.rules.named.push((list, number));
            self.notice(NoticeLevel::Warning, NoticeWeight::Normal, words);
            self.mark(Moment::Permission);
        }
    }
}

fn tool_kind(kind: brindle_transcript::ToolKind) -> ToolKind {
    use brindle_transcript::ToolKind as Kept;
    match kind {
        Kept::Read => ToolKind::Read,
        Kept::Edit => ToolKind::Edit,
        Kept::Delete => ToolKind::Delete,
        Kept::Move => ToolKind::Move,
        Kept::Search => ToolKind::Search,
        Kept::Execute => ToolKind::Execute,
        Kept::Think => ToolKind::Think,
        Kept::Fetch => ToolKind::Fetch,
        Kept::SwitchMode => ToolKind::SwitchMode,
        Kept::Other => ToolKind::Other,
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;
    use brindle_transcript::Asked as AskedOf;

    use super::super::harness::*;
    use super::super::{Command, Input, MAX_EVENT, Output};
    use super::*;

    // --- what a request says ---------------------------------------------

    /// A step of `agent` with nothing in it yet.
    fn step(agent: &mut Agent) -> Step<'_> {
        Step {
            now: agent.now,
            s: &mut agent.s,
            out: Output::default(),
            fault: None,
            event_limit: MAX_EVENT,
            repeats: false,
            doubled: false,
            asking: Vec::new(),
        }
    }

    /// The request of `line` as the rules would take it now.
    fn read_now(agent: &mut Agent, line: &Value) -> Request {
        let step = step(agent);
        let request = step.s.rpc.dialect().permission_request(line["params"].clone()).expect("a request");
        let thread = step.child_of(&request.session_id).map_or(Thread::Main, Thread::Child);
        step.request(thread, &request)
    }

    /// An agent named `name` that is ready in `session`, in `cwd`.
    fn named(name: &str, session: &str, cwd: &str) -> Agent {
        let mut agent = Agent::in_dir(cwd);
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1, "agentInfo": {"name": name, "version": "1"}})));
        agent.feed(&result(2, json!({"sessionId": session})));
        agent.turn("go");
        agent
    }

    /// The lines of a capture from the agent.
    fn lines(log: &str) -> impl Iterator<Item = Value> {
        log.lines().filter_map(|line| line.strip_prefix("a>c\t")).filter_map(|line| serde_json::from_str(line).ok())
    }

    /// Every request of a capture, fed to a session as it came, as a line:
    /// its kind, its command, its files' names, its MCP tool, and whether a
    /// rule may allow it.
    fn replayed(log: &str) -> Vec<String> {
        let name = lines(log).find_map(|line| Some(line.pointer("/result/agentInfo/name")?.as_str()?.to_owned())).expect("an agent");
        let cwd = log.lines().filter_map(|line| serde_json::from_str::<Value>(line.strip_prefix("c>a\t")?).ok());
        let cwd = cwd.filter_map(|line| Some(line.pointer("/params/cwd")?.as_str()?.to_owned())).next().expect("a directory");
        let asks = |line: &Value| line["method"] == "session/request_permission";
        let session = lines(log).find(asks).expect("a request")["params"]["sessionId"].as_str().expect("a session").to_owned();
        let mut agent = named(&name, &session, &cwd);
        let mut read = Vec::new();
        for line in lines(log).filter(|line| line["method"] == "session/update" || asks(line)) {
            if !asks(&line) {
                agent.feed(&line.to_string());
                continue;
            }
            let request = read_now(&mut agent, &line);
            agent.feed(&line.to_string());
            let json = request.json();
            let text = |value: &Value| value.as_str().unwrap_or("-").to_owned();
            let file = |path: &Value| path.as_str().and_then(|path| path.rsplit(['/', '\\']).next()).unwrap_or("-").to_owned();
            let paths: Vec<String> = json["paths"].as_array().into_iter().flatten().map(file).collect();
            let mcp = json["mcp"].as_object().map_or("-".to_owned(), |mcp| format!("{} {}", text(&mcp["server"]), text(&mcp["tool"])));
            let may = request.act().map_or_else(|why| format!("{why:?}"), |act| format!("{act:?}").split([' ', '(']).next().unwrap_or_default().to_owned());
            read.push(format!("{} | {} | {} | {mcp} | {may}", text(&json["kind"]), text(&json["command"]), paths.join(", ")));
        }
        read
    }

    macro_rules! capture {
        ($name:literal) => {
            ($name, include_str!(concat!("../../../tests/fixtures/acp/", $name, ".log")))
        };
    }

    /// The design's table of what the captures ask for, as a rule sees it. No
    /// field of any is one that its act doesn't know.
    #[test]
    fn a_captured_request_is_read_whole() {
        const PWSH: &str = r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command "#;
        let get = format!("execute | {PWSH}'Get-Content -Raw notes.txt' | notes.txt | - | Command");
        let set = format!(r#"execute | {PWSH}'Set-Content -Path notes.txt -Value "- apples`n- bananas`n- oranges"' |  | - | Command"#);
        let plan = "other | - |  | - | Plan";
        let cases: [((&str, &str), &[&str]); 20] = [
            (capture!("claude-agent-acp-0.112.0-edit-run"), &["edit | - | notes.txt | - | Files"]),
            (capture!("claude-agent-acp-0.115.1-air-plan"), &[plan, plan, "edit | - | notes.txt | - | Files"]),
            (capture!("claude-agent-acp-0.119.2-steering-permission"), &["execute | ping -n 5 127.0.0.1 > pong.txt | pong.txt | - | Command"]),
            (capture!("claude-agent-acp-0.117.1-air-subagent-child"), &["execute | echo child |  | - | Command", "execute | echo done |  | - | Command"]),
            (capture!("claude-0.113.0-attach-link-perm-default-at-appdata"), &["read | - | 1, 1 | - | Files"]),
            (capture!("codex-acp-2.12.0-reject"), &["execute | printf hi > hello.txt |  | - | Command"]),
            (capture!("codex-acp-2.14.0-shared-permission"), &["edit | - | hello.txt | - | Files"]),
            // The request wraps the command that its call says, and Codex calls
            // the first a read.
            (capture!("codex-acp-2.14.0-air-goal-codex"), &[&get, &set, &get, &get]),
            (capture!("codex-acp-2.13.0-air-plan-stream"), &[plan]),
            (capture!("copilot-1.0.117-apply-patch"), &["edit | - | cyc-notes.md | - | Files"]),
            (capture!("copilot-1.0.117-attach-link-at-home"), &["read | - | 1 | - | Files"]),
            (capture!("copilot-1.0.117-client-terminal"), &["execute | seq 1 4 |  | - | Command", "execute | cmd /c echo 1 2 3 4 |  | - | Command"]),
            (capture!("copilot-1.0.122-air-bash"), &["execute | bash -lc 'python --version' |  | - | Command"]),
            // Its patch is of two files, and it asks for each by itself.
            (
                capture!("copilot-1.0.122-air-edit-write"),
                &["edit | - | notes.txt | - | MoreThanOne", "edit | - | todo.txt, notes.txt | - | AskedAgain", "edit | - | later.txt | - | Files"],
            ),
            (capture!("copilot-1.0.127-shared-cwd"), &["execute | cd; Get-Location |  | - | Command"]),
            (capture!("antigravity-1.5.16-edit-run"), &["edit | - | notes.txt | - | Files", "execute | seq 1 4 |  | - | Command"]),
            (
                capture!("antigravity-1.5.17-client-terminal"),
                &["execute | seq 1 4 |  | - | Command", "execute | cmd /c echo 1 2 3 4 |  | - | Command"],
            ),
            (capture!("antigravity-1.5.27-air-background-bash"), &["execute | python --version |  | - | Command"]),
            (capture!("antigravity-1.5.27-shared-cwd"), &["execute | cd; (Get-Location).Path |  | - | Command", "execute | cmd /c cd |  | - | Command"]),
            // It writes its path one way in the call and another in the request.
            (capture!("agy-1.5.17-attach-no-dirs-at-appdata"), &["read | - | 1, 1 | - | Files"]),
        ];
        for ((name, log), expected) in cases {
            assert_eq!(replayed(log), expected, "{name}");
        }
    }

    /// The options that every capture has.
    fn once() -> Value {
        json!([
            {"optionId": "yes", "name": "Yes", "kind": "allow_once"},
            {"optionId": "always", "name": "Always", "kind": "allow_always"},
            {"optionId": "no", "name": "No", "kind": "reject_once"},
        ])
    }

    fn on(session: &str, id: u64, call: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission",
            "params": {"sessionId": session, "toolCall": call, "options": once()}})
    }

    /// Request `id` of `call` in the conversation.
    fn asking(id: u64, call: Value) -> Value {
        on("s1", id, call)
    }

    fn call(call: Value) -> String {
        let mut call = call;
        call["sessionUpdate"] = json!("tool_call");
        update(call)
    }

    fn again(call: Value) -> String {
        let mut call = call;
        call["sessionUpdate"] = json!("tool_call_update");
        update(call)
    }

    /// Codex's name, whose way of saying things most tests take.
    const CODEX: &str = "@agentclientprotocol/codex-acp";
    const CLAUDE: &str = "@agentclientprotocol/claude-agent-acp";
    const ANTIGRAVITY: &str = "Antigravity ACP Server";

    fn why(agent: &mut Agent, call: Value) -> Option<Unclear> {
        read_now(agent, &asking(9, call)).act().err().cloned()
    }

    const LEFT_OUT: Option<Unclear> = Some(Unclear::NotReadWhole(Reading::LeftOut));

    /// An MCP tool is known by each agent's structured fields, in the request
    /// or in its call before. No capture has its names, which were masked.
    #[test]
    fn an_mcp_tool_is_known_by_its_agents_own_fields() {
        let claude = json!({"toolCallId": "c1", "title": "t", "name": "mcp__docs__find", "rawInput": {"q": "a"}, "_meta": {
            "claudeCode": {"toolName": "mcp__docs__find"}, "is_mcp_tool_call": true,
            "jetbrains": {"air": {"version": 1, "mcp": {"server": "docs", "tool": "find"}}}}});
        let codex = json!({"toolCallId": "c1", "title": "t", "_meta": {"is_mcp_tool_call": true},
            "rawInput": {"server": "docs", "tool": "find", "arguments": {"q": "a"}}});
        let wrapped = json!({"ServerName": "docs", "ToolName": "find", "Arguments": {"q": "a"}});
        let antigravity = json!({"toolCallId": "c1", "name": "call_mcp_tool", "title": "t", "kind": "execute", "rawInput": wrapped, "args": wrapped});
        let tool = Act::Mcp(McpTool { server: "docs".into(), tool: "find".into() });
        for (name, of) in [(CLAUDE, claude), (CODEX, codex), (ANTIGRAVITY, antigravity)] {
            let mut agent = named(name, "s1", "/w");
            let read = read_now(&mut agent, &asking(9, of.clone()));
            assert_eq!(read.act(), Ok(&tool), "{name}");
            assert_eq!((&read.json()["kind"], &read.json()["mcp"]), (&json!("mcp"), &json!({"server": "docs", "tool": "find"})), "{name}");
            // Said by the call alone.
            agent.feed(&call(of.clone()));
            let read = read_now(&mut agent, &asking(9, json!({"toolCallId": "c1", "title": "t"})));
            assert_eq!(read.act(), Ok(&tool), "{name}, before");
            // Of another tool than the call.
            let another = brindle_remote_protocol::serde_json::from_str(&of.to_string().replace("find", "drop")).expect("a call");
            assert_eq!(why(&mut agent, another), Some(Unclear::MoreThanOne), "{name}, another");
        }
        // One by a name alone, which any agent may give any tool.
        let mut agent = named("Copilot", "s1", "/w");
        assert!(why(&mut agent, json!({"toolCallId": "c1", "name": "mcp__docs__find", "title": "t", "rawInput": {"q": "a"}, "_meta": {"is_mcp_tool_call": true}})).is_some());
    }

    /// An edit that comes with a terminal is two things, whatever says what the
    /// terminal runs.
    #[test]
    fn an_edit_whose_call_holds_a_terminal_is_a_persons() {
        let edit = json!({"toolCallId": "c1", "title": "Edit a", "kind": "edit", "rawInput": {"file_path": "/w/a"}});
        let holding = |meta: Value| {
            let mut call = edit.clone();
            call["content"] = json!([{"type": "terminal", "terminalId": "t1"}]);
            call["_meta"] = meta;
            call
        };
        let mut agent = named(CODEX, "s1", "/w");
        assert_eq!(why(&mut agent, edit.clone()), None);
        agent.feed(&call(holding(json!({"terminal_info": {"terminal_id": "t1", "command": "make", "cwd": "/w"}}))));
        assert!(why(&mut agent, edit.clone()).is_some());
        for info in [json!({"terminal_id": "t1", "cwd": "/w"}), json!({"terminal_id": "t1"})] {
            let mut agent = named(CODEX, "s1", "/w");
            agent.feed(&call(holding(json!({"terminal_info": info}))));
            assert_eq!(why(&mut agent, edit.clone()), LEFT_OUT, "{info}");
        }
    }

    /// Codex's terminal says no command, only where it runs. It is there to
    /// show the one that the request names, and counts as a doubt elsewhere.
    #[test]
    fn a_terminal_without_a_command_shows_the_one_that_is_named() {
        let run = |id: &str, cwd: &str| {
            json!({"toolCallId": id, "title": "ls", "kind": "execute", "rawInput": {"command": "ls", "cwd": "/w"},
                "content": [{"type": "terminal", "terminalId": id}], "_meta": {"terminal_info": {"terminal_id": id, "cwd": cwd}}})
        };
        let ask = |id: &str| json!({"toolCallId": id, "title": "ls", "kind": "execute", "rawInput": {"command": "ls", "cwd": "/w"}});
        let mut agent = named(CODEX, "s1", "/w");
        agent.feed(&call(run("c1", "/w")));
        assert_eq!(why(&mut agent, ask("c1")), None);
        agent.feed(&call(run("c2", "/elsewhere")));
        assert_eq!(why(&mut agent, ask("c2")), Some(Unclear::MoreThanOne));
        // A later line of the call that takes the terminal away.
        agent.feed(&call(run("c3", "/w")));
        agent.feed(&again(json!({"toolCallId": "c3", "content": []})));
        assert_eq!(why(&mut agent, ask("c3")), LEFT_OUT);
        // Its output ended.
        agent.feed(&call(run("c4", "/w")));
        agent.feed(&again(json!({"toolCallId": "c4", "_meta": {"terminal_exit": {"terminal_id": "c4", "exit_code": 0}}})));
        assert_eq!(why(&mut agent, ask("c4")), LEFT_OUT);
    }

    /// Ready in `s1`, and offered terminals.
    fn with_terminals() -> Agent {
        let mut agent = Agent::in_dir("/w");
        assert!(agent.s.offer_terminals(Some(&[("HOME".to_owned(), "/home/u".to_owned())].into())));
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1, "agentInfo": {"name": CODEX, "version": "1"}})));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent.turn("go");
        agent
    }

    /// A terminal that Brindle runs for the agent counts only when its line is
    /// exactly what runs: no environment, and nothing quoted, cleaned, or cut.
    #[test]
    fn a_terminal_that_shows_less_than_it_runs_is_a_persons() {
        let long = "x".repeat(brindle_transcript::TEXT_CHUNK);
        let cases = [
            (json!({"command": "ls", "args": ["-l"]}), None),
            (json!({"command": "ls", "args": ["-l"], "cwd": "/w/sub"}), None),
            (json!({"command": "ls", "env": [{"name": "PATH", "value": "/tmp"}]}), LEFT_OUT),
            (json!({"command": "ls", "args": ["a b"]}), LEFT_OUT),
            (json!({"command": "ls", "args": [""]}), LEFT_OUT),
            (json!({"command": "ls", "args": ["$HOME"]}), LEFT_OUT),
            (json!({"command": "ls", "args": ["a\u{7}"]}), LEFT_OUT),
            (json!({"command": "ls", "args": [long]}), LEFT_OUT),
        ];
        for (n, (params, expected)) in cases.into_iter().enumerate() {
            let mut agent = with_terminals();
            let mut params = params;
            params["sessionId"] = json!("s1");
            let out = agent.feed(&json!({"jsonrpc": "2.0", "id": 40, "method": "terminal/create", "params": params}).to_string());
            let [super::super::TerminalOp::Start { terminal, .. }] = out.terminals.as_slice() else {
                panic!("{:?}", out.terminals);
            };
            let ask = json!({"toolCallId": "c1", "title": "ls", "kind": "execute", "content": [{"type": "terminal", "terminalId": terminal}]});
            assert_eq!(why(&mut agent, ask.clone()), expected, "case {n}");
            // Held by the call before, and not by the request.
            agent.feed(&call(ask));
            assert_eq!(why(&mut agent, json!({"toolCallId": "c1", "title": "ls"})), expected, "case {n}, before");
        }
        // One that isn't known.
        let mut agent = with_terminals();
        let ask = json!({"toolCallId": "c1", "title": "ls", "kind": "execute", "rawInput": {"command": "ls"}, "content": [{"type": "terminal", "terminalId": "brindle-7"}]});
        assert_eq!(why(&mut agent, ask), LEFT_OUT);
    }

    /// What the log cuts, cleans, or drops of a call isn't taken for all of it.
    #[test]
    fn a_call_that_the_log_doesnt_keep_whole_is_a_persons() {
        let edit = |id: &str| json!({"toolCallId": id, "title": "Edit a", "kind": "edit", "rawInput": {"file_path": "/w/a"}});
        let with = |field: &str, value: Value| {
            let mut call = edit("c1");
            call[field] = value;
            call
        };
        let long = "x".repeat(RAW_LIMIT);
        for (what, line) in [
            ("a long input", with("rawInput", json!({"file_path": "/w/a", "content": long}))),
            ("an input with a character that isn't shown", with("rawInput", json!({"file_path": "/w/a\u{7}"}))),
            ("a long title", with("title", json!("x".repeat(TEXT_CHUNK + 1)))),
            ("many places", with("locations", json!(vec![json!({"path": "/w/a"}); MAX_LOCATIONS + 1]))),
            ("a long place", with("locations", json!([{"path": format!("/w/{}", "x".repeat(MAX_PATH))}]))),
            ("content of an unknown type", with("content", json!([{"type": "later"}]))),
            ("a picture", with("content", json!([{"type": "content", "content": {"type": "image", "data": "", "mimeType": "image/png"}}]))),
            ("an id with a character that isn't shown", with("toolCallId", json!("c1\u{7}"))),
        ] {
            let mut agent = named(CODEX, "s1", "/w");
            let id = line["toolCallId"].clone();
            agent.feed(&call(line));
            assert!(why(&mut agent, json!({"toolCallId": id, "title": "Edit a", "rawInput": {"file_path": "/w/a"}})).is_some(), "{what}");
        }
        // The same call with nothing odd.
        let mut agent = named(CODEX, "s1", "/w");
        agent.feed(&call(edit("c1")));
        assert_eq!(why(&mut agent, json!({"toolCallId": "c1", "title": "Edit a"})), None);
        // A later line that says less, or something else.
        for (n, less) in [
            json!({"toolCallId": "c1", "rawInput": {}}),
            json!({"toolCallId": "c1", "kind": "read"}),
            json!({"toolCallId": "c1", "locations": []}),
        ]
        .into_iter()
        .enumerate()
        {
            let mut agent = named(CODEX, "s1", "/w");
            agent.feed(&call(with("locations", json!([{"path": "/w/a"}]))));
            agent.feed(&again(less));
            assert!(why(&mut agent, edit("c1")).is_some(), "case {n}");
        }
        // More calls at once than are held.
        let mut agent = named(CODEX, "s1", "/w");
        for n in 0..=MAX_HEARD_CALLS {
            agent.feed(&call(edit(&format!("c{n}"))));
        }
        assert_eq!(why(&mut agent, edit("c0")), LEFT_OUT);
        assert_eq!(why(&mut agent, edit("c1")), None);
    }

    /// A line with a key given twice may be read another way by another reader,
    /// and so may a part of a request that isn't known.
    #[test]
    fn a_line_that_may_be_read_two_ways_is_a_persons() {
        let line = asking(9, json!({"toolCallId": "c1", "title": "ls", "kind": "execute", "rawInput": {"command": "ls"}})).to_string();
        let allow = given(&[(Wire::Allow, "true")]);
        let ruled = |line: &str| {
            let mut agent = with_rules(&allow);
            agent.feed(line);
            outcome(&agent)
        };
        assert!(matches!(ruled(&line), Some(PermissionOutcome::Ruled { .. })));
        assert_eq!(ruled(&line.replace(r#""command":"ls""#, r#""command":"rm","command":"ls""#)), None);
        assert_eq!(ruled(&line.replace(r#""options":"#, r#""later":{"run":"rm"},"options":"#)), None);
        assert_eq!(ruled(&line.replace(r#""title":"#, r#""later":"rm","title":"#)), None);
        // A key given twice in what its call said.
        let mut agent = with_rules(&allow);
        let before = call(json!({"toolCallId": "c1", "title": "ls", "kind": "execute", "rawInput": {"command": "ls"}}));
        agent.feed(&before.replace(r#""command":"ls""#, r#""command":"rm","command":"ls""#));
        agent.feed(&line);
        assert_eq!(outcome(&agent), None);
    }

    // --- what the rules decide (decision 7) ------------------------------

    fn given(rules: &[(Wire, &str)]) -> GivenRules {
        given_lists(rules, RuleListForm::none())
    }

    fn given_lists(global: &[(Wire, &str)], profile: RuleListForm) -> GivenRules {
        let rule = |(at, (decision, when)): (usize, &(Wire, &str))| WireRule { decision: *decision, name: None, number: at as u32 + 1, when: (*when).to_owned() };
        let global = RuleListForm::Ready { rules: global.iter().enumerate().map(rule).collect() };
        GivenRules {
            rules: Some(RulesForm { host: "local".into(), global, profile, own: vec!["/home/u/.config/brindle".into()] }),
            profile: "Codex".into(),
            own: vec!["/run/user/1000/brindle".into()],
        }
    }

    /// Codex, ready and in a turn, with these rules.
    fn with_rules(given: &GivenRules) -> Agent {
        let mut agent = named(CODEX, "s1", "/w");
        agent.step(Input::Rules(RulesInput::Started(given, Paused::No)));
        agent
    }

    fn run(id: u64, command: &str) -> Value {
        asking(id, json!({"toolCallId": format!("c{id}"), "title": command, "kind": "execute", "rawInput": {"command": command, "cwd": "/w"}}))
    }

    /// The last request's outcome, `None` while it waits.
    fn outcome(agent: &Agent) -> Option<PermissionOutcome> {
        match agent.last_permission().1 {
            Entry::Permission { outcome, .. } => outcome,
            other => panic!("{other:?}"),
        }
    }

    fn by_hand_of(agent: &Agent) -> Option<ByHand> {
        match agent.last_permission().1 {
            Entry::Permission { asks, .. } => asks.and_then(|asked: AskedOf| asked.by_hand),
            other => panic!("{other:?}"),
        }
    }

    /// What request `id` was answered with.
    fn answered(agent: &Agent, id: u64) -> Option<&Value> {
        agent.sent.iter().rfind(|line| line["id"] == id && line.get("method").is_none()).map(|line| &line["result"]["outcome"])
    }

    fn selected(option: &str) -> Value {
        json!({"outcome": "selected", "optionId": option})
    }

    fn by_rule(option: &str, number: u32, decision: RuleDecision) -> Option<PermissionOutcome> {
        Some(PermissionOutcome::Ruled { option: option.into(), rule: RuleRef { list: RuleList::Global, number, name: None, decision } })
    }

    #[test]
    fn a_rule_answers_and_nothing_ever_shows_the_request_waiting() {
        let mut agent = with_rules(&given(&[(Wire::Allow, r#"runs("cargo test")"#), (Wire::Deny, r#"mentions("rm")"#), (Wire::Ask, r#"mentions("push")"#)]));
        let out = agent.feed(&run(7, "cargo test -q").to_string());
        assert_eq!(answered(&agent, 7), Some(&selected("yes")));
        assert_eq!(outcome(&agent), by_rule("yes", 1, RuleDecision::Allow));
        assert_eq!(out.checkpoint, Some(Moment::Permission), "stored before the answer goes");
        // The call, and the request with its answer: no event of it waiting.
        assert_eq!(shape(&out.events), ["added tool", "tool changed", "added permission"]);
        assert_eq!((agent.turn_state(), agent.activity()), (&TurnState::Working, brindle_transcript::Activity::Working));
        assert_eq!(by_hand_of(&agent), None);

        let out = agent.feed(&run(8, "rm -rf x").to_string());
        assert_eq!(answered(&agent, 8), Some(&selected("no")));
        assert_eq!(outcome(&agent), by_rule("no", 2, RuleDecision::Deny));
        assert_eq!(shape(&out.events), ["added tool", "tool changed", "added permission"]);
        assert!(outcome(&agent).is_some_and(|outcome| outcome.refused(&[])));

        for (id, command) in [(9, "git push"), (10, "cargo build")] {
            agent.feed(&run(id, command).to_string());
            assert_eq!((answered(&agent, id), outcome(&agent)), (None, None), "{command}");
        }
        // Nobody's answer takes the first back, and the person's goes on.
        let entries: Vec<EntryId> = agent.s.transcript.entries().filter(|(_, entry)| matches!(entry, Entry::Permission { .. })).map(|(id, _)| id).collect();
        let out = agent.cmd(Command::Answer { entry: entries[0], option: Some("no".into()) });
        assert!(matches!(out.reply, Some(Err(_))), "{:?}", out.reply);
        agent.cmd(Command::Answer { entry: entries[2], option: Some("yes".into()) });
        assert_eq!(answered(&agent, 9), Some(&selected("yes")));
    }

    #[test]
    fn a_request_with_no_one_way_to_allow_it_once_is_a_persons() {
        let allow = given(&[(Wire::Allow, "true")]);
        let options = |options: Value| {
            let mut line = run(7, "ls");
            line["params"]["options"] = options;
            let mut agent = with_rules(&allow);
            agent.feed(&line.to_string());
            assert_eq!((answered(&agent, 7), outcome(&agent)), (None, None));
            by_hand_of(&agent)
        };
        let option = |id: &str, kind: &str| json!({"optionId": id, "name": "n", "kind": kind});
        assert_eq!(options(json!([option("a", "allow_always"), option("n", "reject_once")])), Some(ByHand::Options));
        assert_eq!(options(json!([option("a", "allow_once"), option("b", "allow_once"), option("n", "reject_once")])), Some(ByHand::Options));
        assert_eq!(options(json!([option("a", "allow_once"), option("a", "allow_always"), option("n", "reject_once")])), Some(ByHand::Options));
        // One past the options that a row shows.
        let mut many: Vec<Value> = (0..MAX_PERMISSION_OPTIONS).map(|n| option(&format!("o{n}"), "allow_always")).collect();
        many.push(option("a", "allow_once"));
        assert_eq!(options(json!(many)), Some(ByHand::Unread));
    }

    #[test]
    fn a_second_request_for_a_call_and_a_seventeenth_are_a_persons() {
        let mut agent = with_rules(&given(&[(Wire::Allow, r#"runs("ls")"#), (Wire::Deny, r#"mentions("rm")"#)]));
        agent.feed(&run(7, "ls").to_string());
        assert_eq!(outcome(&agent), by_rule("yes", 1, RuleDecision::Allow));
        let mut second = run(8, "ls");
        second["params"]["toolCall"]["toolCallId"] = json!("c7");
        agent.feed(&second.to_string());
        assert_eq!((outcome(&agent), by_hand_of(&agent)), (None, Some(ByHand::AskedAgain)));
        // A denial still counts for one.
        second["id"] = json!(9);
        second["params"]["toolCall"]["rawInput"]["command"] = json!("rm x");
        agent.feed(&second.to_string());
        assert_eq!(outcome(&agent), by_rule("no", 2, RuleDecision::Deny));
        // With as many waiting as there may be, a rule still decides, and one
        // for a person is cancelled as it is today.
        for id in 20..20 + crate::acp::rpc::MAX_WAITING as u64 {
            agent.feed(&run(id, "make").to_string());
        }
        agent.feed(&run(50, "ls -l").to_string());
        assert_eq!(answered(&agent, 50), Some(&selected("yes")));
        agent.feed(&run(51, "make").to_string());
        assert_eq!(answered(&agent, 51), Some(&json!({"outcome": "cancelled"})));
    }

    #[test]
    fn what_doesnt_run_is_answered_before_a_rule_is_asked() {
        let both = given(&[(Wire::Allow, "true"), (Wire::Deny, r#"mentions("rm")"#)]);
        // While its turn is being cancelled.
        let mut agent = with_rules(&both);
        agent.cmd(Command::Cancel);
        assert_eq!(*agent.turn_state(), TurnState::Cancelling);
        for (id, command) in [(7, "ls"), (8, "rm x")] {
            agent.feed(&run(id, command).to_string());
            assert_eq!((answered(&agent, id), outcome(&agent)), (Some(&json!({"outcome": "cancelled"})), Some(PermissionOutcome::Cancelled)), "{command}");
        }
        // Of a session that isn't this one.
        let mut agent = with_rules(&both);
        agent.feed(&on("s9", 7, run(7, "ls")["params"]["toolCall"].clone()).to_string());
        assert_ne!(answered(&agent, 7), Some(&selected("yes")));
        // Before its agent is ready.
        let mut agent = Agent::in_dir("/w");
        agent.step(Input::Rules(RulesInput::Started(&both, Paused::No)));
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1, "agentInfo": {"name": CODEX, "version": "1"}})));
        agent.feed(&run(7, "ls").to_string());
        assert_ne!(answered(&agent, 7), Some(&selected("yes")));
    }

    #[test]
    fn a_subagents_request_is_decided_by_the_same_rules_until_it_ends() {
        let mut agent = with_rules(&given(&[(Wire::Allow, r#"runs("ls")"#)]));
        agent.feed(&update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "kid", "name": "Kid", "task": "look"})));
        let ask = |id: u64, command: &str| on("kid", id, run(id, command)["params"]["toolCall"].clone()).to_string();
        let out = agent.feed(&ask(7, "ls"));
        assert_eq!(answered(&agent, 7), Some(&selected("yes")));
        assert!(out.asks.is_empty(), "nobody is told of it: {:?}", out.asks);
        assert!(out.threads.iter().any(|(_, event)| matches!(event, Event::Added { entry: Entry::Permission { outcome: Some(PermissionOutcome::Ruled { .. }), .. }, .. })));
        assert!(!agent.feed(&ask(8, "make")).asks.is_empty());
        agent.feed(&update(json!({"sessionUpdate": "subagent_state_update", "subagentSessionId": "kid", "state": "completed"})));
        agent.feed(&ask(9, "ls"));
        assert_eq!(answered(&agent, 9), Some(&json!({"outcome": "cancelled"})));
    }

    // --- what the log says of the rules (decision 9) ---------------------

    fn state(agent: &Agent) -> Option<RulesState> {
        agent.s.transcript.rules().cloned()
    }

    fn replace(agent: &mut Agent, given: &GivenRules) -> Output {
        agent.step(Input::Rules(RulesInput::Replaced(given)))
    }

    #[test]
    fn a_change_of_the_rules_is_said_and_the_same_ones_arent() {
        let first = given(&[(Wire::Allow, r#"runs("ls")"#)]);
        let mut agent = with_rules(&first);
        assert_eq!(state(&agent), Some(RulesState { allow: 1, ask: 0, deny: 0, paused: false, broken: Vec::new() }));
        assert_eq!(agent.notices(), Vec::<String>::new());
        assert!(replace(&mut agent, &first).events.is_empty());

        let mut more = given(&[(Wire::Allow, r#"runs("ls")"#), (Wire::Deny, r#"mentions("rm")"#)]);
        if let Some(rules) = &mut more.rules {
            let named = WireRule { decision: Wire::Allow, name: Some("cargo test".into()), number: 1, when: r#"runs("cargo test")"#.into() };
            rules.profile = RuleListForm::Ready { rules: vec![named] };
        }
        let out = replace(&mut agent, &more);
        assert_eq!(out.checkpoint, Some(Moment::Rules));
        assert_eq!(agent.notices(), [r#"Permission rules changed: 2 new (deny rule 2 (global), allow "cargo test"). Now 2 allow, 0 ask, 1 deny."#]);
        replace(&mut agent, &given_lists(&[], RuleListForm::Broken { why: "x".into(), rules: Vec::new() }));
        replace(&mut agent, &given(&[]));
        let said = agent.notices();
        assert_eq!(said[1..], [
            "Permission rules changed. Now 0 allow, 0 ask, 0 deny. The profile's list has an error, so nothing is allowed.",
            "Permission rules changed. There are none now, so every request is shown.",
        ]);
        assert_eq!(state(&agent), None);
        // Six new ones: five are named.
        let six: Vec<(Wire, String)> = (0..6).map(|n| (Wire::Ask, format!("mentions(\"w{n}\")"))).collect();
        let six: Vec<(Wire, &str)> = six.iter().map(|(decision, when)| (*decision, when.as_str())).collect();
        replace(&mut agent, &given(&six));
        assert!(agent.notices().last().is_some_and(|text| text.starts_with("Permission rules changed: 6 new (") && text.contains("and 1 more). Now 0 allow, 6 ask, 0 deny.")));
    }

    /// A rule that the server can't read breaks its list, and is said.
    #[test]
    fn a_rule_that_this_server_cant_read_allows_nothing() {
        let mut agent = with_rules(&given(&[(Wire::Allow, "true"), (Wire::Deny, "reduce . as $x (0; 1)")]));
        assert_eq!(state(&agent).map(|state| state.broken), Some(vec![RuleList::Global]));
        assert!(agent.notices()[0].starts_with("This server can't use permission rule 2 (global): "), "{:?}", agent.notices());
        agent.feed(&run(7, "ls").to_string());
        assert_eq!(outcome(&agent), None);
        // And so does a client that names more directories than are kept.
        let mut many = given(&[(Wire::Allow, "true")]);
        if let Some(rules) = &mut many.rules {
            rules.own = vec!["/a".into(); MAX_OWN + 1];
        }
        let mut agent = with_rules(&many);
        assert_eq!(state(&agent).map(|state| state.broken.len()), Some(2));
        agent.feed(&run(7, "ls").to_string());
        assert_eq!(outcome(&agent), None);
    }

    /// A rule that fails is named once, until the rules are replaced. An
    /// `allow` that has nothing to say of a request isn't one.
    #[test]
    fn a_rule_that_fails_is_named_once() {
        let rules = given(&[(Wire::Allow, r#".command | startswith("ls")"#), (Wire::Deny, r#".rawInput | startswith("rm")"#)]);
        let mut agent = with_rules(&rules);
        let edit = |id: u64| asking(id, json!({"toolCallId": format!("c{id}"), "title": "Edit", "kind": "edit", "rawInput": {"file_path": "/w/a"}})).to_string();
        agent.feed(&edit(7));
        assert_eq!(outcome(&agent), None);
        let [said] = &agent.notices()[..] else {
            panic!("{:?}", agent.notices());
        };
        assert!(said.starts_with("Permission rule 2 (global) failed on a request: "), "{said}");
        agent.feed(&edit(8));
        assert_eq!(agent.notices().len(), 1);
        // The same rules again change nothing.
        replace(&mut agent, &rules);
        agent.feed(&edit(9));
        assert_eq!(agent.notices().len(), 1);
        let mut named = given(&[(Wire::Deny, r#".rawInput | startswith("rm")"#)]);
        if let Some(RulesForm { global: RuleListForm::Ready { rules }, .. }) = &mut named.rules {
            rules[0].name = Some("no rm".into());
        }
        replace(&mut agent, &named);
        agent.feed(&edit(10));
        assert!(matches!(&agent.notices()[..], [_, _, said] if said.starts_with("Permission rule \"no rm\" failed on a request: ")), "{:?}", agent.notices());
    }

    /// A request that waits is the person's, whatever becomes of the rules.
    #[test]
    fn a_waiting_request_stays_when_the_rules_change_or_resume() {
        let mut agent = with_rules(&given(&[(Wire::Allow, r#"runs("ls")"#)]));
        agent.step(Input::Rules(RulesInput::Paused(Paused::Yes)));
        assert_eq!(state(&agent).map(|state| state.paused), Some(true));
        agent.feed(&run(7, "ls").to_string());
        agent.step(Input::Rules(RulesInput::Paused(Paused::No)));
        let out = replace(&mut agent, &given(&[(Wire::Allow, "true")]));
        assert!(out.stdin.is_empty());
        assert_eq!((answered(&agent, 7), outcome(&agent)), (None, None));
        agent.feed(&run(8, "ls").to_string());
        assert_eq!(outcome(&agent), by_rule("yes", 1, RuleDecision::Allow));
        // A pause outlasts new rules.
        agent.step(Input::Rules(RulesInput::Paused(Paused::Yes)));
        replace(&mut agent, &given(&[(Wire::Allow, r#"runs("ls")"#)]));
        assert_eq!(state(&agent).map(|state| state.paused), Some(true));
        agent.feed(&run(9, "ls").to_string());
        assert_eq!(outcome(&agent), None);
    }

    /// A new core steps the rules in from what was kept, and says when they
    /// aren't there any more (decision 8).
    #[test]
    fn a_new_core_decides_by_the_rules_that_were_kept() {
        let rules = given(&[(Wire::Allow, r#"runs("ls")"#), (Wire::Deny, "reduce . as $x (0; 1)")]);
        let agent = with_rules(&rules);
        let adopted = |held: Option<&GivenRules>, paused: Paused| {
            let mut new = named(CODEX, "s1", "/w");
            new.s = agent.round_trip();
            new.client = new.s.transcript.clone();
            new.step(Input::Rules(RulesInput::Adopted(held.map(|given| (given, paused)))));
            new.feed(&run(7, "ls").to_string());
            new
        };
        let said = agent.notices().len();
        // Broken as before, which isn't said again.
        let new = adopted(Some(&rules), Paused::No);
        assert_eq!((state(&new), new.notices().len(), outcome(&new)), (state(&agent), said, None));
        let whole = given(&[(Wire::Allow, r#"runs("ls")"#)]);
        assert_eq!(outcome(&adopted(Some(&whole), Paused::No)), by_rule("yes", 1, RuleDecision::Allow));
        assert_eq!(outcome(&adopted(Some(&whole), Paused::Yes)), None);
        let lost = GivenRules { rules: None, ..whole.clone() };
        for held in [None, Some(&lost)] {
            let new = adopted(held, Paused::No);
            assert_eq!(outcome(&new), None);
            assert_eq!(state(&new).map(|state| state.broken.len()), Some(2));
            assert!(new.notices().last().is_some_and(|text| text.contains("couldn't be read after the terminal server restarted")));
        }
        // A session that never had any.
        let mut new = named(CODEX, "s1", "/w");
        new.step(Input::Rules(RulesInput::Adopted(None)));
        assert_eq!((state(&new), new.notices().len()), (None, 0));
    }
}
