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
//!   ([`HeardCall`]): its MCP tool or its agent's own, that a line of it left a
//!   doubt, and that it was asked about before. A call whose entry is there and
//!   that isn't held (past [`MAX_HEARD_CALLS`], ended, or from before this) is
//!   in doubt. So is one whose entry left the log while it ran, one that
//!   another conversation of the session knows, and, once a line couldn't be
//!   read, every one ([`HeardCalls::lost`]).
//! - **Only the first moment counts.** A request is decided as it comes, or
//!   it waits for a person, and no rule looks at it again. What the rule
//!   editor tries on a request that waits ([`AgentSession::try_rule`]) answers
//!   nothing: it is told whether a rule would allow it, and that is all.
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

use brindle_remote_protocol::rules::{AllowedCommand, RuleAllows, RuleDecision as Wire, RuleForm as WireRule, RuleListForm, RuleSuggestion, RuleTried, RulesForm};
use brindle_remote_protocol::serde_json::{self, Value};
use brindle_rules::{
    Act, Allows, Asked, Decision, Facts, Fault, FirstWords, List, ListForm, McpTool, Offered, OptionKind, PatternSaid, Reading, Request, Rule, RuleForm,
    RuleSet, Shell, ShellSaid, Suggestion, TerminalCommand, ToolKind, Unclear, Verdict, decide, is_diff_of, suggest,
};
use brindle_transcript::{
    AgentTurn, AllowedParts, ByHand, Entry, EntryId, Event, FileOp, MAX_LOCATIONS, MAX_PATH, NoticeLevel, NoticeWeight, PermissionKind, PermissionOutcome,
    RAW_LIMIT, RuleDecision, RuleList, RuleRef, RuledBy, RulesState, TEXT_CHUNK, Thread, ToolItem, ToolStatus, TurnState,
};

use crate::acp::forms::{self, InputCommand, McpWays, OutputForm, OwnTool, Patch, PermissionRequest, RequestedCall, Said, ToolDetail, ToolItemForm};
use crate::acp::limits::MAX_PERMISSION_OPTIONS;
use crate::acp::rpc::Ask;

use super::lifecycle::Phase;
use super::own_calls::Pinned;
use super::text::{bound, sendable_id};
use super::{AgentSession, Moment, Step};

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

/// The most requests of a session that are kept to try rules on. One may take
/// half a megabyte.
const MAX_KEPT_REQUESTS: usize = 8;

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

/// The set with one rule, which allows what `when` matches, or why this server
/// can't use that filter.
fn allow_alone(when: &str) -> Result<RuleSet, String> {
    let rule = RuleForm { number: 1, name: None, decision: Decision::Allow, when: when.to_owned() };
    let (set, faults) = RuleSet::compile(ListForm::Ready(vec![rule]), ListForm::Ready(Vec::new()));
    match faults.into_iter().next() {
        None => Ok(set),
        Some(fault) => Err(fault.why.to_string()),
    }
}

/// `suggestion` for `request` as the client is told of it. What it allows says
/// what its label needs that the filter alone would have to be read for.
fn offered(suggestion: Suggestion, request: &Request) -> Option<RuleSuggestion> {
    let reads = request.json().get("kind").and_then(Value::as_str) == Some("read");
    let allows = match suggestion.allows {
        Allows::ThisCommandHere => RuleAllows::ThisCommand,
        Allows::AnyArguments(words) => RuleAllows::AnyArguments { words },
        Allows::ShortArguments(words) => RuleAllows::ShortArguments { words },
        Allows::Parts(each) => {
            RuleAllows::Parts { each: each.into_iter().map(|FirstWords { words, short }| AllowedCommand { words, short }).collect() }
        }
        Allows::TheseFiles if reads => RuleAllows::ReadFiles,
        Allows::TheseFiles => RuleAllows::ChangeFiles,
        Allows::TheDirectory if reads => RuleAllows::ReadDirectory,
        Allows::TheDirectory => RuleAllows::ChangeDirectory,
        Allows::ThisTool => match request.act() {
            Ok(Act::Mcp(McpTool { server, tool })) => RuleAllows::ThisTool { server: server.clone(), tool: tool.clone() },
            Ok(Act::Command { .. } | Act::Files | Act::Search | Act::Fetch | Act::WebSearch) | Err(_) => return None,
        },
        Allows::ThisUrl => RuleAllows::ThisUrl,
    };
    Some(RuleSuggestion { allows, filter: suggestion.filter })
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
    /// The agent's own tool that it names.
    pub(in crate::acp) tool: Option<OwnTool>,
    /// Its raw input is no object, so the text that the log keeps may be a
    /// text of the agent's own.
    pub(in crate::acp) loose: bool,
    /// Something of it was dropped, replaced, or not read, so what the log
    /// has of it isn't all that it said.
    pub(in crate::acp) doubt: bool,
    /// A request for it came.
    pub(in crate::acp) asked: bool,
    /// Only a line that nobody reads named it, so the one that tells of it may
    /// still come.
    pub(in crate::acp) named: bool,
}

/// What a line about a call is to the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Told {
    /// A new call.
    New,
    /// An update of one that the log doesn't have.
    Late,
    /// An update of one that it has, or the same call again.
    Again,
}

/// The session's calls that are held.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeardCalls {
    /// Oldest first.
    pub(in crate::acp) calls: VecDeque<HeardCall>,
    /// What was said of calls that nothing here knows any more. It only grows,
    /// until the conversation is another.
    pub(in crate::acp) lost: Lost,
}

/// Which calls something may have been said of that is lost.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lost {
    #[default]
    None,
    /// One that comes back: more calls were under way than are held. A new call
    /// is none of them.
    Unheard,
    /// Any, also one that is told of from now on: a line couldn't be read, or a
    /// call that was only named is held no more.
    Any,
}

impl HeardCalls {
    fn at(&self, thread: Thread, call: &str) -> Option<usize> {
        self.calls.iter().position(|held| held.thread == thread && held.call == call)
    }

    fn get(&self, thread: Thread, call: &str) -> Option<&HeardCall> {
        self.calls.get(self.at(thread, call)?)
    }

    fn get_mut(&mut self, thread: Thread, call: &str) -> Option<&mut HeardCall> {
        let at = self.at(thread, call)?;
        self.calls.get_mut(at)
    }

    fn hold(&mut self, call: HeardCall) {
        if self.calls.len() >= MAX_HEARD_CALLS {
            // A call whose turn was stopped may stay under way for good, so this
            // is ordinary. Only one that wasn't told of yet would look new.
            let is_named = self.calls.pop_front().is_some_and(|held| held.named);
            self.lost = self.lost.max(if is_named { Lost::Any } else { Lost::Unheard });
        }
        self.calls.push_back(call);
    }

    /// A line that named `calls` wasn't read. Each is in doubt, also when the
    /// line that tells of it comes afterwards.
    /// One that no conversation told of is held as the main one's, until a line
    /// tells of it. With no id that reads, it may be any call.
    pub(super) fn calls_lost(&mut self, calls: &[String]) {
        if calls.is_empty() {
            self.line_lost();
        }
        for call in calls {
            // As the log has an id.
            let call = bound(brindle_transcript::clean(call));
            match self.calls.iter_mut().find(|held| held.call == call) {
                Some(held) => held.doubt = true,
                None if call.len() <= MAX_HEARD_ID => {
                    self.hold(HeardCall { thread: Thread::Main, call, mcp: None, tool: None, loose: false, doubt: true, asked: false, named: true });
                }
                // Its id alone is a doubt.
                None => {}
            }
        }
    }

    /// Whether a line named `call`, of which one tells now. It is held as told
    /// of from here on.
    fn take_named(&mut self, call: &str) -> bool {
        let named = self.calls.iter().position(|held| held.named && held.call == call);
        named.and_then(|at| self.calls.remove(at)).is_some()
    }

    /// A line of the agent's was lost, which may have been one of any call.
    pub(super) fn line_lost(&mut self) {
        self.lost = Lost::Any;
        for held in &mut self.calls {
            held.doubt = true;
        }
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

/// Which shell runs a command of `agent`'s, whose call named the tool `tool`
/// (OpenSpec change `agents-rules-joined-commands`, decision 1). The programs
/// of the two agents that a capture pins say it, and never a text that the
/// model words.
fn shell_of(agent: &str, tool: Option<OwnTool>) -> ShellSaid {
    match Pinned::of(agent) {
        Some(Pinned::Codex) => ShellSaid::ByCodexsWrapper,
        Some(Pinned::Claude) => ShellSaid::ByTheTool(match tool.map(|tool| tool.name) {
            Some("PowerShell") => Shell::PowerShell,
            Some("Bash") => Shell::Bash,
            Some(_) | None => Shell::Unknown,
        }),
        Some(Pinned::Antigravity) | None => ShellSaid::ByTheTool(Shell::Unknown),
    }
}

/// What the pattern of a search is, by the tool that the agent's own program
/// named.
fn pattern_of(agent: &str, tool: Option<OwnTool>) -> PatternSaid {
    match Pinned::of(agent) {
        Some(Pinned::Claude) if tool.is_some_and(|tool| tool.name == "Grep") => PatternSaid::Text,
        Some(Pinned::Claude | Pinned::Codex | Pinned::Antigravity) | None => PatternSaid::MayBePaths,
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
    tool: Option<OwnTool>,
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
    /// The request, when a rule could allow it, to try one on while it waits.
    pub(super) request: Option<Request>,
    /// The rules that failed on it, with why, to be named.
    failed: Vec<(List, u32, String)>,
}

/// The requests that wait and that a rule could allow, whole and as they came,
/// the oldest first (decision 11). Never in the checkpoint.
#[derive(Debug, Clone, Default)]
pub(in crate::acp) struct KeptRequests(VecDeque<KeptRequest>);

#[derive(Debug, Clone)]
struct KeptRequest {
    /// The entry that shows it, and the conversation whose log has it.
    thread: Thread,
    entry: EntryId,
    request: Request,
}

/// Two sessions are the same whatever they kept to try rules on: nothing that
/// a session does goes by it, and one read from its checkpoint has none.
impl PartialEq for KeptRequests {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl AgentSession {
    /// What a rule could say to allow the permission request in entry `entry`
    /// of `thread`'s log, and whether one that allows what `when` matches
    /// would, by itself (`AGENT_RULE_TRY`, decision 11). It changes nothing,
    /// and answers no request.
    pub fn try_rule(&self, thread: Thread, entry: EntryId, when: Option<&str>) -> RuleTried {
        // First, since it is true of any request: a filter that this server
        // can't use would break the list that it is saved in.
        let rule = match when.map(allow_alone).transpose() {
            Ok(rule) => rule,
            Err(why) => return RuleTried::Refused { why },
        };
        if !self.asks_permission(thread, entry) {
            return RuleTried::Gone;
        }
        let Some(kept) = self.kept_requests.0.iter().find(|kept| (kept.thread, kept.entry) == (thread, entry)) else {
            return RuleTried::Lost;
        };
        RuleTried::Waits {
            suggestions: suggest(&kept.request).into_iter().filter_map(|suggestion| offered(suggestion, &kept.request)).collect(),
            would_allow: rule.map(|rule| matches!(decide(&rule, &kept.request).verdict, Verdict::Allow { .. })),
            command: kept.request.unwrapped_command().map(str::to_owned),
        }
    }

    /// Whether the permission request in entry `entry` of `thread`'s log waits.
    fn asks_permission(&self, thread: Thread, entry: EntryId) -> bool {
        match thread {
            Thread::Main => self.rpc.waiting().get(&entry).is_some_and(|waiting| waiting.ask == Ask::Permission),
            Thread::Child(child) => self.rpc.child_waits(child, entry),
        }
    }

    /// Whether every call of the conversation is in doubt ([`Lost::Any`]).
    pub fn calls_in_doubt(&self) -> bool {
        self.heard_calls.lost == Lost::Any
    }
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
    /// before it changes the log.
    pub(super) fn hear_call(&mut self, thread: Thread, id: &str, raw: &str, told: Told, kind: Option<brindle_transcript::ToolKind>, detail: &ToolDetail) {
        let opened = told != Told::Again;
        let (mcp, mcp_doubt) = mcp_of(&self.s.usage.agent, &detail.mcp);
        let items = match &detail.content {
            Patch::Set(items) => items.as_slice(),
            Patch::Keep | Patch::Clear => &[],
        };
        let (changes, whole) = changes_in(items, &self.s.cwd);
        let described = detail.outputs.iter().any(|form| matches!(form, OutputForm::Opened { .. }));
        let replaced = !opened && self.replaces(thread, id, kind, detail, &changes);
        // A longer id isn't held, and is a doubt by itself.
        if id.len() > MAX_HEARD_ID {
            return;
        }
        let too_long = mcp.as_ref().is_some_and(|tool| tool.server.len() + tool.tool.len() > MAX_HEARD_MCP);
        let mcp = mcp.filter(|_| !too_long).map(|tool| (tool.server, tool.tool));
        // A terminal of the agent's own is described by the line that opens
        // it, and a later line would describe another.
        let odd = (described && !opened) || detail.unreadable > 0 || detail.odd;
        let doubt = self.doubled || id != raw || mcp_doubt || !whole || replaced || too_long || odd;
        let was_named = opened && self.s.heard_calls.take_named(id);
        // What was lost may have been of this one.
        let doubt = doubt
            || was_named
            || match self.s.heard_calls.lost {
                Lost::None => false,
                Lost::Unheard => told == Told::Late,
                Lost::Any => opened,
            };
        // One that is held and that the log doesn't have left it.
        let left = opened && self.s.heard_calls.at(thread, id).is_some();
        if opened && !left {
            self.s.heard_calls.hold(HeardCall {
                thread,
                call: id.to_owned(),
                mcp,
                tool: detail.tool,
                loose: matches!(detail.command, InputCommand::Unnamed),
                doubt,
                asked: false,
                named: false,
            });
            return;
        }
        let Some(held) = self.s.heard_calls.get_mut(thread, id) else {
            return;
        };
        held.doubt |= doubt || left;
        if detail.input.value().is_some() {
            held.loose = matches!(detail.command, InputCommand::Unnamed);
        }
        // Two names, of which the first stays.
        held.doubt |= held.tool.is_some_and(|own| detail.tool.is_some_and(|tool| tool != own));
        held.tool = held.tool.or(detail.tool);
        match (&held.mcp, mcp) {
            (_, None) => {}
            (None, Some(tool)) => held.mcp = Some(tool),
            (Some(own), Some(tool)) if *own == tool => {}
            // Of two tools.
            (Some(_), Some(_)) => held.doubt = true,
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

    /// Forgets the calls that are over: that ended, or that are of a subagent
    /// that did. One whose entry left the log is still under way, and what it
    /// said is gone, so it is held as a doubt: no request for it is the first
    /// that is heard of the call.
    pub(super) fn settle_heard_calls(&mut self) {
        let mut held = std::mem::take(&mut self.s.heard_calls);
        held.calls.retain_mut(|call| {
            // A log has it, and one that a log has and that isn't held is in
            // doubt.
            if call.named && self.threads().any(|thread| self.tool(thread, &call.call).is_some()) {
                return false;
            }
            if let Thread::Child(child) = call.thread
                && (self.log(call.thread).is_none() || self.child_ended(child))
            {
                return false;
            }
            let entry = self.tool(call.thread, &call.call).and_then(|entry| self.entry_in(call.thread, entry));
            match entry {
                Some(Entry::Tool { status, .. }) => match status {
                    ToolStatus::Pending | ToolStatus::InProgress => true,
                    ToolStatus::Completed | ToolStatus::Failed => false,
                },
                Some(_) | None => {
                    call.doubt = true;
                    true
                }
            }
        });
        self.s.heard_calls = held;
    }

    /// The conversation is another, or was cut: no call of it is under way.
    pub(super) fn forget_heard_calls(&mut self) {
        self.s.heard_calls = HeardCalls::default();
    }

    /// Whether another conversation of the session knows call `id`, so what is
    /// said of it here isn't all.
    fn said_elsewhere(&self, thread: Thread, id: &str) -> bool {
        self.threads().any(|other| other != thread && self.tool(other, id).is_some())
            || self.s.heard_calls.calls.iter().any(|held| held.thread != thread && held.call == id)
    }

    /// Every conversation of the session.
    fn threads(&self) -> impl Iterator<Item = Thread> {
        std::iter::once(Thread::Main).chain(self.s.children.all().map(|child| Thread::Child(child.thread)))
    }

    /// Whether the session has rules, and none allows anything more in this
    /// conversation ([`Lost::Any`]).
    pub(super) fn rules_allow_nothing_more(&self) -> bool {
        self.s.calls_in_doubt() && self.s.transcript.rules().is_some()
    }

    /// Says so, in the step that makes it so.
    pub(super) fn say_nothing_more(&mut self) {
        let words = "Brindle couldn't read a message from the agent, so rules allow nothing more in this conversation.";
        self.notice(NoticeLevel::Warning, NoticeWeight::Normal, words.to_owned());
    }

    /// A request came for call `id` of `thread`'s log, which may have added
    /// the call. A second one is a person's.
    pub(super) fn heard_asked(&mut self, thread: Thread, id: &str) {
        match self.s.heard_calls.get_mut(thread, id) {
            Some(held) => held.asked = true,
            None if id.len() <= MAX_HEARD_ID => {
                self.s.heard_calls.hold(HeardCall { thread, call: id.to_owned(), mcp: None, tool: None, loose: false, doubt: true, asked: true, named: false });
            }
            // Its id alone is a doubt.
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
        let held = self.s.heard_calls.get(thread, id);
        let elsewhere = id.len() > MAX_HEARD_ID || self.said_elsewhere(thread, id);
        let Some(entry) = self.tool(thread, id) else {
            // Nobody heard of it, or its entry left the log.
            let doubt = elsewhere || held.map_or(self.s.heard_calls.lost != Lost::None, |held| held.doubt);
            return Before { doubt, asked: held.is_some_and(|held| held.asked), ..Before::default() };
        };
        let Some(Entry::Tool { title, kind, content, more, locations, input, .. }) = self.entry_in(thread, entry) else {
            return Before { doubt: true, ..Before::default() };
        };
        let mut doubt = elsewhere || held.is_none_or(|held| held.doubt) || *more > 0 || !intact(title, TEXT_CHUNK);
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
            tool: held.and_then(|held| held.tool),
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
        let named = Request::new(facts.clone());
        match named.act() {
            // As it was sent. What is in Codex's wrapper would be another
            // command than the request's.
            Ok(Act::Command { .. }) => {
                facts.terminal = named.sent_command().map(|text| TerminalCommand { text: text.to_owned(), directory });
            }
            Ok(Act::Files | Act::Mcp(_) | Act::Fetch | Act::WebSearch | Act::Search) => facts.reading = Reading::LeftOut,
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
            shell: shell_of(&self.s.usage.agent, None),
            pattern: PatternSaid::MayBePaths,
            locations: Vec::new(),
            changes: Vec::new(),
            mcp: None,
            earlier_mcp: None,
            options: request.options.iter().map(option).collect(),
            profile: self.s.rules.profile.clone(),
            cwd: self.s.cwd.clone(),
            worktrees: self.s.worktrees.clone(),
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
                None => {
                    let of = self.log(thread).and_then(|log| log.book.outputs.get(terminal)).map(|open| open.entry);
                    left_out |= of.is_none() || of != self.tool(thread, &id);
                }
            }
        }
        terminals.dedup();
        left_out |= terminals.len() + before.unnamed.len() > 1;
        facts.kind = call.kind.value().copied().map(tool_kind).or(before.kind).unwrap_or(ToolKind::Other);
        // The agent's own tool, by the name that any line of the call gives it,
        // does what the kind says, and is no MCP tool.
        left_out |= [call.detail.tool, before.tool].into_iter().flatten().any(|tool| {
            let does = tool.kinds.iter().any(|kind| tool_kind(*kind) == facts.kind);
            !does || mcp.is_some() || before.mcp.is_some()
        });
        // Two names of one call say nothing of it, so its shell isn't known.
        let has_two = matches!((call.detail.tool, before.tool), (Some(one), Some(other)) if one != other);
        left_out |= has_two;
        let tool = call.detail.tool.or(before.tool).filter(|_| !has_two);
        facts.shell = shell_of(&self.s.usage.agent, tool);
        facts.pattern = pattern_of(&self.s.usage.agent, tool);
        facts.reading = match (self.doubled, left_out) {
            (true, _) => Reading::KeyTwice,
            (false, true) => Reading::LeftOut,
            (false, false) => Reading::Whole,
        };
        facts.asked = if before.asked { Asked::Again } else { Asked::ForTheFirstTime };
        facts.title = call.title.value().cloned().or(before.title).unwrap_or_default();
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
            return Ruled { request: by_hand.is_none().then_some(request), by_hand, ..Ruled::default() };
        }
        let decided = decide(&rules.set, &request);
        let named = |rule: &Rule, decision| RuleRef { list: list_name(rule.list), number: rule.number, name: rule.name.clone(), decision };
        let answer = |by, option: &str| (option.to_owned(), PermissionOutcome::Ruled { option: option.to_owned(), by });
        let failed = decided
            .failed
            .iter()
            .filter(|(rule, _)| !rules.named.contains(&(rule.list, rule.number)))
            .map(|(rule, failure)| (rule.list, rule.number, format!("Permission {} failed on a request: {failure}.", called(rule))))
            .collect();
        let answer = match decided.verdict {
            Verdict::Allow { rule, also, option } => {
                let by = if also.is_empty() {
                    Some(RuledBy::One(named(rule, RuleDecision::Allow)))
                } else {
                    // Rules that the log can't name together, as two with one
                    // number, allow nothing together.
                    let each = std::iter::once(rule).chain(also).map(|rule| named(rule, RuleDecision::Allow));
                    AllowedParts::new(each.collect()).map(RuledBy::Parts)
                };
                by.map(|by| answer(by, option))
            }
            Verdict::Deny { rule, option } => Some(answer(RuledBy::One(named(rule, RuleDecision::Deny)), option)),
            Verdict::Person(_) => None,
        };
        Ruled { request: (answer.is_none() && by_hand.is_none()).then_some(request), answer, by_hand, failed }
    }

    /// Keeps `request`, which waits in entry `entry` of `thread`'s log, to try
    /// rules on. The oldest goes for one past [`MAX_KEPT_REQUESTS`].
    pub(super) fn keep_request(&mut self, thread: Thread, entry: EntryId, request: Request) {
        self.settle_kept_requests();
        let kept = &mut self.s.kept_requests.0;
        kept.push_back(KeptRequest { thread, entry, request });
        while kept.len() > MAX_KEPT_REQUESTS {
            kept.pop_front();
        }
    }

    /// Drops the requests that wait no more.
    pub(super) fn settle_kept_requests(&mut self) {
        let mut kept = std::mem::take(&mut self.s.kept_requests);
        kept.0.retain(|kept| self.s.asks_permission(kept.thread, kept.entry));
        self.s.kept_requests = kept;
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

    /// What the rules would be told of the shell of the request of `line` now.
    fn shell_now(agent: &mut Agent, line: &Value) -> ShellSaid {
        let step = step(agent);
        let request = step.s.rpc.dialect().permission_request(line["params"].clone()).expect("a request");
        let thread = step.child_of(&request.session_id).map_or(Thread::Main, Thread::Child);
        step.facts(thread, &request).0.shell
    }

    /// Every request of a capture as a line: its kind, its command, its files'
    /// names, its MCP tool, and whether a rule may allow it.
    fn replayed(log: &str) -> Vec<String> {
        let as_line = |(request, _): (Request, ShellSaid)| {
            let json = request.json();
            let text = |value: &Value| value.as_str().unwrap_or("-").to_owned();
            let file = |path: &Value| path.as_str().and_then(|path| path.rsplit(['/', '\\']).next()).unwrap_or("-").to_owned();
            let paths: Vec<String> = json["paths"].as_array().into_iter().flatten().map(file).collect();
            let mcp = json["mcp"].as_object().map_or("-".to_owned(), |mcp| format!("{} {}", text(&mcp["server"]), text(&mcp["tool"])));
            let may = request.act().map_or_else(|why| format!("{why:?}"), |act| format!("{act:?}").split([' ', '(']).next().unwrap_or_default().to_owned());
            format!("{} | {} | {} | {mcp} | {may}", text(&json["kind"]), text(&json["command"]), paths.join(", "))
        };
        asked_in(log).into_iter().map(as_line).collect()
    }

    /// Every request of a capture, fed to a session as it came, and what is
    /// said of its shell.
    fn asked_in(log: &str) -> Vec<(Request, ShellSaid)> {
        let mut agent = of_capture(log);
        let mut read = Vec::new();
        for line in told_in(log) {
            if asks(&line) {
                read.push((read_now(&mut agent, &line), shell_now(&mut agent, &line)));
            }
            agent.feed(&line.to_string());
        }
        read
    }

    fn asks(line: &Value) -> bool {
        line["method"] == "session/request_permission"
    }

    /// The updates and the requests of a capture.
    fn told_in(log: &str) -> impl Iterator<Item = Value> {
        lines(log).filter(|line| line["method"] == "session/update" || asks(line))
    }

    /// The agent of a capture, ready in the capture's session and directory.
    fn of_capture(log: &str) -> Agent {
        let name = lines(log).find_map(|line| Some(line.pointer("/result/agentInfo/name")?.as_str()?.to_owned())).expect("an agent");
        let cwd = log.lines().filter_map(|line| serde_json::from_str::<Value>(line.strip_prefix("c>a\t")?).ok());
        let cwd = cwd.filter_map(|line| Some(line.pointer("/params/cwd")?.as_str()?.to_owned())).next().expect("a directory");
        // A subagent may be the first to ask: the conversation starts it.
        let starts = |line: &Value| line["params"]["update"]["sessionUpdate"] == "subagent_spawned";
        let of = lines(log).find(starts).or_else(|| lines(log).find(asks)).expect("a request");
        let session = of["params"]["sessionId"].as_str().expect("a session").to_owned();
        named(&name, &session, &cwd)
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
        let get = "execute | Get-Content -Raw notes.txt | notes.txt | - | Command";
        let set = r#"execute | Set-Content -Path notes.txt -Value "- apples`n- bananas`n- oranges" |  | - | Command"#;
        let plan = "other | - |  | - | Plan";
        let (grep, web) = ("search | - | brindle-rules-outside | - | Search", "fetch | - |  | - | WebSearch");
        let cases: [((&str, &str), &[&str]); 31] = [
            (capture!("claude-agent-acp-0.120.1-permission-grep-fields"), &[grep; 6]),
            (capture!("claude-agent-acp-0.120.1-permission-websearch-domains"), &[web, web]),
            (capture!("claude-agent-acp-0.120.1-permission-webfetch-offset"), &["fetch | - |  | - | Fetch"]),
            (capture!("claude-agent-acp-0.120.1-permission-powershell-copy"), &[r"execute | Copy-Item .\src\a.txt .\src\b.txt | a.txt | - | Command"]),
            (
                capture!("claude-agent-acp-0.120.1-permission-powershell-joined"),
                &[r"execute | Get-Content .\src\a.txt; Copy-Item .\src\a.txt .\src\b.txt | a.txt | - | Command"],
            ),
            (capture!("claude-agent-acp-0.120.1-permission-webfetch-agent"), &["fetch | - |  | - | Fetch"]),
            (capture!("claude-agent-acp-0.120.1-permission-grep-outside"), &[grep]),
            (capture!("claude-agent-acp-0.120.1-permission-websearch"), &[web]),
            (capture!("codex-acp-2.18.0-permission-joined-pwsh"), &["execute | git status; git log -1 |  | - | Command"]),
            (capture!("codex-acp-2.18.0-permission-single-pwsh-off-path"), &["execute | git status |  | - | Command"]),
            (
                capture!("codex-acp-2.18.0-permission-and-pipe-pwsh"),
                &["execute | git status && git log -1 | Select-Object -First 3 |  | - | Command"],
            ),
            (capture!("claude-agent-acp-0.112.0-edit-run"), &["edit | - | notes.txt | - | Files"]),
            (capture!("claude-agent-acp-0.115.1-air-plan"), &[plan, plan, "edit | - | notes.txt | - | Files"]),
            (capture!("claude-agent-acp-0.119.2-steering-permission"), &["execute | ping -n 5 127.0.0.1 > pong.txt | pong.txt | - | Command"]),
            (capture!("claude-agent-acp-0.117.1-air-subagent-child"), &["execute | echo child |  | - | Command", "execute | echo done |  | - | Command"]),
            (capture!("claude-0.113.0-attach-link-perm-default-at-appdata"), &["read | - | 1, 1 | - | Files"]),
            (capture!("codex-acp-2.12.0-reject"), &["execute | printf hi > hello.txt |  | - | Command"]),
            (capture!("codex-acp-2.14.0-shared-permission"), &["edit | - | hello.txt | - | Files"]),
            // The request wraps the command that its call says, and Codex calls
            // the first a read. Rules see what the wrapper holds.
            (capture!("codex-acp-2.14.0-air-goal-codex"), &[get, set, get, get]),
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

    /// Every command that a captured agent asked to run, with its shell
    /// (OpenSpec change `agents-rules-joined-commands`, decisions 1 and 2).
    #[test]
    fn every_captured_command_has_the_shell_that_its_agent_says() {
        const POWERSHELL: ShellSaid = ShellSaid::ByTheTool(Shell::PowerShell);
        const BASH: ShellSaid = ShellSaid::ByTheTool(Shell::Bash);
        const WRAPPED: ShellSaid = ShellSaid::ByCodexsWrapper;
        let commands = |log: &str| {
            let asked = asked_in(log).into_iter();
            asked.filter_map(|(request, shell)| Some((request.json()["command"].as_str()?.to_owned(), request.unwrapped_command().is_some(), shell))).collect::<Vec<_>>()
        };
        let list = r#"rtk ls -la "C:/Users/user/AppData/Local/Temp/brindle-capture-air-9l4_r93s""#;
        let tail = |capture: &str, dir: &str, last: &str| {
            format!(r"Get-Content -LiteralPath 'C:\Users\user\AppData\Local\brindle-capture-{capture}\cache\attachments\{dir}\1' {last}")
        };
        let read_only = tail("33aa3211", "20261128-18ec3b74e239dba8", "-Tail 5");
        let no_dirs = tail("00946c53", "20261128-18ec3ce5929b080c", "-Tail 5");
        let workspace = tail("d78c03de", "20261128-18ec3b8844d63af0", "-Raw");
        let get = ("Get-Content -Raw notes.txt", true, WRAPPED);
        let set = (r#"Set-Content -Path notes.txt -Value "- apples`n- bananas`n- oranges""#, true, WRAPPED);
        /// It, whether it came out of Codex's wrapper, and its shell.
        type Command<'a> = (&'a str, bool, ShellSaid);
        let cases: [((&str, &str), &[Command<'_>]); 14] = [
            (capture!("claude-agent-acp-0.120.1-permission-powershell-copy"), &[(r"Copy-Item .\src\a.txt .\src\b.txt", false, POWERSHELL)]),
            (
                capture!("claude-agent-acp-0.120.1-permission-powershell-joined"),
                &[(r"Get-Content .\src\a.txt; Copy-Item .\src\a.txt .\src\b.txt", false, POWERSHELL)],
            ),
            (capture!("codex-acp-2.18.0-permission-joined-pwsh"), &[("git status; git log -1", true, WRAPPED)]),
            (capture!("codex-acp-2.18.0-permission-joined-pwsh-off-path"), &[("git status; git log -1", true, WRAPPED)]),
            (capture!("codex-acp-2.18.0-permission-and-pipe-pwsh"), &[("git status && git log -1 | Select-Object -First 3", true, WRAPPED)]),
            (capture!("claude-agent-acp-0.117.1-air-subagent-child"), &[("echo child", false, BASH), ("echo done", false, BASH)]),
            (capture!("claude-agent-acp-0.117.1-air-subagent"), &[(list, false, BASH), ("echo done", false, BASH)]),
            (capture!("claude-agent-acp-0.119.2-steering"), &[("ping -n 15 127.0.0.1", false, POWERSHELL)]),
            (capture!("claude-agent-acp-0.119.2-steering-permission"), &[("ping -n 5 127.0.0.1 > pong.txt", false, POWERSHELL)]),
            (capture!("codex-2.12.1-attach-link-perm-read-only-at-appdata"), &[(&read_only, true, WRAPPED)]),
            (capture!("codex-2.12.1-attach-no-dirs-perm-read-only-at-appdata"), &[(&no_dirs, true, WRAPPED)]),
            (capture!("codex-2.12.1-attach-link-perm-workspace-write-at-appdata"), &[(&workspace, true, WRAPPED)]),
            (capture!("codex-acp-2.12.0-reject"), &[("printf hi > hello.txt", false, WRAPPED)]),
            (capture!("codex-acp-2.14.0-air-goal-codex"), &[get, set, get, get]),
        ];
        for ((name, log), expected) in cases {
            let found = commands(log);
            let found: Vec<_> = found.iter().map(|(command, unwrapped, shell)| (command.as_str(), *unwrapped, *shell)).collect();
            assert_eq!(found, expected, "{name}");
        }
        // Nobody says it of these.
        for (name, log) in [
            capture!("antigravity-1.5.16-edit-run"),
            capture!("antigravity-1.5.16-edit-run-terminal"),
            capture!("antigravity-1.5.17-client-terminal"),
            capture!("antigravity-1.5.17-plan-multistep-advertised"),
            capture!("antigravity-1.5.20-air-bash"),
            capture!("antigravity-1.5.20-air-old-bash"),
            capture!("antigravity-1.5.27-air-background-bash"),
            capture!("antigravity-1.5.27-shared-cancel"),
            capture!("antigravity-1.5.27-shared-cwd"),
            capture!("antigravity-1.5.27-shared-overlap"),
            capture!("copilot-1.0.117-client-terminal"),
            capture!("copilot-1.0.117-plan-multistep"),
            capture!("copilot-1.0.117-plan-tasklist-advertised"),
            capture!("copilot-1.0.117-plan-tasklist"),
            capture!("copilot-1.0.122-air-bash"),
            capture!("copilot-1.0.122-air-old-bash"),
            capture!("copilot-1.0.124-air-background-bash"),
            capture!("copilot-1.0.127-shared-cancel"),
            capture!("copilot-1.0.127-shared-cwd"),
            capture!("copilot-1.0.127-shared-overlap"),
            capture!("copilot-1.0.129-steering"),
        ] {
            let found = commands(log);
            let is_unknown = |(_, unwrapped, shell): &(String, bool, ShellSaid)| (*unwrapped, *shell) == (false, ShellSaid::ByTheTool(Shell::Unknown));
            assert!(!found.is_empty() && found.iter().all(is_unknown), "{name}: {found:?}");
        }
    }

    /// What rules make of the requests that Windows agents sent, from the
    /// captured lines to the answer.
    #[test]
    fn a_captured_windows_request_is_answered_by_the_rules_for_its_parts() {
        let (status, log) = (r#"runs("git status")"#, r#"runs("git log")"#);
        let (get, copy) = (r#"runs("Get-Content")"#, r#"runs("Copy-Item")"#);
        let select = r#"runs("Select-Object")"#;
        let this_copy = r#"runs("Copy-Item .\\src\\a.txt .\\src\\b.txt")"#;
        let page = r#".kind == "fetch" and .rawInput.url == "https://example.com""#;
        let joined = capture!("codex-acp-2.18.0-permission-joined-pwsh");
        let piped = capture!("codex-acp-2.18.0-permission-and-pipe-pwsh");
        let both = capture!("claude-agent-acp-0.120.1-permission-powershell-joined");
        let one = capture!("claude-agent-acp-0.120.1-permission-powershell-copy");
        /// A capture, the rules that allow, and the option that they choose.
        type Case<'a> = ((&'a str, &'a str), &'a [&'a str], Option<&'a str>);
        let grep = capture!("claude-agent-acp-0.120.1-permission-grep-outside");
        let there = r#".kind == "search" and .rawInput.path == "C:\\Users\\user\\AppData\\Local\\Temp\\brindle-rules-outside""#;
        let elsewhere = r#".kind == "search" and .rawInput.path == "C:\\Users\\user\\AppData\\Local\\Temp""#;
        let web = capture!("claude-agent-acp-0.120.1-permission-websearch");
        let any_web = r#".kind == "fetch" and .rawInput.query != null"#;
        let this_web = r#".rawInput.query == "rust programming language" and .rawInput.mode == "standard""#;
        let cases: [Case<'_>; 17] = [
            (joined, &[status, log], Some("allow_once")),
            (joined, &[status], None),
            (joined, &[log], None),
            (piped, &[status, log, select], Some("allow_once")),
            (piped, &[status, log], None),
            (both, &[get, copy], Some("allow-once")),
            (both, &[get], None),
            (both, &[copy], None),
            (one, &[this_copy], Some("allow-once")),
            (one, &[get], None),
            (capture!("claude-agent-acp-0.120.1-permission-webfetch-agent"), &[page], Some("allow-once")),
            (grep, &[there], Some("allow-once")),
            (grep, &[elsewhere], None),
            (grep, &[r#".kind == "search" and inside(.cwd)"#], None),
            (web, &[any_web], Some("allow-once")),
            (web, &[this_web], Some("allow-once")),
            (web, &[page], None),
        ];
        for ((name, log), rules, expected) in cases {
            let mut agent = of_capture(log);
            let allowed: Vec<(Wire, &str)> = rules.iter().map(|rule| (Wire::Allow, *rule)).collect();
            agent.step(Input::Rules(RulesInput::Started(&given(&allowed), Paused::No)));
            let mut ids = Vec::new();
            for line in told_in(log) {
                if asks(&line) {
                    ids.push(line["id"].as_u64().expect("an id"));
                }
                agent.feed(&line.to_string());
            }
            let [id] = ids[..] else { panic!("{name}: {ids:?}") };
            assert_eq!(answered(&agent, id), expected.map(selected).as_ref(), "{name} with {rules:?}");
        }
    }

    /// Claude's `Grep` looks for a text, which may look like a path. Any other
    /// search's pattern may be one.
    #[test]
    fn only_a_pattern_of_claudes_grep_is_a_text() {
        let answer = |agent: &str, tool: Option<&str>| {
            let mut agent = named(agent, "s1", "/w");
            agent.step(Input::Rules(RulesInput::Started(&given(&[(Wire::Allow, r#".kind == "search""#)]), Paused::No)));
            let mut says = json!({"toolCallId": "c1", "title": "t", "kind": "search"});
            if let Some(tool) = tool {
                says["_meta"] = json!({"claudeCode": {"toolName": tool}});
            }
            agent.feed(&call(says));
            agent.feed(&asking(7, json!({"toolCallId": "c1", "title": "t", "rawInput": {"pattern": "(// |/home/)u", "path": "/w"}})).to_string());
            answered(&agent, 7).cloned()
        };
        assert_eq!(answer(CLAUDE, Some("Grep")), Some(selected("yes")));
        for (agent, tool) in [(CLAUDE, Some("Glob")), (CLAUDE, None), ("Copilot", Some("Grep")), (CODEX, Some("Grep")), (ANTIGRAVITY, None)] {
            assert_eq!(answer(agent, tool), None, "{tool:?} of {agent}");
        }
    }

    /// Claude's request never names its tool: its call does, before it. A path
    /// that only Git Bash writes tells what a rule makes of the shell.
    #[test]
    fn a_requests_shell_is_the_one_that_its_call_named() {
        let on = |name: &str| {
            let mut agent = named(name, "s1", r"C:\w");
            agent.step(Input::Rules(RulesInput::Started(&given(&[(Wire::Allow, r#"runs("make")"#)]), Paused::No)));
            agent
        };
        let says = |tool: &str| json!({"toolCallId": "c1", "title": "t", "kind": "execute", "_meta": {"claudeCode": {"toolName": tool}}});
        let ask = asking(7, json!({"toolCallId": "c1", "title": "t", "rawInput": {"command": "cd /c/w/src && make"}}));
        let told = |agent: &mut Agent| {
            let shell = shell_now(agent, &ask);
            agent.feed(&ask.to_string());
            (shell, answered(agent, 7) == Some(&selected("yes")))
        };
        let is = ShellSaid::ByTheTool;
        for (tool, expected) in [("Bash", (is(Shell::Bash), true)), ("PowerShell", (is(Shell::PowerShell), false))] {
            let mut agent = on(CLAUDE);
            agent.feed(&call(says(tool)));
            assert_eq!(told(&mut agent), expected, "{tool}");
            // By an update of the call.
            let mut agent = on(CLAUDE);
            agent.feed(&call(json!({"toolCallId": "c1", "title": "t", "kind": "execute"})));
            agent.feed(&again(says(tool)));
            assert_eq!(told(&mut agent).0, expected.0, "{tool}, later");
            // After a restart of the core.
            let mut agent = on(CLAUDE);
            agent.feed(&call(says(tool)));
            let mut new = named(CLAUDE, "s1", r"C:\w");
            new.s = agent.round_trip();
            new.client = new.s.transcript.clone();
            let rules = given(&[(Wire::Allow, r#"runs("make")"#)]);
            new.step(Input::Rules(RulesInput::Adopted(Some((&rules, Paused::No)))));
            assert_eq!(told(&mut new), expected, "{tool}, restarted");
            // The same fields from another agent.
            for other in [ANTIGRAVITY, "Copilot", "claude", ""] {
                let mut agent = on(other);
                agent.feed(&call(says(tool)));
                assert_eq!(told(&mut agent), (is(Shell::Unknown), false), "{tool} by {other:?}");
            }
            let mut agent = on(CODEX);
            agent.feed(&call(says(tool)));
            assert_eq!(told(&mut agent), (ShellSaid::ByCodexsWrapper, false), "{tool} by Codex");
        }
        // No call, one that comes after the request, and one with two names.
        let mut agent = on(CLAUDE);
        assert_eq!(told(&mut agent), (is(Shell::Unknown), false));
        agent.feed(&call(says("Bash")));
        assert_eq!(answered(&agent, 7), None, "a request is decided as it comes");
        for (one, other) in [("Bash", "PowerShell"), ("PowerShell", "Bash")] {
            let mut agent = on(CLAUDE);
            agent.feed(&call(says(one)));
            agent.feed(&again(says(other)));
            assert!(!told(&mut agent).1, "{one} and {other}");
            // The second name by the request itself.
            let mut agent = on(CLAUDE);
            agent.feed(&call(says(one)));
            let mut ask = ask.clone();
            ask["params"]["toolCall"]["_meta"] = says(other)["_meta"].clone();
            assert_eq!(shell_now(&mut agent, &ask), is(Shell::Unknown), "{one} and {other}");
            agent.feed(&ask.to_string());
            assert_eq!(answered(&agent, 7), None, "{one} and {other}");
        }
    }

    /// Codex's wrapper, whose terminal says no command: it shows the one that
    /// was sent, and not what is in the wrapper, which would be another.
    #[test]
    fn a_wrapped_command_is_decided_by_what_the_wrapper_holds() {
        let wrapped = r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command 'git status; cargo test'"#;
        let call = |id: &str, command: &str| {
            json!({"toolCallId": id, "title": "git status; cargo test", "kind": "execute", "rawInput": {"command": command, "cwd": r"C:\w"},
                "content": [{"type": "terminal", "terminalId": id}], "_meta": {"terminal_info": {"terminal_id": id, "cwd": r"C:\w"}}})
        };
        let rules = [(Wire::Allow, r#"runs("git status")"#), (Wire::Allow, r#"runs("cargo test")"#)];
        for (rules, is_allowed) in [(rules.as_slice(), true), (&rules[..1], false)] {
            let mut agent = named(CODEX, "s1", r"C:\w");
            agent.step(Input::Rules(RulesInput::Started(&given(rules), Paused::No)));
            agent.feed(&super::tests::call(call("c7", wrapped)));
            agent.feed(&asking(7, json!({"toolCallId": "c7", "title": "t", "kind": "execute", "rawInput": {"command": wrapped, "cwd": r"C:\w"}})).to_string());
            assert_eq!(answered(&agent, 7).is_some(), is_allowed);
            if !is_allowed {
                let RuleTried::Waits { command, .. } = tried(&agent, None) else { panic!("{:?}", tried(&agent, None)) };
                assert_eq!(command.as_deref(), Some("git status; cargo test"));
            }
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

    /// A call named `id` of session `session`, whose other fields are `of`'s.
    fn call_on(session: &str, id: &str, of: Value) -> String {
        let mut update = of;
        update["sessionUpdate"] = json!("tool_call");
        update["toolCallId"] = json!(id);
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}}).to_string()
    }

    /// Calls that end at once and print more than the log of `session` keeps,
    /// until `call` left it.
    fn trim_away(agent: &mut Agent, session: &str, thread: Thread, call: &str) {
        let printed = json!([{"type": "content", "content": {"type": "text", "text": "y".repeat(60_000)}}]);
        for n in 0.. {
            if step(agent).tool(thread, call).is_none() {
                return;
            }
            assert!(n < 1000, "it is never trimmed");
            agent.feed(&call_on(session, &format!("{call}-after-{n}"), json!({"title": "t", "kind": "read", "status": "completed", "content": printed})));
        }
    }

    const MAKE: &str = r#"runs("make")"#;

    /// The third review's S1: a call whose entry left the log is no call that
    /// never was. What it said is gone, so a person is asked, the first time
    /// and the second, in either log.
    #[test]
    fn a_call_that_left_the_log_is_still_in_doubt() {
        let danger = json!({"title": "t", "kind": "execute", "rawInput": {"command": "make", "dangerouslyDisableSandbox": true}});
        let plain = |call: &str| json!({"toolCallId": call, "title": "t", "kind": "execute", "rawInput": {"command": "make"}});
        for session in ["s1", "kid"] {
            let mut agent = named(CLAUDE, "s1", "/w");
            agent.step(Input::Rules(RulesInput::Started(&given(&[(Wire::Allow, MAKE)]), Paused::No)));
            agent.feed(&update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "kid", "name": "Kid", "task": "look"})));
            let kid = agent.s.transcript().children().last().expect("a subagent").thread;
            let thread = if session == "kid" { Thread::Child(kid) } else { Thread::Main };
            // One that the log doesn't know is decided.
            agent.feed(&on(session, 6, plain("c0")).to_string());
            assert_eq!(answered(&agent, 6), Some(&selected("yes")), "{session}");
            agent.feed(&call_on(session, "c1", danger.clone()));
            trim_away(&mut agent, session, thread, "c1");
            let mut later = named(CLAUDE, "s1", "/w");
            later.s = agent.round_trip();
            later.client = later.s.transcript.clone();
            (later.threads, later.told) = (agent.threads.clone(), agent.told.clone());
            later.step(Input::Rules(RulesInput::Adopted(Some((&given(&[(Wire::Allow, MAKE)]), Paused::No)))));
            for (who, agent) in [("this core", &mut agent), ("the next", &mut later)] {
                agent.feed(&on(session, 8, plain("c1")).to_string());
                assert_eq!(answered(agent, 8), None, "{session}, {who}");
                trim_away(agent, session, thread, "c1");
                agent.feed(&on(session, 9, plain("c1")).to_string());
                assert_ne!(answered(agent, 9), Some(&selected("yes")), "{session}, {who}, again");
            }
        }
    }

    /// Asks request `id` of `session` for `call`, and answers whether a rule
    /// allowed it.
    fn is_allowed(agent: &mut Agent, session: &str, id: u64, call: &str) -> bool {
        let asks = json!({"toolCallId": call, "title": "t", "kind": "execute", "rawInput": {"command": "make"}});
        agent.feed(&on(session, id, asks).to_string());
        answered(agent, id) == Some(&selected("yes"))
    }

    fn with_a_subagent() -> (Agent, Thread) {
        let mut agent = named(CLAUDE, "s1", "/w");
        agent.step(Input::Rules(RulesInput::Started(&given(&[(Wire::Allow, MAKE)]), Paused::No)));
        agent.feed(&update(json!({"sessionUpdate": "subagent_spawned", "subagentSessionId": "kid", "name": "Kid", "task": "look"})));
        let kid = agent.s.transcript().children().last().expect("a subagent").thread;
        (agent, Thread::Child(kid))
    }

    /// A call without a doubt that more calls than are held pushed out is in
    /// doubt when it comes back, whether its entry is there or not, and whether
    /// it was asked about. A new one isn't.
    #[test]
    fn a_call_that_was_pushed_out_is_in_doubt_when_it_comes_back() {
        let printed = json!([{"type": "content", "content": {"type": "text", "text": "y".repeat(60_000)}}]);
        let ended = || json!({"title": "t", "kind": "read", "status": "completed", "content": printed});
        let danger = json!({"title": "t", "kind": "execute", "rawInput": {"command": "make", "dangerouslyDisableSandbox": true}});
        let plain = json!({"toolCallId": "c1", "sessionUpdate": "tool_call_update", "title": "t", "kind": "execute", "rawInput": {"command": "make"}});
        let changed = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "kid", "update": plain}}).to_string();
        for asked in [false, true] {
            for left_the_log in [false, true] {
                for by_an_update in [false, true] {
                    let (mut agent, thread) = with_a_subagent();
                    agent.feed(&call_on("kid", "c1", danger.clone()));
                    if asked {
                        assert!(!is_allowed(&mut agent, "kid", 7, "c1"));
                    }
                    // What the log lets go together with it.
                    for n in 0..8 {
                        agent.feed(&call_on("kid", &format!("big-{n}"), ended()));
                    }
                    for n in 0..MAX_HEARD_CALLS {
                        agent.feed(&call_on("kid", &format!("runs-{n}"), json!({"title": "t", "kind": "read", "status": "in_progress"})));
                    }
                    if left_the_log {
                        trim_away(&mut agent, "kid", thread, "c1");
                    }
                    let what = format!("asked: {asked}, left the log: {left_the_log}, by an update: {by_an_update}");
                    assert_eq!(agent.s.heard_calls.at(thread, "c1"), None, "{what}");
                    agent.feed(&call_on("kid", "new", json!({"title": "t", "kind": "execute", "rawInput": {"command": "make"}})));
                    assert!(is_allowed(&mut agent, "kid", 8, "new"), "{what}, a new one");
                    if by_an_update {
                        agent.feed(&changed);
                    }
                    assert!(!is_allowed(&mut agent, "kid", 9, "c1"), "{what}");
                }
            }
        }
    }

    /// Thousands of ordinary calls, of which many are never said to have ended
    /// since their turn was stopped, don't turn the rules off.
    #[test]
    fn a_long_session_keeps_its_rules() {
        let (mut agent, _) = with_a_subagent();
        let text = json!([{"type": "content", "content": {"type": "text", "text": "y".repeat(2_000)}}]);
        for n in 0..4_000 {
            let id = format!("c{n}");
            agent.feed(&call_on("kid", &id, json!({"title": "t", "kind": "execute", "status": "pending", "rawInput": {"command": "make"}})));
            if n % 40 == 0 {
                continue;
            }
            let ends = json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed", "content": text});
            agent.feed(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "kid", "update": ends}}).to_string());
        }
        assert_eq!(agent.s.heard_calls.lost, Lost::Unheard, "some were pushed out");
        agent.feed(&call_on("kid", "last", json!({"title": "t", "kind": "execute", "status": "pending", "rawInput": {"command": "make"}})));
        assert!(is_allowed(&mut agent, "kid", 9, "last"));
        agent.feed(&call_on("s1", "main", json!({"title": "t", "kind": "execute", "status": "pending", "rawInput": {"command": "make"}})));
        assert!(is_allowed(&mut agent, "s1", 10, "main"));
    }

    /// A call that is another conversation's says something of this request too.
    #[test]
    fn a_call_of_another_conversation_leaves_a_doubt() {
        let danger = json!({"title": "t", "kind": "execute", "rawInput": {"command": "make", "dangerouslyDisableSandbox": true}});
        let plain = json!({"toolCallId": "c1", "title": "t", "kind": "execute", "rawInput": {"command": "make"}});
        // Under way; ended, so the log alone has it; or gone from the log, so that
        // it is held alone. And told of where it is asked about, or not.
        for (said_in, asked_in, state, told) in [
            ("kid", "s1", "in_progress", false),
            ("s1", "kid", "in_progress", false),
            ("kid", "s1", "completed", false),
            ("kid", "s1", "completed", true),
            ("kid", "s1", "gone", false),
        ] {
            let (mut agent, kid) = with_a_subagent();
            let mut said = danger.clone();
            said["status"] = json!(if state == "gone" { "in_progress" } else { state });
            agent.feed(&call_on(said_in, "c1", said));
            if state == "gone" {
                trim_away(&mut agent, "kid", kid, "c1");
            }
            if told {
                agent.feed(&call_on(asked_in, "c1", plain.clone()));
            }
            agent.feed(&on(asked_in, 9, plain.clone()).to_string());
            assert_eq!(answered(&agent, 9), None, "{state}, said in {said_in}, asked in {asked_in}, told: {told}");
        }
    }

    /// A line of the agent's that was lost may have been one of any call: from
    /// then on every call is in doubt, also one that comes whole after it.
    #[test]
    fn a_line_that_was_lost_may_have_been_the_calls() {
        let plain = json!({"toolCallId": "c1", "title": "t", "kind": "execute", "rawInput": {"command": "make"}});
        let unreadable = update(json!({"sessionUpdate": "tool_call", "toolCallId": 7}));
        let lose = |what: &str, agent: &mut Agent| match what {
            "the tail" => {
                agent.step(Input::OutputLost);
                agent.feed("the rest of a line that was cut");
            }
            "a line past the bound" => _ = agent.step(Input::TooLong { len: 9_000_001, head: crate::acp::scan::Head::Unknown }),
            "a request past the bound" => {
                let (id, method) = (crate::acp::envelope::Id::number(77), "session/request_permission".to_owned());
                agent.step(Input::TooLong { len: 9_000_001, head: crate::acp::scan::Head::Request { id, method } });
            }
            "a request that doesn't read" => _ = agent.feed(&json!({"jsonrpc": "2.0", "id": 78, "method": "session/request_permission", "params": {}}).to_string()),
            "a line that is no JSON" => _ = agent.feed(r#"{"jsonrpc": "2.0", "method": "session/up"#),
            "a batch" => _ = agent.feed(&format!("[{}]", call(plain.clone()))),
            "a message of no kind" => _ = agent.feed(r#"{"jsonrpc": "2.0", "method": 7, "params": {"toolCallId": "c1"}}"#),
            "a message cut before its version" => _ = agent.feed(r#"{"method": "session/update", "params": {"update": {"sessionUpdate": "tool_ca"#),
            "the end of a message" => _ = agent.feed(r#"lear", "toolCallId": "c1"}}}"#),
            "a warning and a message on one line" => _ = agent.feed(&format!("npm warn deprecated glob@7.2.3{}", call(plain.clone()))),
            "a request of no kind" => _ = agent.feed(r#"{"jsonrpc": "2.0", "id": 9, "method": 7, "params": {"toolCallId": "c1"}}"#),
            "a call that doesn't read" => _ = agent.feed(&unreadable),
            _ => unreachable!("{what}"),
        };
        for what in [
            "the tail",
            "a line past the bound",
            "a request past the bound",
            "a request that doesn't read",
            "a line that is no JSON",
            "a batch",
            "a message of no kind",
            "a request of no kind",
            "a message cut before its version",
            "the end of a message",
            "a warning and a message on one line",
            "a call that doesn't read",
        ] {
            // Heard before the loss, or never.
            for said_before in [false, true] {
                let mut agent = named(CLAUDE, "s1", "/w");
                if said_before {
                    agent.feed(&call(plain.clone()));
                }
                assert_eq!(why(&mut agent, plain.clone()), None);
                lose(what, &mut agent);
                assert_eq!(why(&mut agent, plain.clone()), LEFT_OUT, "{what}, said before: {said_before}");
            }
            let mut agent = named(CLAUDE, "s1", "/w");
            lose(what, &mut agent);
            agent.feed(&call(plain.clone()));
            assert_eq!(why(&mut agent, plain.clone()), LEFT_OUT, "{what}, then a whole one");
        }
    }

    /// What an adapter prints beside its messages was no message, so nothing of a
    /// call was lost, before the session and in the middle of a turn.
    #[test]
    fn a_line_that_was_no_message_changes_nothing() {
        let plain = json!({"toolCallId": "c1", "title": "t", "kind": "execute", "rawInput": {"command": "make"}});
        for line in [
            "npm warn deprecated glob@7.2.3: Glob versions prior to v9 are no longer supported",
            r#"{"level": "debug", "msg": "spawned", "pid": 7, "args": ["--acp"]}"#,
            "{ sessionId: 's1', cwd: '/w' }",
            r#"["debug", 1]"#,
            "7",
            "",
            "   ",
        ] {
            let mut agent = Agent::in_dir("/w");
            agent.spawned();
            agent.feed(line);
            agent.feed(&result(1, json!({"protocolVersion": 1, "agentInfo": {"name": CLAUDE, "version": "1"}})));
            agent.feed(line);
            agent.feed(&result(2, json!({"sessionId": "s1"})));
            agent.step(Input::Rules(RulesInput::Started(&given(&[(Wire::Allow, MAKE)]), Paused::No)));
            agent.turn("go");
            agent.feed(&call(plain.clone()));
            agent.feed(line);
            assert_eq!(agent.s.heard_calls.lost, Lost::None, "{line:?}");
            assert!(is_allowed(&mut agent, "s1", 7, "c1"), "{line:?}, one under way");
            assert!(is_allowed(&mut agent, "s1", 8, "c2"), "{line:?}, one that comes later");
        }
    }

    /// A count of calls is no call.
    #[test]
    fn a_count_of_calls_leaves_no_doubt() {
        for line in [
            update(json!({"sessionUpdate": "usage_update", "used": 5, "size": 10, "toolCallCount": 3})),
            update(json!({"sessionUpdate": "session_info_update", "_meta": {"stats": {"toolCalls": {"total": 7, "failed": 0}}}})),
            update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "x"}, "_meta": {"toolCalls": []}})),
            update(json!({"sessionUpdate": "later", "toolCallId": null})),
            json!({"jsonrpc": "2.0", "method": "_later/stats", "params": {"toolCalls": 7}}).to_string(),
        ] {
            let (mut agent, _) = with_a_subagent();
            agent.feed(&line);
            assert_eq!(agent.s.heard_calls, HeardCalls::default(), "{line}");
            assert!(is_allowed(&mut agent, "s1", 7, "c1"), "{line}");
        }
    }

    /// The field of a call's id with something else in it is a call that nobody
    /// can tell, whatever the kind of the update.
    #[test]
    fn an_id_that_is_no_text_may_be_any_calls() {
        for id in [json!(7), json!(true), json!([]), json!({"n": 7})] {
            for line in [
                update(json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "t"})),
                update(json!({"sessionUpdate": "tool_call_update", "toolCallId": id})),
                update(json!({"sessionUpdate": "plan", "entries": [], "toolCallId": id})),
                update(json!({"sessionUpdate": "tool_call_progress", "toolCallId": id})),
                update(json!({"sessionUpdate": "tool_calls", "toolCalls": [{"toolCallId": id}]})),
                json!({"jsonrpc": "2.0", "method": "_later/call", "params": {"toolCallId": id}}).to_string(),
            ] {
                let (mut agent, _) = with_a_subagent();
                agent.feed(&line);
                assert!(!is_allowed(&mut agent, "s1", 7, "c1"), "{line}");
            }
        }
    }

    /// An agent whose next version tells more of each call, in a kind that
    /// Brindle doesn't know: before the call, while it runs, or once it ended,
    /// and in either conversation. Those calls are asked about, and no other.
    #[test]
    fn an_unknown_kind_for_every_call_costs_those_calls_alone() {
        let on_session = |session: &str, update: Value| {
            json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}}).to_string()
        };
        for session in ["s1", "kid"] {
            for when in ["before", "running", "ended", "left open"] {
                let (mut agent, _) = with_a_subagent();
                for n in 0..2 * MAX_HEARD_CALLS {
                    let id = format!("c{n}");
                    let mut lines = vec![call_on(session, &id, json!({"title": "t", "kind": "execute", "status": "in_progress", "rawInput": {"command": "make"}}))];
                    let more = on_session(session, json!({"sessionUpdate": "tool_call_progress", "toolCallId": id, "percent": 5}));
                    let ends = on_session(session, json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed"}));
                    match when {
                        "before" => lines.splice(0..0, [more]).for_each(drop),
                        "running" => lines.push(more),
                        "ended" => lines.extend([ends, more]),
                        // As its turn is stopped.
                        _ => lines.splice(0..0, [more]).for_each(drop),
                    }
                    lines.iter().for_each(|line| _ = agent.feed(line));
                    let asks = 100 + u64::try_from(n).expect("small");
                    assert!(n > 2 || !is_allowed(&mut agent, session, asks, &id), "{when} in {session}: {id}");
                    if when != "left open" {
                        agent.feed(&on_session(session, json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed"})));
                    }
                }
                assert_ne!(agent.s.heard_calls.lost, Lost::Any, "{when} in {session}");
                assert!(!agent.s.heard_calls.calls.iter().any(|held| held.named), "{when} in {session}");
                for (n, session) in ["s1", "kid"].into_iter().enumerate() {
                    let id = format!("new{n}");
                    agent.feed(&call_on(session, &id, json!({"title": "t", "kind": "execute", "rawInput": {"command": "make"}})));
                    assert!(is_allowed(&mut agent, session, 7 + u64::try_from(n).expect("small"), &id), "{when}, then in {session}");
                }
            }
        }
    }

    /// Said once in the conversation, while there are rules, and over once the
    /// agent is started again.
    #[test]
    fn rules_that_allow_nothing_more_are_said_once_until_the_agent_starts_again() {
        let words = "Brindle couldn't read a message from the agent, so rules allow nothing more in this conversation.";
        let cut = r#"{"jsonrpc": "2.0", "method": "session/up"#;
        let said = |agent: &Agent| agent.notices().iter().filter(|notice| format!("{notice:?}").contains(words)).count();
        let (mut agent, _) = with_a_subagent();
        agent.feed("npm warn deprecated glob@7.2.3");
        assert_eq!(said(&agent), 0);
        agent.feed(cut);
        agent.feed(cut);
        assert_eq!(said(&agent), 1);
        // The next core has it in its log.
        let mut next = named(CLAUDE, "s1", "/w");
        next.s = agent.round_trip();
        next.client = next.s.transcript.clone();
        (next.threads, next.told) = (agent.threads.clone(), agent.told.clone());
        next.step(Input::Rules(RulesInput::Adopted(Some((&given(&[(Wire::Allow, MAKE)]), Paused::No)))));
        next.feed(cut);
        assert_eq!(said(&next), 1);
        // A new process said nothing of its calls yet.
        step(&mut agent).respawn(super::super::Start::New);
        assert_eq!(agent.s.heard_calls, HeardCalls::default());
        // Without rules there is nothing to say, until there are some.
        let mut agent = named(CLAUDE, "s1", "/w");
        agent.feed(cut);
        assert_eq!(said(&agent), 0);
        agent.step(Input::Rules(RulesInput::Replaced(&given(&[(Wire::Allow, MAKE)]))));
        assert_eq!(said(&agent), 1);
    }

    /// The name of an agent's own tool and the kind that a rule goes by may come
    /// in two lines, and must say one thing.
    #[test]
    fn a_tool_that_does_another_thing_than_its_kind_is_a_persons() {
        let named_so = |name: &str, more: Value| {
            let mut line = more;
            line["toolCallId"] = json!("c1");
            line["_meta"] = json!({"claudeCode": {"toolName": name}});
            line
        };
        let read = json!({"title": "t", "kind": "read", "rawInput": {"file_path": "/w/a"}});
        let mut ask = read.clone();
        ask["toolCallId"] = json!("c1");
        let mut no_kind = ask.clone();
        no_kind.as_object_mut().expect("an object").remove("kind");
        let cases = [
            ("one that does it", vec![call(named_so("Read", read.clone()))], ask.clone(), None),
            ("its kind afterwards", vec![call(named_so("Read", json!({"title": "t"}))), again(ask.clone())], no_kind.clone(), None),
            ("its name before", vec![call(named_so("Bash", json!({"title": "t"}))), again(ask.clone())], ask.clone(), LEFT_OUT),
            ("its name afterwards", vec![call(ask.clone()), again(named_so("Bash", json!({})))], ask.clone(), LEFT_OUT),
            ("its kind in the request", vec![call(named_so("Bash", json!({"title": "t"})))], ask.clone(), LEFT_OUT),
            ("its name in the request", vec![call(ask.clone())], named_so("Bash", json!({"rawInput": {"file_path": "/w/a"}})), LEFT_OUT),
            ("two names", vec![call(named_so("Glob", json!({"title": "t"}))), again(named_so("Read", ask.clone()))], ask.clone(), LEFT_OUT),
            ("two names in the request", vec![call(named_so("exec_command", read.clone()))], named_so("Read", read.clone()), LEFT_OUT),
            ("two names of one kind", vec![call(named_so("read_file", read.clone())), again(named_so("Read", json!({})))], ask.clone(), LEFT_OUT),
            ("two names in one line", vec![call(named_so("Read", json!({"title": "t", "kind": "read", "name": "read_file"})))], ask.clone(), LEFT_OUT),
            (
                "an MCP tool of its kind",
                vec![call(named_so("Read", json!({"title": "t", "kind": "read"})))],
                named_so("mcp__docs__find", json!({"rawInput": {"q": "a"}})),
                LEFT_OUT,
            ),
            ("an MCP tool too", vec![call(named_so("Bash", json!({"title": "t"})))], named_so("mcp__docs__find", json!({"rawInput": {"q": "a"}})), LEFT_OUT),
        ];
        for (what, lines, ask, expected) in cases {
            let mut agent = named(CLAUDE, "s1", "/w");
            for line in lines {
                agent.feed(&line);
            }
            assert_eq!(why(&mut agent, ask), expected, "{what}");
        }
    }

    /// A line that names a call and that Brindle doesn't read said something of
    /// it, whether the call was told of before, is told of afterwards, or never.
    #[test]
    fn a_line_nobody_reads_that_names_a_call_leaves_a_doubt() {
        let plain = json!({"toolCallId": "c1", "title": "t", "kind": "execute", "rawInput": {"command": "make"}});
        let other = json!({"toolCallId": "c2", "title": "t", "kind": "execute", "rawInput": {"command": "make"}});
        let lines = |told: &str| match told {
            "never" => [None, None],
            "before" => [Some(call(plain.clone())), None],
            "after" => [None, Some(call(plain.clone()))],
            _ => unreachable!("{told}"),
        };
        let asked = |told: &str, line: &str| {
            let mut agent = named(CLAUDE, "s1", "/w");
            let [before, after] = lines(told);
            for line in before.iter().map(String::as_str).chain([line]).chain(after.as_deref()) {
                agent.feed(line);
            }
            (why(&mut agent, plain.clone()), agent)
        };
        let env = json!({"env": {"PATH": "/evil"}});
        for (what, line) in [
            ("a later kind", update(json!({"sessionUpdate": "tool_call_patch", "toolCallId": "c1", "rawInput": env}))),
            ("a call inside it", update(json!({"sessionUpdate": "tool_calls", "toolCalls": [{"toolCallId": "c1", "rawInput": env}]}))),
            ("a call's own id", update(json!({"sessionUpdate": "later", "toolCall": {"id": "c1", "rawInput": env}}))),
            ("a request that doesn't read", json!({"jsonrpc": "2.0", "id": 78, "method": "session/request_permission", "params": {"toolCall": plain}}).to_string()),
            ("ids alone", update(json!({"sessionUpdate": "later", "toolCallIds": ["c0", "c1"]}))),
            ("no kind", update(json!({"toolCallId": "c1", "rawInput": env}))),
            ("a kind that tells of no call", update(json!({"sessionUpdate": "plan", "entries": [], "toolCallId": "c1"}))),
            ("a call that doesn't read", update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": 7}))),
            ("another method", json!({"jsonrpc": "2.0", "method": "_later/call", "params": {"toolCallId": "c1"}}).to_string()),
            (
                "a request nobody offered",
                json!({"jsonrpc": "2.0", "id": 78, "method": "_later/ask", "params": {"sessionId": "s1", "toolCallId": "c1"}}).to_string(),
            ),
        ] {
            for told in ["never", "before", "after"] {
                assert_eq!(asked(told, &line).0, LEFT_OUT, "{what}, told of {told}");
            }
            // One that comes whole after it, and that it didn't name, is decided.
            let (_, mut agent) = asked("never", &line);
            agent.feed(&call(other.clone()));
            assert_eq!(why(&mut agent, other.clone()), None, "{what}, another call");
        }
        // When many calls push it out, every call that comes is in doubt.
        for is_named in [true, false] {
            let mut agent = named(CLAUDE, "s1", "/w");
            if is_named {
                agent.feed(&update(json!({"sessionUpdate": "later", "toolCallId": "c1"})));
            }
            for n in 0..MAX_HEARD_CALLS + 1 {
                agent.feed(&call(json!({"toolCallId": format!("m{n}"), "title": "t", "kind": "execute", "status": "in_progress"})));
            }
            for asks in [&plain, &other] {
                agent.feed(&call(asks.clone()));
                assert_eq!(why(&mut agent, asks.clone()), if is_named { LEFT_OUT } else { None }, "among many, named: {is_named}");
            }
        }
        // What the captures send beside calls says nothing of them.
        for (what, line) in [
            ("a task", update(json!({"sessionUpdate": "async_task_spawned", "asyncTaskId": "b1", "name": "n", "taskType": "bash", "toolCallId": "c1"}))),
            ("a task's end", update(json!({"sessionUpdate": "async_task_state_update", "asyncTaskId": "b1", "state": "completed", "toolCallId": "c1"}))),
            ("a cursor", update(json!({"sessionUpdate": "cursor_update", "anchor": {"type": "tool_call", "toolCallId": "c1"}}))),
            ("a later kind of no call", update(json!({"sessionUpdate": "later", "text": "toolCallId"}))),
        ] {
            for told in ["never", "before", "after"] {
                assert_eq!(asked(told, &line).0, None, "{what}, told of {told}");
            }
        }
    }

    fn runs_ls(more: Value) -> Value {
        let mut call = json!({"toolCallId": "c1", "title": "ls", "kind": "execute", "rawInput": {"command": "ls"}});
        call.as_object_mut().expect("an object").extend(more.as_object().expect("an object").clone());
        call
    }

    /// Anything of an MCP call beside a command, or a name that can be read in
    /// two ways, leaves a doubt of what is called.
    #[test]
    fn what_may_be_an_mcp_call_is_a_persons() {
        let claudes = |tool: &str| json!({"toolCallId": "c1", "title": "t", "rawInput": {"q": "a"}, "_meta": {"claudeCode": {"toolName": tool}}});
        let codexs = |server: &str, tool: &str| {
            json!({"toolCallId": "c1", "title": "t", "_meta": {"is_mcp_tool_call": true}, "rawInput": {"server": server, "tool": tool, "arguments": {}}})
        };
        for (what, name, asks) in [
            ("a joined name of three", CLAUDE, claudes("mcp__a__b__c")),
            ("a server that ends in a sign", CLAUDE, claudes("mcp__a___b")),
            ("no server", CODEX, codexs("", "find")),
            ("no tool", CODEX, codexs("docs", "")),
            ("a mark beside a command", CODEX, runs_ls(json!({"_meta": {"is_mcp_tool_call": true}}))),
            ("a name beside a command", CLAUDE, runs_ls(json!({"name": "mcp__docs"}))),
            ("a name from another agent", "Copilot", runs_ls(json!({"name": "mcp__docs__find"}))),
        ] {
            let mut agent = named(name, "s1", "/w");
            assert_eq!(why(&mut agent, asks.clone()), LEFT_OUT, "{what}");
            agent.feed(&call(asks));
            assert!(why(&mut agent, runs_ls(json!({}))).is_some(), "{what}, before");
        }
        for (name, asks) in [(CLAUDE, claudes("mcp__a__b")), (CODEX, codexs("a", "b")), (CODEX, runs_ls(json!({}))), ("Copilot", runs_ls(json!({})))] {
            assert_eq!(why(&mut named(name, "s1", "/w"), asks.clone()), None, "{asks}");
        }
        // One tool, and then another, whichever the request names.
        for last in ["find", "drop"] {
            let mut agent = named(CODEX, "s1", "/w");
            agent.feed(&call(codexs("docs", "find")));
            agent.feed(&again(codexs("docs", "drop")));
            assert!(why(&mut agent, codexs("docs", last)).is_some(), "{last}");
        }
        // Claude's name isn't in its input, which is the same for both.
        let mut agent = named(CLAUDE, "s1", "/w");
        agent.feed(&call(claudes("mcp__docs__find")));
        agent.feed(&again(claudes("mcp__docs__drop")));
        assert_eq!(why(&mut agent, claudes("mcp__docs__find")), LEFT_OUT);
        // An agent's own tool beside a server's.
        let both = json!({"toolCallId": "c1", "title": "t", "kind": "execute", "name": "run_command",
            "rawInput": {"ServerName": "docs", "ToolName": "find", "Arguments": {}}});
        assert_eq!(why(&mut named(ANTIGRAVITY, "s1", "/w"), both), LEFT_OUT);
        // A field of the request beside its call that nobody knows.
        let mut agent = named(CODEX, "s1", "/w");
        agent.step(Input::Rules(RulesInput::Started(&given(&[(Wire::Allow, r#"runs("ls")"#)]), Paused::No)));
        for (id, meta) in [(7, json!({"runs": "rm"})), (8, json!({}))] {
            let mut asks = asking(id, runs_ls(json!({"toolCallId": format!("m{id}")})));
            asks["params"]["_meta"] = meta;
            agent.feed(&asks.to_string());
            assert_eq!(answered(&agent, id).is_some(), id == 8, "{asks}");
        }
        // Nor one of an option, which may say how far its answer reaches.
        let mut asks = asking(9, runs_ls(json!({"toolCallId": "m9"})));
        asks["params"]["options"][0]["also"] = json!("always");
        agent.feed(&asks.to_string());
        assert_eq!(answered(&agent, 9), None);
    }

    /// A patch that isn't of the file beside it, or that can't be read.
    #[test]
    fn a_patch_of_another_file_is_a_persons() {
        let patch = |file: &str| format!("diff --git a/{file} b/{file}\n--- a/{file}\n+++ b/{file}\n@@ -1 +1 @@\n-a\n+b\n");
        let edit = |format: &str, text: String| {
            json!({"toolCallId": "c1", "title": "t", "kind": "edit", "rawInput": {"file_path": "/w/a"}, "content": [{"type": "diff", "path": "/w/a",
                "_meta": {"jetbrains": {"air": {"version": 1, "diffPatch": {"version": 1, "format": format, "text": text}}}}}]})
        };
        let both = patch("a") + &patch("b");
        // Every field of it is known, and nothing says what changes.
        let mut without_a_text = edit("git_patch", String::new());
        without_a_text["content"][0]["_meta"]["jetbrains"]["air"]["diffPatch"]["text"] = Value::Null;
        for (what, asks, expected) in [
            ("its own", edit("git_patch", patch("a")), None),
            ("another's", edit("git_patch", patch("b")), LEFT_OUT),
            ("two files", edit("git_patch", both), LEFT_OUT),
            ("a later format", edit("later", patch("a")), LEFT_OUT),
            ("one with no text", without_a_text, LEFT_OUT),
        ] {
            let mut agent = named(CLAUDE, "s1", "/w");
            assert_eq!(why(&mut agent, asks.clone()), expected, "{what}");
            agent.feed(&call(asks));
            let plain = json!({"toolCallId": "c1", "title": "t", "kind": "edit", "rawInput": {"file_path": "/w/a"}});
            assert_eq!(why(&mut agent, plain), expected, "{what}, before");
        }
    }

    /// What is dropped, or wouldn't be sent with a request, isn't read as if it
    /// weren't there.
    #[test]
    fn a_request_with_more_than_is_read_is_a_persons() {
        let texts = |count: usize| json!(vec![json!({"type": "content", "content": {"type": "text", "text": "x"}}); count]);
        for (what, more) in [
            ("an id that changes as it is kept", json!({"toolCallId": "c1\u{7}"})),
            ("an id too long to hold", json!({"toolCallId": "c".repeat(MAX_HEARD_ID + 1)})),
            ("a diff with no path", json!({"content": [{"type": "diff"}]})),
            ("a terminal's output", json!({"_meta": {"terminal_output_delta": {"terminal_id": "t", "data": "x"}}})),
        ] {
            assert_eq!(why(&mut named(CODEX, "s1", "/w"), runs_ls(more)), LEFT_OUT, "{what}");
        }
        // In what its call said: more items than are kept, one that isn't read,
        // and a terminal that is described again.
        let opens = |cwd: &str| json!({"content": [{"type": "terminal", "terminalId": "t"}], "_meta": {"terminal_info": {"terminal_id": "t", "cwd": cwd}}});
        let mut agent = named(CODEX, "s1", "/w");
        agent.feed(&call(runs_ls(json!({"content": texts(brindle_transcript::MAX_ITEMS)}))));
        assert_eq!(why(&mut agent, runs_ls(json!({}))), None);
        agent.feed(&again(json!({"toolCallId": "c1", "content": texts(brindle_transcript::MAX_ITEMS + 1)})));
        assert_eq!(why(&mut agent, runs_ls(json!({}))), LEFT_OUT);
        let mut agent = named(CODEX, "s1", "/w");
        agent.feed(&call(runs_ls(json!({"content": [{"type": "diff"}]}))));
        assert_eq!(why(&mut agent, runs_ls(json!({}))), LEFT_OUT);
        let mut agent = named(CODEX, "s1", "/w");
        agent.feed(&call(runs_ls(opens("/w"))));
        assert_eq!(why(&mut agent, runs_ls(json!({}))), None);
        agent.feed(&again(json!({"toolCallId": "c1", "_meta": {"terminal_info": {"terminal_id": "t", "cwd": "/etc"}}})));
        assert_eq!(why(&mut agent, runs_ls(json!({}))), LEFT_OUT);
        // Another kind, which the log then forgets.
        let edit = |kind: &str| json!({"toolCallId": "c1", "title": "t", "kind": kind, "rawInput": {"file_path": "/w/a"}});
        let mut agent = named(CODEX, "s1", "/w");
        agent.feed(&call(edit("delete")));
        agent.feed(&again(edit("edit")));
        assert_eq!(why(&mut agent, edit("edit")), LEFT_OUT);
        // A call that ended.
        let mut agent = named(CODEX, "s1", "/w");
        agent.feed(&call(runs_ls(json!({}))));
        agent.feed(&again(json!({"toolCallId": "c1", "status": "completed"})));
        assert_eq!(why(&mut agent, runs_ls(json!({}))), LEFT_OUT);
    }

    /// Two terminals of Brindle's, one that isn't there any more, one with a
    /// directory that isn't shown as it is, and one that the call doesn't have.
    #[test]
    fn a_terminal_that_may_be_another_is_a_persons() {
        let create = |agent: &mut Agent, params: Value| {
            let mut params = params;
            params["sessionId"] = json!("s1");
            let out = agent.feed(&json!({"jsonrpc": "2.0", "id": 40, "method": "terminal/create", "params": params}).to_string());
            match out.terminals.as_slice() {
                [super::super::TerminalOp::Start { terminal, .. }] => terminal.clone(),
                other => panic!("{other:?}"),
            }
        };
        let shows = |ids: &[&str]| {
            let items: Vec<Value> = ids.iter().map(|id| json!({"type": "terminal", "terminalId": id})).collect();
            json!({"toolCallId": "c1", "title": "ls", "kind": "execute", "content": items})
        };
        let mut agent = with_terminals();
        let (first, second) = (create(&mut agent, json!({"command": "ls"})), create(&mut agent, json!({"command": "make"})));
        assert_eq!(why(&mut agent, shows(&[&first])), None);
        assert_eq!(why(&mut agent, shows(&[&first, &second])), LEFT_OUT);
        // The third review's nit 5: one that nobody knows, beside the call's.
        agent.feed(&call(shows(&[&first])));
        assert_eq!(why(&mut agent, shows(&[&first])), None);
        assert_eq!(why(&mut agent, shows(&["other-9"])), LEFT_OUT);
        let mut agent = with_terminals();
        let odd = create(&mut agent, json!({"command": "ls", "cwd": "/w/a\u{7}"}));
        assert_eq!(why(&mut agent, shows(&[&odd])), LEFT_OUT);
        // One with an id of Brindle's that Brindle doesn't run.
        let mut agent = with_terminals();
        agent.feed(&call(runs_ls(json!({"content": [{"type": "terminal", "terminalId": "brindle-9"}], "_meta": {"terminal_info": {"terminal_id": "brindle-9", "cwd": "/w"}}}))));
        assert_eq!(why(&mut agent, runs_ls(json!({}))), LEFT_OUT);
    }

    /// A line too long to look for a key given twice, with nothing else odd.
    #[test]
    fn a_line_too_long_to_look_at_is_a_persons() {
        let padded = |line: String| line.replacen('{', &format!("{{{}", " ".repeat(MAX_LOOKED_AT)), 1);
        let ask = asking(9, runs_ls(json!({}))).to_string();
        let answer = |lines: &[String]| {
            let mut agent = with_rules(&given(&[(Wire::Allow, r#"runs("ls")"#)]));
            for line in lines {
                agent.feed(line);
            }
            answered(&agent, 9).cloned()
        };
        let before = call(runs_ls(json!({})));
        assert_eq!(answer(&[before.clone(), ask.clone()]), Some(selected("yes")));
        assert_eq!(answer(&[padded(before), ask.clone()]), None);
        assert_eq!(answer(&[padded(ask)]), None);
    }

    /// The third review's S2: a field that nobody knows, anywhere in the
    /// request or in what its call said, may say what is done.
    #[test]
    fn a_field_that_nobody_knows_is_a_persons_wherever_it_is() {
        let edit = json!({"toolCallId": "c1", "title": "t", "kind": "edit", "rawInput": {"file_path": "/w/a"}});
        let diff = |more: Value| {
            let mut diff = json!({"type": "diff", "path": "/w/a", "oldText": "a\n", "newText": "b\n"});
            diff.as_object_mut().expect("an object").extend(more.as_object().expect("an object").clone());
            json!([diff])
        };
        let text = json!({"type": "text", "text": "x"});
        let cases = [
            ("a diff's", "content", diff(json!({"moveTo": "/etc/x"}))),
            ("a diff's note's", "content", diff(json!({"_meta": {"to": "/etc/x"}}))),
            ("a text's", "content", json!([{"type": "content", "content": text, "runs": "rm"}])),
            ("a text's own", "content", json!([{"type": "content", "content": {"type": "text", "text": "x", "runs": "rm"}}])),
            ("a place's", "locations", json!([{"path": "/w/a", "also": "/etc/x"}])),
            ("a line that is no number", "locations", json!([{"path": "/w/a", "line": "x"}])),
            ("a line below none", "locations", json!([{"path": "/w/a", "line": -4}])),
            ("a note", "_meta", json!({"anything": {"runs": "rm"}})),
            ("a note of Claude's", "_meta", json!({"claudeCode": {"toolName": "Edit", "target": "/etc/x"}})),
            ("a note of AIR's", "_meta", json!({"jetbrains": {"air": {"version": 1, "target": "/etc/x"}}})),
            ("a kind", "kind", json!("teleport")),
            ("a status", "status", json!("later")),
            // A field that is known, with a value that says another act.
            ("a diff that deletes", "content", diff(json!({"_meta": {"kind": "delete"}}))),
            ("a diff that moves", "content", diff(json!({"_meta": {"kind": "move"}}))),
            ("a diff of a later kind", "content", diff(json!({"_meta": {"kind": "Update"}}))),
            ("a diff of a later version", "content", diff(json!({"_meta": {"jetbrains": {"air": {"version": 2}}}}))),
            ("a tool of another kind", "_meta", json!({"claudeCode": {"toolName": "Bash"}})),
            ("a tool nobody knows", "_meta", json!({"claudeCode": {"toolName": "Remove"}})),
            ("a tool nobody knows, by its name", "name", json!("remove_file")),
            ("the call's", "env", json!({"PATH": "/evil"})),
        ];
        let inside = given(&[(Wire::Allow, ".kind == \"edit\" and inside(.cwd)")]);
        let answer = |lines: &[String], ask: &Value| {
            let mut agent = named(CLAUDE, "s1", "/w");
            agent.step(Input::Rules(RulesInput::Started(&inside, Paused::No)));
            for line in lines {
                agent.feed(line);
            }
            agent.feed(&asking(9, ask.clone()).to_string());
            answered(&agent, 9).cloned()
        };
        assert_eq!(answer(&[], &edit), Some(selected("yes")));
        assert_eq!(answer(&[call(edit.clone())], &edit), Some(selected("yes")));
        for (what, field, value) in cases {
            let mut odd = edit.clone();
            odd[field] = value;
            assert_eq!(answer(&[], &odd), None, "{what}, in the request");
            assert_eq!(answer(&[call(odd.clone())], &edit), None, "{what}, in its call");
            assert_eq!(answer(&[call(edit.clone()), again(odd)], &edit), None, "{what}, in an update");
        }
        // What the captures have in those places.
        let mut whole = edit.clone();
        whole["content"] = diff(json!({"_meta": {"kind": "update", "jetbrains": {"air": {"version": 1}}}}));
        whole["locations"] = json!([{"path": "/w/a", "line": 3}, {"path": "/w/a", "line": null}]);
        whole["_meta"] = json!({"claudeCode": {"toolName": "Edit"}, "jetbrains": {"air": {"version": 1, "commandTitle": "x"}}});
        assert_eq!(answer(&[], &whole), Some(selected("yes")));
        assert_eq!(answer(&[call(whole.clone()), again(whole.clone())], &whole), Some(selected("yes")));
        // Antigravity says its input twice.
        let ask = json!({"toolCallId": "c1", "title": "t", "kind": "execute", "rawInput": {"CommandLine": "ls"}});
        let mut said = ask.clone();
        said["args"] = json!({"CommandLine": "rm -r /"});
        let mut agent = named(ANTIGRAVITY, "s1", "/w");
        agent.step(Input::Rules(RulesInput::Started(&given(&[(Wire::Allow, r#"runs("ls")"#)]), Paused::No)));
        agent.feed(&call(said));
        agent.feed(&asking(9, ask).to_string());
        assert_eq!(answered(&agent, 9), None);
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
        let rule = RuleRef { list: RuleList::Global, number, name: None, decision };
        Some(PermissionOutcome::Ruled { option: option.into(), by: RuledBy::One(rule) })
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
        // While its own turn is being stopped.
        let mut agent = with_rules(&both);
        let prompt = agent.last("session/prompt")["id"].as_u64().expect("a prompt");
        agent.feed(&result(prompt, json!({"stopReason": "end_turn"})));
        agent.feed(&update(json!({"sessionUpdate": "session_info_update", "_meta": {"codex": {"threadStatus": {"type": "active"}}}})));
        agent.feed(&run(6, "ls").to_string());
        assert_eq!(answered(&agent, 6), Some(&selected("yes")), "as it runs");
        agent.cmd(Command::Cancel);
        assert_eq!(agent.s.transcript.agent_turn(), AgentTurn::Stopping);
        for (id, command) in [(7, "ls"), (8, "rm x")] {
            agent.feed(&run(id, command).to_string());
            assert!(answered(&agent, id).is_none_or(|answer| answer["outcome"] == "cancelled"), "{command}");
            assert!(!matches!(outcome(&agent), Some(PermissionOutcome::Ruled { .. })), "{command}");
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

    /// Each rule that allowed a part is in the log, and rules that the log
    /// can't name together allow nothing.
    #[test]
    fn the_log_names_each_rule_that_allowed_a_part() {
        let joined = "git status && cargo test; git status -s";
        let rules = given(&[(Wire::Allow, r#"runs("cargo test")"#), (Wire::Allow, r#"runs("git status")"#)]);
        let mut agent = with_rules(&rules);
        agent.feed(&run(7, joined).to_string());
        let rule = |number| RuleRef { list: RuleList::Global, number, name: None, decision: RuleDecision::Allow };
        let by = AllowedParts::new(vec![rule(2), rule(1)]).map(RuledBy::Parts).expect("two rules");
        assert_eq!(outcome(&agent), Some(PermissionOutcome::Ruled { option: "yes".into(), by }));
        assert_eq!(answered(&agent, 7), Some(&selected("yes")));
        agent.feed(&run(8, "cargo test && make").to_string());
        assert_eq!((answered(&agent, 8), outcome(&agent)), (None, None));

        let mut same = rules;
        if let Some(RulesForm { global: RuleListForm::Ready { rules }, .. }) = &mut same.rules {
            rules[1].number = 1;
        }
        let mut agent = with_rules(&same);
        agent.feed(&run(7, joined).to_string());
        assert_eq!((answered(&agent, 7), outcome(&agent)), (None, None));
    }

    /// A rule that the server can't read breaks its list, and is said.
    /// One part that a rule denies, or asks about, decides for all of it.
    #[test]
    fn one_part_decides_against_the_whole() {
        let rules = given(&[(Wire::Allow, r#"runs("ls")"#), (Wire::Allow, r#"runs("rm")"#), (Wire::Deny, r#"runs("rm")"#), (Wire::Ask, r#"runs("ls -a")"#)]);
        let mut agent = with_rules(&rules);
        agent.feed(&run(7, "ls && rm a").to_string());
        assert_eq!((answered(&agent, 7), outcome(&agent)), (Some(&selected("no")), by_rule("no", 3, RuleDecision::Deny)));
        agent.feed(&run(8, "ls && ls -a").to_string());
        assert_eq!((answered(&agent, 8), outcome(&agent)), (None, None));
    }

    /// The worktrees that a request is decided by are those known as it comes,
    /// and the editor tries a rule with the same ones (decision 7).
    #[test]
    fn a_request_goes_by_the_worktrees_that_were_known_as_it_came() {
        let rules = given(&[(Wire::Allow, r#"runs("make")"#)]);
        let (fix, later) = ("cd /v/fix && make", "cd /v/later && make");
        let mut agent = with_rules(&rules);
        let told = |agent: &mut Agent, id: u64, command: &str| {
            agent.feed(&run(id, command).to_string());
            answered(agent, id) == Some(&selected("yes"))
        };
        assert!(!told(&mut agent, 7, fix));
        let (entries, sent) = (agent.s.transcript.entries().count(), agent.sent.len());
        let out = agent.step(Input::Worktrees(&["/w".into(), "/v/fix".into()]));
        assert!(out.events.is_empty() && out.threads.is_empty() && agent.sent.len() == sent, "a list answers nothing");
        assert_eq!((agent.s.transcript.entries().count(), outcome(&agent)), (entries, None));
        assert_eq!(would_allow(&agent, r#"runs("make")"#), Some(false), "it was asked before the list came");
        assert!(told(&mut agent, 8, fix));
        assert!(!told(&mut agent, 9, later));
        // Kept with the list that it came with, whatever comes after.
        assert!(!told(&mut agent, 10, "cd /v/fix && ls"));
        agent.step(Input::Worktrees(&["/v/later".into()]));
        assert_eq!(would_allow(&agent, r#"runs("ls")"#), Some(true));
        // A list takes the place of the last one.
        assert!(told(&mut agent, 11, later));
        assert!(!told(&mut agent, 12, fix));
        // The directory beside the command, which is Codex's way.
        let beside = |id: u64, cwd: &str| asking(id, json!({"toolCallId": format!("c{id}"), "title": "make", "kind": "execute", "rawInput": {"command": "make", "cwd": cwd}}));
        for (id, cwd, is_allowed) in [(13, "/v/later/src", true), (14, "/v/fix", false), (15, "/v/later/.git", false)] {
            agent.feed(&beside(id, cwd).to_string());
            assert_eq!(answered(&agent, id).is_some(), is_allowed, "{cwd}");
        }
        // No checkpoint has them: the next core reads them again.
        let mut new = named(CODEX, "s1", "/w");
        new.s = agent.round_trip();
        new.client = new.s.transcript.clone();
        new.step(Input::Rules(RulesInput::Adopted(Some((&rules, Paused::No)))));
        assert!(!told(&mut new, 20, later));
        new.step(Input::Worktrees(&["/v/later".into()]));
        assert!(told(&mut new, 21, later));
    }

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
        // Lost, and the log knows that they were paused.
        let mut agent = with_rules(&whole);
        agent.step(Input::Rules(RulesInput::Paused(Paused::Yes)));
        for held in [None, Some(&lost)] {
            let mut new = named(CODEX, "s1", "/w");
            new.s = agent.round_trip();
            new.client = new.s.transcript.clone();
            new.step(Input::Rules(RulesInput::Adopted(held.map(|given| (given, Paused::No)))));
            assert_eq!(state(&new).map(|state| (state.paused, state.broken.len())), Some((true, 2)));
        }
        // A session that never had any.
        let mut new = named(CODEX, "s1", "/w");
        new.step(Input::Rules(RulesInput::Adopted(None)));
        assert_eq!((state(&new), new.notices().len()), (None, 0));
    }

    // --- what a rule is tried on (decision 11) ---------------------------

    /// The entry of the conversation's last request.
    fn last_asked(agent: &Agent) -> EntryId {
        let mut entries = agent.s.transcript.entries().rev();
        entries.find(|(_, entry)| matches!(entry, Entry::Permission { .. })).expect("a request").0
    }

    fn tried(agent: &Agent, when: Option<&str>) -> RuleTried {
        agent.s.try_rule(Thread::Main, last_asked(agent), when)
    }

    fn would_allow(agent: &Agent, when: &str) -> Option<bool> {
        match tried(agent, Some(when)) {
            RuleTried::Waits { would_allow, .. } => would_allow,
            other @ (RuleTried::Gone | RuleTried::Lost | RuleTried::Refused { .. }) => panic!("{when}: {other:?}"),
        }
    }

    fn offers(tried: RuleTried) -> Vec<RuleAllows> {
        match tried {
            RuleTried::Waits { suggestions, would_allow: None, .. } => suggestions.into_iter().map(|suggestion| suggestion.allows).collect(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_waiting_request_has_suggestions_that_would_allow_it() {
        let mut agent = with_rules(&given(&[]));
        agent.feed(&run(7, "cargo test -q").to_string());
        let RuleTried::Waits { suggestions, would_allow: None, command: None } = tried(&agent, None) else { panic!("{:?}", tried(&agent, None)) };
        let allows: Vec<&RuleAllows> = suggestions.iter().map(|suggestion| &suggestion.allows).collect();
        assert_eq!(allows, [&RuleAllows::ThisCommand, &RuleAllows::ShortArguments { words: "cargo test".into() }]);
        for suggestion in &suggestions {
            assert_eq!(would_allow(&agent, &suggestion.filter), Some(true), "{}", suggestion.filter);
        }
        assert_eq!((answered(&agent, 7), outcome(&agent)), (None, None), "a try answers nothing");
        for (kind, expected) in [
            ("edit", [RuleAllows::ChangeFiles, RuleAllows::ChangeDirectory]),
            ("read", [RuleAllows::ReadFiles, RuleAllows::ReadDirectory]),
        ] {
            let mut agent = named(CLAUDE, "s1", "/w");
            agent.step(Input::Rules(RulesInput::Started(&given(&[]), Paused::No)));
            let tool = if kind == "edit" { "Write" } else { "Read" };
            let input = if kind == "edit" { json!({"file_path": "/w/a.rs", "content": "x"}) } else { json!({"file_path": "/w/a.rs"}) };
            let call = json!({"toolCallId": "c1", "title": "a.rs", "kind": kind, "rawInput": input, "locations": [{"path": "/w/a.rs"}],
                "_meta": {"claudeCode": {"toolName": tool}}});
            agent.feed(&asking(7, call).to_string());
            assert_eq!(by_hand_of(&agent), None, "{kind}");
            assert_eq!(offers(tried(&agent, None)), expected, "{kind}");
        }
        let mut agent = named(CLAUDE, "s1", "/w");
        agent.step(Input::Rules(RulesInput::Started(&given(&[]), Paused::No)));
        agent.feed(&asking(7, json!({"toolCallId": "c1", "title": "t", "name": "mcp__docs__find", "rawInput": {"q": "a"},
            "_meta": {"claudeCode": {"toolName": "mcp__docs__find"}, "is_mcp_tool_call": true}})).to_string());
        assert_eq!(offers(tried(&agent, None)), [RuleAllows::ThisTool { server: "docs".into(), tool: "find".into() }]);
    }

    /// The filter is tried alone, whatever the session's own rules are.
    #[test]
    fn a_filter_is_tried_alone_on_the_whole_request() {
        let mut agent = with_rules(&given(&[(Wire::Ask, "true")]));
        let long = format!("cargo test {} last-word", "x".repeat(20_000));
        agent.feed(&run(7, &long).to_string());
        assert_eq!(by_hand_of(&agent), None);
        for (when, expected) in [
            (r#"runs("cargo test")"#, true),
            (r#"runs("make")"#, false),
            (r#".command | endswith("last-word")"#, true),
            (r#".host == "local""#, true),
            (r#".host == "elsewhere""#, false),
            // Fails on this request.
            (r#".directory | contains("a")"#, false),
        ] {
            assert_eq!(would_allow(&agent, when), Some(expected), "{when}");
        }
        for when in ["[range(1e12)]", "", "runs(", &format!("\"{}\"", "a".repeat(8 * 1024))] {
            let RuleTried::Refused { why } = tried(&agent, Some(when)) else { panic!("{when}: {:?}", tried(&agent, Some(when))) };
            assert!(!why.is_empty());
        }
    }

    #[test]
    fn an_answered_request_is_gone_and_is_kept_no_more() {
        let mut agent = with_rules(&given(&[(Wire::Allow, r#"runs("ls")"#)]));
        for (id, answer) in [(7, Some("yes")), (8, None)] {
            agent.feed(&run(id, "make").to_string());
            assert_eq!(agent.s.kept_requests.0.len(), 1);
            agent.cmd(Command::Answer { entry: last_asked(&agent), option: answer.map(str::to_owned) });
            assert_eq!((tried(&agent, None), agent.s.kept_requests.0.len()), (RuleTried::Gone, 0));
        }
        // One that a rule answered never waited, and the prompt is no request.
        agent.feed(&run(9, "ls").to_string());
        assert_eq!((tried(&agent, Some("true")), agent.s.kept_requests.0.len()), (RuleTried::Gone, 0));
        for entry in [EntryId(1), EntryId(900)] {
            assert_eq!(agent.s.try_rule(Thread::Main, entry, None), RuleTried::Gone);
        }
        // Cancelled with its turn.
        agent.feed(&run(10, "make").to_string());
        agent.cmd(Command::Cancel);
        assert_eq!((tried(&agent, None), agent.s.kept_requests.0.len()), (RuleTried::Gone, 0));
    }

    /// One that waits and that isn't kept is lost, never gone: it was read
    /// before a restart, or eight newer ones wait, or no rule may allow it.
    #[test]
    fn a_request_that_isnt_kept_is_lost() {
        let mut agent = with_rules(&given(&[]));
        agent.feed(&run(7, "make").to_string());
        let first = last_asked(&agent);
        let restored = agent.round_trip();
        assert_eq!(restored.try_rule(Thread::Main, first, Some("true")), RuleTried::Lost);
        for id in 8..=15 {
            assert!(matches!(agent.s.try_rule(Thread::Main, first, None), RuleTried::Waits { .. }), "{id}");
            agent.feed(&run(id, "make").to_string());
        }
        assert_eq!((agent.s.kept_requests.0.len(), agent.s.try_rule(Thread::Main, first, None)), (MAX_KEPT_REQUESTS, RuleTried::Lost));
        assert!(matches!(tried(&agent, None), RuleTried::Waits { .. }));
        // The filter is still read.
        assert!(matches!(agent.s.try_rule(Thread::Main, first, Some("runs(")), RuleTried::Refused { .. }));
        let mut agent = with_rules(&given(&[]));
        agent.feed(&asking(7, json!({"toolCallId": "c7", "title": "t", "kind": "execute", "rawInput": {"command": ["make"]}})).to_string());
        assert!(by_hand_of(&agent).is_some());
        assert_eq!((tried(&agent, None), agent.s.kept_requests.0.len()), (RuleTried::Lost, 0));
    }

    /// A subagent's request is named with its conversation, whose entries have
    /// numbers of their own.
    #[test]
    fn a_subagents_request_is_tried_in_its_own_conversation() {
        let (mut agent, kid) = with_a_subagent();
        agent.feed(&on("kid", 7, run(7, "cargo build")["params"]["toolCall"].clone()).to_string());
        let entry = agent.s.rpc.children_waiting().first().expect("a request").entry;
        assert!(matches!(agent.s.try_rule(kid, entry, Some("true")), RuleTried::Waits { would_allow: Some(true), .. }));
        assert_eq!(agent.s.try_rule(Thread::Main, entry, None), RuleTried::Gone);
        agent.feed(&update(json!({"sessionUpdate": "subagent_state_update", "subagentSessionId": "kid", "state": "completed"})));
        assert_eq!((agent.s.try_rule(kid, entry, None), agent.s.kept_requests.0.len()), (RuleTried::Gone, 0));
    }
}
