//! How the session's agent is paid for (OpenSpec change
//! `agents-billing-plan`, design decision 1): the login its process
//! reported, which its connection hands to every member
//! ([`Input::Login`](super::Input::Login)) or the agent sent to this
//! session alone, kept on the conversation; and the conversation's total
//! cost as the ledger counts it (decision 6;
//! [`Input::Spent`](super::Input::Spent)). Pure, as the rest of the
//! reducer.

use brindle_transcript::{Login, SpentCost};

use super::lifecycle::Phase;
use super::{Moment, Step};

impl Step<'_> {
    /// The login the agent process now has, over the one the session holds
    /// ([`Login::after`]): kept for a conversation that opens later, and
    /// set on the open one, which is sent again. Nothing when it is the
    /// login held already, while the session still waits for its process
    /// (the core gives it the process's login once it joined), nor once
    /// its handling failed (`process R3`).
    pub(super) fn login_read(&mut self, read: &Login) {
        if matches!(self.s.phase, Phase::Broken | Phase::Spawning { .. }) {
            return;
        }
        let login = read.clone().after(self.s.login.as_ref());
        if self.s.login.as_ref() == Some(&login) {
            return;
        }
        self.report_plan(&login);
        self.s.login = Some(login.clone());
        let Some(current) = self.s.transcript.conversation() else {
            return;
        };
        if current.details.login.as_ref() == Some(&login) {
            return;
        }
        let mut next = current.clone();
        next.details.login = Some(login);
        self.emit(brindle_transcript::Event::Conversation { conversation: next });
        self.mark(Moment::Read);
    }

    /// The conversation's total cost as the ledger counts it (decision 6),
    /// beside the agent process's own figure, which stays as it is. Nothing
    /// before the conversation is known, when it is the total held already,
    /// nor once the session's handling failed. No moment to checkpoint, as
    /// the cost it follows isn't one: the turn's end takes both.
    pub(super) fn spent_counted(&mut self, spent: Vec<SpentCost>) {
        if matches!(self.s.phase, Phase::Broken) {
            return;
        }
        let Some(current) = self.s.transcript.conversation() else {
            return;
        };
        if current.details.spent == spent {
            return;
        }
        let mut next = current.clone();
        next.details.spent = spent;
        self.emit(brindle_transcript::Event::Conversation { conversation: next });
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{AccountKind, Billing, Conversation, Event, Nano};

    use super::super::harness::*;
    use super::super::{Input, Output};
    use super::*;

    fn login(kind: AccountKind, label: &str) -> Login {
        Login { kind, plan: None, label: Some(label.into()) }
    }

    fn conversations(out: &Output) -> Vec<&Conversation> {
        out.events
            .iter()
            .filter_map(|event| match event {
                Event::Conversation { conversation } => Some(conversation),
                _ => None,
            })
            .collect()
    }

    fn held(agent: &Agent) -> Option<Login> {
        agent.s.transcript.conversation().and_then(|conversation| conversation.details.login.clone())
    }

    /// Joined, its login read before `session/new` is answered, then ready
    /// in `s1`.
    fn ready_under(login: &Login) -> Agent {
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&initialized(1, both()));
        assert!(agent.step(Input::Login(login)).events.is_empty(), "no conversation yet");
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent
    }

    #[test]
    fn a_login_is_kept_until_the_conversation_opens_and_one_unchanged_sends_nothing() {
        let max = login(AccountKind::Subscription, "Claude Max");
        let mut agent = ready_under(&max);
        assert_eq!(held(&agent).as_ref(), Some(&max));
        // Claude says it again at each prompt.
        let same = agent.step(Input::Login(&max));
        assert!(same.events.is_empty() && same.checkpoint.is_none(), "{same:?}");
        // Codex says it again without its kind.
        let unnamed = login(AccountKind::Unstated, "Claude Max");
        assert!(agent.step(Input::Login(&unnamed)).events.is_empty());
        // Another login replaces it, and is checkpointed.
        let key = login(AccountKind::ApiKey, "Anthropic API key");
        let out = agent.step(Input::Login(&key));
        assert_eq!(conversations(&out).iter().map(|c| c.details.login.clone()).collect::<Vec<_>>(), [Some(key.clone())]);
        assert_eq!(out.checkpoint, Some(Moment::Read));
        assert_eq!(held(&agent), Some(key));
    }

    /// A session that waits for its process takes nothing: the core gives
    /// it the process's login right after its greeting.
    #[test]
    fn a_session_still_waiting_for_its_process_or_broken_takes_no_login() {
        let max = login(AccountKind::Subscription, "Claude Max");
        let mut agent = Agent::new();
        agent.step(Input::Login(&max));
        assert_eq!(agent.s.login, None);
        let mut agent = ready_under(&max);
        agent.step(Input::Fault { reason: "boom".into() });
        let out = agent.step(Input::Login(&login(AccountKind::ApiKey, "k")));
        assert!(out.events.is_empty());
        assert_eq!(held(&agent), Some(max));
    }

    /// Spec "Continued by a process that reports none".
    #[test]
    fn a_new_process_starts_with_no_login_known() {
        let max = login(AccountKind::Subscription, "Claude Max");
        let mut agent = ready_under(&max);
        agent.exit();
        assert_eq!(held(&agent), Some(max.clone()), "an ended agent's conversation keeps it");
        let init = agent.restart();
        agent.feed(&initialized(init, both()));
        assert_eq!(agent.s.login, None);
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&result(resume, json!({})));
        assert_eq!(held(&agent), None);
        // One that reports a login, even the same one, holds it.
        agent.step(Input::Login(&max));
        assert_eq!(held(&agent), Some(max));
    }

    /// The total is sent when it changed, kept through a continue in the
    /// same log, and gone with the conversation it counts.
    #[test]
    fn a_total_is_kept_beside_the_agents_own_cost_and_sent_when_it_changes() {
        let spent = |nano| vec![SpentCost { billing: Billing::Billed, currency: "USD".into(), nano: Nano::new(nano) }];
        let total = |agent: &Agent| agent.s.transcript.conversation().map(|conversation| conversation.details.spent.clone());
        let mut agent = Agent::new();
        agent.spawned();
        assert!(agent.step(Input::Spent(spent(1))).events.is_empty(), "no conversation yet");
        let mut agent = ready_under(&login(AccountKind::ApiKey, "Anthropic API key"));
        agent.feed(&update(json!({"sessionUpdate": "usage_update", "used": 1, "size": 2, "cost": {"amount": 0.12, "currency": "USD"}})));
        let out = agent.step(Input::Spent(spent(420_000_000)));
        assert_eq!(out.checkpoint, None, "as the cost it follows");
        let details = &conversations(&out)[0].details;
        assert_eq!((details.spent.clone(), details.cost.as_ref().map(|cost| cost.amount.to_string())), (spent(420_000_000), Some("0.12".into())));
        assert!(agent.step(Input::Spent(spent(420_000_000))).events.is_empty());
        agent.exit();
        let init = agent.restart();
        agent.feed(&initialized(init, both()));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&result(resume, json!({})));
        assert_eq!(total(&agent), Some(spent(420_000_000)));
        // A ledger that follows it no more says so.
        agent.step(Input::Spent(Vec::new()));
        assert_eq!(total(&agent), Some(Vec::new()));
    }

    /// A status naming this session is its own; one naming none is the
    /// connection's to read, and unreadable params change nothing.
    #[test]
    fn a_status_the_agent_sends_to_the_session_is_read_here() {
        let mut agent = ready_under(&login(AccountKind::Subscription, "Claude Max"));
        let notify = |method: &str, params: Value| format!("{}\n", json!({"jsonrpc": "2.0", "method": method, "params": params}));
        let status = |session: Option<&str>| {
            let mut params = json!({"authStatus": {"kind": "gateway", "label": "Gateway", "account": {"email": "user@example.invalid"}}});
            if let Some(session) = session {
                params["sessionId"] = Value::from(session);
            }
            notify("_auth/status_update", params)
        };
        assert!(agent.feed(&status(None)).events.is_empty());
        let out = agent.feed(&status(Some("s1")));
        assert_eq!(conversations(&out)[0].details.login, Some(login(AccountKind::Gateway, "Gateway")));
        assert!(!format!("{out:?} {:?}", agent.s).contains("example.invalid"), "the email is dropped as it is read");
        let bad = notify("auth/status_update", json!({"sessionId": "s1", "state": 3}));
        assert!(agent.feed(&bad).events.is_empty());
        assert_eq!(held(&agent), Some(login(AccountKind::Gateway, "Gateway")));
    }
}
