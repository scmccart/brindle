//! The agent's goal (OpenSpec change `agents-air-background-work`,
//! decision 12): AIR's snapshot in `session_info_update`, already taken
//! out of the update's kept keys by the decoder, sets the main
//! transcript's goal (`Event::Goal`) when it changes; a snapshot older
//! than the one last applied by Codex's `updatedAt` is ignored (B12).
//! And `AGENT_GOAL`'s pause, resume and clear through `_session/goal`,
//! answered once the agent has. Pure, as the rest of the reducer.

use brindle_remote_protocol::RequestId;
use brindle_transcript::{Event, Goal, GoalAction, clean};

use crate::acp::air::{AirRecord, GoalSnapshot};
use crate::acp::limits::MAX_GOAL_OBJECTIVE;

use super::failures::error_words;
use super::text::cut_at;
use super::{Answer, Managed, Moment, Refused, Settled, Step};

impl Step<'_> {
    /// A goal snapshot from the conversation's own session: `null` clears
    /// the goal and the kept time; a goal is bounded, given the agent's
    /// advertised actions, and set unless its `updatedAt` is earlier than
    /// the one last applied. An unread snapshot, and one in a muted
    /// replay (the kept log has the goal), change nothing. Emitted only
    /// on a change.
    pub(super) fn goal_snapshot(&mut self, snapshot: AirRecord<Option<GoalSnapshot>>) {
        if self.muted_replay() {
            return;
        }
        let goal = match snapshot {
            AirRecord::Read(None) => {
                self.s.goal_updated = None;
                None
            }
            AirRecord::Read(Some(GoalSnapshot { goal, updated })) => {
                if let (Some(updated), Some(kept)) = (updated, self.s.goal_updated)
                    && updated < kept
                {
                    return;
                }
                self.s.goal_updated = updated;
                Some(self.bounded_goal(goal))
            }
            AirRecord::Absent | AirRecord::Unread { .. } => return,
        };
        if self.s.transcript.goal() != goal.as_ref() {
            self.emit(Event::Goal { goal });
        }
    }

    /// `goal` as kept: its objective cleaned and cut at
    /// [`MAX_GOAL_OBJECTIVE`], and the actions the agent advertised.
    fn bounded_goal(&self, goal: Goal) -> Goal {
        Goal {
            objective: cut_at(clean(&goal.objective), MAX_GOAL_OBJECTIVE).0,
            actions: self.s.air.goal.map(|control| control.actions()).unwrap_or_default(),
            ..goal
        }
    }

    /// `AGENT_GOAL` `req`: refused unless the agent is ready, holds a goal
    /// and advertised `action`; else `_session/goal` goes out.
    pub(super) fn goal_action(&mut self, req: RequestId, action: GoalAction) -> Result<(), Refused> {
        let session = self.readiness()?;
        if self.s.transcript.goal().is_none() {
            return Err(Refused::NoGoal);
        }
        if !self.s.air.goal.is_some_and(|control| control.offers(action)) {
            return Err(Refused::GoalActionNotOffered { action });
        }
        let line = self.s.rpc.goal(req, &session, action);
        self.out.stdin.extend(line);
        // Not kept, but the id it took is (`BeforeRequest`).
        self.mark(Moment::BeforeRequest);
        Ok(())
    }

    /// The agent's answer to a goal `action` for `req`: an object or
    /// `null` is done, the new goal coming in the agent's own snapshot;
    /// another answer, or an error in the agent's words, refuses it.
    pub(super) fn goal_answered(&mut self, req: RequestId, action: GoalAction, result: Answer<'_>) {
        let result = match result {
            Answer::Result(result) => match self.s.rpc.dialect().goal_result(&result) {
                Ok(()) => Ok(Settled::Done),
                Err(_) => Err(format!(
                    "the agent's answer to the goal {} isn't one Brindle can read",
                    action.name()
                )),
            },
            Answer::Error(error) => Err(error_words(error)),
            Answer::Unread(unread) => Err(format!(
                "the agent's answer to the goal {} {}",
                action.name(),
                unread.cause()
            )),
        };
        self.out.managed.push(Managed { req, result });
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::GoalStatus;

    use super::super::Command;
    use super::super::harness::*;
    use super::*;

    /// A session whose agent advertised `actions` through `_session/goal`.
    fn offering(actions: &[&str]) -> Agent {
        let mut agent = Agent::new();
        agent.step(crate::acp::reduce::Input::Spawned);
        agent.feed(&result(1, json!({"protocolVersion": 1, "agentCapabilities": {},
            "agentInfo": {"name": "fake", "version": "2.0"},
            "_meta": {"jetbrains": {"air": {"version": 1, "capabilities": [],
                "goal": {"version": 1, "controlMethod": "_session/goal", "actions": actions}}}}})));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent
    }

    fn snapshot(goal: Value) -> String {
        update(json!({"sessionUpdate": "session_info_update", "_meta": {"jetbrains": {"air": {"version": 1, "goal": goal}}}}))
    }

    fn codex(status: &str, updated: u64) -> Value {
        json!({"objective": "Three fruits", "status": status, "tokenBudget": null, "tokensUsed": 6149,
            "timeUsedSeconds": 17, "createdAt": 1, "updatedAt": updated, "controlMethod": "_session/goal"})
    }

    fn goal(agent: &Agent) -> Option<Goal> {
        agent.s.transcript().goal().cloned()
    }

    #[test]
    fn a_snapshot_sets_the_goal_on_a_change_only_with_the_advertised_actions() {
        let mut agent = offering(&["set", "pause", "resume", "clear"]);
        let out = agent.feed(&snapshot(codex("active", 10)));
        assert_eq!(out.events.iter().filter(|event| matches!(event, Event::Goal { .. })).count(), 1);
        let held = goal(&agent).expect("a goal");
        assert_eq!(
            (held.objective.as_str(), held.status, held.tokens, held.budget, held.seconds),
            ("Three fruits", GoalStatus::Active, Some(6149), None, Some(17))
        );
        assert_eq!(held.actions, GoalAction::ALL);
        // The same goal again, with a later time, says nothing.
        let out = agent.feed(&snapshot(codex("active", 11)));
        assert!(out.events.is_empty(), "{:?}", out.events);
        // The goal isn't kept among the conversation's other keys.
        let info = &agent.s.transcript().conversation().expect("a conversation").details.info;
        assert!(info.get("_meta").is_none(), "{info:?}");
    }

    #[test]
    fn an_older_snapshot_is_ignored_and_null_clears_and_resets_the_time() {
        let mut agent = offering(&["pause", "resume", "clear"]);
        agent.feed(&snapshot(codex("active", 10)));
        agent.feed(&snapshot(codex("complete", 30)));
        // B12: an older `active` after the `complete`.
        let out = agent.feed(&snapshot(codex("active", 20)));
        assert!(out.events.is_empty());
        assert_eq!(goal(&agent).map(|goal| goal.status), Some(GoalStatus::Complete));
        // A core restart keeps the time, and the goal with the log.
        let bytes = crate::acp::checkpoint::encode(&agent.s).expect("it fits").bytes;
        let restored = crate::acp::checkpoint::decode(&bytes, std::time::Instant::now()).expect("it reads");
        assert_eq!((restored.goal_updated, restored.transcript.goal()), (Some(30), agent.s.transcript.goal()));
        agent.feed(&snapshot(Value::Null));
        assert_eq!(goal(&agent), None);
        assert_eq!(agent.s.goal_updated, None);
        agent.feed(&snapshot(codex("active", 5)));
        assert_eq!(goal(&agent).map(|goal| goal.status), Some(GoalStatus::Active), "the time was reset");
        // Claude's, with no time, is always applied.
        agent.feed(&snapshot(json!({"objective": "Claude's", "status": "paused"})));
        assert_eq!(goal(&agent).map(|goal| goal.objective), Some("Claude's".into()));
        // An unread one changes nothing.
        let out = agent.feed(&snapshot(json!({"objective": "x", "status": "dreaming"})));
        assert!(out.events.iter().all(|event| !matches!(event, Event::Goal { .. })));
    }

    #[test]
    fn a_goals_objective_is_cut_and_cleaned() {
        let mut agent = offering(&[]);
        agent.feed(&snapshot(json!({"objective": format!("a\u{7}{}", "o".repeat(MAX_GOAL_OBJECTIVE)),
            "status": "active"})));
        let held = goal(&agent).expect("a goal");
        assert!(held.objective.len() <= MAX_GOAL_OBJECTIVE && !held.objective.contains('\u{7}'));
        assert!(held.actions.is_empty(), "none advertised");
    }

    #[test]
    fn a_goal_action_is_refused_without_a_goal_an_advertised_action_or_a_ready_agent() {
        let action = |action| Command::Goal { req: 3, action };
        assert_eq!(Agent::new().cmd(action(GoalAction::Clear)).reply, Some(Err(Refused::NotReady)));
        let mut agent = offering(&["set", "clear"]);
        assert_eq!(agent.cmd(action(GoalAction::Clear)).reply, Some(Err(Refused::NoGoal)));
        agent.feed(&snapshot(json!({"objective": "o", "status": "active", "controlMethod": "_session/goal"})));
        assert_eq!(
            agent.cmd(action(GoalAction::Pause)).reply,
            Some(Err(Refused::GoalActionNotOffered { action: GoalAction::Pause }))
        );
        assert_eq!(Refused::NoGoal.to_string(), "the agent has no goal");
        let mut plain = Agent::ready();
        plain.feed(&snapshot(json!({"objective": "o", "status": "active"})));
        assert_eq!(
            plain.cmd(action(GoalAction::Clear)).reply,
            Some(Err(Refused::GoalActionNotOffered { action: GoalAction::Clear }))
        );
    }

    #[test]
    fn a_goal_action_goes_out_and_the_agents_answer_settles_it() {
        let mut agent = offering(&["pause", "resume", "clear"]);
        agent.feed(&snapshot(codex("active", 10)));
        let out = agent.cmd(Command::Goal { req: 3, action: GoalAction::Pause });
        assert_eq!((out.reply, out.checkpoint), (Some(Ok(())), Some(Moment::BeforeRequest)));
        let line = agent.last("_session/goal").clone();
        assert_eq!(line["params"], json!({"sessionId": "s1", "action": "pause"}));
        let out = agent.feed(&result(line["id"].as_u64().unwrap(), json!({})));
        assert_eq!(out.managed, [Managed { req: 3, result: Ok(Settled::Done) }]);
        agent.cmd(Command::Goal { req: 4, action: GoalAction::Clear });
        let id = agent.last("_session/goal")["id"].as_u64().unwrap();
        let out = agent.feed(&error(id, -32602, "goal action must be \"set\" or \"clear\""));
        assert_eq!(out.managed, [Managed { req: 4, result: Err("goal action must be \"set\" or \"clear\"".into()) }]);
        agent.cmd(Command::Goal { req: 5, action: GoalAction::Resume });
        let id = agent.last("_session/goal")["id"].as_u64().unwrap();
        let out = agent.feed(&result(id, json!("done")));
        assert_eq!(
            out.managed,
            [Managed { req: 5, result: Err("the agent's answer to the goal resume isn't one Brindle can read".into()) }]
        );
        agent.cmd(Command::Goal { req: 6, action: GoalAction::Resume });
        let out = agent.exit();
        assert_eq!(out.managed.iter().map(|m| m.req).collect::<Vec<_>>(), [6]);
    }

    /// `agents-bounds-no-silent-loss` task 2.1.
    #[test]
    fn a_goal_answer_too_long_or_unreadable_is_an_error_saying_so() {
        let mut agent = offering(&["pause", "resume", "clear"]);
        agent.feed(&snapshot(codex("active", 10)));
        agent.small_lines();
        agent.cmd(Command::Goal { req: 3, action: GoalAction::Pause });
        let id = agent.last("_session/goal")["id"].as_u64().unwrap();
        let out = agent.feed(&long_answer(id));
        let said = format!("the agent's answer to the goal pause {}", long_cause(id));
        assert_eq!(out.managed, [Managed { req: 3, result: Err(said) }]);
        agent.cmd(Command::Goal { req: 4, action: GoalAction::Clear });
        let id = agent.last("_session/goal")["id"].as_u64().unwrap();
        let out = agent.feed(&bad_answer(id));
        let said = "the agent's answer to the goal clear isn't one Brindle can read".to_owned();
        assert_eq!(out.managed, [Managed { req: 4, result: Err(said) }]);
    }
}
