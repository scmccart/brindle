//! OpenSpec change `agents-form-elicitation`, task 3.4 (decision 14): the
//! turn an agent runs on its own after a late answer, as Codex does, told
//! by its `threadStatus` updates. The fake agent's form outlives its
//! prompt's turn, the test answers it late, and the agent then goes
//! `active` and, once its gate opens, `idle`.

use brindle_remote_protocol::client::Reply;
use brindle_transcript::AgentTurn;

use support::fake_agent::{elicit, fruit_form, thread_status};

use super::*;

fn agent_turn_is(state: AgentTurn) -> impl FnMut(&Transcript) -> bool {
    move |log| log.agent_turn() == state
}

/// The log's question still waiting once its prompt's turn ended.
fn left_waiting(log: &Transcript) -> Option<u64> {
    if *log.turn() != end(StopReason::EndTurn) {
        return None;
    }
    log.entries()
        .find_map(|(id, entry)| matches!(entry, Entry::Question { outcome: None, .. }).then_some(id.0))
}

/// The agent's own turn on a script: its first prompt asks [`fruit_form`]
/// as `q1` and ends its turn with the form waiting; once answered, the
/// agent goes `active`, plays `during` (its steps), waits at the gate,
/// goes `idle`, and writes the mark `idle`; a later prompt is answered
/// `next turn` with `end_turn`.
struct OwnTurn {
    script: PathBuf,
    record: PathBuf,
    gate: Gate,
    idle: PathBuf,
}

impl OwnTurn {
    fn new(dir: &TempDir, name: &str, during: &[String]) -> Self {
        let (mut script, record) = started(&dir.path, name);
        script
            .step("expect session/prompt")
            .step(elicit("q1", fruit_form()))
            .step(stop("end_turn"))
            .step(r#"expect-response "q1""#)
            .step(thread_status("active"));
        for step in during {
            script.step(step.clone());
        }
        let gate = script.gate();
        script.step(thread_status("idle"));
        let idle = script.reached();
        script.step("expect session/prompt").step(said("next turn")).step(stop("end_turn"));
        Self {
            script: script.write(),
            record,
            gate,
            idle,
        }
    }
}

/// Starts `script`'s session (detached when `outlives`), sends a prompt,
/// waits for its turn to end with the form waiting, and answers it late.
fn answered_late(client: &mut TestClient, dir: &mut TempDir, script: &Path, outlives: bool) -> (SessionId, u32) {
    let spawn = if outlives { detached(script) } else { client_agent(script) };
    let (id, pid) = spawned(client, dir, spawn);
    client.transcript_until(id, "is ready", ready);
    client.prompt(id, "ask").unwrap();
    let log = client.transcript_until(id, "has the form outlive its turn", |log| left_waiting(log).is_some());
    let entry = left_waiting(&log).expect("the waiting question");
    let values = [("fruit".to_owned(), json!("apple"))].into_iter().collect();
    client.answer_question(id, entry, Reply::Submit { values }).unwrap();
    (id, pid)
}

/// The agent's own turn running, and what it said in it.
fn running_and_said(text: &str) -> impl FnMut(&Transcript) -> bool {
    let said = format!("agent: {text}");
    move |log| log.agent_turn() == AgentTurn::Running && says(log).contains(&said)
}

#[test]
fn the_agents_own_turn_runs_after_a_late_answer_and_ends_at_idle() {
    let (mut dir, mut client) = agent_core("agent-own-turn", &[]);
    let own = OwnTurn::new(&dir, "own-turn", &[said("on my own")]);
    let (id, _) = answered_late(&mut client, &mut dir, &own.script, false);

    let log = client.transcript_until(id, "has the agent's own turn", running_and_said("on my own"));
    // No prompt of Brindle's runs: the prompt's turn stays ended.
    assert_eq!(*log.turn(), end(StopReason::EndTurn));
    own.gate.open();
    client.transcript_until(id, "has the agent's turn end", agent_turn_is(AgentTurn::Idle));
    assert_in_order(&client.events(id), &["replied Answered", "agent turn Running", "agent turn Idle"]);
    assert_eq!(methods(&own.record), ["initialize", "session/new", "session/prompt"]);
}

#[test]
fn a_stop_during_the_agents_own_turn_sends_session_cancel_and_ends_at_idle() {
    let (mut dir, mut client) = agent_core("agent-own-turn-stop", &[]);
    let own = OwnTurn::new(&dir, "own-turn-stop", &["expect session/cancel".to_owned()]);
    let (id, _) = answered_late(&mut client, &mut dir, &own.script, false);
    client.transcript_until(id, "has the agent's own turn", agent_turn_is(AgentTurn::Running));

    client.cancel(id);
    client.transcript_until(id, "has the agent's turn stopping", agent_turn_is(AgentTurn::Stopping));
    until("the agent is sent session/cancel", TIMEOUT, || {
        methods(&own.record).iter().any(|method| method == "session/cancel").then_some(())
    });
    assert_eq!(methods(&own.record), ["initialize", "session/new", "session/prompt", "session/cancel"]);

    own.gate.open();
    let log = client.transcript_until(id, "has the agent's turn end", agent_turn_is(AgentTurn::Idle));
    assert_eq!(*log.turn(), end(StopReason::EndTurn));
    let shapes: Vec<String> = client.events(id).iter().map(shape).collect();
    assert_in_order(&client.events(id), &["agent turn Running", "agent turn Stopping", "agent turn Idle"]);
    assert_eq!(shapes.iter().filter(|shape| *shape == "agent turn Stopping").count(), 1, "{shapes:#?}");
}

/// OpenSpec change `agents-stop-own-turn`: the agent takes the stop and
/// never says it is idle, as `claude-agent-acp` 0.119.2 does when the
/// result of the turn it interrupted names no origin.
#[test]
fn a_second_stop_ends_an_own_turn_the_agent_never_ends() {
    let (mut dir, mut client) = agent_core("agent-own-turn-stuck", &[]);
    let (mut script, record) = started(&dir.path, "own-turn-stuck");
    script
        .step("expect session/prompt")
        .step(elicit("q1", fruit_form()))
        .step(stop("end_turn"))
        .step(r#"expect-response "q1""#)
        .step(thread_status("active"))
        .step("expect session/cancel")
        .step("expect session/cancel")
        .step("expect session/prompt")
        .step(said("back"))
        .step(stop("end_turn"));
    let script = script.write();
    let (id, _) = answered_late(&mut client, &mut dir, &script, false);
    client.transcript_until(id, "has the agent's own turn", agent_turn_is(AgentTurn::Running));

    client.cancel(id);
    client.transcript_until(id, "has the agent's turn stopping", agent_turn_is(AgentTurn::Stopping));
    // Stops within the first second are the same press, so one after
    // another until the turn is over.
    until("a second stop ends the turn", TIMEOUT, || {
        client.cancel(id);
        core_messages(&dir).iter().any(|line| line.ends_with("its agent's own turn ended (without the agent's word)")).then_some(())
    });
    client.transcript_until(id, "has the agent's turn end", agent_turn_is(AgentTurn::Idle));
    client.prompt(id, "next").unwrap();
    client.transcript_until(id, "has the next turn's end", |log| {
        says(log).contains(&"agent: back".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    prompted(&record, &["ask", "next"]);
    assert_in_order(
        &client.events(id),
        &["agent turn Running", "agent turn Stopping", "agent turn Idle", "user next"],
    );
    // The core's log alone tells the story.
    let said: Vec<String> = core_messages(&dir)
        .iter()
        .filter_map(|line| line.strip_prefix(&format!("session {id}: ")).map(str::to_owned))
        .filter(|line| line.contains("turn") && !line.starts_with("pid ") && !line.ends_with("nothing sent"))
        .collect();
    assert_eq!(
        said,
        [
            "a prompt's turn starts",
            "the prompt's turn ended (end_turn)",
            "its agent's own turn starts",
            "a stop (agent ready): the agent's own turn; session/cancel sent",
            "a stop (agent ready): the agent's own turn, stopping already; session/cancel sent again",
            "its agent's own turn ended (without the agent's word)",
            "a prompt's turn starts",
            "the prompt's turn ended (end_turn)",
        ]
    );
}

#[test]
fn a_prompt_sent_during_the_agents_own_turn_reaches_it_after_idle() {
    let (mut dir, mut client) = agent_core("agent-own-turn-prompt", &[]);
    let own = OwnTurn::new(&dir, "own-turn-prompt", &[]);
    let (id, _) = answered_late(&mut client, &mut dir, &own.script, false);
    client.transcript_until(id, "has the agent's own turn", agent_turn_is(AgentTurn::Running));

    client.prompt(id, "next").unwrap();
    client.transcript_until(id, "has the prompt waiting", slot_is(waiting("next")));
    assert_eq!(prompts(&own.record), ["ask"]);
    own.gate.open();
    // The agent goes idle before it reads its next prompt.
    reaches(&own.idle);
    let log = client.transcript_until(id, "has the next turn's end", |log| {
        says(log).contains(&"agent: next turn".to_owned()) && *log.turn() == end(StopReason::EndTurn)
    });
    prompted(&own.record, &["ask", "next"]);
    assert_eq!(*log.slot(), Slot::Empty);
    assert_in_order(&client.events(id), &["agent turn Running", "queue waiting next", "agent turn Idle", "user next"]);
}

#[test]
fn the_agents_own_turn_is_kept_across_a_core_kill() {
    let token = "token-agent-own-turn-killed";
    let (mut dir, mut client) = agent_core("agent-own-turn-killed", &[]);
    let own = OwnTurn::new(&dir, "own-turn-killed", &[said("on my own")]);
    let (id, pid) = answered_late(&mut client, &mut dir, &own.script, true);
    client.transcript_until(id, "has the agent's own turn", running_and_said("on my own"));

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    assert_eq!(client.transcript(id).agent_turn(), AgentTurn::Running);
    own.gate.open();
    client.transcript_until(id, "has the agent's turn end", agent_turn_is(AgentTurn::Idle));
}

#[test]
fn an_idle_written_while_no_core_ran_ends_the_agents_own_turn_on_adoption() {
    let token = "token-agent-own-turn-idle-unseen";
    let (mut dir, mut client) = agent_core("agent-own-turn-idle-unseen", &[]);
    let own = OwnTurn::new(&dir, "own-turn-idle-unseen", &[said("on my own")]);
    let (id, pid) = answered_late(&mut client, &mut dir, &own.script, true);
    client.transcript_until(id, "has the agent's own turn", running_and_said("on my own"));

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {
        own.gate.open();
        reaches(&own.idle);
    });
    let (start, _) = client.reconnect_replay();
    assert_eq!((start.session, start.pid), (id, pid));
    client.transcript_until(id, "has the agent's turn end", agent_turn_is(AgentTurn::Idle));
}
