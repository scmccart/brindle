use brindle_remote_protocol::serde_json::Value;
use brindle_transcript::{
    Entry, EntryId, Event, NoticeLevel, NoticeWeight, PermissionOption, PermissionOutcome, QuestionOutcome,
    Thread, ThreadId, ToolKind, ToolStatus, TurnState, clean,
};
#[cfg(test)]
use brindle_transcript::Transcript;

use crate::acp::air::{AirRecord, Presentation};
use crate::acp::envelope::Id;
use crate::acp::forms::{OptionKind, Patch, Request, ToolChange, ToolDetail};
use crate::acp::limits::{FIELD_LIMIT, MAX_PERMISSION_NAME, MAX_PERMISSION_OPTIONS};
use crate::acp::rpc::{self, Ask, Cancelled};

use super::lifecycle::Phase;
use super::text::{bound, cut_at, sendable_id};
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
                self.add_tool(thread, id, title, kind, status)
            }
        };
        let detail = ToolDetail {
            result: Patch::Keep,
            outputs: Vec::new(),
            ..change.detail
        };
        self.tool_detail(thread, entry, detail);
    }

    pub(super) fn permission(&mut self, id: Id, params: Value) {
        let Ok(request) = self.s.rpc.dialect().permission_request(params) else {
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
        // At most `MAX_PERMISSION_OPTIONS`, each with an id an answer can
        // send back as it came (`agents-event-bounds` decision 3): one that
        // is empty, past `MAX_PERMISSION_ID` or holds a control character
        // is left out rather than cut, and counted.
        let mut options = Vec::new();
        let mut unknown = Vec::new();
        let mut left_out = 0usize;
        for option in request.options {
            match option.kind {
                OptionKind::Known(kind) => {
                    if options.len() >= MAX_PERMISSION_OPTIONS || !sendable_id(&option.id) {
                        left_out += 1;
                        continue;
                    }
                    options.push(PermissionOption {
                        id: option.id,
                        name: cut_at(clean(&option.name), MAX_PERMISSION_NAME).0,
                        kind,
                    });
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
        let call = request.call.as_ref().map(|call| bound(clean(&call.call)));
        let call_title = request
            .call
            .as_ref()
            .and_then(|call| call.title.value())
            .map(|title| bound(clean(title)));
        if let Some(change) = request.call {
            self.permission_tool(thread, change);
        }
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
                    | Entry::Failure(_) | Entry::Sent { .. }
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
        }
        let entry = self.add_in(
            thread,
            Entry::Permission {
                call,
                title,
                description,
                options,
                // Answered as it is added, so no copy of the log shows it
                // waiting.
                outcome: own.clone().map(|option| PermissionOutcome::AllowedByBrindle { option }),
            },
        );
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
                    "permission request {entry}: {left_out} of its options were left out, past {MAX_PERMISSION_OPTIONS} or with an id Brindle can't send back"
                ),
            );
        }
        if let Some(option) = own {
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
                options: vec![
                    PermissionOption {
                        id: "allow-once".into(),
                        name: "ALLOW-ONCE".into(),
                        kind: PermissionKind::AllowOnce
                    },
                    PermissionOption {
                        id: "reject-once".into(),
                        name: "REJECT-ONCE".into(),
                        kind: PermissionKind::RejectOnce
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
