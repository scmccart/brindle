// OpenSpec change `agents-permission-rules`, task 4.4: a session's rules
// through a real core and holder: with no client, replaced while the agent
// works, paused, and kept through a core that is killed, and a fork.

use std::fs;

use brindle_remote_protocol::RequestId;
use brindle_remote_protocol::holder::{SetMeta, ToHolder};
use brindle_remote_protocol::rules::{RuleDecision, RuleForm, RuleListForm, RulesForm};
use brindle_transcript::{ByHand, RulesState};

use super::*;

const PROFILE: &str = "Fake";

/// A list of rules for every profile, and none for this one's.
fn rules(list: &[(RuleDecision, &str)]) -> RulesForm {
    let rule = |(at, (decision, when)): (usize, &(RuleDecision, &str))| RuleForm {
        decision: *decision,
        name: None,
        number: u32::try_from(at).unwrap() + 1,
        when: (*when).to_owned(),
    };
    RulesForm {
        host: "local".into(),
        global: RuleListForm::Ready { rules: list.iter().enumerate().map(rule).collect() },
        profile: RuleListForm::none(),
        own: Vec::new(),
    }
}

fn tests_only() -> RulesForm {
    rules(&[(RuleDecision::Allow, r#"runs("cargo test")"#), (RuleDecision::Deny, r#"mentions("rm")"#)])
}

/// A detached start of `script` with `rules`.
fn with_rules(script: &Path, rules: RulesForm) -> client::SpawnAgent {
    client::SpawnAgent { rules: Some(Box::new(rules)), profile: Some(PROFILE.into()), ..detached(script) }
}

/// A `send` step of request `id`, for running `command`.
fn asks(id: &str, command: &str) -> String {
    asks_in("s1", id, command)
}

fn asks_in(session: &str, id: &str, command: &str) -> String {
    let message = json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
        "sessionId": session,
        "toolCall": {"toolCallId": format!("call-{id}"), "title": command, "kind": "execute", "rawInput": {"command": command}},
        "options": [
            {"optionId": "allow-once", "name": "Allow", "kind": "allow_once"},
            {"optionId": "reject-once", "name": "Reject", "kind": "reject_once"},
        ],
    }});
    format!("send {message}")
}

fn allowed() -> Value {
    json!({"outcome": "selected", "optionId": "allow-once"})
}

fn denied() -> Value {
    json!({"outcome": "selected", "optionId": "reject-once"})
}

/// The outcome of each request in the log, `None` for one that waits.
fn outcomes(log: &Transcript) -> Vec<Option<PermissionOutcome>> {
    permissions(log)
        .into_iter()
        .map(|(_, entry)| match entry {
            Entry::Permission { outcome, .. } => outcome,
            other => panic!("{other:?}"),
        })
        .collect()
}

fn is_ruled(outcome: &Option<PermissionOutcome>, wanted: u32) -> bool {
    matches!(outcome, Some(PermissionOutcome::Ruled { by, .. }) if by.rules().iter().map(|rule| rule.number).eq([wanted]))
}

fn is_paused(wanted: bool) -> impl FnMut(&Transcript) -> bool {
    move |log| log.rules().is_some_and(|state| state.paused == wanted)
}

impl TestClient {
    fn done(&mut self, message: impl FnOnce(RequestId) -> client::ToCore) -> Result<(), client::ErrorMessage> {
        match self.request(message) {
            ToClient::Ok(_) => Ok(()),
            ToClient::Error(error) => Err(error),
            other => panic!("{other:?}"),
        }
    }

    /// `AGENT_RULES`, for `session` or for the profile's detached ones.
    fn rules(&mut self, session: Option<SessionId>, rules: RulesForm) -> Result<(), client::ErrorMessage> {
        self.done(|req| client::ToCore::AgentRules(client::AgentRules { req, session, profile: PROFILE.into(), rules }))
    }

    fn pause_rules(&mut self, session: SessionId, paused: bool) -> Result<(), client::ErrorMessage> {
        self.done(|req| client::ToCore::AgentRulesPause(client::AgentRulesPause { req, session, paused }))
    }
}

/// Specs "Allowed with no client attached" and "A rule taken away": a detached session's requests are decided by its rules, and by
/// the new ones of its profile once another client sends them.
#[test]
fn a_detached_session_is_decided_by_its_profiles_rules() {
    let (mut dir, mut client) = agent_core("rules-detached", &[]);
    assert!(client.welcome().rules, "offered on protocol 4");
    let (mut script, record) = started(&dir.path, "detached");
    script.step("expect session/prompt");
    let first = script.gate();
    script.step(asks("p1", "cargo test")).step(r#"expect-response "p1""#).step(asks("p2", "rm x")).step(r#"expect-response "p2""#);
    let second = script.gate();
    script.step(asks("p3", "cargo test")).step(r#"expect-response "p3""#).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, with_rules(&script.write(), tests_only()));
    let log = client.transcript_until(id, "is ready", ready);
    assert_eq!(log.rules(), Some(&RulesState { allow: 1, ask: 0, deny: 1, paused: false, broken: Vec::new() }));
    client.prompt(id, "go").unwrap();
    client.detach(id);
    first.open();
    let got = answered(&record, 2);
    assert_eq!((outcome_sent(&got[0], "p1"), outcome_sent(&got[1], "p2")), (allowed(), denied()));

    // Another client, whose window doesn't have the session, for the profile.
    let mut other = TestClient::hello(&dir.path, "token-rules-other");
    let another = |req| {
        let rules = rules(&[(RuleDecision::Deny, "true")]);
        client::ToCore::AgentRules(client::AgentRules { req, session: None, profile: "Another".into(), rules })
    };
    other.done(another).unwrap();
    other.rules(None, rules(&[(RuleDecision::Ask, "true")])).unwrap();
    second.open();
    other.attach_agent(id).unwrap();
    let log = other.transcript_until(id, "waits on the third request", blocked);
    let shown = outcomes(&log);
    assert!(is_ruled(&shown[0], 1) && is_ruled(&shown[1], 2) && shown[2].is_none(), "{shown:?}");
    assert_eq!(notices(&log), ["Permission rules changed: 1 new (ask rule 1 (global)). Now 0 allow, 1 ask, 0 deny."], "another profile's aren't its own");
    other.answer(id, permissions(&log)[2].0, Some("allow-once")).unwrap();
    assert_eq!(outcome_sent(&answered(&record, 3)[2], "p3"), allowed());
}

/// Spec "Replaced while a request waits": the attached client's rules count from the next request on, and only it may change them.
#[test]
fn only_the_sessions_own_client_changes_its_rules() {
    let (mut dir, mut client) = agent_core("rules-owner", &[]);
    let (mut script, record) = started(&dir.path, "owner");
    script.step("expect session/prompt").step(asks("p1", "cargo test")).step(r#"expect-response "p1""#);
    let gate = script.gate();
    script.step(asks("p2", "cargo build")).step(r#"expect-response "p2""#).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, with_rules(&script.write(), rules(&[(RuleDecision::Deny, r#"mentions("rm")"#)])));
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "waits on the first request", blocked);

    let mut other = TestClient::hello(&dir.path, "token-rules-intruder");
    let everything = || rules(&[(RuleDecision::Allow, "true")]);
    let refused = other.rules(Some(id), everything()).unwrap_err();
    assert_eq!(refused.message, format!("session {id} isn't attached to this client"));
    assert_eq!(other.pause_rules(id, true).unwrap_err().message, refused.message);
    // One that a client has isn't among the profile's.
    other.rules(None, everything()).unwrap();
    assert!(listed(&mut client, id).is_some(), "a round trip, after which it was told");
    let own = RulesState { allow: 0, ask: 0, deny: 1, paused: false, broken: Vec::new() };
    assert_eq!(client.transcript(id).rules(), Some(&own));

    client.rules(Some(id), everything()).unwrap();
    let log = client.transcript(id);
    assert_eq!(outcomes(&log), [None], "the one that waits stays the person's");
    client.answer(id, permissions(&log)[0].0, Some("reject-once")).unwrap();
    gate.open();
    let got = answered(&record, 2);
    assert_eq!((outcome_sent(&got[0], "p1"), outcome_sent(&got[1], "p2")), (denied(), allowed()));
    let log = client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    assert_eq!(notices(&log).len(), 1, "one change: {:?}", notices(&log));

    // A terminal has none, and neither has a session that was given none.
    let (terminal, pid) = client.spawn(programs::echoer());
    dir.track(parent(pid).unwrap());
    assert_eq!(client.rules(Some(terminal), everything()).unwrap_err().message, format!("session {terminal} isn't an agent session"));
    client.rules(Some(id), rules(&[])).unwrap();
    assert_eq!(client.pause_rules(id, true).unwrap_err().message, format!("session {id}: the session has no permission rules"));
}

/// Specs "Paused and detached" and "A core killed while no client is
/// attached": the rules and the pause outlast a
/// detach and a core that is killed, and a request that came while no core
/// ran is decided by them.
#[test]
fn rules_and_their_pause_outlast_a_killed_core() {
    let token = "token-rules-killed";
    let (mut dir, mut client) = agent_core("rules-killed", &[]);
    let (mut script, record) = started(&dir.path, "killed");
    script.step("expect session/prompt");
    let first = script.gate();
    script.step(asks("p1", "cargo test"));
    let asked = script.reached();
    script.step(r#"expect-response "p1""#);
    let second = script.gate();
    script.step(asks("p2", "cargo test")).step(r#"expect-response "p2""#).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, with_rules(&script.write(), tests_only()));
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "works", |log| *log.turn() == TurnState::Working);

    // The request comes while no core runs, so no checkpoint has it.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {
        first.open();
        reaches(&asked);
    });
    client.reconnect_replay();
    assert_eq!(outcome_sent(&answered(&record, 1)[0], "p1"), allowed());
    let log = client.transcript_until(id, "has the answer", |log| outcomes(log).iter().any(|outcome| is_ruled(outcome, 1)));
    assert_eq!(notices(&log), Vec::<String>::new(), "nothing changed");

    // Killed right after the pause, with the session attached.
    client.pause_rules(id, true).unwrap();
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    client.transcript_until(id, "is paused", is_paused(true));
    client.detach(id);
    assert!(listed(&mut client, id).is_some_and(|info| !info.attached), "let go before the kill");
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    second.open();
    client.attach_agent(id).unwrap();
    let log = client.transcript_until(id, "waits on the second request", blocked);
    assert_eq!(log.rules().map(|state| state.paused), Some(true));
    assert_eq!(outcomes(&log)[1], None);
    client.pause_rules(id, false).unwrap();
    let log = client.transcript_until(id, "decides again", is_paused(false));
    assert_eq!(outcomes(&log)[1], None, "resuming answers nothing that waits");
    client.answer(id, permissions(&log)[1].0, Some("allow-once")).unwrap();
    client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
}

// OpenSpec change `agents-rules-joined-commands`, task 4.2: the worktrees of a
// session's repository, which its rules go by.

/// A Git repository as Git writes one, with no `git` needed, in a directory
/// whose path has no link in it. It isn't the core's: a command in that one is
/// always a person's.
struct Repository {
    root: PathBuf,
    _dir: TempDir,
}

impl Repository {
    fn new(tag: &str) -> Self {
        let dir = TempDir::new(tag);
        let root = dir.path.canonicalize().unwrap();
        let plain = root.to_str().unwrap().strip_prefix(r"\\?\").map(PathBuf::from);
        let repository = Self { root: plain.unwrap_or(root), _dir: dir };
        fs::create_dir_all(repository.project().join(".git/worktrees")).unwrap();
        fs::write(repository.project().join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        repository
    }

    fn project(&self) -> PathBuf {
        self.root.join("project")
    }

    /// Where `git worktree add` writes of the worktree `name`.
    fn entry(&self, name: &str) -> PathBuf {
        self.project().join(".git").join("worktrees").join(name)
    }

    fn add(&self, name: &str) -> PathBuf {
        let (entry, top) = (self.entry(name), self.root.join(name));
        for dir in [&entry, &top] {
            fs::create_dir(dir).unwrap();
        }
        fs::write(entry.join("commondir"), "../..\n").unwrap();
        fs::write(entry.join("gitdir"), format!("{}\n", top.join(".git").display())).unwrap();
        fs::write(top.join(".git"), format!("gitdir: {}\n", entry.display())).unwrap();
        top
    }
}

fn make_only() -> RulesForm {
    rules(&[(RuleDecision::Allow, r#"runs("make")"#)])
}

/// A detached start of `script` in `cwd` with `rules`.
fn with_rules_in(cwd: &Path, script: &Path, rules: RulesForm) -> client::SpawnAgent {
    client::SpawnAgent { cwd: Some(cwd.display().to_string()), ..with_rules(script, rules) }
}

/// A `send` step of request `id`, for running `make` in `dir`: after a `cd`
/// there, and on Windows, where no shell is known that reads such a path, by
/// the directory beside the command.
fn asks_to_make_in(id: &str, dir: &Path) -> String {
    let dir = dir.display();
    if cfg!(windows) {
        let message = json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
            "sessionId": "s1",
            "toolCall": {"toolCallId": format!("call-{id}"), "title": "make", "kind": "execute", "rawInput": {"command": "make", "cwd": dir.to_string()}},
            "options": [{"optionId": "allow-once", "name": "Allow", "kind": "allow_once"}, {"optionId": "reject-once", "name": "Reject", "kind": "reject_once"}],
        }});
        return format!("send {message}");
    }
    asks(id, &format!("cd {dir} && make"))
}

/// A step of a tool call that ends at once.
fn ends_a_call(call: &str) -> String {
    update(json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "t", "kind": "edit", "status": "completed"}))
}

/// How many worktrees the rules of session `id` went by, by every core so far.
fn known_worktrees(dir: &TempDir, id: SessionId) -> Vec<String> {
    let start = format!("session {id}: permission rules go by ");
    let of = |message: String| Some(message.strip_prefix(&start)?.split(' ').next()?.to_owned());
    core_messages(dir).into_iter().filter_map(of).collect()
}

fn knows(dir: &TempDir, id: SessionId, counts: &[&str]) {
    let known = eventually(TIMEOUT, || known_worktrees(dir, id) == counts);
    assert!(known, "{counts:?} of session {id}; the log:\n{}", core_messages(dir).join("\n"));
}

/// Specs "A worktree that the agent made" and "After a restart of the core",
/// with no client attached from the turn's start.
#[test]
fn a_worktree_that_a_tool_call_made_counts_from_then_on() {
    let token = "token-rules-worktree";
    let (mut dir, mut client) = agent_core("rules-worktree", &[]);
    let repository = Repository::new("repository");
    let (mut script, record) = started(&dir.path, "worktree");
    script.step("expect session/prompt");
    let made = script.gate();
    script.step(ends_a_call("c1"));
    let read = script.gate();
    script.step(asks_to_make_in("p1", &repository.root.join("fix"))).step(r#"expect-response "p1""#);
    let adopted = script.gate();
    script.step(asks_to_make_in("p2", &repository.root.join("fix"))).step(r#"expect-response "p2""#);
    // One that isn't a worktree: a person is asked.
    script.step(asks_to_make_in("p3", &repository.root.join("other"))).step(r#"expect-response "p3""#).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, with_rules_in(&repository.project(), &script.write(), make_only()));
    knows(&dir, id, &["1"]);
    client.prompt(id, "go").unwrap();
    client.detach(id);
    repository.add("fix");
    made.open();
    knows(&dir, id, &["1", "2"]);
    read.open();
    assert_eq!(outcome_sent(&answered(&record, 1)[0], "p1"), allowed());

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    knows(&dir, id, &["1", "2", "2"]);
    adopted.open();
    assert_eq!(outcome_sent(&answered(&record, 2)[1], "p2"), allowed());
    client.attach_agent(id).unwrap();
    let log = client.transcript_until(id, "waits on the third request", blocked);
    assert!(outcomes(&log)[2].is_none());
    client.answer(id, permissions(&log)[2].0, Some("reject-once")).unwrap();
    client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
}

/// A session with no `allow` rule has none read, as it starts and after a tool
/// call, until its first one comes.
#[test]
fn a_session_with_no_allow_rule_has_no_worktrees_read() {
    let (mut dir, mut client) = agent_core("rules-worktree-none", &[]);
    let repository = Repository::new("repository");
    repository.add("fix");
    let of = |dir: &TempDir, name: &str| {
        let (mut script, _) = started(&dir.path, name);
        script.step("expect session/prompt").step(ends_a_call("c1")).step(stop("end_turn"));
        script.write()
    };
    let deny = rules(&[(RuleDecision::Deny, r#"mentions("rm")"#)]);
    let (first, second) = (of(&dir, "without"), of(&dir, "with"));
    let (without, _) = spawned(&mut client, &mut dir, with_rules_in(&repository.project(), &first, deny));
    client.prompt(without, "go").unwrap();
    client.transcript_until(without, "has the turn's end", turn_is(end(StopReason::EndTurn)));
    let (with, _) = spawned(&mut client, &mut dir, with_rules_in(&repository.project(), &second, make_only()));
    knows(&dir, with, &["2"]);
    assert_eq!(known_worktrees(&dir, without), [""; 0]);
    client.rules(Some(without), make_only()).unwrap();
    knows(&dir, without, &["2"]);
}

/// Spec "A file that isn't one": a pipe that nobody writes to, where Git has a
/// file, ends its read, since the next one runs.
#[cfg(unix)]
#[test]
fn a_pipe_in_the_repository_holds_no_read() {
    let (mut dir, mut client) = agent_core("rules-worktree-pipe", &[]);
    let repository = Repository::new("repository");
    let fix = repository.add("fix");
    let common = repository.entry("fix").join("commondir");
    fs::remove_file(&common).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(&common).status().unwrap().success());
    let (mut script, record) = started(&dir.path, "pipe");
    script.step("expect session/prompt").step(asks("p1", "make")).step(r#"expect-response "p1""#);
    let written = script.gate();
    script.step(ends_a_call("c1"));
    let read = script.gate();
    script.step(asks_to_make_in("p2", &repository.project())).step(r#"expect-response "p2""#).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, with_rules_in(&fix, &script.write(), make_only()));
    client.prompt(id, "go").unwrap();
    assert_eq!(outcome_sent(&answered(&record, 1)[0], "p1"), allowed());
    fs::remove_file(&common).unwrap();
    fs::write(&common, "../..\n").unwrap();
    written.open();
    knows(&dir, id, &["2"]);
    read.open();
    assert_eq!(outcome_sent(&answered(&record, 2)[1], "p2"), allowed());
    client.transcript_until(id, "has the turn's end", turn_is(end(StopReason::EndTurn)));
}

/// Kills the client's core, makes the rules in session `id`'s meta ones that
/// can't be read, saying nothing of a pause, and starts another core.
fn restarted_with_odd_rules(dir: &mut TempDir, client: &mut TestClient, token: &str, id: SessionId) -> TestClient {
    kill(client.core_pid());
    assert!(client.closes());
    let meta_of = |adopted: &Adopted| adopted.welcome().sessions.iter().find(|held| held.session == id).expect("the session").meta.clone();
    let mut core = TestCore::connect_to(dir);
    let mut meta = meta_of(&core.hello(7));
    assert!(meta["rules"]["rules"]["lists"].is_array(), "{meta}");
    meta["rules"] = json!({"rules": 7});
    core.send(ToHolder::SetMeta(SetMeta { session: id, meta: meta.clone() }));
    drop(core);
    // The holder has it once it says so to another core.
    let mut instance = 7;
    until("the holder keeps the meta", TIMEOUT, || {
        instance += 1;
        (meta_of(&TestCore::connect_to(dir).hello(instance)) == meta).then_some(())
    });
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    client.reconnect_replay();
    client
}

/// Decision 8: only a person ends a pause. It outlasts rules that were lost,
/// those that take their place, and an upgrade.
#[test]
fn a_pause_outlasts_lost_rules_and_an_upgrade() {
    let token = "token-rules-paused";
    let (mut dir, mut client) = agent_core("rules-paused", &[]);
    let (mut script, record) = started(&dir.path, "paused");
    script.step("expect session/prompt");
    let gate = script.gate();
    script.step(asks("p1", "cargo test")).step(r#"expect-response "p1""#).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, with_rules(&script.write(), tests_only()));
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "works", |log| *log.turn() == TurnState::Working);
    client.pause_rules(id, true).unwrap();
    // The log has the pause from here on: a detach stores it.
    client.detach(id);
    client.attach_agent(id).unwrap();

    let mut client = restarted_with_odd_rules(&mut dir, &mut client, token, id);
    let lost = |log: &Transcript| log.rules().is_some_and(|state| state.paused && state.broken.len() == 2);
    client.transcript_until(id, "is paused with its rules lost", lost);
    // Said to the next core too.
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    client.transcript_until(id, "is still paused", lost);
    client.rules(Some(id), tests_only()).unwrap();
    let whole = |log: &Transcript| log.rules().is_some_and(|state| state.paused && state.allow == 1 && state.broken.is_empty());
    client.transcript_until(id, "has rules again, paused", whole);

    let old = client.core_pid();
    client.step_down();
    assert!(client.closes() && gone(old));
    start_core(&dir.path, &[]).unwrap();
    let mut client = TestClient::hello(&dir.path, token);
    dir.track(client.core_pid());
    client.reconnect_replay();
    client.transcript_until(id, "is paused after the upgrade", whole);
    gate.open();
    let log = client.transcript_until(id, "waits on the request", blocked);
    client.pause_rules(id, false).unwrap();
    client.answer(id, permissions(&log)[0].0, Some("allow-once")).unwrap();
    answered(&record, 1);
}

/// Decision 8: a meta whose rules can't be read allows nothing, and the
/// session says so.
#[test]
fn rules_that_cant_be_read_back_allow_nothing() {
    let token = "token-rules-unread";
    let (mut dir, mut client) = agent_core("rules-unread", &[]);
    let (mut script, record) = started(&dir.path, "unread");
    script.step("expect session/prompt");
    let gate = script.gate();
    script.step(asks("p1", "cargo test")).step(r#"expect-response "p1""#).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, with_rules(&script.write(), tests_only()));
    client.prompt(id, "go").unwrap();
    client.transcript_until(id, "works", |log| *log.turn() == TurnState::Working);

    let mut client = restarted_with_odd_rules(&mut dir, &mut client, token, id);
    gate.open();
    let log = client.transcript_until(id, "waits on the request", blocked);
    assert_eq!(log.rules().map(|state| state.broken.len()), Some(2));
    assert!(notices(&log).iter().any(|text| text.contains("couldn't be read after the terminal server restarted")), "{:?}", notices(&log));
    assert_eq!(log.rules().map(|state| state.paused), Some(false));
    // Sent again, they count for the next request.
    client.rules(Some(id), tests_only()).unwrap();
    let log = client.transcript_until(id, "has its rules", |log| log.rules().is_some_and(|state| state.broken.is_empty()));
    client.answer(id, permissions(&log)[0].0, Some("allow-once")).unwrap();
    answered(&record, 1);
}

/// Decision 8: a client may send more than a holder keeps. They decide while
/// this core runs, the next one says that they are lost, and the holder's
/// other sessions keep theirs.
#[test]
fn rules_past_what_a_holder_keeps_are_lost_with_the_core() {
    let token = "token-rules-long";
    let (mut dir, mut client) = agent_core("rules-long", &[]);
    let mut start = |client: &mut TestClient, name: &str, rules: RulesForm| {
        let script = started(&dir.path, name).0.write();
        let id = spawned(client, &mut dir, with_rules(&script, rules)).0;
        client.transcript_until(id, "is ready", ready);
        id
    };
    // In the rules alone, each of which can be used: 63 KiB in each list, so
    // that both together pass what a session keeps once their quotes are
    // escaped.
    let list = || {
        let when = format!("mentions(\"{}\")", "\\\"".repeat(1000));
        let rule = |number| RuleForm { decision: RuleDecision::Deny, name: None, number, when: when.clone() };
        RuleListForm::Ready { rules: (1..=30).map(rule).collect() }
    };
    let long = RulesForm { global: list(), profile: list(), ..tests_only() };
    let (long, short) = (start(&mut client, "long", long), start(&mut client, "short", tests_only()));
    let log = client.transcript(long);
    assert_eq!(log.rules(), Some(&RulesState { allow: 0, ask: 0, deny: 60, paused: false, broken: Vec::new() }), "they count in this core");

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    client.reconnect_replay();
    let log = client.transcript_until(long, "has lost its rules", |log| log.rules().is_some_and(|state| state.broken.len() == 2));
    assert_eq!(log.rules().map(|state| state.allow + state.deny), Some(0));
    assert_eq!(client.transcript(short).rules(), Some(&RulesState { allow: 1, ask: 0, deny: 1, paused: false, broken: Vec::new() }));
}

/// Decision 11: a session without a rule, whose request waits, says what a
/// first one could be and whether a filter would allow the request, which it
/// reads whole. Only its own client may ask, a burst is answered to its end,
/// and nothing of it answers the request.
#[test]
fn a_filter_is_tried_on_a_request_that_waits() {
    let token = "token-rules-try";
    let (mut dir, mut client) = agent_core("rules-try", &[]);
    let (mut script, record) = started(&dir.path, "try");
    // Far more than the log keeps of it.
    let long = format!("cargo test {} rm", "x".repeat(20_000));
    script.step("expect session/prompt").step(asks("p1", &long)).step(r#"expect-response "p1""#).step(stop("end_turn"));
    let (id, _) = spawned(&mut client, &mut dir, with_rules(&script.write(), rules(&[])));
    client.prompt(id, "go").unwrap();
    let log = client.transcript_until(id, "waits on the request", blocked);
    let entry = permissions(&log)[0].0;
    let tried = |client: &mut TestClient, when: Option<&str>| {
        let req = client.start_rule_try(id, entry, when);
        client.tried_reply(id, req)
    };
    let waits = |would_allow| {
        let filter = r#"runs("cargo test") and (.command | contains("--") or contains("/") or contains("\\") or contains(".toml") | not)"#;
        let allows = client::RuleAllows::ShortArguments { words: "cargo test".into() };
        Ok(client::RuleTried::Waits { suggestions: vec![client::RuleSuggestion { allows, filter: filter.into() }], would_allow, command: None })
    };
    assert_eq!(tried(&mut client, None), waits(None));
    assert_eq!(tried(&mut client, Some(r#"mentions("rm") and .host == "local""#)), waits(Some(true)));
    assert_eq!(tried(&mut client, Some(r#"runs("make")"#)), waits(Some(false)));
    let refused = tried(&mut client, Some("range(1e12)"));
    assert!(matches!(&refused, Ok(client::RuleTried::Refused { why }) if why.contains("range")), "{refused:?}");

    let mut other = TestClient::hello(&dir.path, "token-rules-try-other");
    assert_eq!(tried(&mut other, Some("true")).unwrap_err().message, format!("session {id} isn't attached to this client"));

    // Each is answered: with a try, or that a newer one took its place.
    let burst: Vec<RequestId> = (0..200).map(|n| client.start_rule_try(id, entry, Some(if n == 199 { "true" } else { "false" }))).collect();
    let answers: Vec<_> = burst.into_iter().map(|req| client.tried_reply(id, req)).collect();
    assert_eq!(answers.last(), Some(&waits(Some(true))));
    for answer in &answers[..199] {
        match answer {
            Ok(tried) => assert_eq!(Ok(tried.clone()), waits(Some(false))),
            Err(error) => assert_eq!(error.message, "a newer AGENT_RULE_TRY took its place"),
        }
    }

    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    client.transcript_until(id, "still waits", blocked);
    assert_eq!(tried(&mut client, Some("true")), Ok(client::RuleTried::Lost));
    client.answer(id, entry,Some("reject-once")).unwrap();
    assert_eq!(outcome_sent(&answered(&record, 1)[0], "p1"), denied());
    assert_eq!(tried(&mut client, Some("true")), Ok(client::RuleTried::Gone));

    let (terminal, pid) = client.spawn(programs::echoer());
    dir.track(parent(pid).unwrap());
    let req = client.start_rule_try(terminal, 1, None);
    assert_eq!(client.tried_reply(terminal, req).unwrap_err().message, format!("session {terminal} isn't an agent session"));
}

/// Spec "A fork while paused": a fork's session has the rules it is started
/// with, and its source's pause.
#[test]
fn a_fork_of_a_paused_session_is_paused() {
    let (mut dir, mut client) = agent_core("rules-fork", &[]);
    let forks = r#"{"loadSession":true,"sessionCapabilities":{"fork":{},"close":{}}}"#;
    let (mut script, _) = initialized(&dir.path, "fork", forks);
    script.step("expect session/new").step(r#"respond {"sessionId":"s1"}"#);
    for fork in ["f1", "f2"] {
        script
            .step("expect session/fork")
            .step(format!(r#"respond {{"sessionId":"{fork}"}}"#))
            .step("expect session/close")
            .step("respond {}")
            .step("expect session/load")
            .step("respond {}");
    }
    script.step("expect session/prompt").step(asks_in("f1", "p1", "cargo test")).step(r#"expect-response "p1""#).step(stop("end_turn"));
    let script = script.write();
    let (source, _) = spawned(&mut client, &mut dir, with_rules(&script, tests_only()));
    client.transcript_until(source, "is ready", ready);
    client.pause_rules(source, true).unwrap();
    let mut forked = |client: &mut TestClient| {
        let fork = client.fork(source, None).unwrap();
        let (id, _) = spawned(client, &mut dir, client::SpawnAgent { conversation: Some(fork), ..with_rules(&script, tests_only()) });
        client.transcript_until(id, "is ready in the fork", ready);
        id
    };
    let paused = forked(&mut client);
    client.transcript_until(paused, "is paused as its source", is_paused(true));
    client.pause_rules(source, false).unwrap();
    let running = forked(&mut client);
    client.transcript_until(running, "decides as its source", is_paused(false));

    client.prompt(paused, "go").unwrap();
    let log = client.transcript_until(paused, "waits on the request", blocked);
    let (entry, Entry::Permission { asks: Some(asked), .. }) = &permissions(&log)[0] else {
        panic!("{log:?}");
    };
    assert_eq!(asked.by_hand, None::<ByHand>, "a rule could have allowed it");
    client.answer(paused, *entry, Some("allow-once")).unwrap();
    client.transcript_until(paused, "has the turn's end", turn_is(end(StopReason::EndTurn)));
}

/// The same when the core is killed between the fork and its start: the
/// client says that the source was paused.
#[test]
fn a_fork_continued_after_a_killed_core_is_paused() {
    let token = "token-rules-fork-killed";
    let (mut dir, mut client) = agent_core("rules-fork-killed", &[]);
    let forks = r#"{"loadSession":true,"sessionCapabilities":{"fork":{},"close":{}}}"#;
    let (mut script, _) = initialized(&dir.path, "fork", forks);
    script
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step("expect session/fork")
        .step(r#"respond {"sessionId":"f1"}"#)
        .step("expect session/close")
        .step("respond {}")
        .step("expect session/load")
        .step("respond {}");
    let script = script.write();
    let (source, _) = spawned(&mut client, &mut dir, with_rules(&script, tests_only()));
    client.transcript_until(source, "is ready", ready);
    client.pause_rules(source, true).unwrap();
    let fork = client.fork(source, None).unwrap();
    let mut client = kill_and_restart_core(&mut dir, &mut client, token, || {});
    client.reconnect_replay();
    let start = client::SpawnAgent { conversation: Some(fork), rules_paused: true, ..with_rules(&script, tests_only()) };
    let (forked, _) = spawned(&mut client, &mut dir, start);
    client.transcript_until(forked, "is paused as its source", is_paused(true));
}
