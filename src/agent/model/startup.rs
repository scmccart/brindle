//! An agent zone's start: the steps it shows while connecting and starting,
//! and the times logged at its end (OpenSpec change `agents-fast-start`,
//! decisions 8 and 11).
//!
//! Whole pure module: it is given the times (`Instant`s from the entity's
//! executor) and reads no clock, so every rule here is a unit test.

use std::time::{Duration, Instant};

use brindle_remote_protocol::client::{StartingOption, StartingValue};

use crate::agent::transcript::{AgentState, StartStage};

use super::ChatModel;
use super::phase::{AgentPhase, Session, SessionLife};
use super::SessionHandle;

/// One step of a start, in the order they happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Connecting to the terminal server, and the session being handed over.
    Connecting,
    /// The server starting the agent's program.
    Launching,
    /// Opening a new conversation.
    Opening,
    /// Continuing a conversation (a resume or a load).
    Continuing,
    /// Setting the starting options, or the conversation's back.
    Applying,
}

impl Step {
    /// The dump's word for it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Connecting => "connecting",
            Self::Launching => "launching",
            Self::Opening => "opening",
            Self::Continuing => "continuing",
            Self::Applying => "applying",
        }
    }
}

/// Whether a step is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    Done,
    Running,
}

impl StepState {
    pub fn word(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Running => "running",
        }
    }
}

/// A step as the startup block draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepRow {
    pub step: Step,
    pub state: StepState,
    /// Past tense once done, present while running.
    pub label: String,
    /// The running step's whole seconds so far, from 1 s.
    pub elapsed: Option<u64>,
}

/// A time the start reached, stamped once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// The prompt input could take a keystroke.
    Typable,
    /// The session's thread handed over the running session.
    Running,
    Launching,
    Opening,
    Continuing,
    Applying,
}

/// A start's times, as `Duration`s since the zone opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    opened: Instant,
    profile: String,
    /// The remote endpoint's name, `None` for this machine.
    endpoint: Option<String>,
    typable: Option<Duration>,
    running: Option<Duration>,
    launching: Option<Duration>,
    opening: Option<Duration>,
    continuing: Option<Duration>,
    applying: Option<Duration>,
    ready: Option<Duration>,
    /// Ready, or ended before it: no rows, one log line.
    over: bool,
    logged: bool,
    /// A clear's new conversation (OpenSpec change `agents-clear-rename`,
    /// decision 8), not a zone's start: no connecting step, the agent's
    /// program started only when the clear restarts it, and over only
    /// once the agent was seen starting.
    clearing: bool,
}

impl Start {
    /// A start that began at `opened` for `profile`'s agent, on `endpoint`
    /// when it isn't this machine.
    pub fn new(opened: Instant, profile: impl Into<String>, endpoint: Option<String>) -> Self {
        Self {
            opened,
            profile: profile.into(),
            endpoint,
            typable: None,
            running: None,
            launching: None,
            opening: None,
            continuing: None,
            applying: None,
            ready: None,
            over: false,
            logged: false,
            clearing: false,
        }
    }

    /// A clear's new conversation, asked for at `opened`, of `profile`'s
    /// agent: its steps begin with the agent's own start.
    pub fn clearing(opened: Instant, profile: impl Into<String>) -> Self {
        Self { clearing: true, ..Self::new(opened, profile, None) }
    }

    pub fn opened(&self) -> Instant {
        self.opened
    }

    /// The agent was seen starting at `now` in `stage`: a zone's start
    /// reaches launching with any stage, a clear's only with launching
    /// itself (its restart).
    fn starting(&mut self, stage: &StartStage, now: Instant) {
        if !self.clearing || *stage == StartStage::Launching {
            self.stamp(Mark::Launching, now);
        }
        match stage {
            StartStage::Launching => {}
            StartStage::Opening => self.stamp(Mark::Opening, now),
            StartStage::Continuing => self.stamp(Mark::Continuing, now),
            StartStage::Applying => self.stamp(Mark::Applying, now),
        }
    }

    /// Whether the agent's ready ends the start: a clear's only once the
    /// agent was seen starting, since it is ready when the clear is sent.
    fn ends_at_ready(&self) -> bool {
        !self.clearing || self.launching.or(self.opening).or(self.applying).is_some()
    }

    /// Stamps `mark` at `now`; the first stamp stays, and none comes after
    /// the start is over.
    pub fn stamp(&mut self, mark: Mark, now: Instant) {
        if self.over {
            return;
        }
        let since = now.saturating_duration_since(self.opened);
        let slot = match mark {
            Mark::Typable => &mut self.typable,
            Mark::Running => &mut self.running,
            Mark::Launching => &mut self.launching,
            Mark::Opening => &mut self.opening,
            Mark::Continuing => &mut self.continuing,
            Mark::Applying => &mut self.applying,
        };
        slot.get_or_insert(since);
    }

    /// The agent is ready (`ready`) or the start ended without it, at `now`.
    pub fn finish(&mut self, ready: bool, now: Instant) {
        if self.over {
            return;
        }
        if ready {
            self.ready = Some(now.saturating_duration_since(self.opened));
        }
        self.over = true;
    }

    /// The line to log, once, when the start is over (decision 11): the
    /// times in milliseconds since the zone opened, `-` for a stage the start
    /// never reached, and `ready=never` when it ended first.
    pub fn log_line(&mut self, zone: u64) -> Option<String> {
        if !self.over || self.logged {
            return None;
        }
        self.logged = true;
        let ms = |time: Option<Duration>| time.map_or_else(|| "-".to_string(), |time| time.as_millis().to_string());
        Some(format!(
            "agent {} zone={zone} typable={} running={} launching={} opening={} continuing={} applying={} ready={}",
            if self.clearing { "clear" } else { "start" },
            ms(self.typable),
            ms(self.running),
            ms(self.launching),
            ms(self.opening),
            ms(self.continuing),
            ms(self.applying),
            self.ready.map_or_else(|| "never".to_string(), |time| time.as_millis().to_string()),
        ))
    }
}

/// The steps reached so far, each with when it began, in order.
fn reached(start: &Start) -> Vec<(Step, Duration)> {
    // A clear's session is connected already.
    let mut steps = if start.clearing { Vec::new() } else { vec![(Step::Connecting, Duration::ZERO)] };
    // The agent starts once the session is handed over, or its first
    // state arrives, whichever the zone saw first; a clear's only when it
    // restarts the agent.
    let launching = match (start.running, start.launching) {
        _ if start.clearing => start.launching,
        (Some(running), Some(launching)) => Some(running.min(launching)),
        (one, other) => one.or(other),
    };
    let mut push = |step, at: Option<Duration>| {
        if let Some(at) = at {
            steps.push((step, at));
        }
    };
    push(Step::Launching, launching);
    push(Step::Opening, start.opening);
    push(Step::Continuing, start.continuing);
    push(Step::Applying, start.applying);
    steps
}

/// The label of `step`, past tense when `done` (decision 8).
fn label(start: &Start, step: Step, done: bool) -> String {
    let pick = |running: &str, finished: &str| if done { finished } else { running }.to_string();
    match step {
        Step::Connecting => {
            let place = start.endpoint.as_deref().unwrap_or("the terminal server");
            format!("{} {place}", if done { "Connected to" } else { "Connecting to" })
        }
        Step::Launching => format!("{} {}", if done { "Started" } else { "Starting" }, start.profile),
        Step::Opening => pick("Opening a new conversation", "Opened a new conversation"),
        Step::Continuing => pick("Continuing the conversation", "Continued the conversation"),
        Step::Applying => {
            // After Opening the starting options; after Continuing the
            // conversation's own, set back.
            if start.clearing {
                pick("Setting the conversation's options again", "Set the conversation's options again")
            } else if start.continuing.is_some() {
                pick("Setting the conversation's options back", "Set the conversation's options back")
            } else {
                pick("Setting the starting options", "Set the starting options")
            }
        }
    }
}

/// The rows the startup block draws at `now`: each step once reached, the
/// last one running with its seconds from 1 s, the earlier ones done. None
/// once the start is over.
pub fn rows(start: &Start, now: Instant) -> Vec<StepRow> {
    let steps = reached(start);
    let Some(last) = steps.len().checked_sub(1).filter(|_| !start.over) else { return Vec::new() };
    let since = now.saturating_duration_since(start.opened);
    steps
        .iter()
        .enumerate()
        .map(|(index, (step, began))| {
            let running = index == last;
            let elapsed = running.then(|| since.saturating_sub(*began).as_secs()).filter(|seconds| *seconds >= 1);
            StepRow {
                step: *step,
                state: if running { StepState::Running } else { StepState::Done },
                label: label(start, *step, !running),
                elapsed,
            }
        })
        .collect()
}

/// A starting option the profile asked for, shown under the input until
/// the agent's own options arrive (decision 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingOption {
    /// The option as the profile names it.
    pub key: String,
    /// The value as the profile writes it.
    pub value: String,
}

impl PendingOption {
    /// The pending option for one of the profile's starting values.
    pub fn of(option: &StartingOption) -> Self {
        let value = match &option.value {
            StartingValue::Text { text } => text.clone(),
            StartingValue::Flag { on: true } => "on".to_string(),
            StartingValue::Flag { on: false } => "off".to_string(),
        };
        Self { key: option.option.clone(), value }
    }
}

impl ChatModel {
    /// A spawned zone's start began at `opened`, on `endpoint` when it is
    /// remote, asking for `options` (decisions 9 and 11). An attached or
    /// restored zone never calls it, so it has no steps, no pending options
    /// and logs nothing.
    pub fn begin_start(&mut self, opened: Instant, endpoint: Option<String>, options: &[StartingOption]) {
        self.start = Some(Start::new(opened, self.profile.clone(), endpoint));
        self.starting_options = options.iter().map(PendingOption::of).collect();
    }

    /// A clear went out at `now` (OpenSpec change `agents-clear-rename`):
    /// the startup block shows the new conversation's steps once the agent
    /// starts it, and logs their times when it is ready.
    pub fn begin_clear(&mut self, now: Instant) {
        self.start = Some(Start::clearing(now, self.profile.clone()));
    }

    /// The clear was refused or never sent: no steps to show for it.
    pub(super) fn drop_clear_start(&mut self) {
        if self.start.as_ref().is_some_and(|start| start.clearing) {
            self.start = None;
        }
    }

    /// A new conversation in the zone's place (a stopped zone's New
    /// conversation) asked for `options`: shown pending until the agent's
    /// own options arrive, as a spawned zone's are (OpenSpec change
    /// `agents-option-memory`).
    pub fn show_pending_options(&mut self, options: &[StartingOption]) {
        self.starting_options = options.iter().map(PendingOption::of).collect();
    }

    /// A continued conversation's zone has no starting values to wait for:
    /// its options are the conversation's own.
    pub fn drop_pending_options(&mut self) {
        self.starting_options.clear();
    }

    /// The prompt input could take a keystroke at `now`.
    pub fn mark_typable(&mut self, now: Instant) {
        if let Some(start) = &mut self.start {
            start.stamp(Mark::Typable, now);
        }
    }

    /// Stamps what the model now shows, at `now` (call after each change):
    /// the session running, the stage the agent is in, the start's end.
    /// The line to log, once, when the start is over (`zone` its number).
    pub fn progress(&mut self, now: Instant, zone: u64) -> Option<String> {
        let start = self.start.as_mut()?;
        if self.session.handle() == SessionHandle::Running && !start.clearing {
            start.stamp(Mark::Running, now);
        }
        match self.session.phase() {
            AgentPhase::Connecting => {}
            AgentPhase::Live(AgentState::Starting { stage }) => start.starting(stage, now),
            AgentPhase::Live(AgentState::Ready { .. }) => {
                if start.ends_at_ready() {
                    start.finish(true, now);
                }
            }
            // The agent waits for the user, who the block doesn't hurry.
            AgentPhase::Live(AgentState::Choosing { .. } | AgentState::LoggingIn { .. } | AgentState::LoginRequired { .. }) => {}
            AgentPhase::NotStarted(_)
            | AgentPhase::Lost { .. }
            | AgentPhase::Broken { .. }
            | AgentPhase::Live(AgentState::Failed { .. } | AgentState::Exited { .. } | AgentState::Lost { .. }) => {
                start.finish(false, now);
            }
        }
        if self.session.life() == SessionLife::Ended {
            start.finish(false, now);
        }
        start.log_line(zone)
    }

    /// The steps the startup block draws at `now`: only while the zone is
    /// connecting or its agent is starting.
    pub fn startup_rows(&self, now: Instant) -> Vec<StepRow> {
        startup_rows(self.start.as_ref(), &self.session, now)
    }

    /// The steps for the dump: as [`Self::startup_rows`], with no seconds.
    pub(super) fn startup_steps(&self) -> Vec<StepRow> {
        self.list_context().startup()
    }

    /// The profile's starting options, until the agent's own arrive.
    pub fn pending_options(&self) -> &[PendingOption] {
        &self.starting_options
    }
}

/// [`ChatModel::startup_rows`] of `start` while the session is `session`.
pub(super) fn startup_rows(start: Option<&Start>, session: &Session, now: Instant) -> Vec<StepRow> {
    match (start, session.phase(), session.life()) {
        (Some(start), AgentPhase::Connecting | AgentPhase::Live(AgentState::Starting { .. }), SessionLife::Open) => {
            rows(start, now)
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: &Start, ms: u64) -> Instant {
        start.opened + Duration::from_millis(ms)
    }

    fn started() -> Start {
        Start::new(Instant::now(), "Claude", None)
    }

    fn words(rows: &[StepRow]) -> Vec<(&'static str, &'static str, String)> {
        rows.iter().map(|row| (row.step.word(), row.state.word(), row.label.clone())).collect()
    }

    #[test]
    fn steps_show_only_once_reached() {
        let mut start = started();
        let now = at(&start, 0);
        assert_eq!(words(&rows(&start, now)), [("connecting", "running", "Connecting to the terminal server".into())]);
        start.stamp(Mark::Running, at(&start, 40));
        assert_eq!(
            words(&rows(&start, now)),
            [
                ("connecting", "done", "Connected to the terminal server".into()),
                ("launching", "running", "Starting Claude".into()),
            ]
        );
        // No pending rows ahead of time: opening isn't there until reached.
        start.stamp(Mark::Opening, at(&start, 900));
        let shown = words(&rows(&start, now));
        assert_eq!(shown.len(), 3);
        assert_eq!(shown[1], ("launching", "done", "Started Claude".into()));
        assert_eq!(shown[2], ("opening", "running", "Opening a new conversation".into()));
    }

    #[test]
    fn a_stage_seen_before_the_session_runs_also_reaches_launching() {
        let mut start = started();
        start.stamp(Mark::Launching, at(&start, 10));
        let steps: Vec<_> = rows(&start, at(&start, 20)).iter().map(|row| row.step).collect();
        assert_eq!(steps, [Step::Connecting, Step::Launching]);
    }

    #[test]
    fn the_applying_label_follows_what_came_before() {
        let mut start = started();
        start.stamp(Mark::Opening, at(&start, 10));
        start.stamp(Mark::Applying, at(&start, 20));
        assert_eq!(rows(&start, at(&start, 30)).last().unwrap().label, "Setting the starting options");

        let mut start = started();
        start.stamp(Mark::Continuing, at(&start, 10));
        start.stamp(Mark::Applying, at(&start, 20));
        let last = rows(&start, at(&start, 30)).pop().unwrap();
        assert_eq!((last.step, last.label.as_str()), (Step::Applying, "Setting the conversation's options back"));
        start.stamp(Mark::Running, at(&start, 5));
        let shown = rows(&start, at(&start, 30));
        assert_eq!(shown[shown.len() - 2].label, "Continued the conversation");
    }

    #[test]
    fn the_running_steps_seconds_are_whole_and_start_at_one() {
        let mut start = started();
        start.stamp(Mark::Running, at(&start, 100));
        let elapsed = |ms| rows(&start, at(&start, ms)).last().unwrap().elapsed;
        assert_eq!(elapsed(900), None, "under a second since the step began");
        assert_eq!(elapsed(1_099), None);
        assert_eq!(elapsed(1_100), Some(1));
        assert_eq!(elapsed(2_599), Some(2), "whole seconds, not rounded");
        // Done steps show none.
        assert_eq!(rows(&start, at(&start, 5_000))[0].elapsed, None);
        // The next step counts from its own start.
        start.stamp(Mark::Opening, at(&start, 4_000));
        let last = rows(&start, at(&start, 5_500)).pop().unwrap();
        assert_eq!((last.step, last.elapsed), (Step::Opening, Some(1)));
    }

    #[test]
    fn a_remote_endpoint_is_named() {
        let mut start = Start::new(Instant::now(), "Claude", Some("A8".into()));
        assert_eq!(rows(&start, start.opened())[0].label, "Connecting to A8");
        start.stamp(Mark::Running, at(&start, 5));
        assert_eq!(rows(&start, start.opened())[0].label, "Connected to A8");
    }

    #[test]
    fn there_are_no_rows_when_ready_or_failed() {
        let mut ready = started();
        ready.stamp(Mark::Running, at(&ready, 5));
        ready.finish(true, at(&ready, 800));
        assert!(rows(&ready, at(&ready, 900)).is_empty());
        let mut failed = started();
        failed.finish(false, at(&failed, 800));
        assert!(rows(&failed, at(&failed, 900)).is_empty());
        // Nothing is stamped after the end.
        failed.stamp(Mark::Running, at(&failed, 1_000));
        assert_eq!(failed.running, None);
    }

    #[test]
    fn the_log_line_has_missing_stages_as_dashes_and_ready_never() {
        let mut start = started();
        start.stamp(Mark::Typable, at(&start, 32));
        start.stamp(Mark::Running, at(&start, 41));
        start.stamp(Mark::Launching, at(&start, 45));
        start.stamp(Mark::Opening, at(&start, 1_200));
        start.stamp(Mark::Applying, at(&start, 1_250));
        assert_eq!(start.log_line(3), None, "not over yet");
        start.finish(true, at(&start, 1_310));
        assert_eq!(
            start.log_line(3).as_deref(),
            Some("agent start zone=3 typable=32 running=41 launching=45 opening=1200 continuing=- applying=1250 ready=1310")
        );
        assert_eq!(start.log_line(3), None, "once");

        let mut never = started();
        never.stamp(Mark::Typable, at(&never, 20));
        never.finish(false, at(&never, 500));
        assert_eq!(
            never.log_line(1).as_deref(),
            Some("agent start zone=1 typable=20 running=- launching=- opening=- continuing=- applying=- ready=never")
        );
    }

    // The model's side: stamps from what the zone shows, the dump's lines,
    // and the pending options.

    use super::super::harness::*;
    use crate::agent::transcript::Event;
    use brindle_remote_protocol::client::StartingValue;

    fn text(option: &str, value: &str) -> StartingOption {
        StartingOption { option: option.into(), value: StartingValue::Text { text: value.into() } }
    }

    fn instant(zone_start: Instant, ms: u64) -> Instant {
        zone_start + Duration::from_millis(ms)
    }

    #[test]
    fn the_model_stamps_the_stages_it_shows_and_logs_once_at_ready() {
        let t0 = Instant::now();
        let mut zone = Zone::starting(None);
        zone.model.begin_start(t0, None, &[]);
        zone.model.mark_typable(instant(t0, 30));
        assert_eq!(zone.model.progress(instant(t0, 30), 1), None);
        assert_eq!(zone.model.startup_rows(t0).len(), 1, "connecting");
        zone.model.session_running();
        zone.model.progress(instant(t0, 50), 1);
        zone.feed(&[agent_state(AgentState::starting_in(StartStage::Opening))]);
        zone.model.progress(instant(t0, 900), 1);
        let steps: Vec<_> = zone.model.startup_rows(instant(t0, 950)).iter().map(|row| row.step).collect();
        assert_eq!(steps, [Step::Connecting, Step::Launching, Step::Opening]);
        zone.feed(&[ready()]);
        let line = zone.model.progress(instant(t0, 1_200), 7).expect("ready ends the start");
        assert_eq!(
            line,
            "agent start zone=7 typable=30 running=50 launching=900 opening=900 continuing=- applying=- ready=1200"
        );
        assert_eq!(zone.model.progress(instant(t0, 1_300), 7), None, "once");
        assert!(zone.model.startup_rows(instant(t0, 1_300)).is_empty());
    }

    /// `agents-clear-rename` 5.4: a clear's steps begin with the agent's
    /// own start of the new conversation, after the clear's `OK`: nothing
    /// while the agent is still ready, opening then setting the options
    /// again, launching first when the clear restarts the agent; logged
    /// as a clear once ready. A refused clear shows nothing.
    #[test]
    fn a_clear_shows_the_new_conversations_steps() {
        let t0 = Instant::now();
        let mut zone = Zone::new(None);
        zone.feed(&[ready()]);
        zone.model.begin_clear(t0);
        assert_eq!(zone.model.progress(instant(t0, 10), 1), None, "ready before the clear isn't its end");
        assert!(zone.model.startup_rows(instant(t0, 10)).is_empty());
        zone.feed(&[agent_state(AgentState::starting_in(StartStage::Opening))]);
        zone.model.progress(instant(t0, 300), 1);
        assert_eq!(words(&zone.model.startup_rows(instant(t0, 350))), [("opening", "running", "Opening a new conversation".into())]);
        zone.feed(&[agent_state(AgentState::starting_in(StartStage::Applying))]);
        zone.model.progress(instant(t0, 400), 1);
        assert_eq!(
            words(&zone.model.startup_rows(instant(t0, 450))),
            [
                ("opening", "done", "Opened a new conversation".into()),
                ("applying", "running", "Setting the conversation's options again".into()),
            ]
        );
        zone.feed(&[ready()]);
        assert_eq!(
            zone.model.progress(instant(t0, 500), 1).as_deref(),
            Some("agent clear zone=1 typable=- running=- launching=- opening=300 continuing=- applying=400 ready=500")
        );
        assert!(zone.model.startup_rows(instant(t0, 550)).is_empty());

        // The restart: the agent's program starts first.
        let mut restart = Start::clearing(t0, "Fake");
        restart.starting(&StartStage::Launching, instant(t0, 100));
        restart.starting(&StartStage::Opening, instant(t0, 900));
        assert_eq!(
            words(&rows(&restart, instant(t0, 950))),
            [("launching", "done", "Started Fake".into()), ("opening", "running", "Opening a new conversation".into())]
        );

        // A refused clear leaves no start behind.
        let mut zone = Zone::new(None);
        zone.feed(&[ready()]);
        zone.model.begin_clear(t0);
        zone.model.drop_clear_start();
        zone.feed(&[agent_state(AgentState::starting_in(StartStage::Opening))]);
        assert_eq!(zone.model.progress(instant(t0, 10), 1), None);
        assert!(zone.model.startup_rows(instant(t0, 10)).is_empty());
    }

    #[test]
    fn an_attached_zone_has_no_start() {
        let mut zone = Zone::new(None);
        zone.feed(&[ready()]);
        assert_eq!(zone.model.progress(Instant::now(), 1), None);
        assert!(zone.model.startup_rows(Instant::now()).is_empty());
        assert!(zone.model.pending_options().is_empty());
    }

    #[test]
    fn a_start_that_ends_logs_ready_never() {
        let t0 = Instant::now();
        let mut zone = Zone::new(None);
        zone.model.begin_start(t0, None, &[]);
        zone.feed(&[agent_state(AgentState::Failed { message: "x".into() })]);
        let line = zone.model.progress(instant(t0, 400), 2).unwrap();
        assert!(line.ends_with("ready=never"), "{line}");
        assert!(zone.model.startup_rows(instant(t0, 500)).is_empty());
    }

    #[test]
    fn the_block_hides_while_the_agent_waits_for_the_user() {
        let t0 = Instant::now();
        let mut zone = Zone::new(None);
        zone.model.begin_start(t0, None, &[]);
        zone.feed(&[agent_state(AgentState::Choosing { message: None })]);
        zone.model.progress(instant(t0, 100), 1);
        assert!(zone.model.startup_rows(instant(t0, 200)).is_empty());
        zone.feed(&[agent_state(AgentState::starting_in(StartStage::Continuing))]);
        zone.model.progress(instant(t0, 300), 1);
        assert_eq!(zone.model.startup_rows(instant(t0, 300)).last().unwrap().step, Step::Continuing);
    }

    #[test]
    fn pending_options_come_from_the_profile_and_go_with_the_agents() {
        let mut zone = Zone::new(None);
        zone.model.begin_start(
            Instant::now(),
            None,
            &[text("model", "Sonnet"), StartingOption { option: "fast".into(), value: StartingValue::Flag { on: true } }],
        );
        let shown: Vec<_> = zone.model.pending_options().iter().map(|o| (o.key.as_str(), o.value.as_str())).collect();
        assert_eq!(shown, [("model", "Sonnet"), ("fast", "on")]);
        let dump = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- startup step=connecting state=running \"Connecting to the terminal server\"\n"), "{dump}");
        assert!(dump.contains("--- pending-option key=\"model\" value=\"Sonnet\"\n--- pending-option key=\"fast\" value=\"on\"\n"), "{dump}");
        assert!(dump.contains("--- prompt status=starting\n"), "{dump}");
        // The agent's own first options replace them.
        let fast = crate::agent::transcript::SessionOption {
            id: "fast".into(),
            name: "Fast".into(),
            description: None,
            category: crate::agent::transcript::OptionCategory::Other { name: "speed".into() },
            kind: crate::agent::transcript::OptionControl::Toggle { on: false },
            default: None,
            recommended: None,
        };
        zone.feed(&[Event::Options { options: vec![fast] }]);
        assert!(zone.model.pending_options().is_empty());
    }

    #[test]
    fn a_first_stamp_stays() {
        let mut start = started();
        start.stamp(Mark::Running, at(&start, 10));
        start.stamp(Mark::Running, at(&start, 99));
        start.finish(true, at(&start, 100));
        assert!(start.log_line(1).unwrap().contains("running=10 "));
    }
}
