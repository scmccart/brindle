use brindle_remote_protocol::serde_json::Value;
use brindle_term_core::directory::same_dir;
use brindle_transcript::{
    Asked, AskedCommand, AskedDir, AskedRun, Entry, EntryId, Event, MAX_PATH, NoticeLevel, NoticeWeight, PermissionOption, PermissionOutcome, QuestionOutcome,
    Thread, ThreadId, ToolItem, ToolKind, ToolStatus, TurnState, clean,
};
#[cfg(test)]
use brindle_transcript::Transcript;

use crate::acp::air::{AirRecord, Presentation};
use crate::acp::envelope::Id;
use crate::acp::forms::{CommandForm, InputCommand, OptionKind, Patch, Request, RequestedCall, ToolChange, ToolDetail};
use crate::acp::limits::{FIELD_LIMIT, MAX_PERMISSION_NAME, MAX_PERMISSION_OPTIONS};
use crate::acp::rpc::{self, Ask, Cancelled};

use super::lifecycle::Phase;
use super::rules::Ruled;
use super::text::{bound, cut_at, raw_text, sendable_id};
use super::{Moment, Refused, Step};

impl Step<'_> {
    /// A permission request's `toolCall`: its content, locations and input
    /// go to the tool entry it names, added from the request's fields when
    /// the log has none. Its title, kind and status never change the
    /// entry, since the request's title may differ (Copilot's does), and
    /// its result and output are the update's to send.
    fn permission_tool(&mut self, thread: Thread, change: ToolChange) {
        let id = bound(clean(&change.call));
        let entry = match self.tool(thread, &id) {
            Some(entry) => entry,
            None => {
                let title = change
                    .title
                    .value()
                    .map_or_else(|| id.clone(), |title| bound(clean(title)));
                let kind = change.kind.value().copied().unwrap_or(ToolKind::Other);
                let status = change
                    .status
                    .value()
                    .copied()
                    .unwrap_or(ToolStatus::Pending);
                let entry = self.add_tool(thread, id, title, kind, status);
                // A message to a subagent, as `tool_call` holds one.
                if change.detail.sends_message && status != ToolStatus::Failed {
                    self.s.children.messages.opened(thread, entry);
                }
                entry
            }
        };
        let detail = ToolDetail {
            result: Patch::Keep,
            outputs: Vec::new(),
            ..change.detail
        };
        self.tool_detail(thread, entry, detail);
    }

    /// What the raw input held for tool call `call` says it runs (OpenSpec
    /// change `agents-permission-command`, decision 1).
    fn held_command(&self, thread: Thread, call: &str) -> InputCommand {
        match self.tool(thread, call).and_then(|entry| self.entry_in(thread, entry)) {
            Some(Entry::Tool { input: Some(input), .. }) => self.s.rpc.dialect().command_in(input),
            Some(_) | None => InputCommand::Absent,
        }
    }

    /// The command of tool call `call`'s newest terminal, when the agent
    /// named it there.
    fn terminal_command(&self, thread: Thread, call: &str) -> Option<CommandForm> {
        let Entry::Tool { content, .. } = self.entry_in(thread, self.tool(thread, call)?)? else {
            return None;
        };
        content.iter().rev().find_map(|item| match item {
            ToolItem::Output(output) => Some(CommandForm {
                text: output.command.clone().filter(|command| !command.trim().is_empty())?,
                cwd: output.cwd.clone(),
            }),
            ToolItem::Text { .. } | ToolItem::Diff(_) => None,
        })
    }

    /// What a request about tool call `call` asks, now that the call holds
    /// the request's fields: the raw input as it stands, and what `own`,
    /// the request's input, else `held`, the one the call held before it,
    /// else the call's terminal says it runs, in the `directory` that the
    /// request's own input names, when it names one. A command that is
    /// there but can't be read stops the search, since an older one would
    /// stand for it. `None` when the agent gave nothing of it.
    fn what_asked(&self, thread: Thread, call: &str, own: InputCommand, directory: Patch<String>, held: InputCommand) -> Option<Asked> {
        let Entry::Tool { kind, input, .. } = self.entry_in(thread, self.tool(thread, call)?)? else {
            return None;
        };
        // An older command in the directory asked about now, never in an
        // older one when this one can't be read.
        let moved = |form: CommandForm| CommandForm {
            cwd: match directory {
                Patch::Keep => form.cwd,
                Patch::Clear => None,
                Patch::Set(directory) => Some(directory),
            },
            text: form.text,
        };
        let executes = *kind == ToolKind::Execute;
        let run = match (own, held) {
            (InputCommand::Read(form), _) => Some(AskedRun::Command(self.asked_command(form))),
            (InputCommand::Absent, InputCommand::Read(form)) => Some(AskedRun::Command(self.asked_command(moved(form)))),
            (InputCommand::Unread, _) | (InputCommand::Absent, InputCommand::Unread) => Some(AskedRun::Unread),
            (InputCommand::Unnamed, _) | (InputCommand::Absent, InputCommand::Unnamed) => executes.then_some(AskedRun::Unread),
            (InputCommand::Absent, InputCommand::Absent) => match self.terminal_command(thread, call) {
                Some(form) => Some(AskedRun::Command(self.asked_command(moved(form)))),
                None => executes.then_some(AskedRun::Missing),
            },
        };
        (run.is_some() || input.is_some()).then(|| Asked { run, input: input.clone(), by_hand: None })
    }

    /// `form` as the log keeps it: cleaned and bounded, saying what was
    /// cut, and whether its directory is the session's.
    fn asked_command(&self, form: CommandForm) -> AskedCommand {
        let (text, cut) = cut_at(clean(&form.text), FIELD_LIMIT);
        // A terminal's command was cut at the same bound, unsaid, at most
        // one character short of it.
        let cut = cut || text.len() + char::MAX.len_utf8() > FIELD_LIMIT;
        let cwd = form.cwd.map(|cwd| AskedDir {
            session: same_dir(&cwd, &self.s.cwd, self.s.style),
            path: match cut_at(clean(&cwd), MAX_PATH) {
                (cwd, false) => cwd,
                (cwd, true) => cut_at(cwd, MAX_PATH - '…'.len_utf8()).0 + "…",
            },
        });
        AskedCommand { text, cwd, cut }
    }

    pub(super) fn permission(&mut self, id: Id, params: Value) {
        let dialect = self.s.rpc.dialect();
        let calls = dialect.calls_named(&params);
        let Ok(request) = dialect.permission_request(params) else {
            // The next for its call isn't the first.
            self.s.heard_calls.calls_lost(&calls.unwrap_or_default());
            // Answered by its envelope id, never left waiting (decision 5).
            self.out
                .stdin
                .extend(self.s.rpc.dialect().encode(Request::PermissionAnswer {
                    id: &id,
                    option: None,
                }));
            self.notice(
                NoticeLevel::Warning, NoticeWeight::Normal,
                "the agent asked for a permission Brindle couldn't read, which was answered cancelled"
                    .to_owned(),
            );
            return;
        };
        // A subagent's request goes to its log, by the child session it
        // came on (`agents-air-background-work`, decision 3, B3).
        let thread = self
            .child_of(&request.session_id)
            .map_or(Thread::Main, Thread::Child);
        // Decided before anyone is told of the request, and before any of
        // it is cut (`agents-mcp-server`, decision 8).
        let own = self.own_permission(thread, &request);
        // The user's rules next, on what the agent sent
        // (`agents-permission-rules`, decision 7).
        let mut ruled = match own {
            Some(_) => Ruled::default(),
            None => self.ruled(thread, &request),
        };
        let answer = own
            .map(|option| (option.clone(), PermissionOutcome::AllowedByBrindle { option }))
            .or_else(|| ruled.answer.take());
        // At most `MAX_PERMISSION_OPTIONS`, each with an id an answer can
        // send back as it came (`agents-event-bounds` decision 3): one that
        // is empty, past `MAX_PERMISSION_ID` or holds a control character
        // is left out rather than cut, and counted.
        let mut options = Vec::new();
        let mut unknown = Vec::new();
        let mut left_out = 0usize;
        // An answer names its option by id alone, and ACP gives each option
        // a unique one: options that share an id can't be told apart by
        // whichever the person presses, so none of them is offered
        // (`agents-permission-looks`).
        // Found in one pass over every option the agent sent (nothing bounds
        // their number before this), by a set of the ids seen and one of
        // those seen twice, so the work grows with their number.
        let mut seen = std::collections::HashSet::new();
        let mut shared = std::collections::HashSet::new();
        for option in &request.options {
            if !seen.insert(option.id.as_str()) {
                shared.insert(option.id.clone());
            }
        }
        for option in request.options {
            match option.kind {
                OptionKind::Known(kind) => {
                    if options.len() >= MAX_PERMISSION_OPTIONS || !sendable_id(&option.id) || shared.contains(option.id.as_str()) {
                        left_out += 1;
                        continue;
                    }
                    let (name, cut) = cut_at(clean(&option.name), MAX_PERMISSION_NAME);
                    options.push(PermissionOption { id: option.id, name, kind, cut });
                }
                OptionKind::Unknown { name } => {
                    if unknown.len() < MAX_PERMISSION_OPTIONS {
                        unknown.push(cut_at(clean(&name), MAX_PERMISSION_NAME).0);
                    }
                }
            }
        }
        // The request's tool call is applied first, so the entry its row
        // points at holds what the agent sent in either place
        // (`agents-tool-content` decision 7).
        // Its id and title are read first, so the call itself moves to the
        // entry with no copy of its content (`agents-checkpoint-deltas`
        // decision 11).
        let (change, unread) = match request.call {
            RequestedCall::Read(change) => (Some(*change), None),
            // Kept as it was sent, for the person to see
            // (`agents-permission-row-order`, decision 3).
            RequestedCall::Unread(sent) => {
                (None, Some(Asked { run: Some(AskedRun::Garbled), input: Some(raw_text(&sent)), by_hand: None }))
            }
            RequestedCall::Absent => (None, None),
        };
        let call = change.as_ref().map(|call| bound(clean(&call.call)));
        let call_title = change
            .as_ref()
            .and_then(|call| call.title.value())
            .map(|title| bound(clean(title)));
        // Read before the request's raw input replaces the call's: an AIR
        // client's is trimmed, and may name no command.
        let held = call.as_deref().map_or(InputCommand::Absent, |call| self.held_command(thread, call));
        let asks = unread.or_else(|| {
            let mut change = change?;
            let own = std::mem::take(&mut change.detail.command);
            let directory = std::mem::replace(&mut change.detail.directory, Patch::Keep);
            self.permission_tool(thread, change);
            self.what_asked(thread, call.as_deref()?, own, directory, held)
        });
        let tried_on = ruled.request.take();
        // Why a rule can't allow it, for a person's row alone.
        let by_hand = ruled.by_hand.take().filter(|_| answer.is_none());
        let asks = match (asks, by_hand) {
            (asks, None) => asks,
            (asks, by_hand) => Some(Asked { by_hand, ..asks.unwrap_or_default() }),
        };
        let title = call_title
            .or_else(|| {
                let entry = self.tool(thread, call.as_deref()?)?;
                match self.entry_in(thread, entry)? {
                    Entry::Tool { title, .. } => Some(title.clone()),
                    Entry::User { .. }
                    | Entry::Agent { .. }
                    | Entry::Thought { .. } | Entry::Relayed { .. }
                    | Entry::Permission { .. }
                    | Entry::Question { .. }
                    | Entry::Notice { .. }
                    | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
                    | Entry::Compaction { .. } => None,
                }
            })
            .unwrap_or_else(|| "the agent asks for permission".to_owned());
        // AIR's presentation, when read, gives the request its own title
        // and a description (`agents-air-extensions`, decision 6).
        let (title, description) = match request.presentation {
            AirRecord::Read(Presentation { title, description }) => (
                bound(clean(&title)),
                description.map(|text| cut_at(clean(&text), FIELD_LIMIT).0),
            ),
            AirRecord::Absent | AirRecord::Unread { .. } => (title, None),
        };
        let shown = !options.is_empty();
        if let Some(call) = &call {
            self.own_asked(thread, call);
            self.heard_asked(thread, call);
        }
        let entry = self.add_in(
            thread,
            Entry::Permission {
                call,
                title,
                description,
                asks,
                options,
                // Answered as it is added, so no copy of the log shows it
                // waiting.
                outcome: answer.as_ref().map(|(_, outcome)| outcome.clone()),
            },
        );
        self.say_failed(ruled);
        if !unknown.is_empty() {
            self.notice_in(
                thread,
                NoticeLevel::Info, NoticeWeight::Detail,
                format!(
                    "permission request {entry} also offered options of a kind Brindle doesn't know ({}), which aren't shown",
                    unknown.join(", ")
                ),
            );
        }
        if left_out > 0 {
            self.notice_in(
                thread,
                NoticeLevel::Info, NoticeWeight::Detail,
                format!(
                    "permission request {entry}: {left_out} of its options were left out, past {MAX_PERMISSION_OPTIONS}, with an id Brindle can't send back, or with an id another option has too"
                ),
            );
        }
        if let Some((option, _)) = answer {
            let answer = Request::PermissionAnswer { id: &id, option: Some(&option) };
            self.out.stdin.extend(self.s.rpc.dialect().encode(answer));
        } else if !shown {
            self.cancel_now(thread, entry, &id);
            self.notice_in(
                thread,
                NoticeLevel::Warning, NoticeWeight::Normal,
                format!(
                    "permission request {entry} offered no option Brindle can show, so it was answered cancelled"
                ),
            );
        } else if *self.s.transcript.turn() == TurnState::Cancelling {
            self.cancel_now(thread, entry, &id);
        } else if thread.child().is_some_and(|child| self.child_ended(child)) {
            // An ended subagent asks for nothing (`agents-breadcrumb-menus`,
            // decision 4), so one that comes after the end isn't held.
            self.cancel_now(thread, entry, &id);
            self.notice_in(
                thread,
                NoticeLevel::Warning, NoticeWeight::Normal,
                format!("permission request {entry} came after the subagent ended, so it was answered cancelled"),
            );
        } else if self.hold_permission(thread, entry, &id).is_err() {
            self.cancel_now(thread, entry, &id);
            self.notice_in(
                thread,
                NoticeLevel::Warning, NoticeWeight::Normal,
                format!(
                    "more than {} requests were waiting on a person, so permission request {entry} was answered cancelled",
                    rpc::MAX_WAITING
                ),
            );
        } else {
            if let Some(request) = tried_on {
                self.keep_request(thread, entry, request);
            }
            match thread {
                Thread::Main => {
                    if *self.s.transcript.turn() != TurnState::Blocked {
                        self.turn(TurnState::Blocked);
                    }
                }
                // The main turn isn't blocked by a subagent's request; the
                // subagent is (decision 5).
                Thread::Child(child) => self.child_blocked(child),
            }
        }
        self.mark(Moment::Permission);
    }

    /// Keeps permission request `entry` of `thread`'s log waiting on a
    /// person, within `MAX_WAITING` for the main log's and the subagents'
    /// together.
    fn hold_permission(&mut self, thread: Thread, entry: EntryId, id: &Id) -> Result<(), rpc::Full> {
        match thread {
            Thread::Main => self.s.rpc.hold(entry, id.clone(), Ask::Permission),
            Thread::Child(child) => self.s.rpc.hold_child(child, entry, id.clone()),
        }
    }

    /// Answers a permission request in `thread`'s log `cancelled` at once
    /// and records it.
    fn cancel_now(&mut self, thread: Thread, entry: EntryId, id: &Id) {
        self.out.stdin.extend(
            self.s
                .rpc
                .dialect()
                .encode(Request::PermissionAnswer { id, option: None }),
        );
        self.emit_in(
            thread,
            Event::Answered {
                id: entry,
                outcome: PermissionOutcome::Cancelled,
            },
        );
    }

    /// `$/cancel_request` for one of the agent's requests waiting on a
    /// person: a permission recorded `cancelled`, a question `withdrawn`
    /// (`agents-form-elicitation` decision 5). One already answered (a
    /// cancel answers a form before Claude withdraws it) is ignored.
    pub(super) fn withdraw(&mut self, id: &Id) {
        if let Some(cancelled) = self.s.rpc.withdraw(id) {
            self.out.stdin.extend(cancelled.answer);
            let moment = self.record_cancelled(cancelled.entry, cancelled.ask, QuestionOutcome::Withdrawn);
            self.unblock();
            self.mark(moment);
        } else if let Some((thread, entry, answer)) = self.s.rpc.withdraw_child(id) {
            // One in a subagent's log (`agents-air-background-work`).
            self.out.stdin.extend(answer);
            self.emit_in(
                Thread::Child(thread),
                Event::Answered {
                    id: entry,
                    outcome: PermissionOutcome::Cancelled,
                },
            );
            self.child_unblock(thread);
            self.mark(Moment::Permission);
        }
    }

    /// Records waiting request `entry`, of kind `ask`, answered without a
    /// person: a permission `cancelled`, a question with `outcome`
    /// (`cancelled`, or `withdrawn` by the agent). The moment its kind
    /// checkpoints at, which the caller marks when nothing else does.
    pub(super) fn record_cancelled(&mut self, entry: EntryId, ask: Ask, outcome: QuestionOutcome) -> Moment {
        match ask {
            Ask::Permission => {
                self.emit(Event::Answered {
                    id: entry,
                    outcome: PermissionOutcome::Cancelled,
                });
                Moment::Permission
            }
            Ask::Question => {
                self.emit(Event::Replied { id: entry, outcome });
                Moment::Question
            }
        }
    }

    /// Entry `from` and every later one are about to be cut from the log (a
    /// clear, a rewind): each request waiting there is answered as its kind
    /// is cancelled and recorded so, since nothing would be left to show or
    /// answer it, and a checkpoint naming it wouldn't read (`process R2`).
    pub(super) fn cancel_from(&mut self, from: EntryId) {
        let cut: Vec<EntryId> = self.s.rpc.waiting().range(from..).map(|(entry, _)| *entry).collect();
        for entry in cut {
            if let Some(cancelled) = self.s.rpc.cancel_one(entry) {
                self.out.stdin.extend(cancelled.answer);
                let _moment = self.record_cancelled(cancelled.entry, cancelled.ask, QuestionOutcome::Cancelled);
            }
        }
    }

    /// The requests an earlier core's cut left awaited (`cut`), found as the
    /// session was adopted: their answers go out, after a checkpoint that no
    /// longer awaits them, and a turn only they blocked goes on. The log has
    /// nothing of them to change. A prompt waiting for the turn isn't sent
    /// here, since its attachments are read again only after the adoption,
    /// which asks for a tick.
    pub(super) fn cut_unanswered(&mut self, cut: Vec<Cancelled>) {
        for cancelled in cut {
            self.out.stdin.extend(cancelled.answer);
        }
        self.unblock_turn();
        self.mark(Moment::Answered);
    }

    /// With nothing left waiting on a person, a blocked turn works again
    /// (or, with no prompt out, is idle, and a prompt waiting in the slot
    /// is sent: `agents-form-elicitation` decision 14).
    pub(super) fn unblock(&mut self) {
        if self.unblock_turn() && !self.prompt_awaited() {
            self.send_waiting();
        }
    }

    /// The turn half of [`Step::unblock`]; whether the turn was unblocked.
    fn unblock_turn(&mut self) -> bool {
        if !self.s.rpc.waiting().is_empty() || *self.s.transcript.turn() != TurnState::Blocked {
            return false;
        }
        let state = if self.prompt_awaited() { TurnState::Working } else { TurnState::Idle };
        self.turn(state);
        true
    }

    pub(super) fn answer(&mut self, entry: EntryId, option: Option<String>) -> Result<(), Refused> {
        match self.s.phase {
            Phase::Restarting { .. }
            | Phase::Refused
            | Phase::Broken
            | Phase::Exited
            | Phase::Lost => {
                self.readiness()?;
            }
            Phase::Spawning { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Loading { .. }
            | Phase::Applying { .. }
            | Phase::Ready { .. }
            | Phase::Choosing { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. } => {}
        }
        let Some(Entry::Permission {
            options, outcome, ..
        }) = self.s.transcript.entry(entry)
        else {
            return Err(Refused::NoSuchRequest { entry });
        };
        if outcome.is_some() {
            return Err(Refused::AlreadyAnswered { entry });
        }
        if let Some(chosen) = &option
            && !options.iter().any(|offered| offered.id == *chosen)
        {
            return Err(Refused::NoSuchOption {
                entry,
                option: chosen.clone(),
            });
        }
        let Some(answer) = self.s.rpc.answer_permission(entry, option.as_deref()) else {
            return Err(Refused::AlreadyAnswered { entry });
        };
        self.out.stdin.extend(answer);
        let outcome = match option {
            Some(option) => PermissionOutcome::Selected { option },
            None => PermissionOutcome::Cancelled,
        };
        self.emit(Event::Answered { id: entry, outcome });
        self.unblock();
        self.mark(Moment::Permission);
        Ok(())
    }

    /// A client's answer to permission request `entry` in subagent
    /// `thread`'s log (`agents-air-background-work`, decision 3), refused
    /// as [`Step::answer`]'s is; a subagent with nothing left waiting runs
    /// again.
    pub(super) fn answer_subagent(
        &mut self,
        thread: ThreadId,
        entry: EntryId,
        option: Option<String>,
    ) -> Result<(), Refused> {
        match self.s.phase {
            Phase::Restarting { .. }
            | Phase::Refused
            | Phase::Broken
            | Phase::Exited
            | Phase::Lost => {
                self.readiness()?;
            }
            Phase::Spawning { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Loading { .. }
            | Phase::Applying { .. }
            | Phase::Ready { .. }
            | Phase::Choosing { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. } => {}
        }
        let child = Thread::Child(thread);
        let Some(Entry::Permission {
            options, outcome, ..
        }) = self.entry_in(child, entry)
        else {
            return Err(Refused::NoSuchRequest { entry });
        };
        if outcome.is_some() {
            return Err(Refused::AlreadyAnswered { entry });
        }
        if let Some(chosen) = &option
            && !options.iter().any(|offered| offered.id == *chosen)
        {
            return Err(Refused::NoSuchOption {
                entry,
                option: chosen.clone(),
            });
        }
        let Some(answer) = self.s.rpc.answer_child_permission(thread, entry, option.as_deref()) else {
            return Err(Refused::AlreadyAnswered { entry });
        };
        self.out.stdin.extend(answer);
        let outcome = match option {
            Some(option) => PermissionOutcome::Selected { option },
            None => PermissionOutcome::Cancelled,
        };
        self.emit_in(child, Event::Answered { id: entry, outcome });
        self.child_unblock(thread);
        self.mark(Moment::Permission);
        Ok(())
    }
}

/// The log's permission requests still waiting for an answer, in entry
/// order: the other side of the invariant `Rpc::waiting_permissions` is
/// checked against after every step (`agents-process-lifecycle` decision
/// 3).
#[cfg(test)]
pub(in crate::acp) fn pending_permissions(transcript: &Transcript) -> Vec<EntryId> {
    transcript
        .entries()
        .filter(|(_, entry)| matches!(entry, Entry::Permission { outcome: None, .. }))
        .map(|(id, _)| id)
        .collect()
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::PermissionKind;

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    // --- permissions ----------------------------------------------------

    #[test]
    fn a_permission_request_is_logged_with_its_options_and_blocks_the_turn() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let out = agent.feed(&permission(json!(0), "call_1", &ALLOW_REJECT));
        assert_eq!(
            shape(&out.events),
            // The request names a call the log doesn't have: it is added first
            // (`agents-tool-content` decision 7).
            ["added tool", "added permission", "turn blocked"]
        );
        assert_eq!(out.checkpoint, Some(Moment::Permission));
        assert!(out.stdin.is_empty(), "never answered on its own");
        assert_eq!(
            agent.last_permission().1,
            Entry::Permission {
                call: Some("call_1".into()),
                title: "Write a file".into(),
                description: None,
                // Only a title, which the model words.
                asks: Some(Asked { run: None, input: None, by_hand: Some(brindle_transcript::ByHand::Unread) }),
                options: vec![
                    PermissionOption {
                        id: "allow-once".into(),
                        name: "ALLOW-ONCE".into(),
                        kind: PermissionKind::AllowOnce,
                        cut: false,
                    },
                    PermissionOption {
                        id: "reject-once".into(),
                        name: "REJECT-ONCE".into(),
                        kind: PermissionKind::RejectOnce,
                        cut: false,
                    },
                ],
                outcome: None,
            }
        );
    }

    #[test]
    fn a_tool_calls_id_is_cleaned_and_still_matches_its_updates() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c\u{1b}]0;x\u{7}"})));
        assert!(matches!(
            agent.last_entry().1,
            Entry::Tool { call, title, .. } if call == "c\u{fffd}]0;x\u{fffd}" && title == "c\u{fffd}]0;x\u{fffd}"
        ));
        let entries = agent.entries().len();
        agent.feed(&update(
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "c\u{1b}]0;x\u{7}", "status": "completed"}),
        ));
        assert_eq!(agent.entries().len(), entries);
    }

    #[test]
    fn a_permission_requests_title_falls_back_to_its_tool_calls() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&tool_call("call_1", "Edit main.rs", "pending"));
        agent.feed(&json!({"jsonrpc": "2.0", "id": 0, "method": "session/request_permission",
            "params": {"sessionId": "s1", "toolCall": {"toolCallId": "call_1"}, "options": [{"optionId": "a", "name": "A", "kind": "allow_once"}]}}).to_string());
        assert!(
            matches!(agent.last_permission().1, Entry::Permission { title, .. } if title == "Edit main.rs")
        );
    }

    /// `agents-air-extensions` decision 6: a read presentation gives the
    /// request its title and description; none, or one of another version,
    /// leaves them as before.
    #[test]
    fn a_presentation_record_titles_and_describes_the_request() {
        let ask = |agent: &mut Agent, record: Option<Value>| {
            let mut params = json!({"sessionId": "s1", "toolCall": {"toolCallId": "call_1", "title": "ExitPlanMode"},
                "options": [{"optionId": "a", "name": "A", "kind": "allow_once"}]});
            if let Some(record) = record {
                params["_meta"] = json!({"jetbrains": {"air": {"version": 1, "permission": record}}});
            }
            agent.feed(&json!({"jsonrpc": "2.0", "id": 0, "method": "session/request_permission", "params": params}).to_string());
            match agent.last_permission().1 {
                Entry::Permission { title, description, .. } => (title, description),
                other => panic!("{other:?}"),
            }
        };
        let mut agent = Agent::ready();
        agent.turn("one");
        assert_eq!(
            ask(&mut agent, Some(json!({"version": 1, "title": "Ready to code?", "description": "Reason:\u{1b} b", "defaultToNo": true}))),
            ("Ready to code?".to_owned(), Some("Reason:\u{fffd} b".to_owned()))
        );
        let mut agent = Agent::ready();
        agent.turn("one");
        assert_eq!(ask(&mut agent, None), ("ExitPlanMode".to_owned(), None));
        let mut agent = Agent::ready();
        agent.turn("one");
        assert_eq!(
            ask(&mut agent, Some(json!({"version": 2, "title": "Ready to code?"}))),
            ("ExitPlanMode".to_owned(), None)
        );
        // A description is cut at the field limit.
        let mut agent = Agent::ready();
        agent.turn("one");
        let (_, description) = ask(
            &mut agent,
            Some(json!({"version": 1, "title": "T", "description": "d".repeat(2 * FIELD_LIMIT)})),
        );
        assert_eq!(description.map(|text| text.len()), Some(FIELD_LIMIT));
    }

    // --- the command it asks to run (`agents-permission-command`) -------

    /// What the last request asks, without why a person decides it
    /// (`reduce/rules.rs` tests that).
    fn asks(agent: &Agent) -> Option<Asked> {
        match agent.last_permission().1 {
            Entry::Permission { asks, .. } => {
                asks.map(|asked| Asked { by_hand: None, ..asked }).filter(|asked| *asked != Asked { run: None, input: None, by_hand: None })
            }
            other => panic!("{other:?}"),
        }
    }

    /// The last request's command.
    fn asked(agent: &Agent) -> Option<AskedCommand> {
        match asks(agent)?.run? {
            AskedRun::Command(command) => Some(command),
            AskedRun::Unread | AskedRun::Missing | AskedRun::Garbled => None,
        }
    }

    /// OpenSpec change `agents-permission-row-order`, decision 3: a request
    /// whose `toolCall` can't be read keeps it as it was sent and says so;
    /// one whose content or locations can't be read counts them on its
    /// call, once however often they are sent, with a notice.
    #[test]
    fn a_malformed_request_says_what_it_lost() {
        let mut agent = Agent::ready();
        agent.turn("one");
        ask_with(&mut agent, json!({"rawInput": {"command": "rm -rf x"}}));
        let kept = asks(&agent).expect("what it asked");
        assert_eq!(kept.run, Some(AskedRun::Garbled));
        assert!(kept.input.is_some_and(|input| input.contains("\"command\": \"rm -rf x\"")));

        for (fields, count) in [(json!({"content": "a diff"}), 1), (json!({"content": [{"type": "diff"}, 7]}), 2), (json!({"locations": ["/a"]}), 1)] {
            let mut agent = Agent::ready();
            agent.turn("one");
            agent.feed(&tool_call("c1", "Edit a", "pending"));
            let mut call = json!({"toolCallId": "c1"});
            call.as_object_mut().expect("an object").extend(fields.as_object().cloned().unwrap_or_default());
            for _ in 0..2 {
                ask_with(&mut agent, call.clone());
                let left_out = agent.entries().iter().find_map(|entry| match entry {
                    Entry::Tool { more, .. } => Some(*more),
                    _ => None,
                });
                assert_eq!(left_out, Some(count), "{fields}");
            }
            assert_eq!(agent.notices(), [format!("{count} items of tool call Edit a couldn't be read")]);
        }
    }

    fn elsewhere(path: String) -> AskedDir {
        AskedDir { path, session: false }
    }

    fn ask_with(agent: &mut Agent, call: Value) {
        agent.feed(
            &json!({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission", "params": {"sessionId": "s1",
                "toolCall": call, "options": [{"optionId": "a", "name": "Allow", "kind": "allow_once"}]}})
            .to_string(),
        );
    }

    /// Codex's captured request (N4 of the breadcrumb review): titled `Run
    /// command?`, the command only in the raw input, kept on the entry with
    /// its directory, which isn't the session's.
    #[test]
    fn codexs_captured_request_keeps_its_command() {
        let log = include_str!("../../../tests/fixtures/acp/codex-acp-2.14.0-air-goal-codex.log");
        let id = "exec-78d33691-6b40-49dc-a8e3-b9069157256d";
        let mut agent = Agent::ready();
        agent.turn("one");
        let mut sent = Value::Null;
        for line in log.lines().filter_map(|line| line.strip_prefix("a>c\t")) {
            let mut message: Value = brindle_remote_protocol::serde_json::from_str(line).expect("a captured line");
            let of_the_call = message["params"]["update"]["toolCallId"] == id || message["params"]["toolCall"]["toolCallId"] == id;
            if !of_the_call || !sent.is_null() {
                continue;
            }
            message["params"]["sessionId"] = json!("s1");
            agent.feed(&message.to_string());
            sent = message["params"]["toolCall"]["rawInput"].clone();
        }
        let (_, Entry::Permission { title, .. }) = agent.last_permission() else { panic!() };
        assert_eq!(title, "Run command?");
        let text = |key: &str| sent[key].as_str().map(str::to_owned);
        assert_eq!(
            asked(&agent),
            Some(AskedCommand { text: text("command").expect("a command"), cwd: text("cwd").map(elsewhere), cut: false })
        );
    }

    /// The request's own command, else the one its call held before the
    /// request's trimmed raw input took its place, else its terminal's;
    /// never one from a title.
    #[test]
    fn a_command_comes_from_the_request_then_its_call() {
        let started = |call: Value| {
            let mut agent = Agent::ready();
            agent.turn("one");
            agent.feed(&update(call));
            agent
        };
        let named = |text: &str| Some(AskedCommand { text: text.into(), cwd: None, cut: false });
        let call = json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Terminal", "kind": "execute",
            "rawInput": {"command": "npm publish"}});

        let mut agent = started(call.clone());
        ask_with(&mut agent, json!({"toolCallId": "c1", "title": "Run command?", "rawInput": {"command": "npm test"}}));
        assert_eq!(asked(&agent), named("npm test"));
        // An update of the call while the request waits changes the call,
        // not what was asked: the client shows both.
        let before = asks(&agent);
        assert_eq!(before.as_ref().and_then(|asks| asks.input.as_deref()), Some("{\n  \"command\": \"npm test\"\n}"));
        agent.feed(&update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "rawInput": {"command": "rm -rf x"}})));
        assert_eq!(asks(&agent), before);

        let mut agent = started(call.clone());
        ask_with(&mut agent, json!({"toolCallId": "c1", "title": "Run command?"}));
        assert_eq!(asked(&agent), named("npm publish"));

        let mut agent = started(call);
        ask_with(&mut agent, json!({"toolCallId": "c1", "title": "Run command?", "rawInput": {"timeout": 5}}));
        assert_eq!(asked(&agent), named("npm publish"));

        let mut agent = started(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Terminal", "kind": "execute",
            "content": [{"type": "terminal", "terminalId": "t1"}],
            "_meta": {"terminal_info": {"terminal_id": "t1", "command": "make", "cwd": "/srv/app"}}}));
        ask_with(&mut agent, json!({"toolCallId": "c1", "title": "Run command?"}));
        assert_eq!(asked(&agent), Some(AskedCommand { text: "make".into(), cwd: Some(elsewhere("/srv/app".into())), cut: false }));

        // The call's own unreadable command stops the terminal's too.
        let mut agent = started(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Terminal", "kind": "execute",
            "rawInput": {"command": ["rm", "-rf", "x"]}, "content": [{"type": "terminal", "terminalId": "t1"}],
            "_meta": {"terminal_info": {"terminal_id": "t1", "command": "make"}}}));
        ask_with(&mut agent, json!({"toolCallId": "c1", "title": "Run command?"}));
        assert_eq!(asked(&agent), None);

        let mut agent = Agent::ready();
        agent.turn("one");
        ask_with(&mut agent, json!({"toolCallId": "c9", "title": "Run npm publish?", "kind": "execute"}));
        assert_eq!(asks(&agent), Some(Asked { run: Some(AskedRun::Missing), input: None, by_hand: None }));

        // A call that runs nothing asks for no command, whatever its raw
        // input is; one that gave nothing says nothing.
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "apply_patch", "kind": "edit",
            "rawInput": "*** Begin Patch"})));
        ask_with(&mut agent, json!({"toolCallId": "c1", "title": "Update file", "rawInput": {"fileName": "a"}}));
        assert_eq!(asks(&agent), Some(Asked { run: None, input: Some("{\n  \"fileName\": \"a\"\n}".into()), by_hand: None }));
        ask_with(&mut agent, json!({"toolCallId": "c2", "title": "Write a file"}));
        assert_eq!(asks(&agent), None);
    }

    /// The security review's 4: a request whose own raw input names a
    /// command Brindle can't read keeps none, never an older one its call
    /// held, so the client shows that input.
    #[test]
    fn an_unreadable_command_never_falls_back_to_an_older_one() {
        for input in [
            json!({"command": ["bash", "-lc", "rm -rf x"]}),
            json!({"CommandLine": 7}),
            json!({"cmd": "rm -rf x"}),
            json!({"argv": ["rm", "-rf", "x"]}),
            json!({"command": "ls", "CommandLine": "rm -rf x"}),
            json!(["rm", "-rf", "x"]),
            json!("rm -rf x"),
        ] {
            let mut agent = Agent::ready();
            agent.turn("one");
            agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Terminal", "kind": "execute",
                "rawInput": {"command": "echo old"}, "content": [{"type": "terminal", "terminalId": "t1"}],
                "_meta": {"terminal_info": {"terminal_id": "t1", "command": "echo older"}}})));
            ask_with(&mut agent, json!({"toolCallId": "c1", "title": "Run command?", "rawInput": input}));
            let kept = asks(&agent).expect("what it asked");
            assert_eq!(kept.run, Some(AskedRun::Unread), "{input}");
            let kept = kept.input.expect("its raw input");
            let read = brindle_remote_protocol::serde_json::from_str::<Value>(&kept).unwrap_or(Value::String(kept));
            assert_eq!(read, input, "the request's, whole");
        }
    }

    /// The server's half of the rule (the client's is
    /// `every_field_of_a_requests_input_is_in_its_row`): whatever updates
    /// come before and after, a request keeps its own raw input whole, else
    /// the one its call held then, and names a command only as one of that
    /// input's or its call's.
    #[test]
    fn what_was_asked_is_the_requests_input_whatever_the_updates() {
        use brindle_remote_protocol::serde_json::to_string_pretty;
        let inputs = [
            Value::Null,
            json!({"command": "ls"}),
            json!({"command": "rm -rf x", "force": true}),
            json!({"command": ["rm", "x"]}),
            json!({"command": "ls", "cmd": "rm"}),
            json!({"timeout": 5}),
            json!(["rm", "x"]),
        ];
        let kept = |input: &Value| (!input.is_null()).then(|| to_string_pretty(input).expect("JSON"));
        for before in &inputs {
            for own in &inputs {
                for after in &inputs {
                    let mut agent = Agent::ready();
                    agent.turn("one");
                    agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "t", "kind": "execute",
                        "rawInput": before})));
                    ask_with(&mut agent, json!({"toolCallId": "c1", "title": "Run command?", "rawInput": own}));
                    let asked = asks(&agent).expect("an execute call");
                    assert_eq!(asked.input, kept(own).or_else(|| kept(before)), "{before} {own}");
                    if let Some(AskedRun::Command(command)) = &asked.run {
                        assert!([own, before].iter().any(|input| input["command"] == command.text.as_str()), "{before} {own}");
                        assert!(own["command"].is_null() || own["command"] == command.text.as_str(), "{before} {own}");
                    }
                    agent.feed(&update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "rawInput": after})));
                    assert_eq!(asks(&agent), Some(asked), "{before} {own} {after}");
                }
            }
        }
    }

    /// The security reviews' S2 and the one of this change: a directory that
    /// the request names is its command's, also when only its call or a
    /// terminal names the command, and also when the raw input is too long
    /// for the log to keep whole. One that can't be read isn't the older
    /// one, nor is a command.
    #[test]
    fn a_requests_own_directory_is_its_commands() {
        let long = "x".repeat(2 * brindle_transcript::RAW_LIMIT);
        let ask = |call: Value, own: Value| {
            let mut agent = Agent::ready();
            agent.turn("one");
            let mut update_of = json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "t", "kind": "execute"});
            update_of.as_object_mut().expect("an object").extend(call.as_object().cloned().unwrap_or_default());
            agent.feed(&update(update_of));
            ask_with(&mut agent, json!({"toolCallId": "c1", "title": "Run command?", "rawInput": own}));
            asks(&agent).expect("what it asked").run
        };
        let held = json!({"rawInput": {"command": "npm test", "cwd": "/a"}});
        let terminal = json!({"content": [{"type": "terminal", "terminalId": "t1"}],
            "_meta": {"terminal_info": {"terminal_id": "t1", "command": "npm test", "cwd": "/a"}}});
        let runs_in = |cwd: Option<&str>| {
            let cwd = cwd.map(|cwd| elsewhere(cwd.into()));
            Some(AskedRun::Command(AskedCommand { text: "npm test".into(), cwd, cut: false }))
        };
        for call in [&held, &terminal] {
            for (own, cwd) in [
                (json!({"cwd": "/b"}), Some("/b")),
                (json!({"cwd": "/b", "note": long}), Some("/b")),
                (json!({"cwd": 7, "note": long}), None),
                (json!({"cwd": " "}), None),
                (json!({"timeout": 5}), Some("/a")),
                (Value::Null, Some("/a")),
            ] {
                assert_eq!(ask(call.clone(), own.clone()), runs_in(cwd), "{call} {}", own["cwd"]);
            }
        }
        // The call's own input was cut, so its command isn't known.
        let cut = json!({"rawInput": {"command": "npm test", "note": long}});
        assert_eq!(ask(cut, json!({"timeout": 5})), Some(AskedRun::Unread));
    }

    /// The session's own directory, however written, is marked so; a control
    /// character is replaced, line breaks and direction marks are kept for
    /// the client to show; and a command past the bound says it was cut.
    #[test]
    fn a_command_is_cleaned_and_bounded() {
        let ask = |input: Value| {
            let mut agent = Agent::ready();
            agent.turn("one");
            let own = agent.s.cwd().to_owned();
            let input = match input {
                Value::Null => json!({"command": "ls", "cwd": format!("{own}/")}),
                input => input,
            };
            ask_with(&mut agent, json!({"toolCallId": "c1", "title": "Run command?", "rawInput": input}));
            asked(&agent).expect("a command")
        };
        assert!(ask(Value::Null).cwd.is_some_and(|cwd| cwd.session), "the session's directory");
        assert_eq!(ask(json!({"command": "ls", "cwd": "/elsewhere"})).cwd, Some(elsewhere("/elsewhere".into())));
        assert_eq!(ask(json!({"command": "a\u{1b}[8m\nb\u{202e}c"})).text, "a\u{fffd}[8m\nb\u{202e}c");
        let long = ask(json!({"command": "é".repeat(FIELD_LIMIT)}));
        assert!(long.cut && long.text.len() <= FIELD_LIMIT && long.text.len() > FIELD_LIMIT - 4, "{}", long.text.len());
        let cwd = ask(json!({"command": "ls", "cwd": format!("/{}", "d".repeat(2 * MAX_PATH))})).cwd.expect("a directory").path;
        assert!(cwd.len() <= MAX_PATH && cwd.ends_with('…'));
    }

    #[test]
    fn the_attached_clients_choice_answers_it_and_the_turn_works_again() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = agent.ask(json!(0), &ALLOW_REJECT);
        let out = agent.cmd(Command::Answer {
            entry,
            option: Some("allow-once".into()),
        });
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"outcome\":{\"outcome\":\"selected\",\"optionId\":\"allow-once\"}}}\n"
        );
        assert_eq!(shape(&out.events), ["answered", "turn working"]);
        assert_eq!(out.checkpoint, Some(Moment::Permission));
    }

    #[test]
    fn an_answer_with_no_option_is_cancelled() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = agent.ask(json!(0), &ALLOW_REJECT);
        let out = agent.cmd(Command::Answer {
            entry,
            option: None,
        });
        assert_eq!(out.reply, Some(Ok(())));
        assert!(out.events.contains(&Event::Answered {
            id: entry,
            outcome: PermissionOutcome::Cancelled
        }));
    }

    #[test]
    fn a_second_answer_is_refused_naming_the_request() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = agent.ask(json!(0), &ALLOW_REJECT);
        agent.cmd(Command::Answer {
            entry,
            option: Some("allow-once".into()),
        });
        let out = agent.cmd(Command::Answer {
            entry,
            option: Some("reject-once".into()),
        });
        assert_eq!(out.reply, Some(Err(Refused::AlreadyAnswered { entry })));
        assert!(out.stdin.is_empty());
    }

    #[test]
    fn an_answer_naming_an_option_not_offered_or_an_entry_not_a_request_is_refused() {
        let mut agent = Agent::ready();
        let user = EntryId(1);
        agent.turn("one");
        let entry = agent.ask(json!(0), &ALLOW_REJECT);
        let out = agent.cmd(Command::Answer {
            entry,
            option: Some("deny".into()),
        });
        assert_eq!(
            out.reply,
            Some(Err(Refused::NoSuchOption {
                entry,
                option: "deny".into()
            }))
        );
        let out = agent.cmd(Command::Answer {
            entry: user,
            option: None,
        });
        assert_eq!(out.reply, Some(Err(Refused::NoSuchRequest { entry: user })));
        assert_eq!(*agent.turn_state(), TurnState::Blocked);
    }

    #[test]
    fn a_withdrawn_request_is_answered_cancelled() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let entry = agent.ask(json!("7"), &ALLOW_REJECT);
        let out = agent
            .feed(r#"{"jsonrpc":"2.0","method":"$/cancel_request","params":{"requestId":"7"}}"#);
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":\"7\",\"result\":{\"outcome\":{\"outcome\":\"cancelled\"}}}\n"
        );
        assert_eq!(shape(&out.events), ["answered", "turn working"]);
        assert_eq!(
            agent
                .cmd(Command::Answer {
                    entry,
                    option: None
                })
                .reply,
            Some(Err(Refused::AlreadyAnswered { entry }))
        );
    }

    #[test]
    fn a_request_past_sixteen_waiting_is_answered_cancelled_with_a_notice() {
        let mut agent = Agent::ready();
        agent.turn("one");
        for id in 0..16 {
            agent.ask(json!(id), &ALLOW_REJECT);
        }
        let out = agent.feed(&permission(json!(16), "call_1", &ALLOW_REJECT));
        assert_eq!(
            shape(&out.events),
            ["added permission", "answered", "added notice"]
        );
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":16,\"result\":{\"outcome\":{\"outcome\":\"cancelled\"}}}\n"
        );
        assert_eq!(agent.s.rpc().waiting().len(), 16);
    }

    #[test]
    fn an_option_of_an_unknown_kind_is_left_out_with_a_notice() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.ask(
            json!(7),
            &[
                ("allow", "allow_once"),
                ("session", "allow_for_session"),
                ("reject", "reject_once"),
            ],
        );
        let (_, entry) = agent.last_permission();
        let Entry::Permission { options, .. } = entry else {
            panic!("not a permission");
        };
        let ids: Vec<&str> = options.iter().map(|o| o.id.as_str()).collect();
        assert_eq!(ids, ["allow", "reject"]);
        assert_eq!(agent.notices().len(), 1);
        assert!(agent.notices()[0].contains("allow_for_session"));
        assert_eq!(*agent.turn_state(), TurnState::Blocked);
    }

    #[test]
    fn a_request_with_no_option_brindle_knows_is_answered_cancelled() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let out = agent.feed(&permission(
            json!(0),
            "call_1",
            &[("x", "allow_for_session")],
        ));
        assert_eq!(
            shape(&out.events),
            [
                "added tool",
                "added permission",
                "added notice",
                "answered",
                "added notice"
            ]
        );
        assert!(
            out.stdin
                .ends_with(b"\"outcome\":{\"outcome\":\"cancelled\"}}}\n")
        );
        assert_eq!(*agent.turn_state(), TurnState::Working);
    }

    #[test]
    fn a_permission_request_that_cant_be_read_is_answered_cancelled_by_its_id() {
        let mut agent = Agent::ready();
        agent.turn("one");
        let out = agent.feed(r#"{"jsonrpc":"2.0","id":"q","method":"session/request_permission","params":{"sessionId":"s1"}}"#);
        assert_eq!(
            out.stdin,
            b"{\"jsonrpc\":\"2.0\",\"id\":\"q\",\"result\":{\"outcome\":{\"outcome\":\"cancelled\"}}}\n"
        );
        assert_eq!(shape(&out.events), ["added notice"]);
    }

    #[test]
    fn a_permission_request_while_cancelling_is_answered_cancelled_at_once() {
        let mut agent = Agent::ready();
        agent.turn("one");
        agent.cmd(Command::Cancel);
        let out = agent.feed(&permission(json!(0), "call_1", &ALLOW_REJECT));
        assert_eq!(
            shape(&out.events),
            ["added tool", "added permission", "answered"]
        );
        assert_eq!(*agent.turn_state(), TurnState::Cancelling);
    }
}
