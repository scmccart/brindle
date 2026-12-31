// A GUI program on Windows, so launching it opens no console window (see
// `console_output`). Test builds keep the console subsystem.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]
// railway R3, types R2: no `_ =>` on one of Brindle's own enums. Non-test
// code only; `docs/architecture/README.md` lists the exceptions.
#![cfg_attr(not(test), warn(clippy::wildcard_enum_match_arm))]

mod actions;
mod agent;
mod close_confirm;
mod config;
mod config_edit;
mod cursor;
mod desktop;
mod directory_palette;
mod downloads;
mod find_bar;
mod grid_size;
mod icon;
mod ids;
mod instance;
mod latency;
mod layout;
mod link_confirm;
mod links;
mod mark;
mod motion;
mod notify;
mod palette_rows;
mod permission_rules;
mod picker;
mod pointer_hook;
mod primary;
mod queue_marks;
mod reattach;
mod rule_editor;
mod recent_dirs;
mod agent_options;
mod session;
mod server;
mod secrets;
mod session_env;
mod settings;
mod settings_dialog;
mod start_dir;
mod tab_note;
mod terminal;
mod terminal_element;
mod terminal_view;
#[cfg(test)]
mod test_support;
mod theme;
mod tray;
#[cfg(windows)]
mod win;
mod workspace;
mod zone_feed;
mod zone_tree;
mod zone_view;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gpui::{
    App, AppContext as _, BorrowAppContext as _, Bounds, Global, Keystroke, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowOptions, px, size,
};

use crate::actions::{Quit, ReloadConfig};
use crate::agent::model::LaunchChoice;
use crate::config::{Config, ConfigReport};
use crate::latency::Latency;
use crate::reattach::Listing;
use brindle_remote_protocol::client::SessionInfo;
use crate::server::hosts::Hosts;
use crate::settings::Settings;
use crate::pointer_hook::{PointerAction, PointerButton, PointerStep, PointerTarget};
use crate::session::{PendingWrite, SessionStore, WindowState};
use crate::workspace::{Launch, LaunchRequest, LaunchWith, Workspace};

const HELP: &str = "\
Brindle — a GPU-accelerated terminal

USAGE:
    brindle [OPTIONS]            Open the window (the restored tabs, else the
                                 default profile)
    brindle terminal [PROFILE] [-d DIR] [-e COMMAND [ARGS]...] [OPTIONS]
                                 Open a terminal tab
    brindle agent [PROFILE] [-d DIR] [-p PROMPT] [-o KEY=VALUE]... [OPTIONS]
                                 Open an agent tab
    brindle --attach <ID> [OPTIONS]
                                 Open a tab on a detached session
    brindle secret set NAME < FILE
                                 Store a secret, its value read from standard
                                 input; with the store locked, through the
                                 running Brindle while it has secrets unlocked
    brindle secret rm NAME       Delete a secret, as set does
    brindle secret list          Print the secrets' names
                                 (secret never asks for an unlock)

TERMINAL:
    PROFILE                      A terminal profile's name (default: config's
                                 default_profile when it is a terminal profile,
                                 else the first terminal profile)
    -d, --working-directory <DIR>
                                 Start in DIR
    -e, --command <CMD> [ARGS]   Run CMD instead of the profile's program (must
                                 be last: it takes every argument after it)

AGENT:
    PROFILE                      An agent profile's name (default: config's
                                 default_profile when it is an agent profile,
                                 else the first agent profile)
    -d, --working-directory <DIR>
                                 Start in DIR (default: the profile's cwd, else
                                 the directory brindle agent runs in)
    -p, --prompt <PROMPT>        A first prompt, sent once the agent is ready;
                                 - reads it from standard input
    -c, --continue               Continue the latest conversation in the
                                 directory, else choose one or start anew
    -r, --resume                 List the directory's conversations to choose
                                 one
    -o, --option <KEY=VALUE>     A starting value for the new conversation, over
                                 the profile's options (repeatable; KEY as an
                                 options key, e.g. -o mode=plan -o fast=true);
                                 not with -c or -r

OPTIONS:
        --config <FILE>          Use FILE instead of ~/.config/brindle/config.toml
        --no-restore             Reopen nothing this time: no saved tabs, no
                                 detached sessions
        --attach <ID>            Open a tab attached to the terminal server's
                                 detached session ID (see brindle-remote list);
                                 not with a subcommand
        --list-actions           Print bindable action names and exit
        --list-themes            Print built-in theme names and exit
        --export-ui-tokens       Print the built-in themes' UI tokens as CSS
                                 (shadcn/ui variable names) and exit
        --shell-integration <SHELL>
                                 Print the bash, zsh, fish or pwsh (PowerShell)
                                 integration script (OSC 133 prompt marks) and
                                 exit, e.g. in ~/.bashrc:
                                 eval \"$(brindle --shell-integration bash)\"
        --install-desktop        Add Brindle to the desktop's launcher, then exit
        --uninstall-desktop      Remove it from the launcher, then exit
        --prefix <DIR>           With the two above: use DIR/share instead of
                                 ~/.local/share (e.g. /usr/local)
    -h, --help                   Print help
    -V, --version                Print version

DEBUGGING:
        --send <TEXT>            Type TEXT into the focused text field, else
                                 the active tab (\\r = Enter)
        --action <NAME>          Run an action (see --list-actions)
        --key <KEYSTROKE>        Press a key (e.g. tab, shift-tab, enter) through the
                                 app's own key dispatch; in-process, not OS input
        --modality <M>           Count focus as moved by the pointer or the keyboard
                                 from now on, which decides whether focus rings show
        --hover <POS>            Move the mouse to POS: a cell of the active terminal,
                                 [MODS-]COL,ROW (e.g. ctrl-3,0), or an element painted
                                 in the window, [MODS-]@NAME[+FX,FY] (e.g. @tab:1,
                                 ctrl-@link:2.0.0, @backdrop+0.02,0.02); through the
                                 window's own dispatch, in-process, not OS input
        --click <POS>            Left-click POS (e.g. ctrl-3,0 opens a link)
        --right-click <POS>      Right-click POS (e.g. shift-5,1)
        --double-click <POS>     Double-click POS with the left button
        --press <POS>            Press the left button on POS and hold it, so a
                                 --hover drags
        --release <POS>          Release the held left button over POS
        --find <TEXT>            Open the find bar on the active terminal and search for TEXT
        --wait-for <TEXT>        Hold the later steps until the active terminal shows
                                 TEXT (\\n = a line break), for at most 30 step
                                 intervals (30s by default)
                                 Steps run in order, 1s apart
        --wait-for-dump <TEXT>   As --wait-for, until the dump --dump-screen-after
                                 would print now holds TEXT (focus, palette, menus…)
        --step-interval <S>      Run the steps S seconds apart instead (default 1)
        --dump-screen-after <S>  Print the active tab's screen after S seconds and exit
        --dump-when <TEXT>       Dump as soon as, after the last steps, the dump holds
                                 TEXT (repeatable: every TEXT), --dump-screen-after
                                 becoming the latest time; a wait, and the step after
                                 one, then run at once
        --list-fault-switches    Print the BRINDLE_TEST_* fault switches this build
                                 honours (none in a release build) and exit
        --latency-log <FILE>     Time each keystroke (key to output, paint and next
                                 frame), append them to FILE as JSON lines, and
                                 print a summary on exit
        --latency-bench <N>      After the steps, type N keystrokes into the active
                                 tab, print latency percentiles and exit
";

/// Shell integration scripts, by shell (`--shell-integration`).
const SHELL_SCRIPTS: &[(&str, &str)] = &[
    ("bash", include_str!("../shell-integration/brindle.bash")),
    ("zsh", include_str!("../shell-integration/brindle.zsh")),
    ("fish", include_str!("../shell-integration/brindle.fish")),
    ("pwsh", include_str!("../shell-integration/brindle.ps1")),
];

#[derive(Debug, Clone)]
enum Step {
    Send(String),
    /// `--action`: an action's name, checked against the action table when
    /// the arguments were parsed.
    Action(String),
    /// `--hover` / `--click` / `--right-click` / `--double-click` /
    /// `--press` / `--release`: a cell or a named element, pressed through
    /// the window's own dispatch ([`pointer_step`]).
    Pointer(PointerStep),
    Find(String),
    /// `--wait-for` (the active zone's screen must show the text) or
    /// `--wait-for-dump` (the dump must): the text that must show before the
    /// steps after it run.
    Wait(WaitTarget, String),
    /// `--key`: a keystroke through gpui's own key dispatch (bindings, key
    /// listeners, keystroke observers), as a real key press reaches them.
    Key(Keystroke),
    /// `--modality`: how focus counts as moved in the window from now on,
    /// as after a pointer press on a control (`pointer`) or a key press
    /// (`keyboard`); it decides whether focus rings show.
    Modality(brindle_ui::Modality),
    /// `--attach-file`, hidden: the active agent zone takes the file as if
    /// it were dropped on it (OpenSpec change `agents-prompt-images`), since
    /// the debug hooks can't paste or drop. Checked readable when the
    /// arguments were parsed.
    AttachFile(PathBuf),
}

impl Step {
    /// A wait step's target and text; `None` for a plain step.
    fn wait(&self) -> Option<(WaitTarget, &str)> {
        match self {
            Self::Wait(target, text) => Some((*target, text)),
            Self::Send(_)
            | Self::Action(_)
            | Self::Pointer(_)
            | Self::Find(_)
            | Self::Key(_)
            | Self::Modality(_)
            | Self::AttachFile(_) => None,
        }
    }
}

/// What a wait step reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaitTarget {
    /// `--wait-for`: the active zone's screen text, or an agent zone's
    /// lines ([`Workspace::active_screen_text`]).
    Screen,
    /// `--wait-for-dump`: the dump as `--dump-screen-after` would print it
    /// now, without its wait lines.
    Dump,
}

impl WaitTarget {
    /// The option's name, which is also its dump lines' name.
    fn option(self) -> &'static str {
        match self {
            Self::Screen => "wait-for",
            Self::Dump => "wait-for-dump",
        }
    }
}

/// How the steps are spaced (OpenSpec change `e2e-wait-backoff` decision 3).
/// Not stored: it follows from the run's [`DumpTrigger`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pacing {
    /// Every step a step interval after the one before it, the first one
    /// and a half intervals after the window opens.
    Fixed,
    /// As `Fixed`, except that a wait, and the step after a wait, run at
    /// once.
    Ready,
}

/// How long before `step` runs, after `previous` (none: the window just
/// opened).
fn step_delay(pacing: Pacing, previous: Option<&Step>, step: &Step, interval: Duration) -> Duration {
    let fixed = match previous {
        None => interval + interval / 2,
        Some(_) => interval,
    };
    match pacing {
        Pacing::Fixed => fixed,
        Pacing::Ready if step.wait().is_some() || previous.is_some_and(|p| p.wait().is_some()) => Duration::ZERO,
        Pacing::Ready => fixed,
    }
}

/// The longest gap between two checks of a condition: the poll period
/// every wait had before the backoff.
const POLL_CAP: Duration = Duration::from_millis(100);

/// The gap before a condition's next check, after a gap of `previous`
/// (none: the first check, made at once, found nothing): 10 ms, doubling
/// to at most [`POLL_CAP`].
fn next_poll(previous: Option<Duration>) -> Duration {
    match previous {
        None => Duration::from_millis(10),
        Some(gap) => (gap * 2).min(POLL_CAP),
    }
}

/// When the dump is taken, parsed once from the arguments.
#[derive(Debug, Clone, PartialEq)]
enum DumpTrigger {
    /// `--dump-screen-after` alone: at this time after the window opens.
    At(Duration),
    /// With `--dump-when`: once every text shows after the last step, at
    /// `deadline` after the window opens at the latest. Built only with at
    /// least one text.
    When { texts: Vec<String>, deadline: Duration },
}

impl DumpTrigger {
    /// The steps' pacing this dump calls for.
    fn pacing(&self) -> Pacing {
        match self {
            Self::At(_) => Pacing::Fixed,
            Self::When { .. } => Pacing::Ready,
        }
    }

    /// The latest the dump comes, after the window opens.
    fn deadline(&self) -> Duration {
        match self {
            Self::At(at) => *at,
            Self::When { deadline, .. } => *deadline,
        }
    }

    /// The `--dump-when` texts (none for a fixed dump).
    fn texts(&self) -> &[String] {
        match self {
            Self::At(_) => &[],
            Self::When { texts, .. } => texts,
        }
    }
}

/// Why a `--dump-when` run dumped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DumpCause {
    /// Every text showed after the last step.
    Matched,
    /// The deadline came first.
    Deadline,
}

/// The `--dump-when` texts `dump` doesn't contain, in their order.
fn missing_texts<'a>(dump: &str, texts: &'a [String]) -> Vec<&'a str> {
    texts.iter().map(String::as_str).filter(|text| !dump.contains(text)).collect()
}

/// The dump's lines for the `--dump-when` texts that didn't show by the
/// deadline: `--- dump-when timeout "TEXT"`, escaped onto one line as the
/// wait lines are.
fn dump_when_lines(missing: &[&str]) -> String {
    missing.iter().map(|text| format!("--- dump-when timeout {text:?}\n")).collect()
}

/// The info line saying when a `--dump-when` run dumped and why.
fn dump_when_note(elapsed: Duration, deadline: Duration, cause: DumpCause) -> String {
    let cause = match cause {
        DumpCause::Matched => "matched",
        DumpCause::Deadline => "deadline",
    };
    format!(
        "--dump-when: dumped {:.1} s after the window opened (deadline {:.1} s): {cause}",
        elapsed.as_secs_f64(),
        deadline.as_secs_f64()
    )
}

/// A text a ready-paced run expects a plain step to bring about: a wait
/// step's, or a `--dump-when` text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected<'a> {
    Wait(WaitTarget, &'a str),
    DumpWhen(&'a str),
}

impl Expected<'_> {
    /// Whether checking this text needs the whole dump, not only the
    /// screen text.
    fn reads_dump(&self) -> bool {
        match self {
            Self::Wait(WaitTarget::Screen, _) => false,
            Self::Wait(WaitTarget::Dump, _) | Self::DumpWhen(_) => true,
        }
    }

    /// The warning for this text, which already showed before the step
    /// meant to bring it about ran.
    fn stale_warning(&self) -> String {
        let (option, text) = match self {
            Self::Wait(target, text) => (target.option(), text),
            Self::DumpWhen(text) => ("dump-when", text),
        };
        format!(
            "--{option} {text:?} already showed before the step it follows ran: it can't tell that step's effect, \
             and with no interval the next step may run too early"
        )
    }
}

/// What the plain step `steps[index]` is expected to bring about: the
/// waits after it up to the next plain step, and when no plain step
/// follows it, the `--dump-when` texts. Nothing for a wait step.
fn expected_after<'a>(steps: &'a [Step], index: usize, dump_texts: &'a [String]) -> Vec<Expected<'a>> {
    let Some(step) = steps.get(index) else { return Vec::new() };
    if step.wait().is_some() {
        return Vec::new();
    }
    let rest = &steps[index + 1..];
    let waits = rest.iter().map_while(Step::wait).map(|(target, text)| Expected::Wait(target, text));
    let last_plain = rest.iter().all(|step| step.wait().is_some());
    let dump = dump_texts.iter().filter(|_| last_plain).map(|text| Expected::DumpWhen(text));
    waits.chain(dump).collect()
}

/// The expected texts that already show, `screen` and `dump` being what
/// the waits read just before the step runs: those that can't tell the
/// step's effect.
fn stale_texts<'a>(expected: &[Expected<'a>], screen: &str, dump: &str) -> Vec<Expected<'a>> {
    expected
        .iter()
        .copied()
        .filter(|expected| match expected {
            Expected::Wait(WaitTarget::Screen, text) => screen.contains(text),
            Expected::Wait(WaitTarget::Dump, text) | Expected::DumpWhen(text) => dump.contains(text),
        })
        .collect()
}

/// Why `--attach-file`'s file can't be attached, or nothing: it must be a
/// file this process can open.
fn attach_file_refusal(path: &std::path::Path) -> Option<String> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_dir() => Some(format!("--attach-file: {} is a directory", path.display())),
        Ok(_) => std::fs::File::open(path).err().map(|why| format!("--attach-file: {} can't be read: {why}", path.display())),
        Err(why) => Some(format!("--attach-file: {} can't be read: {why}", path.display())),
    }
}

/// How many step intervals a `--wait-for` step waits before giving up (30 s
/// at the default interval, longer when `--step-interval` is stretched).
const WAIT_FOR_INTERVALS: u32 = 30;

/// How long a `--wait-for` step waits before giving up, for the run's step
/// interval.
fn wait_for_limit(interval: Duration) -> Duration {
    interval * WAIT_FOR_INTERVALS
}

/// Where a `--wait-for` step that hasn't found its text stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaitState {
    /// Still waiting.
    Pending,
    /// Gave up after its limit.
    TimedOut,
}

/// The `--wait-for` steps that haven't found their text, shared by the step
/// runner (which records them) and the dump (which reports them). A wait
/// that finds its text, or whose window closed, leaves no entry.
#[derive(Debug, Default, Clone)]
struct WaitLog {
    waits: std::sync::Arc<std::sync::Mutex<Waits>>,
}

/// What a [`WaitLog`] holds: its entries, and the handle the next wait
/// gets. Handles are never given out twice, so a wait that ended can't
/// reach a later one.
#[derive(Debug, Default)]
struct Waits {
    next: u64,
    entries: Vec<(u64, WaitTarget, String, WaitState)>,
    /// The pointer steps that pressed nothing, as their dump lines
    /// (`pointer_hook::miss_line`), in order.
    misses: Vec<String>,
    /// The steps not started yet: a dump taken before the last step ran
    /// says so rather than showing a state the steps never reached.
    unstarted: usize,
}

impl WaitLog {
    fn lock(&self) -> std::sync::MutexGuard<'_, Waits> {
        self.waits.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Records a wait as pending, and returns its handle for [`Self::set`]
    /// and [`Self::clear`].
    fn begin(&self, target: WaitTarget, text: &str) -> u64 {
        let mut waits = self.lock();
        let id = waits.next;
        waits.next += 1;
        waits.entries.push((id, target, text.to_string(), WaitState::Pending));
        id
    }

    fn set(&self, id: u64, state: WaitState) {
        if let Some(entry) = self.lock().entries.iter_mut().find(|(i, ..)| *i == id) {
            entry.3 = state;
        }
    }

    fn clear(&self, id: u64) {
        self.lock().entries.retain(|(i, ..)| *i != id);
    }

    /// A pointer step pressed nothing: the dump says so after the wait
    /// lines.
    fn miss(&self, step: &PointerStep, miss: pointer_hook::Miss) {
        self.lock().misses.push(pointer_hook::miss_line(&step.pos, miss));
    }

    /// The run has `count` steps, none started.
    fn plan(&self, count: usize) {
        self.lock().unstarted = count;
    }

    /// The next step starts.
    fn start_step(&self) {
        let mut waits = self.lock();
        waits.unstarted = waits.unstarted.saturating_sub(1);
    }

    /// The dump's lines: `--- wait-for timeout "TEXT"` for each wait that
    /// timed out and `--- wait-for pending "TEXT"` for one still waiting
    /// (`--- wait-for-dump …` for a `--wait-for-dump`),
    /// the text escaped onto one line as the selection line is, then
    /// `--- steps unstarted N` while steps remain that haven't started.
    ///
    /// Both schedules count the same way. A fixed dump (`--dump-screen-after`)
    /// comes at its time, so it can fall before the last steps. A
    /// `--dump-when` run's ready dump is checked only after the step loop
    /// ends, every step started, so it never has steps left by design; only
    /// its deadline dump can, when a step or a wait ran past the deadline,
    /// which the line then reports as it does for a fixed dump.
    fn describe(&self) -> String {
        let waits = self.lock();
        let mut lines: String = waits
            .entries
            .iter()
            .map(|(_, target, text, state)| {
                let state = match state {
                    WaitState::Pending => "pending",
                    WaitState::TimedOut => "timeout",
                };
                format!("--- {} {state} {text:?}\n", target.option())
            })
            .collect();
        lines.extend(waits.misses.iter().map(String::as_str));
        if waits.unstarted > 0 {
            lines += &format!("--- steps unstarted {}\n", waits.unstarted);
        }
        lines
    }
}

/// The kinds of tab a subcommand opens: the subcommand's word, the profile
/// check's kind and the hand-off's `kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabKind {
    /// `brindle terminal`.
    Terminal,
    /// `brindle agent`.
    Agent,
}

impl TabKind {
    /// The subcommand's word, which is also the hand-off's `kind`.
    pub fn word(self) -> &'static str {
        match self {
            Self::Terminal => "terminal",
            Self::Agent => "agent",
        }
    }

    /// The kind of tab a profile of `kind` opens (a restored tab's, from
    /// its profile).
    pub fn of(kind: config::ProfileKind) -> Self {
        match kind {
            config::ProfileKind::Terminal => Self::Terminal,
            config::ProfileKind::Agent => Self::Agent,
        }
    }
}

/// The longest first prompt, in bytes of UTF-8: the terminal server's limit
/// for one prompt, the shared constant, so nothing a launch accepts is
/// refused by the server for its size unless it holds control characters.
pub const PROMPT_LIMIT: usize = agent::transcript::MAX_PROMPT;

/// A launch's first prompt (`brindle agent -p`): UTF-8 that isn't blank, at
/// most [`PROMPT_LIMIT`] bytes. Built only by [`FirstPrompt::new`] and
/// [`FirstPrompt::from_stdin`] (`types R6`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstPrompt(String);

/// Why a first prompt can't be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptError {
    /// `-p -` with no standard input at all (on Windows, a GUI program
    /// started with nothing redirected).
    Absent,
    /// Over [`PROMPT_LIMIT`].
    TooLong,
    /// Standard input held bytes that aren't UTF-8.
    NotUtf8,
    /// Empty, or only whitespace.
    Blank,
}

impl std::fmt::Display for PromptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Absent => "-p - needs a file or pipe on standard input",
            Self::TooLong => "the prompt is over the 256 KiB limit",
            Self::NotUtf8 => "the prompt isn't UTF-8",
            Self::Blank => "the prompt is blank",
        })
    }
}

impl FirstPrompt {
    /// `text` as a first prompt: refused when it is blank or over
    /// [`PROMPT_LIMIT`].
    pub fn new(text: String) -> Result<Self, PromptError> {
        if text.len() > PROMPT_LIMIT {
            Err(PromptError::TooLong)
        } else if text.trim().is_empty() {
            Err(PromptError::Blank)
        } else {
            Ok(Self(text))
        }
    }

    /// The prompt `-p -` read from standard input: `None` when there was no
    /// standard input, else what was read of it, at most one byte over
    /// [`PROMPT_LIMIT`] (so more than the limit reads as too long). One trailing
    /// line ending (`\n` or `\r\n`) is dropped, since files and
    /// here-strings end with one; nothing else is changed.
    pub fn from_stdin(bytes: Option<&[u8]>) -> Result<Self, PromptError> {
        let bytes = bytes.ok_or(PromptError::Absent)?;
        if bytes.len() > PROMPT_LIMIT {
            return Err(PromptError::TooLong);
        }
        let mut text = String::from_utf8(bytes.to_vec()).map_err(|_| PromptError::NotUtf8)?;
        if text.ends_with('\n') {
            text.pop();
            if text.ends_with('\r') {
                text.pop();
            }
        }
        Self::new(text)
    }

    pub fn text(&self) -> &str {
        &self.0
    }

    pub fn into_text(self) -> String {
        self.0
    }
}

/// `brindle agent`'s `-p`, as parsed: the text, or `-` for standard input,
/// which `main` reads and turns into [`PromptArg::Text`] before anything
/// else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptArg {
    Text(FirstPrompt),
    Stdin,
}

/// The most starting values one launch takes, with its profile's: the
/// protocol's bound (OpenSpec change `agents-option-flags` decisions 3, 5).
pub const MAX_LAUNCH_OPTIONS: usize = brindle_remote_protocol::client::MAX_STARTING_OPTIONS;

/// One `brindle agent -o KEY=VALUE` starting value (OpenSpec change
/// `agents-option-flags` decisions 1, 2, 9): a key named as a profile's
/// `options` key is, and its value. Only checked entries are made
/// ([`LaunchOption::new`], [`parse_launch_option`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchOption {
    option: String,
    value: config::OptionSetting,
}

impl LaunchOption {
    /// The value `value` for the key `option`, or the usage error naming
    /// `-o`: an empty key, an empty text value, and what
    /// [`config::check_option_entry`] refuses.
    pub fn new(option: String, value: config::OptionSetting) -> Result<Self, String> {
        use config::{OptionEntryProblem, OptionSetting};
        if option.is_empty() {
            return Err("-o: the key is empty".into());
        }
        if value == OptionSetting::Text(String::new()) {
            return Err(format!("-o: {option} has no value"));
        }
        match config::check_option_entry(&option, &value) {
            None => Ok(Self { option, value }),
            Some(problem @ (OptionEntryProblem::EmptyKey | OptionEntryProblem::TooLong | OptionEntryProblem::ControlCharacter)) => {
                Err(format!("-o has {}", problem.words()))
            }
        }
    }

    /// The key, as given.
    pub fn option(&self) -> &str {
        &self.option
    }

    /// The value.
    pub fn value(&self) -> &config::OptionSetting {
        &self.value
    }

    /// The value as `SPAWN_AGENT` sends it.
    pub fn starting(&self) -> brindle_remote_protocol::client::StartingOption {
        brindle_remote_protocol::client::StartingOption { option: self.option.clone(), value: self.value.starting_value() }
    }
}

/// `-o`'s `text`, `KEY=VALUE` split at the first `=`: VALUE exactly `true`
/// or `false` is an on/off value, any other a text (decisions 1, 2); or
/// the usage error (decision 3).
pub fn parse_launch_option(text: &str) -> Result<LaunchOption, String> {
    let Some((key, value)) = text.split_once('=') else {
        return Err("-o takes KEY=VALUE, as -o mode=plan".into());
    };
    LaunchOption::new(key.to_string(), config::OptionSetting::from_field(value))
}

/// `brindle agent [PROFILE] [-d DIR] [-p PROMPT] [-c | -r] [-o KEY=VALUE]…`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentLaunch {
    pub profile: Option<String>,
    pub cwd: Option<PathBuf>,
    pub prompt: Option<PromptArg>,
    /// `-c` or `-r` (OpenSpec change `agents-session-list` decision 8).
    pub choose: Option<LaunchChoice>,
    /// `-o`'s starting values, in the order given (OpenSpec change
    /// `agents-option-flags`): no key twice, ASCII case ignored, and at
    /// most [`MAX_LAUNCH_OPTIONS`] ([`AgentLaunch::add_option`]).
    options: Vec<LaunchOption>,
}

impl AgentLaunch {
    /// The launch's starting values, in the order given.
    pub fn options(&self) -> &[LaunchOption] {
        &self.options
    }

    /// Adds `option` after the others, or the usage error: its key given
    /// already (ASCII case ignored), or one past [`MAX_LAUNCH_OPTIONS`].
    pub fn add_option(&mut self, option: LaunchOption) -> Result<(), String> {
        if self.options.iter().any(|given| given.option.eq_ignore_ascii_case(&option.option)) {
            return Err(format!("-o {} was given twice", option.option));
        }
        if self.options.len() >= MAX_LAUNCH_OPTIONS {
            return Err(format!("brindle agent takes at most {MAX_LAUNCH_OPTIONS} -o values"));
        }
        self.options.push(option);
        Ok(())
    }
}

impl AgentLaunch {
    /// The first prompt, once `main` has read `-p -`'s (a `Stdin` still
    /// unread has none).
    pub fn first_prompt(&self) -> Option<FirstPrompt> {
        match &self.prompt {
            Some(PromptArg::Text(prompt)) => Some(prompt.clone()),
            Some(PromptArg::Stdin) | None => None,
        }
    }
}

/// A program and its arguments (`brindle terminal -e`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub program: String,
    pub args: Vec<String>,
}

impl Command {
    /// The command from an argument list: `None` when it is empty.
    pub fn from_argv(argv: &[String]) -> Option<Self> {
        let (program, args) = argv.split_first()?;
        Some(Self { program: program.clone(), args: args.to_vec() })
    }

    /// The program followed by its arguments.
    pub fn argv(&self) -> Vec<String> {
        std::iter::once(self.program.clone()).chain(self.args.iter().cloned()).collect()
    }
}

/// `brindle terminal [PROFILE] [-d DIR] [-e COMMAND…]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TerminalLaunch {
    pub profile: Option<String>,
    pub cwd: Option<PathBuf>,
    pub command: Option<Command>,
}

/// What a launch asks for beyond the window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Asked {
    /// Bare `brindle`: the restored tabs, else one default-profile tab; a
    /// hand-off only raises the window.
    #[default]
    Window,
    /// `brindle terminal …`: a new terminal tab, even with nothing named.
    Terminal(TerminalLaunch),
    /// `brindle agent …`: a new agent tab, even with nothing named.
    Agent(AgentLaunch),
    /// `--attach ID`.
    Attach(u32),
}

/// What the arguments ask for: a run, or text to print before exiting 0
/// (the parser does no IO).
#[derive(Debug)]
enum Parsed {
    Run(Box<Args>),
    Print(Info),
    /// `brindle secret …`: run against the store, with no window and no
    /// hand-off (OpenSpec change `env-secrets`).
    Secret(secrets::cli::SecretCommand),
}

/// The informational options' output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Info {
    Help,
    Version,
    Actions,
    FaultSwitches,
    Themes,
    UiTokens,
    /// `--shell-integration SHELL`: that shell's script.
    ShellScript(&'static str),
}

/// What a launch opens as its active tab, after anything restored.
enum Opening {
    Tab(LaunchRequest),
    Attach(u32),
}

#[derive(Default, Debug)]
struct Args {
    /// The subcommand, or `--attach`.
    asked: Asked,
    /// `--config`: the config file, which `main` hands on as
    /// `BRINDLE_CONFIG` before anything reads it.
    config: Option<PathBuf>,
    /// `--send` / `--action` / `--find` / `--wait-for` steps, run in order one
    /// second apart.
    steps: Vec<Step>,
    /// `--step-interval`: the steps' spacing in seconds, when not one.
    step_interval: Option<f64>,
    /// `--dump-screen-after`, with `--dump-when`'s texts when given.
    dump: Option<DumpTrigger>,
    latency_log: Option<PathBuf>,
    latency_bench: Option<usize>,
    desktop: Option<desktop::Request>,
    no_restore: bool,
}

impl Args {
    /// `--attach`'s session.
    fn attach(&self) -> Option<u32> {
        match &self.asked {
            Asked::Attach(session) => Some(*session),
            Asked::Window | Asked::Terminal(_) | Asked::Agent(_) => None,
        }
    }

    /// What the launch opens as its active tab, `profile` being the checked
    /// profile of a terminal or agent launch and `here` the directory the
    /// launch runs in: nothing for bare `brindle`.
    fn opening(&self, profile: usize, here: Option<PathBuf>) -> Option<Opening> {
        match &self.asked {
            Asked::Window => None,
            Asked::Terminal(launch) => Some(Opening::Tab(LaunchRequest {
                profile,
                // No person at the window: it never asks for a directory.
                with: launch.command.clone().map_or(LaunchWith::Scripted, |c| LaunchWith::Command(c.program, c.args)),
                cwd: launch.cwd.clone(),
            })),
            Asked::Agent(launch) => Some(Opening::Tab(LaunchRequest {
                profile,
                // Relative to where this launch runs: the agent's directory
                // is the server's to resolve.
                cwd: launch.cwd.as_ref().map(|d| match &here {
                    Some(here) => here.join(d),
                    None => d.clone(),
                }),
                with: LaunchWith::Agent {
                    launched_in: here,
                    first: launch.first_prompt(),
                    choose: launch.choose,
                    options: launch.options.clone(),
                },
            })),
            Asked::Attach(session) => Some(Opening::Attach(*session)),
        }
    }

    /// A run driven by debug options, which runs on its own beside a
    /// running Brindle instead of handing it the request.
    fn is_debug_run(&self) -> bool {
        !self.steps.is_empty() || self.dump.is_some() || self.latency_log.is_some() || self.latency_bench.is_some()
    }

    /// The pointer steps, in order.
    fn pointer_steps(&self) -> impl Iterator<Item = &PointerStep> {
        self.steps.iter().filter_map(|step| match step {
            Step::Pointer(pointer) => Some(pointer),
            Step::Send(_)
            | Step::Action(_)
            | Step::Find(_)
            | Step::Wait(..)
            | Step::Key(_)
            | Step::Modality(_)
            | Step::AttachFile(_) => None,
        })
    }

    /// Whether a pointer step names a window element (`@NAME`), which needs
    /// the hit-target registry recording from the first frame.
    fn has_element_steps(&self) -> bool {
        self.pointer_steps().any(PointerStep::names_element)
    }

    /// This launch as a request to the running Brindle, made where the
    /// launch runs (`here`) with the launcher's activation `token`.
    fn instance_request(&self, here: Option<PathBuf>, token: Option<String>) -> instance::Request {
        let mut request = instance::Request { launch_dir: here, activation_token: token, ..Default::default() };
        match &self.asked {
            Asked::Window => {}
            Asked::Terminal(launch) => {
                request.kind = Some(TabKind::Terminal.word().into());
                request.profile = launch.profile.clone();
                // Relative to where this launch runs, not the instance.
                request.cwd = launch.cwd.as_ref().map(|d| match &request.launch_dir {
                    Some(here) => here.join(d),
                    None => d.clone(),
                });
                request.command = launch.command.as_ref().map(Command::argv);
            }
            Asked::Agent(launch) => {
                // A continue, and a launch with starting values, go under a
                // kind of their own, which an older Brindle refuses by name
                // (`agents-session-list` decision 8, `agents-option-flags`
                // decision 6); the parser never lets the two meet.
                request.kind = Some(match (launch.choose, launch.options.is_empty()) {
                    (Some(_), _) => instance::AGENT_CHOOSE_KIND.into(),
                    (None, false) => instance::AGENT_OPTIONS_KIND.into(),
                    (None, true) => TabKind::Agent.word().into(),
                });
                let prompt = match &launch.prompt {
                    Some(PromptArg::Text(prompt)) => Some(prompt.text().to_string()),
                    // `main` read standard input before anything else, so
                    // nothing is left unread by now.
                    Some(PromptArg::Stdin) | None => None,
                };
                request.agent = Some(instance::AgentRequest {
                    profile: launch.profile.clone(),
                    cwd: launch.cwd.as_ref().map(|d| match &request.launch_dir {
                        Some(here) => here.join(d),
                        None => d.clone(),
                    }),
                    prompt,
                    choose: launch.choose.map(instance::AgentChoose::of),
                    options: launch.options.iter().map(instance::RequestOption::of).collect(),
                });
            }
            Asked::Attach(session) => request.attach = Some(*session),
        }
        request
    }
}

fn parse_args() -> Args {
    match parse_args_from(std::env::args().skip(1), dirs::home_dir().as_deref()) {
        Ok(Parsed::Run(args)) => *args,
        Ok(Parsed::Print(info)) => {
            console_output();
            print_info(info);
            std::process::exit(0);
        }
        Ok(Parsed::Secret(command)) => std::process::exit(run_secret(&command)),
        Err(message) => usage_error(&message),
    }
}

/// Hands `brindle secret set` or `rm` to the running Brindle, when the
/// store was locked, or `list`, where a locked store isn't listed (OpenSpec
/// change `secrets-unlock-on-request`, decision 6 and review S5). A free
/// session lock means no instance runs: taking it for a moment says so
/// without the hand-off's wait for one that is starting.
fn hand_secret_off(request: &secrets::cli::SecretAsk) -> secrets::cli::HandedOff {
    let Ok(dir) = launch_state_dir() else { return secrets::cli::HandedOff::NoInstance };
    match session::Lock::acquire(&dir) {
        Ok(_free) => secrets::cli::HandedOff::NoInstance,
        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
            let request = instance::Request::secret(request);
            if let Err(why) = instance::fits(&request.encode()) {
                return secrets::cli::HandedOff::Failed(why);
            }
            instance::secret_answer(instance::forward(&dir, &request))
        }
        Err(err) => {
            log::debug!("the session lock in {}: {err}", dir.display());
            secrets::cli::HandedOff::NoInstance
        }
    }
}

/// Runs `brindle secret …` against the store this run uses (the stand-in
/// in a debug build that names one), printing what it prints; its status.
/// It never shows an unlock prompt.
fn run_secret(command: &secrets::cli::SecretCommand) -> i32 {
    use std::io::{IsTerminal as _, Read as _, Write as _};
    console_output();
    #[cfg(debug_assertions)]
    let switch = std::env::var(secrets::store::stand_in::SWITCH).ok();
    #[cfg(not(debug_assertions))]
    let switch: Option<String> = None;
    let state_dir = launch_state_dir().ok();
    let flag = |name| held_flag(state_dir.as_deref(), name);
    let store = match secrets::store::Store::for_run(cfg!(debug_assertions), switch.as_deref(), flag) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("brindle: {error}");
            return 1;
        }
    };
    let input = || {
        let stdin = std::io::stdin();
        if stdin_absent() {
            secrets::cli::Input::Absent
        } else if stdin.is_terminal() {
            secrets::cli::Input::Terminal
        } else {
            let mut bytes = Vec::new();
            match stdin.lock().read_to_end(&mut bytes) {
                Ok(_) => secrets::cli::Input::Read(bytes),
                Err(_) => secrets::cli::Input::Absent,
            }
        }
    };
    let ran = secrets::cli::run(command, &store, input, hand_secret_off);
    print!("{}", ran.stdout);
    eprint!("{}", ran.stderr);
    let _ = std::io::stdout().flush();
    ran.status
}

/// Prints what an informational option asks for.
fn print_info(info: Info) {
    match info {
        Info::Help => print!("{HELP}"),
        Info::Version => println!("brindle {}", env!("CARGO_PKG_VERSION")),
        Info::Actions => {
            for name in actions::action_names() {
                println!("{name}");
            }
        }
        Info::FaultSwitches => {
            for name in fault_switches() {
                println!("{name}");
            }
        }
        Info::Themes => {
            for name in theme::BUILTIN_THEMES {
                println!("{name}");
            }
        }
        Info::UiTokens => print!("{}", theme::ui_tokens_css(env!("CARGO_PKG_VERSION"))),
        Info::ShellScript(script) => print!("{script}"),
    }
}

/// `word` as a shell would need it typed: as it is when it is plain, else
/// in single quotes.
fn shell_word(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_./:=@%+,-~".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// `words` as a shell would need them typed, `placeholder` when there are
/// none.
fn shell_words(words: &[String], placeholder: &str) -> String {
    if words.is_empty() {
        placeholder.to_string()
    } else {
        words.iter().map(|w| shell_word(w)).collect::<Vec<_>>().join(" ")
    }
}

/// The value `option` takes: the next argument, or a usage error naming
/// the option and `what` it needs.
fn value_of(it: &mut impl Iterator<Item = String>, option: &str, what: &str) -> Result<String, String> {
    it.next().ok_or_else(|| format!("{option} needs {what}"))
}

/// `brindle agent`'s `-p VALUE`: `-` for standard input, else the prompt,
/// or the usage error naming `option`.
fn prompt_arg(option: &str, value: String) -> Result<PromptArg, String> {
    if value == "-" {
        return Ok(PromptArg::Stdin);
    }
    FirstPrompt::new(value).map(PromptArg::Text).map_err(|why| format!("{option}: {why}"))
}

/// The arguments, with a leading `~` in a path expanded to `home`, or the
/// usage error to print: an unknown argument, an option without its value,
/// a value it can't use, a removed option, or a subcommand combined with
/// what it can't take, each naming the option. The debug steps are checked
/// here, so a run never starts with one it can't take.
///
/// One pass, left to right (design.md decision 1): the global options are
/// taken anywhere; the first bare word is the subcommand, and the first
/// after it its PROFILE; `-d`, `-e` and `-p` belong to the subcommand: `-e`
/// to `terminal`, taking every argument after it, and `-p` (a prompt) to
/// `agent`.
fn parse_args_from(mut it: impl Iterator<Item = String>, home: Option<&Path>) -> Result<Parsed, String> {
    let mut args = Args::default();
    let (mut install_desktop, mut uninstall_desktop, mut prefix) = (false, false, None);
    let mut subcommand: Option<TabKind> = None;
    let mut terminal = TerminalLaunch::default();
    let mut agent = AgentLaunch::default();
    let mut attach = None;
    let (mut dump_after, mut dump_when) = (None, Vec::new());
    while let Some(arg) = it.next() {
        let it = &mut it;
        match arg.as_str() {
            "-h" | "--help" => return Ok(Parsed::Print(Info::Help)),
            "-V" | "--version" => return Ok(Parsed::Print(Info::Version)),
            "--list-actions" => return Ok(Parsed::Print(Info::Actions)),
            "--list-fault-switches" => return Ok(Parsed::Print(Info::FaultSwitches)),
            "--list-themes" => return Ok(Parsed::Print(Info::Themes)),
            "--export-ui-tokens" => return Ok(Parsed::Print(Info::UiTokens)),
            "--shell-integration" => {
                let shell = it.next().unwrap_or_default();
                match SHELL_SCRIPTS.iter().find(|(name, _)| *name == shell) {
                    Some((_, script)) => return Ok(Parsed::Print(Info::ShellScript(script))),
                    None => {
                        let names: Vec<&str> = SHELL_SCRIPTS.iter().map(|(name, _)| *name).collect();
                        return Err(format!(
                            "--shell-integration needs a shell: {} (got {shell:?})",
                            names.join(", ")
                        ));
                    }
                }
            }
            // A prompt only after `agent`: elsewhere `-p` is the removed
            // option below.
            "-p" | "--prompt" if subcommand == Some(TabKind::Agent) => {
                if agent.prompt.is_some() {
                    return Err(format!("{arg} was given twice: brindle agent takes one prompt"));
                }
                agent.prompt = Some(prompt_arg(&arg, value_of(it, &arg, "a prompt (- reads it from standard input)")?)?);
            }
            "--prompt" => return Err("--prompt belongs to brindle agent: brindle agent [PROFILE] --prompt PROMPT".into()),
            // An earlier conversation (OpenSpec change `agents-session-list`
            // decision 8), only after `agent`.
            "-c" | "--continue" | "-r" | "--resume" if subcommand == Some(TabKind::Agent) => {
                let choose = match arg.as_str() {
                    "-c" | "--continue" => LaunchChoice::Last,
                    _ => LaunchChoice::List,
                };
                agent.choose = Some(match (agent.choose, choose) {
                    (None, choose) => choose,
                    (Some(was), now) if was == now => {
                        return Err(format!("{arg} was given twice: brindle agent continues one conversation"));
                    }
                    (Some(_), _) => {
                        return Err("-c and -r can't be given together: -c continues the latest conversation, \
                                    -r lists them"
                            .into());
                    }
                });
            }
            "-c" | "--continue" | "-r" | "--resume" => {
                return Err(format!(
                    "{arg} belongs to brindle agent: brindle agent [PROFILE] {arg} continues an earlier conversation"
                ));
            }
            // A starting value (OpenSpec change `agents-option-flags`
            // decisions 1 to 4), only after `agent`.
            "-o" | "--option" if subcommand == Some(TabKind::Agent) => {
                agent.add_option(parse_launch_option(&value_of(it, &arg, "KEY=VALUE, as -o mode=plan")?)?)?;
            }
            "-o" | "--option" => {
                return Err(format!("{arg} belongs to brindle agent: brindle agent [PROFILE] {arg} KEY=VALUE"));
            }
            // The flat launch options, removed (decision 3): each says what
            // to type instead, with the user's own values.
            "-p" | "--profile" => {
                let name = it.next().map_or_else(|| "NAME".to_string(), |name| shell_word(&name));
                return Err(format!("{arg} was removed: name the profile after the subcommand, as brindle terminal {name}"));
            }
            "-d" | "--working-directory" if subcommand.is_none() => {
                let dir = it.next().map_or_else(|| "DIR".to_string(), |dir| shell_word(&dir));
                return Err(format!("{arg} belongs to a subcommand now: brindle terminal {arg} {dir}"));
            }
            "-e" | "--command" if subcommand.is_none() => {
                let command = shell_words(&it.collect::<Vec<_>>(), "COMMAND");
                return Err(format!("{arg} belongs to a subcommand now: brindle terminal {arg} {command}"));
            }
            "-e" | "--command" if subcommand == Some(TabKind::Agent) => {
                return Err(format!("an agent runs its profile's command; {arg} belongs to brindle terminal"));
            }
            "-e" | "--command" => {
                let rest: Vec<String> = it.collect();
                let Some(command) = Command::from_argv(&rest) else {
                    return Err(format!("{arg} needs a command"));
                };
                terminal.command = Some(command);
            }
            "-d" | "--working-directory" => {
                let dir = Some(config::expand_tilde(&value_of(it, &arg, "a directory")?, home));
                match subcommand {
                    Some(TabKind::Agent) => agent.cwd = dir,
                    Some(TabKind::Terminal) | None => terminal.cwd = dir,
                }
            }
            "--config" => args.config = Some(PathBuf::from(value_of(it, &arg, "a file")?)),
            "--no-restore" => args.no_restore = true,
            "--attach" if cfg!(not(any(target_os = "linux", windows))) => {
                return Err("--attach needs the terminal server, which runs only on Linux and Windows".into());
            }
            "--attach" => match it.next().and_then(|id| id.parse().ok()) {
                Some(id) => attach = Some(id),
                None => return Err("--attach needs a session id (brindle-remote list prints them)".into()),
            },
            "--send" => args.steps.push(Step::Send(unescape(&value_of(it, &arg, "text to type")?))),
            "--action" => {
                let name = value_of(it, &arg, "an action name (see --list-actions)")?;
                if actions::action_by_name(&name).is_none() {
                    return Err(format!("{arg}: no action is named {name:?} (see --list-actions)"));
                }
                args.steps.push(Step::Action(name));
            }
            "--hover" | "--click" | "--right-click" | "--double-click" | "--press" | "--release" => {
                let pos = value_of(it, &arg, "a cell, [MODS-]COL,ROW, or an element, [MODS-]@NAME[+FX,FY]")?;
                let action = match arg.as_str() {
                    "--click" => PointerAction::Click(PointerButton::Left),
                    "--right-click" => PointerAction::Click(PointerButton::Right),
                    "--double-click" => PointerAction::DoubleClick,
                    "--press" => PointerAction::Press,
                    "--release" => PointerAction::Release,
                    _ => PointerAction::Hover,
                };
                let step = PointerStep::parse(&pos, action).map_err(|why| format!("{arg}: {why}"))?;
                args.steps.push(Step::Pointer(step));
            }
            "--find" => args.steps.push(Step::Find(value_of(it, &arg, "text to find")?)),
            "--wait-for" => args.steps.push(Step::Wait(WaitTarget::Screen, unescape(&value_of(it, &arg, "text to wait for")?))),
            "--wait-for-dump" => {
                args.steps.push(Step::Wait(WaitTarget::Dump, unescape(&value_of(it, &arg, "text to wait for")?)));
            }
            "--dump-when" => dump_when.push(unescape(&value_of(it, &arg, "text the dump must show")?)),
            "--key" => {
                let key = value_of(it, &arg, "a keystroke (e.g. shift-tab)")?;
                let keystroke = Keystroke::parse_with_os(&key, actions::host_os()).map_err(|why| format!("{arg}: {why}"))?;
                args.steps.push(Step::Key(keystroke));
            }
            "--attach-file" => {
                let path = config::expand_tilde(&value_of(it, &arg, "a file")?, home);
                if let Some(why) = attach_file_refusal(&path) {
                    return Err(why);
                }
                args.steps.push(Step::AttachFile(path));
            }
            "--modality" => match it.next().as_deref() {
                Some("pointer") => args.steps.push(Step::Modality(brindle_ui::Modality::Pointer)),
                Some("keyboard") => args.steps.push(Step::Modality(brindle_ui::Modality::Keyboard)),
                _ => return Err("--modality needs pointer or keyboard".into()),
            },
            "--step-interval" => match it.next().and_then(|s| s.parse::<f64>().ok()) {
                Some(secs) if secs > 0.0 && secs.is_finite() => args.step_interval = Some(secs),
                _ => return Err("--step-interval needs a positive number of seconds".into()),
            },
            "--dump-screen-after" => match it.next().and_then(|s| s.parse::<f64>().ok()) {
                Some(secs) if secs >= 0.0 && secs.is_finite() => dump_after = Some(Duration::from_secs_f64(secs)),
                _ => return Err("--dump-screen-after needs a number of seconds".into()),
            },
            "--latency-log" => args.latency_log = Some(config::expand_tilde(&value_of(it, &arg, "a file")?, home)),
            "--latency-bench" => match it.next().and_then(|n| n.parse().ok()) {
                Some(n) if n > 0 => args.latency_bench = Some(n),
                _ => return Err("--latency-bench needs a positive number of keystrokes".into()),
            },
            "--install-desktop" => install_desktop = true,
            "--uninstall-desktop" => uninstall_desktop = true,
            "--prefix" => prefix = Some(config::expand_tilde(&value_of(it, &arg, "a directory")?, home)),
            option if option.starts_with('-') => return Err(format!("unknown argument {option:?}")),
            // A bare word: the subcommand, then its profile.
            word => match subcommand {
                None => match word {
                    "terminal" => subcommand = Some(TabKind::Terminal),
                    "agent" => subcommand = Some(TabKind::Agent),
                    // The rest of the line is the secret command's.
                    "secret" => {
                        let rest: Vec<String> = it.collect();
                        return secrets::cli::parse(&rest).map(Parsed::Secret);
                    }
                    other => {
                        return Err(format!(
                            "unknown argument {other:?}: to open a profile, run brindle terminal {}",
                            shell_word(other)
                        ));
                    }
                },
                Some(TabKind::Terminal) if terminal.profile.is_none() => terminal.profile = Some(word.to_string()),
                Some(TabKind::Agent) if agent.profile.is_none() => agent.profile = Some(word.to_string()),
                Some(kind @ (TabKind::Terminal | TabKind::Agent)) => {
                    return Err(format!("unexpected argument {word:?}: brindle {} takes one profile", kind.word()));
                }
            },
        }
    }
    args.asked = match (subcommand, attach) {
        (Some(kind), Some(_)) => {
            return Err(format!(
                "--attach opens a tab of its own, so it can't be given with brindle {}",
                kind.word()
            ));
        }
        (Some(TabKind::Terminal), None) => Asked::Terminal(terminal),
        (Some(TabKind::Agent), None) => {
            // A continued conversation keeps its own values (decision 4).
            if let (Some(choose), false) = (agent.choose, agent.options.is_empty()) {
                let flag = match choose {
                    LaunchChoice::Last => "-c",
                    LaunchChoice::List => "-r",
                };
                return Err(format!(
                    "-o sets a new conversation's starting values; a continued conversation keeps its own ({flag})"
                ));
            }
            Asked::Agent(agent)
        }
        (None, Some(session)) => Asked::Attach(session),
        (None, None) => Asked::Window,
    };
    args.dump = dump_trigger(dump_after, dump_when, args.latency_bench.is_some())?;
    pointer_hook::check_holds(&args.pointer_steps().cloned().collect::<Vec<_>>())?;
    args.desktop =desktop::request(install_desktop, uninstall_desktop, prefix).map_err(str::to_string)?;
    Ok(Parsed::Run(Box::new(args)))
}

/// The dump's trigger from `--dump-screen-after` and the `--dump-when`
/// texts: refused for texts with no deadline, or beside `--latency-bench`,
/// whose own quit would race the dump.
fn dump_trigger(after: Option<Duration>, texts: Vec<String>, latency_bench: bool) -> Result<Option<DumpTrigger>, String> {
    match (after, texts.is_empty()) {
        (_, false) if latency_bench => {
            Err("--dump-when can't be given with --latency-bench, which ends the run itself".into())
        }
        (None, false) => Err("--dump-when needs --dump-screen-after, the latest time for the dump".into()),
        (Some(deadline), false) => Ok(Some(DumpTrigger::When { texts, deadline })),
        (Some(at), true) => Ok(Some(DumpTrigger::At(at))),
        (None, true) => Ok(None),
    }
}

/// Prints `message` with the help and exits 2. On Windows a launch with no
/// console, such as a shortcut's, shows the message in a message box too.
fn usage_error(message: &str) -> ! {
    console_output();
    eprintln!("brindle: {message}\n\n{HELP}");
    show_unprinted(&format!("brindle: {message}"));
    std::process::exit(2);
}

/// Ends a launch that can't go on, with `why` on standard error (and in a
/// message box on Windows, for a launch with no console) and exit status 1.
/// For a refusal that isn't about the command line, which [`usage_error`]
/// answers with the usage and status 2.
fn refuse_launch(why: &str) -> ! {
    console_output();
    eprintln!("brindle: {why}");
    show_unprinted(&format!("brindle: {why}"));
    std::process::exit(1);
}

/// Called before printing on a path that exits right after. On Windows,
/// where Brindle is a GUI program with no console of its own, it attaches
/// to the console Brindle was started from. A GUI session never attaches
/// while it runs, so ctrl-c in that console, or closing it, can't end it.
fn console_output() {
    #[cfg(windows)]
    win::attach_parent_console();
}

/// Shows `text`, already printed after [`console_output`], in a message box
/// when the launch has no console for it (on Windows, a Start Menu launch).
/// Elsewhere stderr is all: a desktop launch on Linux has the journal.
fn show_unprinted(text: &str) {
    #[cfg(windows)]
    win::show_unprinted(text);
    #[cfg(not(windows))]
    let _ = text;
}

/// What `-p -` says when standard input is a terminal: it would wait for
/// typing, so it is refused at once.
const STDIN_IS_A_TERMINAL: &str =
    "-p - reads the prompt from standard input, which is a terminal; redirect a file or pipe into it";

/// Reads `-p -`'s prompt from standard input, or the usage error: refused
/// at once when it is a terminal or absent, else at most
/// [`PROMPT_LIMIT`] + 1 bytes read and checked by
/// [`FirstPrompt::from_stdin`]. No window exists yet, so this may block
/// (on a pipe whose writer is slow).
fn read_stdin_prompt() -> Result<FirstPrompt, String> {
    use std::io::{IsTerminal as _, Read as _};
    if stdin_absent() {
        return FirstPrompt::from_stdin(None).map_err(|why| why.to_string());
    }
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Err(STDIN_IS_A_TERMINAL.into());
    }
    let mut bytes = Vec::new();
    stdin
        .lock()
        .take(PROMPT_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("-p -: reading standard input: {e}"))?;
    FirstPrompt::from_stdin(Some(&bytes)).map_err(|why| why.to_string())
}

/// Whether this process has no standard input at all: on Windows a GUI
/// program started with nothing redirected; never on Linux, where a
/// closed one reads as empty.
#[cfg(windows)]
fn stdin_absent() -> bool {
    win::stdin_absent()
}

#[cfg(not(windows))]
fn stdin_absent() -> bool {
    false
}

/// Whether this process runs elevated: from its token on Windows, never on
/// Linux.
#[cfg(windows)]
fn elevation() -> Result<bool, String> {
    win::elevated()
}

#[cfg(not(windows))]
fn elevation() -> Result<bool, String> {
    Ok(false)
}

/// Makes and holds an elevated Brindle's own state directory, for
/// Administrators and SYSTEM only; only Windows has one.
#[cfg(windows)]
fn protect_state_dir(dir: &Path) -> Result<(), String> {
    win::protect_state_dir(dir)
}

#[cfg(not(windows))]
fn protect_state_dir(_: &Path) -> Result<(), String> {
    Ok(())
}

/// The launch's state directory, or the window's notice saying why it has
/// none. An elevated Brindle's own on Windows is made for Administrators
/// and SYSTEM only, and held, before the session lock is taken in it.
fn launch_state_dir() -> Result<PathBuf, String> {
    let mut env = session::StateEnv::read();
    match elevation() {
        Ok(elevated) => env.elevated = elevated,
        Err(why) if session::depends_on_elevation(&env) => return Err(session::unknown_elevation_notice(&why)),
        // A named directory is used whatever the level.
        Err(_) => {}
    }
    let dir = session::state_dir(&env).ok_or_else(|| session::NO_STATE_DIR.to_string())?;
    if session::is_elevated_default(&env) {
        protect_state_dir(&dir).map_err(|why| session::elevated_dir_notice(&why))?;
    }
    Ok(dir)
}

/// What `--install-desktop` and `--uninstall-desktop` write the icon from
/// (`themed-app-icon` decision 9): the config's global theme (the default
/// theme when there is no config file, which the install doesn't create,
/// or a bad one, as a launch falls back), and on Windows the state
/// directory an unelevated launch would use, for the generated icons.
fn desktop_install(stand_in: Option<PathBuf>) -> desktop::Install {
    let path = Config::path();
    let theme = if path.exists() { Config::load_or_default(&path).0.theme(None) } else { theme::Theme::default() };
    let elevated = elevation();
    let mut env = session::StateEnv::read();
    env.elevated = elevated.as_ref().is_ok_and(|elevated| *elevated);
    let state_dir = session::state_dir(&env);
    desktop::Install {
        icon: icon::model::AppIcon::for_theme(&theme),
        stand_in,
        icons_dir: icon::model::shortcut_icon_dir(elevated, state_dir.as_deref()),
    }
}

fn unescape(s: &str) -> String {
    s.replace("\\r", "\r").replace("\\n", "\n").replace("\\e", "\x1b").replace("\\t", "\t")
}

/// Opens Brindle's window on what `launch` asks for. `origin` is this
/// Brindle's id in its tabs' layouts ([`layout::origin_id`]). gpui opens
/// windows asynchronously: the task ends with the window, or `None` when it
/// failed to open (logged).
pub fn open_window(
    launch: Launch,
    origin: gpui::SharedString,
    cx: &mut App,
) -> gpui::Task<Option<gpui::WindowHandle<Workspace>>> {
    let (mut width, mut height, mut maximized) = (1000.0, 660.0, false);
    if let Launch::Restore(state) = &launch {
        width = state.width.unwrap_or(width).max(session::MIN_SIZE.0);
        height = state.height.unwrap_or(height).max(session::MIN_SIZE.1);
        maximized = state.maximized;
    }
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    let options = WindowOptions {
        window_bounds: Some(if maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some("Brindle".into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_background: WindowBackgroundAppearance::Opaque,
        window_decorations: Some(WindowDecorations::Client),
        window_min_size: Some(size(px(360.0), px(200.0))),
        app_id: Some("brindle".into()),
        ..Default::default()
    };
    // Zones start their agents on the terminal server.
    let starts = zone_view::Starts::Server;
    let opening = cx.open_window(options, |window, cx| {
        // The app icon from the start (`themed-app-icon`): Windows only.
        icon::AppIconState::apply_to(window, cx);
        cx.new(|cx| Workspace::new(launch, origin, starts, window, cx))
    });
    cx.spawn(async move |cx| match opening.await {
        Ok(handle) => {
            cx.update(|cx| cx.activate(true));
            Some(handle)
        }
        Err(err) => {
            log::error!("failed to open window: {err:#}");
            None
        }
    })
}

/// The queue of config reloads ([`request_config_reload`]), which one
/// worker task takes in request order ([`start_config_reloads`],
/// design.md decision 4).
struct ConfigReloads(futures::channel::mpsc::UnboundedSender<Reload>);

impl Global for ConfigReloads {}

/// One request to read the config again.
struct Reload {
    /// The profiles the settings dialog renamed.
    renames: Vec<(String, String)>,
    /// Told once the config read for this request has been applied.
    applied: Option<futures::channel::oneshot::Sender<()>>,
}

/// Asks for the config file to be read again and applied to every window,
/// after the reloads asked for before. `renames` are profiles renamed in
/// the settings dialog, whose open tabs follow the new name. It returns at
/// once: the worker reads the file off the UI thread, and applies it
/// outside any window's update, so a window's own handler can ask.
pub(crate) fn request_config_reload(renames: Vec<(String, String)>, cx: &mut App) {
    send_reload(Reload { renames, applied: None }, cx);
}

/// [`request_config_reload`], answered once the file has been read and
/// applied, so that what is sent after it comes after the new config's rules.
/// The answer is an error where no worker runs.
pub(crate) fn request_config_reload_then(cx: &mut App) -> futures::channel::oneshot::Receiver<()> {
    let (applied, then) = futures::channel::oneshot::channel();
    send_reload(Reload { renames: Vec::new(), applied: Some(applied) }, cx);
    then
}

fn send_reload(reload: Reload, cx: &mut App) {
    if let Some(reloads) = cx.try_global::<ConfigReloads>() {
        reloads.0.unbounded_send(reload).ok();
    }
}

/// Starts the config reload worker: one foreground task that takes a
/// request with whatever else is queued by then, reads the file once on the
/// background executor, and applies it. One worker keeps reloads in order,
/// so a slow read never lands after a newer one, and the queue holds at
/// most what came during one read (`process R9`). It reads the file the
/// settings name ([`Settings::config_path`]), which every reload keeps.
fn start_config_reloads(cx: &mut App) {
    use futures::StreamExt as _;

    let (requests, mut queued) = futures::channel::mpsc::unbounded::<Reload>();
    cx.set_global(ConfigReloads(requests));
    let path = Settings::get(cx).config_path().to_path_buf();
    cx.spawn(async move |cx| {
        while let Some(first) = queued.next().await {
            let mut batch = vec![first];
            while let Ok(more) = queued.try_recv() {
                batch.push(more);
            }
            let (renames, applied): (Vec<_>, Vec<_>) = batch.into_iter().map(|reload| (reload.renames, reload.applied)).unzip();
            let renames = merge_renames(renames);
            let path = path.clone();
            let (config, report) = cx.background_executor().spawn(async move { Config::load_or_default(&path) }).await;
            cx.update(|cx| apply_config(config, report, &renames, cx));
            for applied in applied.into_iter().flatten() {
                applied.send(()).ok();
            }
        }
    })
    .detach();
}

/// The app icon after the config's theme was applied: the windows take the
/// chrome's (unchanged during a preview, which a reload ends), the
/// launchers the config's global theme.
fn apply_icon_theme(cx: &mut App) {
    let chrome = Settings::chrome_theme(cx).clone();
    icon::AppIconState::window_theme(&chrome, cx);
    let theme = Settings::get(cx).config.theme(None);
    icon::AppIconState::config_theme(&theme, cx);
}

/// How often the downloads of sent files are swept while Brindle runs.
const DOWNLOAD_SWEEPS: Duration = Duration::from_secs(24 * 60 * 60);

/// Sweeps the downloads of the files agents sent now and once a day (OpenSpec
/// change `agents-sent-files`, decision 8), on the background executor, with
/// the keep time that the config has by then.
fn sweep_downloads(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            let settings = cx.update(|cx| {
                let settings = Settings::get(cx);
                Some((settings.sessions_dir()?.clone(), settings.config.agent.keep_days()))
            });
            let Some((dir, keep_days)) = settings else { return };
            cx.background_executor().spawn(async move { agent::sweep_downloads(&dir, keep_days, SystemTime::now()) }).await;
            cx.background_executor().timer(DOWNLOAD_SWEEPS).await;
        }
    })
    .detach();
}

/// Binds the keys, and adds the config's keybindings that couldn't be bound
/// to the window's config line.
fn bind_keys(cx: &mut App) {
    let findings = actions::bind_keys(cx);
    cx.update_global(|settings: &mut Settings, _| settings.add_binding_findings(findings));
}

/// Gives every server the permission rules of the agent sessions that no window
/// has there (`agents-permission-rules`, decision 8), at the launch, since the
/// config may have changed while Brindle was closed, and at each reload. None
/// is connected to for it.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(unused_variables))]
fn give_server_rules(settings: &Settings) {
    #[cfg(any(target_os = "linux", windows))]
    server::client::give_rules(agent::rules::for_servers(settings));
}

/// Applies a config read from the file to every window. `renames` are
/// profiles renamed in the settings dialog, whose open tabs follow the new
/// name.
fn apply_config(config: Config, report: ConfigReport, renames: &[(String, String)], cx: &mut App) {
    let settings = Settings::get(cx);
    let (zoom, notices, path) = (settings.zoom, settings.notices().to_vec(), settings.config_path().to_path_buf());
    let opener = settings.link_opener().clone();
    let folder_opener = settings.folder_opener().clone();
    let sessions_dir = settings.sessions_dir().cloned();
    let state_dir = settings.state_dir().map(Path::to_path_buf);
    let mut settings = Settings::reloaded(config, report, path, settings, cx)
        .with_notices(notices)
        .with_link_opener(opener)
        .with_folder_opener(folder_opener)
        .with_sessions_dir(sessions_dir)
        .with_state_dir(state_dir);
    settings.zoom = zoom;
    let previous = Settings::get(cx);
    // Said once in each window, which also shows what is wrong with a list on
    // its config line (`agents-permission-rules`, decisions 6 and 9).
    let rule_notices = settings.rule_notices(Some(previous));
    give_server_rules(&settings);
    cx.set_global(settings);
    // A renamed profile's remembered option values go with it, once for
    // every window (`agents-option-memory`, decision 8).
    if !renames.is_empty() && cx.has_global::<session::AgentOptionsStore>() {
        cx.update_global(|store: &mut session::AgentOptionsStore, _| store.rename(renames));
    }
    Settings::apply_ui_theme(cx);
    apply_icon_theme(cx);
    bind_keys(cx);
    for window in cx.windows() {
        if let Some(window) = window.downcast::<Workspace>() {
            window
                .update(cx, |workspace, _, cx| {
                    workspace.apply_config(renames, cx);
                    workspace.show_notices(&rule_notices, cx);
                })
                .ok();
        }
    }
    keep_hosts_connected(cx);
    cx.refresh_windows();
}

/// Keeps the remote endpoints' states in the [`Hosts`] global, for the
/// sessions palette (design.md decision 11): every remote connection reports
/// its changes on a channel this drains on the UI thread, so nothing polls
/// them. Then connects to the endpoints of the profiles that connect at
/// launch, on every launch (`--no-restore` included). Before any window
/// opens, so the restored tabs' connections report too.
fn watch_hosts(cx: &mut App) {
    cx.set_global(Hosts::default());
    #[cfg(any(target_os = "linux", windows))]
    {
        use futures::StreamExt as _;

        let (reported, mut reports) = futures::channel::mpsc::unbounded();
        server::client::watch_hosts(move |host, conn, state| {
            reported.unbounded_send((host.clone(), conn, state)).ok();
        });
        cx.spawn(async move |cx| {
            while let Some(report) = reports.next().await {
                // What has come meanwhile, applied in one update.
                let mut batch = vec![report];
                while let Ok(report) = reports.try_recv() {
                    batch.push(report);
                }
                cx.update(|cx| {
                    let changed = cx.update_global(|hosts: &mut Hosts, _| hosts.apply_all(batch));
                    if changed {
                        hosts_changed(cx);
                    }
                });
            }
        })
        .detach();
    }
    keep_hosts_connected(cx);
}

/// Keeps the endpoints of the config's profiles that connect at launch
/// connected, and lets go of those it no longer names (a reload).
fn keep_hosts_connected(cx: &mut App) {
    let eager = reattach::eager_hosts(&Settings::get(cx).config);
    let changed = cx.update_global(|hosts: &mut Hosts, _| hosts.want(&eager));
    #[cfg(any(target_os = "linux", windows))]
    server::client::keep_connected(eager);
    if changed {
        hosts_changed(cx);
    }
}

/// Tells every window the endpoints' states changed.
fn hosts_changed(cx: &mut App) {
    for window in cx.windows() {
        if let Some(window) = window.downcast::<Workspace>() {
            window.update(cx, |workspace, window, cx| workspace.hosts_changed(window, cx)).ok();
        }
    }
}

fn config_mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Reloads the config whenever the file the settings name
/// ([`Settings::config_path`]) changes on disk: stats it once a second on
/// the background executor.
fn watch_config(cx: &mut App) {
    let path = Settings::get(cx).config_path().to_path_buf();
    cx.spawn(async move |cx| {
        let stat = |path: PathBuf| async move { config_mtime(&path) };
        let mut last = cx.background_executor().spawn(stat(path.clone())).await;
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let now = cx.background_executor().spawn(stat(path.clone())).await;
            if now != last {
                last = now;
                log::info!("config changed, reloading");
                cx.update(|cx| request_config_reload(Vec::new(), cx));
            }
        }
    })
    .detach();
}

/// A later launch's request, handed from the instance socket's thread to
/// the UI thread.
struct Forwarded {
    request: instance::Request,
    /// For `--attach`: the server's sessions, listed on the socket's thread;
    /// [`Listing::Skipped`] otherwise.
    listing: Listing,
    reply: std::sync::mpsc::Sender<instance::Answer>,
}

/// Why a later launch's request opens nothing.
#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    /// Its profile can't open its tab: a usage error for the launch.
    Usage(workspace::LaunchRefusal),
    /// It asks for something this Brindle can't open, or with values the
    /// command line refuses ([`instance::Unasked`]).
    Unasked(instance::Unasked),
}

impl Refusal {
    fn answer(self) -> instance::Answer {
        match self {
            Self::Usage(refusal) => instance::Answer::Usage(refusal.to_string()),
            Self::Unasked(instance::Unasked::Refused(why)) => instance::Answer::Refused(why),
            Self::Unasked(instance::Unasked::Usage(why)) => instance::Answer::Usage(why),
        }
    }
}

/// Opens later launches' requests in `window` and raises it.
fn take_launches(
    window: gpui::WindowHandle<Workspace>,
    mut requests: futures::channel::mpsc::UnboundedReceiver<Forwarded>,
    cx: &mut App,
) {
    use futures::StreamExt as _;
    cx.spawn(async move |cx| {
        while let Some(Forwarded { request, listing, reply }) = requests.next().await {
            // `brindle secret`: carried out while secrets are unlocked, off
            // the UI thread; nothing opens and the window stays where it is.
            let shut_down = || secrets::store::StoreError::Failed("secrets were shut down".into());
            match request.asked() {
                Ok(instance::Forward::Secret(secrets::cli::SecretAsk::Write(secret))) => {
                    let carried = cx.update(|cx| secrets::Secrets::carry_out(secret, cx));
                    let done = carried.await.unwrap_or_else(|_| Err(shut_down()));
                    reply.send(instance::secret_reply(done)).ok();
                    continue;
                }
                Ok(instance::Forward::Secret(secrets::cli::SecretAsk::List)) => {
                    let listing = cx.update(secrets::Secrets::list_for_request);
                    let listed = listing.await.unwrap_or_else(|_| Err(shut_down()));
                    reply.send(instance::list_reply(listed)).ok();
                    continue;
                }
                Ok(
                    instance::Forward::Raise
                    | instance::Forward::Terminal(_)
                    | instance::Forward::Agent(_)
                    | instance::Forward::Attach(_),
                )
                | Err(_) => {}
            }
            let answer = window
                .update(cx, |ws, window, cx| {
                    let settings = Settings::get(cx);
                    match forwarded_launch(&request, &listing, &settings.config, settings.has_config_error()) {
                        Ok(launch) => {
                            if let Some(launch) = launch {
                                ws.open(launch, window, cx);
                            }
                            notify::activation::raise(window, request.activation_token.as_deref(), cx);
                            instance::Answer::Accepted
                        }
                        Err(refusal) => {
                            log::warn!("refused a launch: {refusal:?}");
                            refusal.answer()
                        }
                    }
                })
                .unwrap_or_else(|_| instance::Answer::Refused("Brindle's window is gone".into()));
            reply.send(answer).ok();
        }
    })
    .detach();
}

/// What a later launch's request opens: nothing for a plain launch, which
/// only raises the window. Its profile is checked against `config`, the
/// one the tab would open with (`config_error`: it failed to load, so the
/// defaults apply), and a refused one opens nothing.
fn forwarded_launch(
    request: &instance::Request,
    listing: &Listing,
    config: &Config,
    config_error: bool,
) -> Result<Option<Launch>, Refusal> {
    match request.asked().map_err(Refusal::Unasked)? {
        instance::Forward::Raise => Ok(None),
        instance::Forward::Attach(session) => {
            Ok(Some(Launch::Attach { session, target: Box::new(listing.attach_target(session)) }))
        }
        instance::Forward::Terminal(launch) => {
            let profile = workspace::profile_for(config, TabKind::Terminal, launch.profile.as_deref(), config_error)
                .map_err(Refusal::Usage)?;
            // A command starts where it was typed, unless `-d` says
            // otherwise.
            let cwd = launch.cwd.or_else(|| launch.command.as_ref().and(request.launch_dir.clone()));
            // A launch command never asks for a directory (`Scripted`).
            let with = launch.command.map_or(LaunchWith::Scripted, |c| LaunchWith::Command(c.program, c.args));
            Ok(Some(Launch::Request(LaunchRequest { profile, with, cwd })))
        }
        instance::Forward::Agent(launch) => {
            let profile = agent_profile(config, &launch, config_error).map_err(Refusal::Usage)?;
            // `-d` was made absolute where the launch ran; without it, the
            // profile's `cwd`, else that directory.
            let with = LaunchWith::Agent {
                launched_in: request.launch_dir.clone(),
                first: launch.first_prompt(),
                choose: launch.choose,
                options: launch.options.clone(),
            };
            Ok(Some(Launch::Request(LaunchRequest { profile, with, cwd: launch.cwd })))
        }
        // [`take_launches`] carries these out before it gets here.
        instance::Forward::Secret(_) => {
            Err(Refusal::Unasked(instance::Unasked::Refused("a secret request opens no tab".into())))
        }
    }
}

/// The profile a launch that opens its own tab opens with: a terminal
/// launch's, checked against `config` ([`workspace::profile_for`]), else
/// the default one.
fn launch_profile(asked: &Asked, config: &Config, config_error: bool) -> Result<usize, workspace::LaunchRefusal> {
    match asked {
        Asked::Terminal(launch) => {
            workspace::profile_for(config, TabKind::Terminal, launch.profile.as_deref(), config_error)
        }
        Asked::Agent(launch) => agent_profile(config, launch, config_error),
        Asked::Window | Asked::Attach(_) => Ok(config.default_profile_index()),
    }
}

/// The profile an agent launch opens with, checked against `config`
/// ([`workspace::profile_for`]), and refused when its `options` and the
/// launch's `-o` values together name more than [`MAX_LAUNCH_OPTIONS`]
/// keys (OpenSpec change `agents-option-flags` decision 5): the one check
/// for a launch that opens its own tab and one handed to a running Brindle.
fn agent_profile(config: &Config, launch: &AgentLaunch, config_error: bool) -> Result<usize, workspace::LaunchRefusal> {
    let index = workspace::profile_for(config, TabKind::Agent, launch.profile.as_deref(), config_error)?;
    let profile = &config.profiles[index];
    // The keys the two layers name before the bound trims them; the
    // remembered values never fail a launch (`agents-option-memory`
    // decision 8): the merged list drops them first.
    let (options, dropped) = agent::spawn::layered(profile, &[], launch.options());
    let named = options.len() + dropped;
    if named > MAX_LAUNCH_OPTIONS {
        return Err(workspace::LaunchRefusal::TooManyOptions { profile: profile.name.clone(), named });
    }
    Ok(index)
}

/// What a launch opens ([`startup_launch`]).
struct Startup {
    /// What the [`reattach::Detached`] global starts with: the restored
    /// zones take theirs from it, and the rest open as tabs.
    detached: Vec<SessionInfo>,
    /// The window's first content.
    first: Launch,
    /// The tab opened after it, active: the asked tab, behind a restore.
    then: Option<Launch>,
}

/// What a launch opens, given this machine's `listing`, the `recorded`
/// window (the state file's windows merged), whether it `restoring`, the
/// tab it `asked` for (`brindle terminal`'s, or `--attach`'s session) and
/// the `profile` a default tab opens with (design.md decision 3).
///
/// When restoring, `detached` is the listed sessions that are detached and
/// aren't `--attach`'s. The restore is `recorded` without the zones whose
/// session isn't among them; when the listing failed (or was skipped)
/// nothing tells a lost zone from a live one, so every zone is kept and
/// nothing is detached. The asked tab comes after a restore, and without
/// one it is the window's first content, else a default-profile tab is.
fn startup_launch(
    listing: &Listing,
    recorded: Option<WindowState>,
    restoring: bool,
    asked: Option<Opening>,
    profile: usize,
) -> Startup {
    let attach = match &asked {
        Some(Opening::Attach(session)) => Some(*session),
        Some(Opening::Tab(_)) | None => None,
    };
    let detached: Vec<SessionInfo> = match listing {
        Listing::Listed(sessions) if restoring => {
            sessions.iter().filter(|s| !s.attached && Some(s.session) != attach).cloned().collect()
        }
        Listing::Listed(_) | Listing::Failed(_) | Listing::Skipped => Vec::new(),
    };
    let restored = if restoring {
        match listing {
            Listing::Listed(_) => {
                // A local copy: the global is the shell's to set.
                let alive = reattach::Detached::new(detached.clone());
                recorded.and_then(|window| session::drop_lost_zones(window, |recorded| alive.has(recorded)))
            }
            Listing::Failed(_) | Listing::Skipped => recorded,
        }
    } else {
        None
    };
    let asked = asked.map(|asked| match asked {
        Opening::Attach(session) => Launch::Attach { session, target: Box::new(listing.attach_target(session)) },
        Opening::Tab(request) => Launch::Request(request),
    });
    match restored {
        Some(window) => Startup { detached, first: Launch::Restore(window), then: asked },
        None => Startup {
            detached,
            first: asked.unwrap_or_else(|| Launch::Request(LaunchRequest::profile(profile))),
            then: None,
        },
    }
}

/// The launch listing's fault switch, which [`launch_listing`] reads and
/// [`fault_switches`] lists.
const LAUNCH_LISTING: &str = "BRINDLE_TEST_LAUNCH_LISTING";

/// The fault switches (`process R20`) this build honours, as
/// `--list-fault-switches` prints them: all five in a debug build, none in a
/// release build, which never reads them.
fn fault_switches() -> &'static [&'static str] {
    if cfg!(debug_assertions) {
        &[
            zone_feed::SINK_PANIC,
            LAUNCH_LISTING,
            server::SESSION_START_DELAY,
            secrets::store::stand_in::SWITCH,
            session_env::BASE_ENV_SWITCH,
        ]
    } else {
        &[]
    }
}

/// The saved "holds a Brindle secret" flag (OpenSpec change
/// `secrets-unlock-on-request`, review S5): the file `name` in `state_dir`,
/// written as the other state files are (private, in one step); in memory
/// with no state directory.
fn held_flag(state_dir: Option<&Path>, name: &'static str) -> secrets::store::held_flag::HeldFlag {
    match state_dir {
        Some(dir) => {
            let file = session::StateFile::new(dir.to_path_buf(), name);
            let path = file.path();
            secrets::store::held_flag::HeldFlag::file(path, move |text| file.write(text, file.ticket()))
        }
        None => secrets::store::held_flag::HeldFlag::memory(None),
    }
}

/// Installs the instance's secrets (OpenSpec change `env-secrets`): over
/// the operating system's store, or the `BRINDLE_TEST_SECRET_STORE`
/// stand-in in a debug build, which alone reads it (`process R20`). The
/// stand-in's run hears no real workstation lock, only the
/// `simulate_workstation_lock` action. A fixture that can't be read ends
/// the run, so a case never runs against the real store by mistake.
fn install_secrets(state_dir: Option<&Path>, cx: &mut App) {
    #[cfg(debug_assertions)]
    let switch = std::env::var(secrets::store::stand_in::SWITCH).ok();
    #[cfg(not(debug_assertions))]
    let switch: Option<String> = None;
    let flag = |name| held_flag(state_dir, name);
    let store = match secrets::store::Store::for_run(cfg!(debug_assertions), switch.as_deref(), flag) {
        Ok(store) => store,
        Err(error) => {
            console_output();
            eprintln!("brindle: {error}");
            std::process::exit(1);
        }
    };
    let locks =
        if store.as_stand_in().is_some() { futures::channel::mpsc::unbounded().1 } else { secrets::session_lock::watch() };
    secrets::Secrets::install(store, locks, cx);
    cx.on_action(|_: &actions::SimulateWorkstationLock, cx| secrets::Secrets::simulate_workstation_lock(cx));
}

/// `BRINDLE_TEST_LAUNCH_LISTING` (debug builds only, `process R20`): what
/// the e2e cases make the launch's listing do.
#[cfg(debug_assertions)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TestListing {
    /// Wait this long, then list.
    Delay(Duration),
    /// Fail without listing.
    Fail,
}

/// The test switch's value: `fail`, or a whole number of milliseconds to
/// wait; anything else, or nothing, leaves the listing alone.
#[cfg(debug_assertions)]
fn test_listing(value: Option<&str>) -> Option<TestListing> {
    match value? {
        "fail" => Some(TestListing::Fail),
        millis if !millis.is_empty() && millis.bytes().all(|b| b.is_ascii_digit()) => {
            millis.parse().ok().map(|millis| TestListing::Delay(Duration::from_millis(millis)))
        }
        _ => None,
    }
}

/// The rename lists of the config reloads taken in one turn, as one list
/// in request order: a profile renamed `a`→`b`, then `b`→`c`, stays two
/// steps, applied in turn.
fn merge_renames(batch: Vec<Vec<(String, String)>>) -> Vec<(String, String)> {
    batch.into_iter().flatten().collect()
}

/// The running terminal server's (`local`'s) sessions, attached or not:
/// none when no server runs (none is started), [`Listing::Failed`] when
/// listing fails (logged). It blocks (see
/// `server::client::running_sessions`), so it runs on the `launch-list`
/// thread and the instance listener's, never the UI thread.
fn running_sessions(local: &server::LocalServer) -> Listing {
    #[cfg(any(target_os = "linux", windows))]
    match server::client::running_sessions(local, Duration::from_secs(2)) {
        Ok(sessions) => Listing::Listed(sessions),
        Err(why) => {
            log::warn!("not attaching detached sessions: {why:#}");
            Listing::Failed(format!("{why:#}"))
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = local;
        Listing::Listed(Vec::new())
    }
}

/// What a launch reads before its window opens ([`read_launch`]).
struct LaunchReads {
    listing: Listing,
    /// The state file's windows merged into one, when restoring; `None`
    /// when it is missing, unusable (logged) or has no tabs.
    recorded: Option<WindowState>,
}

/// The launch's blocking reads, on the `launch-list` thread: this machine's
/// sessions when the launch restores or attaches, and the recorded window
/// when it restores (from the state directory `restore_from` names).
fn read_launch(restore_from: Option<&Path>, attach: bool, local: &server::LocalServer) -> LaunchReads {
    let listing = if restore_from.is_some() || attach { launch_listing(local) } else { Listing::Skipped };
    let recorded = restore_from.and_then(recorded_window);
    LaunchReads { listing, recorded }
}

/// [`running_sessions`], slowed or failed by `BRINDLE_TEST_LAUNCH_LISTING`
/// in debug builds.
fn launch_listing(local: &server::LocalServer) -> Listing {
    #[cfg(debug_assertions)]
    match test_listing(std::env::var(LAUNCH_LISTING).ok().as_deref()) {
        Some(TestListing::Fail) => {
            let why = format!("{LAUNCH_LISTING}=fail");
            log::warn!("not attaching detached sessions: {why}");
            return Listing::Failed(why);
        }
        // The fault injector's delay, not a wait for a condition.
        Some(TestListing::Delay(delay)) => std::thread::sleep(delay),
        None => {}
    }
    running_sessions(local)
}

/// The windows recorded in `state_dir`, merged into the one window Brindle
/// has; `None` when the state file is missing, unusable (logged) or has no
/// tabs.
fn recorded_window(state_dir: &Path) -> Option<WindowState> {
    match session::load(state_dir) {
        Ok(state) => session::merge_windows(state?.windows),
        Err(why) => {
            log::warn!("{why}");
            None
        }
    }
}

/// Runs [`read_launch`] on a thread named `launch-list` and answers on the
/// returned channel. When no thread can be started, the reads run here, on
/// the main thread before GPUI starts, where nothing waits on them yet
/// (design.md decision 1).
fn start_launch_reads(
    restore_from: Option<&Path>,
    attach: bool,
    local: &server::LocalServer,
) -> futures::channel::oneshot::Receiver<LaunchReads> {
    let (answer, answered) = futures::channel::oneshot::channel();
    let (dir, listed) = (restore_from.map(Path::to_path_buf), local.clone());
    let spawned = std::thread::Builder::new().name("launch-list".into()).spawn(move || {
        answer.send(read_launch(dir.as_deref(), attach, &listed)).ok();
    });
    match spawned {
        Ok(_) => answered,
        Err(error) => {
            log::warn!("no launch-list thread ({error}): listing sessions before the window can start");
            let (answer, answered) = futures::channel::oneshot::channel();
            answer.send(read_launch(restore_from, attach, local)).ok();
            answered
        }
    }
}

/// For a restoring launch: connects, on background threads, to the remote
/// endpoints of the restored zones and of the profiles that connect at
/// launch (which [`watch_hosts`] keeps connected whether or not the launch
/// restores); on each one's first listing, attaches its detached sessions
/// that nothing restored as tabs at the end ([`Workspace::attach_swept`],
/// design.md decision 10).
fn sweep_launch_hosts(window: gpui::WindowHandle<Workspace>, cx: &mut App) {
    #[cfg(any(target_os = "linux", windows))]
    {
        use futures::StreamExt as _;

        let restored = window.update(cx, |ws, _, _| ws.restored_hosts().to_vec()).unwrap_or_default();
        let hosts = reattach::launch_hosts(&restored, &Settings::get(cx).config);
        if hosts.is_empty() {
            return;
        }
        let (listed, mut listings) = futures::channel::mpsc::unbounded();
        for host in hosts {
            let (listed, local) = (listed.clone(), server::LocalServer::get(cx).clone());
            let spawned = std::thread::Builder::new().name("launch-connect".into()).spawn(move || {
                let named = host.clone();
                let hook: server::client::ListingHook = Box::new(move |sessions| {
                    listed.unbounded_send((named, sessions)).ok();
                });
                server::client::when_listed(&host, &local, hook);
            });
            if let Err(error) = spawned {
                log::warn!("not connecting at launch: {error}");
            }
        }
        // Ends once every hook has run or was dropped with its connection.
        drop(listed);
        cx.spawn(async move |cx| {
            while let Some((host, sessions)) = listings.next().await {
                window.update(cx, |ws, window, cx| ws.attach_swept(host, sessions, window, cx)).ok();
            }
        })
        .detach();
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    let _ = (window, cx);
}

/// Writes the session state when it changes (off the UI thread), and sends
/// changed tab layouts to the terminal server, both checked once a second;
/// and writes the state once
/// more, synchronously, when Brindle quits, after each window still open
/// has recorded itself and left its terminals' sessions (`Workspace::quit`).
/// The quit writes even a state the tick already took: the exit ends the
/// tick's background write if it hasn't landed (issue #204).
fn record_session(state_dir: Option<PathBuf>, cx: &mut App) {
    let state_dir_for_recent = state_dir.clone();
    fn pending(file: &session::StateFile, cx: &mut App, decide: fn(&mut SessionStore) -> PendingWrite) -> Option<String> {
        let outcome = cx.update_global(|store: &mut SessionStore, _| {
            if store.is_owner() { decide(store) } else { PendingWrite::Nothing }
        });
        match outcome {
            PendingWrite::Write(text) => Some(text),
            PendingWrite::Unserializable(err) => {
                log::warn!("not writing session state to {}: it can't be serialized: {err}", file.path().display());
                None
            }
            PendingWrite::Nothing | PendingWrite::StillUnserializable => None,
        }
    }
    fn write(file: &session::StateFile, text: &str, ticket: u64) {
        if let Err(err) = file.write(text, ticket) {
            log::warn!("could not write session state to {}: {err}", file.path().display());
        }
    }
    // One ordering for the tick's background writes and the last one. No
    // state directory, no file: the layouts still go to the server.
    let file = state_dir.map(|dir| Arc::new(session::StateFile::new(dir, session::FILE_NAME)));
    let ticking = file.clone();
    let options_file = state_dir_for_recent.clone().map(|dir| Arc::new(session::StateFile::new(dir, agent_options::FILE_NAME)));
    let options_ticking = options_file.clone();
    let recent_file = state_dir_for_recent.map(|dir| Arc::new(session::StateFile::new(dir, recent_dirs::FILE_NAME)));
    let recent_ticking = recent_file.clone();
    cx.spawn(async move |cx| {
        let mut ticks = 0u32;
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            ticks = ticks.wrapping_add(1);
            // Each window's tabs keep their sessions' layouts current on
            // the same tick: a throttle, changes only (`send_layouts`).
            cx.update(|cx| {
                for window in cx.windows() {
                    if let Some(window) = window.downcast::<Workspace>() {
                        window.read_with(cx, |ws, cx| ws.send_layouts(cx)).ok();
                    }
                }
            });
            let Some(ticking) = &ticking else { continue };
            let text = cx.update(|cx| pending(ticking, cx, SessionStore::pending_write));
            if let Some(text) = text {
                let (file, ticket) = (ticking.clone(), ticking.ticket());
                cx.background_executor().spawn(async move { write(&file, &text, ticket) }).detach();
            }
            if let Some(recent_file) = recent_ticking.as_ref().filter(|_| ticks.is_multiple_of(2)) {
                let text = cx.update(|cx| cx.update_global(|store: &mut session::RecentStore, _| store.pending_write()));
                // Every other tick (2 s), and only a change.
                if let Some(text) = text {
                    let (file, ticket) = (recent_file.clone(), recent_file.ticket());
                    cx.background_executor().spawn(async move { write(&file, &text, ticket) }).detach();
                }
            }
            // The remembered option values, as the recent directories: every
            // other tick, and only a change.
            if let Some(options_file) = options_ticking.as_ref().filter(|_| ticks.is_multiple_of(2)) {
                let text = cx.update(|cx| cx.update_global(|store: &mut session::AgentOptionsStore, _| store.pending_write()));
                if let Some(text) = text {
                    let (file, ticket) = (options_file.clone(), options_file.ticket());
                    cx.background_executor().spawn(async move { write(&file, &text, ticket) }).detach();
                }
            }
        }
    })
    .detach();
    cx.on_app_quit(move |cx| {
        // The windows still open now are the ones to keep. Each detaches
        // its tabs' sessions (`brindle terminal -e` ones close) itself, every debug run's
        // included, rather than leaving it to the terminals' drops, which
        // on Windows don't run before the exit. A window that closed did
        // so as it closed.
        for window in cx.windows() {
            if let Some(window) = window.downcast::<Workspace>() {
                window.update(cx, |ws, window, cx| ws.quit(window, cx)).ok();
            }
        }
        // A tick's write still in flight holds the file's lock through its
        // rename, so this waits for it, and this ticket is newer than any
        // the ticks took, so one of theirs that takes the lock after this
        // one is skipped.
        if let Some(file) = &file
            && let Some(text) = pending(file, cx, SessionStore::final_write)
        {
            write(file, &text, file.ticket());
        }
        // The recent directories, last: the windows above recorded their zones'.
        if let Some(file) = &recent_file
            && let Some(text) = cx.update_global(|store: &mut session::RecentStore, _| store.final_write())
        {
            write(file, &text, file.ticket());
        }
        // The remembered option values, after the windows' zones took
        // their last confirmed choices.
        if let Some(file) = &options_file
            && let Some(text) = cx.update_global(|store: &mut session::AgentOptionsStore, _| store.final_write())
        {
            write(file, &text, file.ticket());
        }
        async {}
    })
    .detach();
}

/// Takes `state_dir`'s session lock, making this process the instance, or
/// hands a launch that isn't a debug run to the running instance and exits.
/// `None` when another Brindle holds the lock and this one runs beside it.
fn session_lock(state_dir: &Path, args: &Args) -> Option<session::Lock> {
    match session::Lock::acquire(state_dir) {
        Ok(lock) => Some(lock),
        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock && !args.is_debug_run() => {
            let request = args.instance_request(
                std::env::current_dir().ok(),
                instance::launch_token(
                    std::env::var("XDG_ACTIVATION_TOKEN").ok(),
                    std::env::var("DESKTOP_STARTUP_ID").ok(),
                ),
            );
            let line = request.encode();
            if let Err(why) = instance::fits(&line) {
                console_output();
                eprintln!("brindle: {why}");
                show_unprinted(&why);
                std::process::exit(1);
            }
            let refused = match instance::forward(state_dir, &request) {
                // A launch asks for no list; a list answer took it all the
                // same.
                Ok(instance::Answer::Accepted | instance::Answer::Listed(_)) => std::process::exit(0),
                Ok(instance::Answer::Usage(why)) => {
                    console_output();
                    eprintln!("brindle: {why}");
                    show_unprinted(&why);
                    std::process::exit(2);
                }
                Ok(instance::Answer::Refused(why)) | Err(why) => why,
            };
            // The running Brindle may have quit meanwhile.
            match session::Lock::acquire(state_dir) {
                Ok(lock) => {
                    log::info!("the running Brindle went away ({refused}); starting");
                    Some(lock)
                }
                Err(_) => {
                    let refused = instance::refusal_text(request.kind.as_deref(), &refused);
                    console_output();
                    eprintln!("brindle: {refused}");
                    show_unprinted(&refused);
                    std::process::exit(1);
                }
            }
        }
        Err(err) => {
            log::info!(
                "another Brindle owns the session in {} ({err}); not restoring or recording",
                state_dir.display()
            );
            None
        }
    }
}

fn main() {
    // The background indicator's process runs before anything else: no
    // config, instance lock or GPUI (OpenSpec change `server-tray-indicator`).
    let raw: Vec<String> = std::env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned()).collect();
    if let Some(request) = tray::request(&raw) {
        match request {
            Ok(request) => std::process::exit(tray::run(&request)),
            Err(why) => usage_error(&why),
        }
    }
    let started = Instant::now();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("brindle=info,warn"))
        .init();
    let mut args = parse_args();
    // `-p -`: the prompt is read here, before the config, the hand-off or
    // any window, so a refusal opens nothing.
    if let Asked::Agent(AgentLaunch { prompt: Some(prompt @ PromptArg::Stdin), .. }) = &mut args.asked {
        match read_stdin_prompt() {
            Ok(text) => *prompt = PromptArg::Text(text),
            Err(why) => usage_error(&why),
        }
    }
    if let Some(path) = &args.config {
        // SAFETY: single-threaded at this point, before anything reads the
        // config.
        unsafe { std::env::set_var("BRINDLE_CONFIG", path) };
    }
    // Tests' stand-in for the user's data directory and Start Menu folder
    // (`themed-app-icon` decision 10), read once here and passed down.
    let desktop_stand_in = std::env::var_os("BRINDLE_TEST_DESKTOP_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from);
    // Desktop registration needs no display, so it runs before GPUI starts.
    if let Some(request) = &args.desktop {
        console_output();
        if let Err(err) = desktop::run(request, &desktop_install(desktop_stand_in)) {
            eprintln!("brindle: {err:#}");
            std::process::exit(1);
        }
        return;
    }

    // One Brindle per state directory: the process that takes the session
    // lock is the instance, and a later launch hands it its request and
    // exits. A debug run beside it runs on its own instead, and so does a
    // Brindle with no state directory, whose window says so.
    let (state_dir, notices) = match launch_state_dir() {
        Ok(dir) => (Some(dir), Vec::new()),
        Err(notice) => (None, vec![notice]),
    };
    let lock = match &state_dir {
        Some(state_dir) => session_lock(state_dir, &args),
        None => {
            log::warn!("no state directory: running on its own, without restoring or recording ({})", notices.join("; "));
            None
        }
    };
    // A plain value, read before any event loop exists. This launch opens
    // its own tab, so its profile is checked against the config it opens
    // it with, before any window (a handed-off launch is checked by the
    // running Brindle).
    // Where the config file is, read once here: what reads or writes it
    // later takes it from `Settings` (OpenSpec change `e2e-move-down`,
    // design D6). Whole, since an agent's rules say where it is
    // (`agents-permission-rules`, decision 9).
    let config_path = Config::path();
    let config_path = std::path::absolute(&config_path).unwrap_or(config_path);
    // What opens a clicked link, read once here as the config path is:
    // every link's owner takes it from `Settings` (design D8).
    let link_opener = links::opener_from_env();
    // And what shows a sent file in its folder (`BRINDLE_FOLDER_OPENER`).
    let folder_opener = links::folder_opener_from_env();
    // Where the files an agent sent are downloaded to (`BRINDLE_SESSIONS_DIR`).
    let sessions_dir = downloads::dir_from_env();
    // This machine's terminal server, read once here as the config path
    // is: the helper lookup's inputs (the variables and the executable's
    // paths) and the server directory. Every start, attach and listing on
    // this machine takes it from the `LocalServer` global, and the launch's
    // and the instance listener's listings from here (design D8).
    let local_server = server::LocalServer::from_env();
    let (config, report) = Config::load_or_default(&config_path);
    let profile = launch_profile(&args.asked, &config, report.error.is_some())
        .unwrap_or_else(|refusal| usage_error(&refusal.to_string()));
    let (forwarded, requests) = futures::channel::mpsc::unbounded::<Forwarded>();
    let mut socket = None;
    if lock.is_some()
        && let Some(state_dir) = &state_dir
    {
        let local = local_server.clone();
        let handler = move |request: instance::Request| {
            // Listed here, off the UI thread.
            let listing = request.attach.map_or(Listing::Skipped, |_| running_sessions(&local));
            let (reply, answer) = std::sync::mpsc::channel();
            if forwarded.unbounded_send(Forwarded { request, listing, reply }).is_err() {
                return instance::Answer::Refused("Brindle is quitting".into());
            }
            answer
                .recv_timeout(instance::FORWARD_LIMIT)
                .unwrap_or_else(|_| instance::Answer::Refused("Brindle didn't take the request in time".into()))
        };
        match instance::listen(state_dir, Box::new(handler)) {
            Ok(path) => {
                log::debug!("taking launches at {}", path.display());
                socket = Some(path);
            }
            Err(err) => log::warn!("later launches can't reach this Brindle: {err}"),
        }
    }
    // The Brindle that owns the session state restores it and attaches the
    // server's detached sessions (restored zones take theirs, the rest
    // become tabs), unless `--no-restore`. What that needs is read on a
    // thread of its own while GPUI starts, so the UI thread never waits on
    // the terminal server or the state file (`process R13`).
    let restoring = !args.no_restore && lock.is_some();
    let restore_from = state_dir.clone().filter(|_| restoring);
    let reads = start_launch_reads(restore_from.as_deref(), args.attach().is_some(), &local_server);

    // The recent directories of agent zones, read here as the config is, for
    // the same reason: no file is read on the UI thread (`process R13`).
    let (recent, recent_notice) = session::RecentStore::load(state_dir.as_deref(), lock.is_some());
    if let Some(notice) = recent_notice {
        log::warn!("{notice}");
    }
    // The option values agent profiles remember, likewise (OpenSpec change
    // `agents-option-memory`): `--no-restore` doesn't skip them.
    let (agent_options, agent_options_notice) = session::AgentOptionsStore::load(state_dir.as_deref(), lock.is_some());
    if let Some(notice) = agent_options_notice {
        log::warn!("{notice}");
    }

    // Where the app icon's launcher refresh looks (`themed-app-icon`): only
    // the instance refreshes, and an elevated Brindle, or one that can't
    // tell, leaves the launchers alone.
    let icon_place = desktop::LauncherPlace {
        instance: lock.is_some(),
        elevated: elevation().unwrap_or(true),
        stand_in: desktop_stand_in.clone(),
        state_dir: state_dir.clone(),
    };

    // Before any window: windows, shortcuts and toasts share one identity.
    #[cfg(windows)]
    win::set_app_id();

    gpui_platform::application().run(move |cx: &mut App| {
        // This Brindle's id in its tabs' layouts, made once: its pid and
        // when it started.
        let since_epoch = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let origin: gpui::SharedString = layout::origin_id(std::process::id(), since_epoch).into();
        // The first thing the app does, so a machine with no usable font
        // ends the launch before a window opens or a terminal server
        // starts: the fonts can only be asked of GPUI's text system, which
        // exists only here.
        let settings = match Settings::from_platform(config, report, config_path, cx) {
            Ok(settings) => settings,
            Err(why) => refuse_launch(&why.to_string()),
        };
        let settings = settings
            .with_notices(notices)
            .with_link_opener(link_opener)
            .with_folder_opener(folder_opener)
            .with_sessions_dir(sessions_dir)
            .with_state_dir(state_dir.clone());
        give_server_rules(&settings);
        cx.set_global(settings);
        cx.set_global(local_server);
        // The app icon follows the chrome's theme, a preview's included,
        // and its launchers the config's (`themed-app-icon`): before the
        // first theme is applied, so it sees that one.
        icon::AppIconState::init(icon_place, cx);
        cx.observe_global::<brindle_ui::UiTheme>(|cx| {
            let theme = Settings::chrome_theme(cx).clone();
            icon::AppIconState::window_theme(&theme, cx);
        })
        .detach();
        Settings::apply_ui_theme(cx);
        apply_icon_theme(cx);
        notify::Notifier::init(desktop_stand_in.is_some(), cx);
        install_secrets(state_dir.as_deref(), cx);
        // The one stepped clock every spinner and shimmer follows.
        cx.set_global(motion::Motion::default());
        // The syntax grammars and the one turn every agent zone's highlight
        // job waits for; the grammars are decoded by the first job, on the
        // background executor (`agents-code-highlighting`, decision 3).
        cx.set_global(agent::view::Highlighter::new());
        bind_keys(cx);
        // brindle-ui's keystroke observer: a key sets keyboard modality, so
        // focus rings come back after a click had hidden them.
        brindle_ui::init(cx);
        // A run that presses a window element by name records the named
        // elements' painted bounds from the first frame (`debug-pointer-hook`).
        if args.has_element_steps() {
            brindle_ui::enable_hit_targets(cx);
        }
        // RUST_LOG=brindle=debug shows every keystroke and what it ran.
        cx.observe_keystrokes(|e, _, _| {
            let action = e.action.as_ref().map(|a| a.name()).unwrap_or("no action");
            log::debug!("keystroke {} -> {action}", e.keystroke.unparse(actions::host_os()));
        })
        .detach();
        if args.latency_log.is_some() || args.latency_bench.is_some() {
            if let Err(err) = Latency::install(args.latency_log.as_deref(), cx) {
                console_output();
                eprintln!("brindle: --latency-log: {err}");
                std::process::exit(1);
            }
            cx.on_app_quit(|cx| {
                if let Some(summary) = Latency::log_summary(cx) {
                    console_output();
                    eprint!("{summary}");
                }
                async {}
            })
            .detach();
        }

        cx.on_action(|_: &Quit, cx| cx.quit());
        // Global listeners run inside the dispatching window's update, which
        // a reload couldn't update; the worker applies it after that.
        start_config_reloads(cx);
        cx.on_action(|_: &ReloadConfig, cx| request_config_reload(Vec::new(), cx));
        cx.on_window_closed(|cx, _| {
            let live: Vec<u64> = cx.windows().iter().map(|w| w.window_id().as_u64()).collect();
            cx.update_global(|store: &mut SessionStore, _| store.prune(&live));
            if live.is_empty() {
                // Not inside the close: when the window manager closed the
                // window, GPUI's X11 client is still borrowed here, and
                // quitting needs it.
                cx.spawn(async |cx| cx.update(|cx| cx.quit())).detach();
            }
        })
        .detach();

        cx.set_global(SessionStore::new(lock));
        cx.set_global(recent);
        cx.set_global(agent_options);
        // The next instance would replace it anyway; this keeps the runtime
        // directory tidy.
        #[cfg(unix)]
        if let Some(socket) = socket {
            cx.on_app_quit(move |_| {
                std::fs::remove_file(&socket).ok();
                async {}
            })
            .detach();
        }
        #[cfg(not(unix))]
        let _ = socket;
        // What the launch asked for opens as the active tab.
        let asked = args.opening(profile, std::env::current_dir().ok());
        sweep_downloads(cx);
        // Before the wait: the endpoints of profiles that connect at launch
        // start connecting while this machine's listing runs.
        watch_hosts(cx);
        // The window opens once the launch's reads have answered or failed,
        // with what the launch opens for that answer (design.md decision 2).
        cx.spawn(async move |cx| {
            let reads = match reads.await {
                Ok(reads) => reads,
                Err(futures::channel::oneshot::Canceled) => {
                    let why = "the launch's listing thread ended without an answer";
                    log::error!("{why}; not attaching detached sessions");
                    // Read again, so a bug in the listing can't cost the
                    // saved tabs, which the next record would overwrite.
                    let recorded = match restore_from.clone() {
                        Some(dir) => cx.background_executor().spawn(async move { recorded_window(&dir) }).await,
                        None => None,
                    };
                    LaunchReads { listing: Listing::Failed(why.into()), recorded }
                }
            };
            let answered = started.elapsed();
            let (opening, then) = cx.update(|cx| {
                let startup = startup_launch(&reads.listing, reads.recorded, restoring, asked, profile);
                cx.set_global(reattach::Detached::new(startup.detached));
                if let (Launch::Restore(state), Some(dir)) = (&startup.first, &restore_from) {
                    log::info!("restoring {} tab(s) from {}", state.tabs.len(), session::state_path(dir).display());
                }
                (open_window(startup.first, origin, cx), startup.then)
            });
            let Some(window) = opening.await else {
                cx.update(|cx| cx.quit());
                return;
            };
            cx.update(|cx| {
                // Raises with an activation token need an attachment to the
                // display, made off the UI thread from now on.
                window.update(cx, |_, window, cx| notify::activation::prepare(window, cx)).ok();
                // What the config's permission rules are warned of, once.
                let rule_notices = Settings::get(cx).rule_notices(None);
                window.update(cx, |ws, _, cx| ws.show_notices(&rule_notices, cx)).ok();
                log::debug!(
                    "launch: the listing answered {answered:?} and the window opened {:?} after the start",
                    started.elapsed()
                );
                let rest = cx.update_global(|detached: &mut reattach::Detached, _| detached.take_rest());
                if !rest.is_empty() {
                    log::info!("attaching {} detached session(s)", rest.len());
                    window.update(cx, |ws, window, cx| ws.attach_detached(rest, window, cx)).ok();
                }
                if let Some(request) = then {
                    window.update(cx, |ws, window, cx| ws.open(request, window, cx)).ok();
                }
                if restoring {
                    sweep_launch_hosts(window, cx);
                }
                watch_config(cx);
                record_session(state_dir.clone(), cx);
                take_launches(window, requests, cx);
                run_debug_steps(window, &args, cx);
            });
        })
        .detach();
    });
    // Every way out of `run` has detached (or closed) the tabs' sessions:
    // the quit (`record_session`'s quit handler) or the window's close
    // (`Workspace::quit`). Those messages are only queued for the
    // connections' writer threads, which the exit would end (Windows ends
    // them at once). A lost `DETACH` leaves a session its owner, so the
    // next launch wouldn't open it as a tab.
    #[cfg(any(target_os = "linux", windows))]
    if !server::client::flush(server::client::QUIT_FLUSH) {
        log::info!("quitting before every terminal server connection had written what its tabs sent");
    }
}

/// The debug steps (`--send`, `--action`, `--key`, …, `--latency-bench`)
/// and the dump, counted from the window's opening: at its time, or with
/// `--dump-when` as soon as its texts show after the last step, its time
/// then the deadline (OpenSpec change `e2e-wait-backoff`).
fn run_debug_steps(window: gpui::WindowHandle<Workspace>, args: &Args, cx: &mut App) {
    let opened = Instant::now();
    let steps = args.steps.clone();
    let latency_bench = args.latency_bench;
    let interval = Duration::from_secs_f64(args.step_interval.unwrap_or(1.0));
    let dump = args.dump.clone();
    let pacing = dump.as_ref().map_or(Pacing::Fixed, DumpTrigger::pacing);
    let dump_texts: Vec<String> = dump.as_ref().map(|d| d.texts().to_vec()).unwrap_or_default();
    let waits = WaitLog::default();
    let step_waits = waits.clone();
    step_waits.plan(steps.len());
    // Set by whichever dump prints first: the ready one or the deadline's.
    let dumped = std::rc::Rc::new(std::cell::Cell::new(false));
    let ready_dumped = dumped.clone();
    let deadline = dump.as_ref().map_or(Duration::ZERO, DumpTrigger::deadline);
    cx.spawn(async move |cx| {
        let mut previous: Option<&Step> = None;
        // What the pointer steps hold between them: a pressed button and
        // modifier keys.
        let mut held = pointer_hook::Held::default();
        for (index, step) in steps.iter().enumerate() {
            let delay = step_delay(pacing, previous, step, interval);
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            previous = Some(step);
            step_waits.start_step();
            match pacing {
                Pacing::Ready => warn_stale(window, &expected_after(&steps, index, &dump_texts), cx),
                Pacing::Fixed => {}
            }
            if let Some((target, text)) = step.wait() {
                wait_for_text(window, target, text, wait_for_limit(interval), &step_waits, cx).await;
                continue;
            }
            if let Step::Key(keystroke) = step {
                // Not inside the workspace's update: the key's actions
                // update it themselves.
                let keystroke = keystroke.clone();
                cx.update_window(window.into(), move |_, window, cx| {
                    draw_for_dispatch(window, cx);
                    window.dispatch_keystroke(keystroke, cx);
                })
                .ok();
                continue;
            }
            if let Step::Pointer(pointer) = step {
                pointer_step(window, pointer, &mut held, &step_waits, cx).await;
                continue;
            }
            if let Step::Action(name) = step {
                // Not inside the workspace's update either: the draw
                // renders the workspace, which that update leases.
                let action = actions::action_by_name(name).expect("checked when the arguments were parsed");
                cx.update_window(window.into(), move |_, window, cx| dispatch_step_action(window, action, cx)).ok();
                continue;
            }
            window
                .update(cx, |ws, window, cx| match step {
                    Step::Send(text) => ws.send_to_active(text.as_bytes(), window, cx),
                    Step::Find(text) => ws.find_in_active(text, window, cx),
                    Step::Modality(modality) => brindle_ui::set_modality(window, *modality, cx),
                    Step::AttachFile(path) => ws.attach_file_to_active(path, cx),
                    Step::Wait(..) | Step::Key(_) | Step::Action(_) | Step::Pointer(_) => {}
                })
                .ok();
        }
        if let Some(samples) = latency_bench {
            latency_bench_run(window, samples, cx).await;
            cx.update(|cx| {
                console_output();
                print!("{}", Latency::summary(cx));
                cx.quit();
            });
        }
        if !dump_texts.is_empty() {
            dump_when_ready(window, &dump_texts, (opened, deadline), &step_waits, &ready_dumped, cx).await;
        }
    })
    .detach();
    if let Some(trigger) = dump {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(trigger.deadline()).await;
            if dumped.replace(true) {
                return;
            }
            console_output();
            window
                .update(cx, |ws, window, cx| {
                    // The wait lines come last, after the focus line, so
                    // a dump that shows an unexpected screen says which
                    // wait failed; the texts that didn't show after them.
                    let screen = ws.dump_active_screen(window, cx);
                    let missing = missing_texts(&screen, trigger.texts());
                    print!("{screen}{}{}", waits.describe(), dump_when_lines(&missing));
                })
                .ok();
            match trigger.pacing() {
                Pacing::Ready => log::info!("{}", dump_when_note(opened.elapsed(), deadline, DumpCause::Deadline)),
                Pacing::Fixed => {}
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    }
}

/// `--dump-when`, once the last step has run: checks the dump on the
/// backoff ([`next_poll`]) until it holds every text, then prints that
/// dump and quits, unless the deadline's dump (`dumped`) came first.
async fn dump_when_ready(
    window: gpui::WindowHandle<Workspace>,
    texts: &[String],
    (opened, deadline): (Instant, Duration),
    waits: &WaitLog,
    dumped: &std::cell::Cell<bool>,
    cx: &mut gpui::AsyncApp,
) {
    let mut gap = None;
    loop {
        if dumped.get() {
            return;
        }
        // The check and the print are one update, so the dump printed is
        // the one that matched.
        let printed = window.update(cx, |ws, window, cx| {
            let screen = ws.dump_active_screen(window, cx);
            if !missing_texts(&screen, texts).is_empty() {
                return false;
            }
            dumped.set(true);
            console_output();
            print!("{screen}{}", waits.describe());
            true
        });
        match printed {
            Ok(true) => {
                log::info!("{}", dump_when_note(opened.elapsed(), deadline, DumpCause::Matched));
                cx.update(|cx| cx.quit());
                return;
            }
            Ok(false) => {
                let next = next_poll(gap);
                gap = Some(next);
                cx.background_executor().timer(next).await;
            }
            // A closed window has nothing to dump.
            Err(_) => return,
        }
    }
}

/// In a ready-paced run, just before a plain step: logs a warning for
/// each text expected after it that already shows ([`stale_texts`]).
fn warn_stale(window: gpui::WindowHandle<Workspace>, expected: &[Expected<'_>], cx: &mut gpui::AsyncApp) {
    if expected.is_empty() {
        return;
    }
    let reads_dump = expected.iter().any(Expected::reads_dump);
    window
        .update(cx, |ws, window, cx| {
            let screen = ws.active_screen_text(cx).unwrap_or_default();
            let dump = if reads_dump { ws.dump_active_screen(window, cx) } else { String::new() };
            for stale in stale_texts(expected, &screen, &dump) {
                log::warn!("{}", stale.stale_warning());
            }
        })
        .ok();
}

/// A pointer step (`--hover`, `--click`, …), through the window's own input
/// dispatch and hit-testing, as real pointer input is, outside the
/// workspace's update since the listeners update it themselves
/// (`debug-pointer-hook`, decisions 1 to 3). A first draw makes the frame
/// the step is resolved in: its named elements' records, the active zone
/// and the active terminal's grid. Then each planned event is one update
/// that draws (so a link sees the frame after its press before the
/// release) and dispatches, with a yield between events so the work a
/// press queued runs before the release, as it does between real events.
/// A step that resolves to nothing presses nothing and says why in the
/// dump.
async fn pointer_step(
    window: gpui::WindowHandle<Workspace>,
    step: &PointerStep,
    held: &mut pointer_hook::Held,
    waits: &WaitLog,
    cx: &mut gpui::AsyncApp,
) {
    let cell = match step.target {
        PointerTarget::Cell { col, row } => Some((col, row)),
        PointerTarget::Element { .. } => None,
    };
    let resolved = cx.update_window(window.into(), |root, win, cx| {
        draw_for_dispatch(win, cx);
        let records: Vec<pointer_hook::Recorded> = brindle_ui::hit_targets(win, cx)
            .iter()
            .filter_map(|record| pointer_hook::Recorded::new(&record.name, record.bounds, record.hidden))
            .collect();
        // The root view, not `window.read`: the window is leased to this
        // update, so its handle reads nothing.
        let (zone, point) =
            root.downcast::<Workspace>().map(|ws| ws.read(cx).pointer_context(cell, cx)).unwrap_or_default();
        pointer_hook::resolve(&records, &step.target, zone, point)
    });
    let position = match resolved {
        Ok(Ok(position)) => position,
        Ok(Err(miss)) => {
            log::warn!("{} {}: pressed nothing ({})", step.action.option(), step.pos, miss.word());
            waits.miss(step, miss);
            return;
        }
        // A closed window has nothing to press.
        Err(_) => return,
    };
    for (index, event) in pointer_hook::plan(step.action, step.modifiers, held).iter().enumerate() {
        if index > 0 {
            YieldNow::default().await;
        }
        let input = pointer_hook::input(event, position, held);
        let dispatched = cx.update_window(window.into(), move |_, win, cx| {
            draw_for_dispatch(win, cx);
            win.dispatch_event(input, cx);
        });
        if dispatched.is_err() {
            return;
        }
        held.apply(event);
    }
}

/// Gives way to the foreground executor once: what a spawned task or a
/// deferred effect queued runs before the next event.
#[derive(Default)]
struct YieldNow {
    yielded: bool,
}

impl std::future::Future for YieldNow {
    type Output = ();

    fn poll(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        if self.yielded {
            return std::task::Poll::Ready(());
        }
        self.yielded = true;
        cx.waker().wake_by_ref();
        std::task::Poll::Pending
    }
}

/// An `--action` step: [`draw_for_dispatch`], then the action.
fn dispatch_step_action(window: &mut gpui::Window, action: Box<dyn gpui::Action>, cx: &mut App) {
    draw_for_dispatch(window, cx);
    window.dispatch_action(action, cx);
}

/// GPUI routes an action or a key from the focused element through the
/// dispatch tree of the frame it last drew. A window the platform has
/// stopped drawing (X11 pauses it while the window is unmapped or fully
/// obscured) keeps the frame from before the last change, so after a focus
/// move (a new tab) a step would start at the tree's root, above the
/// workspace's listeners, and be dropped without a word. Drawing first
/// makes the tree match the state the step acts on; the platform presents
/// the frame on its next refresh.
fn draw_for_dispatch(window: &mut gpui::Window, cx: &mut App) {
    window.draw(cx).clear(cx);
}

/// `--wait-for` and `--wait-for-dump`: checks `target` until it shows
/// `text`, at once and then on the backoff ([`next_poll`]), for at most
/// `limit` ([`wait_for_limit`]). `waits` shows it as pending while it
/// waits, and as timed out if it gives up.
async fn wait_for_text(
    window: gpui::WindowHandle<Workspace>,
    target: WaitTarget,
    text: &str,
    limit: Duration,
    waits: &WaitLog,
    cx: &mut gpui::AsyncApp,
) {
    let deadline = std::time::Instant::now() + limit;
    let id = waits.begin(target, text);
    let mut gap = None;
    loop {
        let shown = window.update(cx, |ws, window, cx| match target {
            WaitTarget::Screen => ws.active_screen_text(cx).is_some_and(|screen| screen.contains(text)),
            WaitTarget::Dump => ws.dump_active_screen(window, cx).contains(text),
        });
        match shown {
            // A closed window has nothing to wait for.
            Ok(true) | Err(_) => {
                waits.clear(id);
                return;
            }
            Ok(false) if std::time::Instant::now() >= deadline => {
                log::warn!("--{}: {text:?} didn't appear within {limit:?}", target.option());
                waits.set(id, WaitState::TimedOut);
                return;
            }
            Ok(false) => {
                let next = next_poll(gap);
                gap = Some(next);
                cx.background_executor().timer(next).await;
            }
        }
    }
}

/// `--latency-bench`: types `samples` keystrokes (after a warm-up) into the
/// active tab through GPUI's own key dispatch, the path real key presses
/// take, one at a time with a randomized gap so they don't line up with
/// frames.
async fn latency_bench_run(window: gpui::WindowHandle<Workspace>, samples: usize, cx: &mut gpui::AsyncApp) {
    const WARMUP: usize = 10;
    let mut seed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
    let mut gap = move || {
        // xorshift64
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        Duration::from_millis(10 + seed % 31)
    };
    let mut waiting_for_tab = 0;
    let mut i = 0;
    while i < WARMUP + samples {
        if i == WARMUP {
            cx.update(Latency::reset);
        }
        let key = if i % 2 == 0 { "x" } else { "backspace" };
        let keystroke = gpui::Keystroke::parse(key).expect("valid keystroke");
        let before = cx.update(|cx| Latency::started(cx));
        // Not `window.update`: that holds the Workspace, and a key handled
        // by the Workspace itself would then panic.
        if cx.update_window(window.into(), |_, window, cx| window.dispatch_keystroke(keystroke, cx)).is_err() {
            return;
        }
        if cx.update(|cx| Latency::started(cx)) == before {
            // No terminal took it: the tab isn't ready yet.
            waiting_for_tab += 1;
            if waiting_for_tab > 50 {
                log::error!("--latency-bench: the active tab doesn't take keystrokes");
                return;
            }
            cx.background_executor().timer(Duration::from_millis(200)).await;
            continue;
        }
        loop {
            cx.background_executor().timer(Duration::from_millis(1)).await;
            match cx.update(Latency::poll) {
                Some((_, true)) => break,
                Some(_) => {}
                None => return,
            }
        }
        cx.background_executor().timer(gap()).await;
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Parsed, String> {
        parse_args_from(args.iter().map(|s| s.to_string()), Some(Path::new("/home/u")))
    }

    fn parse(args: &[&str]) -> Args {
        match parsed(args) {
            Ok(Parsed::Run(parsed)) => *parsed,
            Ok(Parsed::Print(info)) => panic!("{args:?} prints {info:?}"),
            Ok(Parsed::Secret(command)) => panic!("{args:?} runs {command:?}"),
            Err(why) => panic!("{args:?}: {why}"),
        }
    }

    /// The usage error `args` give.
    fn refused(args: &[&str]) -> String {
        match parsed(args) {
            Ok(parsed) => panic!("{args:?} parsed: {parsed:?}"),
            Err(why) => why,
        }
    }

    /// The terminal launch `args` ask for.
    fn terminal(args: &[&str]) -> TerminalLaunch {
        match parse(args).asked {
            Asked::Terminal(launch) => launch,
            other => panic!("{args:?} asks for {other:?}"),
        }
    }

    fn command(program: &str, args: &[&str]) -> Option<Command> {
        Some(Command { program: program.into(), args: args.iter().map(|s| s.to_string()).collect() })
    }

    #[test]
    fn an_option_without_its_value_is_a_usage_error() {
        for option in ["-d", "--working-directory"] {
            let why = refused(&["terminal", option]);
            assert!(why.starts_with(&format!("{option} needs ")), "{option}: {why}");
        }
        for option in [
            "--config",
            "--send",
            "--action",
            "--find",
            "--wait-for",
            "--key",
            "--hover",
            "--click",
            "--right-click",
            "--press",
            "--release",
            "--double-click",
            "--dump-screen-after",
            "--latency-log",
            "--prefix",
        ] {
            let why = refused(&[option]);
            assert!(why.starts_with(&format!("{option} needs ")), "{option}: {why}");
        }
        assert_eq!(refused(&["--dump-screen-after", "soon"]), "--dump-screen-after needs a number of seconds");
        assert_eq!(refused(&["--dump-screen-after", "-1"]), "--dump-screen-after needs a number of seconds");
        assert_eq!(parse(&["--dump-screen-after", "2.5"]).dump, Some(DumpTrigger::At(Duration::from_secs_f64(2.5))));
    }

    #[test]
    fn dash_e_without_a_command_is_a_usage_error() {
        assert_eq!(refused(&["terminal", "-e"]), "-e needs a command");
        assert_eq!(refused(&["terminal", "work", "--command"]), "--command needs a command");
    }

    #[test]
    fn a_terminal_launch_takes_a_profile_a_directory_and_a_command() {
        assert_eq!(terminal(&["terminal"]), TerminalLaunch::default(), "brindle terminal alone asks for a tab");
        let expected =
            TerminalLaunch { profile: Some("Work".into()), cwd: Some("/srv".into()), command: command("htop", &[]) };
        assert_eq!(terminal(&["terminal", "Work", "-d", "/srv", "-e", "htop"]), expected);
        assert_eq!(terminal(&["terminal", "-d", "/srv", "Work", "-e", "htop"]), expected, "PROFILE and -d in either order");
        assert_eq!(
            terminal(&["terminal", "--working-directory", "/srv", "Work", "--command", "htop"]),
            expected,
            "the long forms"
        );
        assert_eq!(terminal(&["terminal", "-d", "~/src"]).cwd, Some(PathBuf::from("/home/u/src")));
    }

    /// The position decides: the first bare word after the subcommand is
    /// its profile, whatever it is called.
    #[test]
    fn a_profile_may_be_named_like_a_subcommand() {
        assert_eq!(terminal(&["terminal", "terminal"]).profile.as_deref(), Some("terminal"));
        assert_eq!(terminal(&["terminal", "agent"]).profile.as_deref(), Some("agent"));
    }

    #[test]
    fn a_second_profile_is_refused() {
        assert_eq!(
            refused(&["terminal", "Work", "Shell"]),
            "unexpected argument \"Shell\": brindle terminal takes one profile"
        );
    }

    /// `-e` takes every argument after it as the command's, debug options
    /// and `-d` included.
    #[test]
    fn dash_e_takes_the_rest() {
        let args = parse(&["terminal", "-e", "grep", "--send", "x", "-d", "/srv"]);
        assert!(!args.is_debug_run(), "no step runs");
        let Asked::Terminal(launch) = args.asked else { panic!("{:?}", args.asked) };
        assert_eq!(launch.command, command("grep", &["--send", "x", "-d", "/srv"]));
        assert_eq!(launch.cwd, None);
    }

    #[test]
    fn global_options_work_before_and_after_the_subcommand() {
        let after = parse(&["terminal", "Shell", "--no-restore", "--send", "echo hi\\r", "--dump-screen-after", "3"]);
        let before = parse(&["--no-restore", "--send", "echo hi\\r", "--dump-screen-after", "3", "terminal", "Shell"]);
        assert_eq!(format!("{after:?}"), format!("{before:?}"));
        assert_eq!(after.asked, Asked::Terminal(TerminalLaunch { profile: Some("Shell".into()), ..Default::default() }));
        assert!(after.no_restore && after.is_debug_run());
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn attach_with_a_subcommand_is_refused() {
        let why = "--attach opens a tab of its own, so it can't be given with brindle terminal";
        assert_eq!(refused(&["terminal", "Work", "--attach", "7"]), why);
        assert_eq!(refused(&["--attach", "7", "terminal"]), why);
    }

    /// The agent launch `args` ask for.
    fn agent(args: &[&str]) -> AgentLaunch {
        match parse(args).asked {
            Asked::Agent(launch) => launch,
            other => panic!("{args:?} asks for {other:?}"),
        }
    }

    fn text(prompt: &str) -> Option<PromptArg> {
        Some(PromptArg::Text(FirstPrompt::new(prompt.into()).unwrap()))
    }

    #[test]
    fn an_agent_launch_takes_a_profile_a_directory_and_a_prompt() {
        assert_eq!(agent(&["agent"]), AgentLaunch::default(), "brindle agent alone asks for a tab");
        let expected = AgentLaunch {
            profile: Some("Fake".into()),
            cwd: Some("/srv".into()),
            prompt: text("run the tests"),
            ..Default::default()
        };
        for args in [
            &["agent", "Fake", "-d", "/srv", "-p", "run the tests"][..],
            &["agent", "-p", "run the tests", "Fake", "-d", "/srv"],
            &["agent", "-d", "/srv", "-p", "run the tests", "Fake"],
            &["agent", "--working-directory", "/srv", "--prompt", "run the tests", "Fake"],
            &["--no-restore", "agent", "-d", "/srv", "Fake", "-p", "run the tests"],
        ] {
            assert_eq!(agent(args), expected, "{args:?}: in any order, short or long");
        }
        assert_eq!(agent(&["agent", "-d", "~/src"]).cwd, Some(PathBuf::from("/home/u/src")));
        assert_eq!(agent(&["agent", "-p", "-"]).prompt, Some(PromptArg::Stdin), "-p - reads standard input");
        assert_eq!(agent(&["agent", "-p", " two\nlines "]).prompt, text(" two\nlines "), "a prompt is kept as it is");
        assert_eq!(agent(&["agent", "agent"]).profile.as_deref(), Some("agent"), "a profile named like a subcommand");
    }

    /// `agents-session-list` 6.1: `-c` and `-r` under `agent`, with the
    /// other options in any order, and their usage errors.
    #[test]
    fn an_agent_launch_continues_or_lists() {
        for (args, choose) in [
            (&["agent", "-c"][..], LaunchChoice::Last),
            (&["agent", "--continue", "Fake"], LaunchChoice::Last),
            (&["agent", "-r"], LaunchChoice::List),
            (&["agent", "-d", "/srv", "--resume", "-p", "hi"], LaunchChoice::List),
        ] {
            assert_eq!(agent(args).choose, Some(choose), "{args:?}");
        }
        let refused = |args: &[&str]| match parse_args_from(args.iter().map(|a| a.to_string()), None) {
            Err(why) => why,
            Ok(_) => panic!("{args:?} was taken"),
        };
        assert!(refused(&["agent", "-c", "-r"]).starts_with("-c and -r can't be given together"));
        assert!(refused(&["agent", "--resume", "--continue"]).starts_with("-c and -r can't be given together"));
        assert_eq!(refused(&["agent", "-c", "--continue"]), "--continue was given twice: brindle agent continues one conversation");
        assert_eq!(refused(&["agent", "-r", "-r"]), "-r was given twice: brindle agent continues one conversation");
        for option in ["-c", "--continue", "-r", "--resume"] {
            let why = refused(&["terminal", option]);
            assert!(why.starts_with(&format!("{option} belongs to brindle agent")), "{why}");
            assert!(refused(&[option]).starts_with(&format!("{option} belongs to brindle agent")));
        }
        let request = parse(&["agent", "Fake", "-c"]).instance_request(None, None);
        assert_eq!(request.encode(), "{\"kind\":\"agent-choose\",\"agent\":{\"profile\":\"Fake\",\"choose\":\"last\"}}\n");
    }

    /// `agents-option-flags` 2.2: one `-o` value, and each usage error of
    /// decision 3's table that a single value can meet.
    #[test]
    fn parse_launch_option_splits_at_the_first_equals_sign() {
        use crate::config::OptionSetting;
        let taken = |text: &str| {
            let option = parse_launch_option(text).unwrap_or_else(|why| panic!("{text:?}: {why}"));
            (option.option().to_string(), option.value().clone())
        };
        let text = |text: &str| OptionSetting::Text(text.into());
        assert_eq!(taken("mode=plan"), ("mode".into(), text("plan")));
        assert_eq!(taken("fast=true"), ("fast".into(), OptionSetting::Flag(true)));
        assert_eq!(taken("fast=false"), ("fast".into(), OptionSetting::Flag(false)));
        assert_eq!(taken("fast=on"), ("fast".into(), text("on")), "on and off stay text");
        assert_eq!(taken("fast=True"), ("fast".into(), text("True")), "only exactly true or false");
        assert_eq!(taken("Fast mode=true"), ("Fast mode".into(), OptionSetting::Flag(true)));
        assert_eq!(taken("model=a=b"), ("model".into(), text("a=b")), "split at the first =");
        let long = "p".repeat(1025);
        let refused: &[(&str, &str)] = &[
            ("plan", "-o takes KEY=VALUE, as -o mode=plan"),
            ("=plan", "-o: the key is empty"),
            ("mode=", "-o: mode has no value"),
            (&format!("mode={long}"), "-o has a key or value over 1 KiB"),
            (&format!("{long}=plan"), "-o has a key or value over 1 KiB"),
            ("mode=pl\u{1b}an", "-o has a key or value holding a control character"),
            ("mo\nde=plan", "-o has a key or value holding a control character"),
        ];
        for (text, why) in refused {
            assert_eq!(parse_launch_option(text).map(|_| ()), Err(why.to_string()), "{text:?}");
        }
        let edge = "p".repeat(1024);
        assert!(parse_launch_option(&format!("mode={edge}")).is_ok(), "1 KiB is allowed");
    }

    /// `agents-option-flags` 2.3: `-o` under `agent`, repeatable, in any
    /// order with PROFILE, `-d` and `-p`, and its usage errors.
    #[test]
    fn an_agent_launch_takes_starting_values() {
        let given = |launch: AgentLaunch| -> Vec<String> {
            launch.options().iter().map(|option| format!("{}={}", option.option(), option.value().field_text())).collect()
        };
        for args in [
            &["agent", "Claude", "-o", "mode=plan", "--option", "fast=true", "-p", "hi"][..],
            &["agent", "-o", "mode=plan", "-d", "/srv", "Claude", "-o", "fast=true", "-p", "hi"],
            &["agent", "-p", "hi", "--option", "mode=plan", "-o", "fast=true", "Claude"],
        ] {
            let launch = agent(args);
            assert_eq!(launch.profile.as_deref(), Some("Claude"), "{args:?}");
            assert_eq!(given(launch), ["mode=plan", "fast=true"], "{args:?}: in the order given");
        }
        assert!(agent(&["agent"]).options().is_empty());
        let refused = |args: &[&str]| match parse_args_from(args.iter().map(|a| a.to_string()), None) {
            Err(why) => why,
            Ok(_) => panic!("{args:?} was taken"),
        };
        assert_eq!(refused(&["agent", "-o", "mode=plan", "-o", "Mode=ask"]), "-o Mode was given twice");
        assert_eq!(refused(&["agent", "-o", "plan"]), "-o takes KEY=VALUE, as -o mode=plan");
        assert_eq!(refused(&["agent", "-o"]), "-o needs KEY=VALUE, as -o mode=plan");
        let mut many = vec!["agent".to_string()];
        for n in 0..32 {
            many.extend(["-o".to_string(), format!("k{n}=v")]);
        }
        let taken = parse_args_from(many.iter().cloned(), None).map(|_| ());
        assert!(taken.is_ok(), "32 values: {taken:?}");
        many.extend(["-o".to_string(), "k32=v".to_string()]);
        let past = parse_args_from(many.into_iter(), None).map(|_| ());
        assert_eq!(past, Err("brindle agent takes at most 32 -o values".to_string()));
        assert_eq!(
            refused(&["terminal", "Work", "-o", "mode=plan"]),
            "-o belongs to brindle agent: brindle agent [PROFILE] -o KEY=VALUE"
        );
        assert_eq!(
            refused(&["--option", "mode=plan", "agent"]),
            "--option belongs to brindle agent: brindle agent [PROFILE] --option KEY=VALUE"
        );
        assert_eq!(
            refused(&["agent", "Claude", "-c", "-o", "model=opus"]),
            "-o sets a new conversation's starting values; a continued conversation keeps its own (-c)"
        );
        assert_eq!(
            refused(&["agent", "-o", "model=opus", "--resume"]),
            "-o sets a new conversation's starting values; a continued conversation keeps its own (-r)"
        );
        // Handed to a running Brindle under its own kind, and without `-o`
        // the line it always was.
        let request = parse(&["agent", "Claude", "-o", "mode=plan"]).instance_request(None, None);
        assert_eq!(
            request.encode(),
            "{\"kind\":\"agent-options\",\"agent\":{\"profile\":\"Claude\",\"options\":[\
             {\"option\":\"mode\",\"value\":{\"kind\":\"text\",\"text\":\"plan\"}}]}}\n"
        );
        let plain = parse(&["agent", "Claude"]).instance_request(None, None);
        assert_eq!(plain.encode(), "{\"kind\":\"agent\",\"agent\":{\"profile\":\"Claude\"}}\n");
    }

    #[test]
    fn an_agent_launch_refuses_what_it_cant_take() {
        let long = "x".repeat(PROMPT_LIMIT + 1);
        let cases: &[(&[&str], &str)] = &[
            (&["agent", "Fake", "-e", "other-acp"], "an agent runs its profile's command; -e belongs to brindle terminal"),
            (&["agent", "--command", "x"], "an agent runs its profile's command; --command belongs to brindle terminal"),
            (&["agent", "-p", ""], "-p: the prompt is blank"),
            (&["agent", "--prompt", " \n\t"], "--prompt: the prompt is blank"),
            (&["agent", "-p", &long], "-p: the prompt is over the 256 KiB limit"),
            (&["agent", "Fake", "Other"], "unexpected argument \"Other\": brindle agent takes one profile"),
            (&["agent", "-p", "a", "-p", "b"], "-p was given twice: brindle agent takes one prompt"),
            (&["agent", "-p", "-", "-p", "-"], "-p was given twice: brindle agent takes one prompt"),
            (&["agent", "-p", "-", "--prompt", "b"], "--prompt was given twice: brindle agent takes one prompt"),
            (&["agent", "-p", "a", "-p", "-"], "-p was given twice: brindle agent takes one prompt"),
            (&["agent", "-p"], "-p needs a prompt (- reads it from standard input)"),
        ];
        for (args, why) in cases {
            assert_eq!(refused(args), *why, "{args:?}");
        }
        assert_eq!(agent(&["agent", "-p", &"x".repeat(PROMPT_LIMIT)]).prompt.map(|_| ()), Some(()), "256 KiB fits");
    }

    /// `-p` means a prompt only after `agent`: before a subcommand and
    /// under `terminal` it is the removed flat option, as before.
    #[test]
    fn dash_p_outside_agent_keeps_its_removed_option_messages() {
        let removed = "-p was removed: name the profile after the subcommand, as brindle terminal work";
        assert_eq!(refused(&["-p", "work", "agent"]), removed);
        assert_eq!(refused(&["terminal", "-p", "work"]), removed);
        assert_eq!(
            refused(&["agent", "--profile", "work"]),
            "--profile was removed: name the profile after the subcommand, as brindle terminal work"
        );
        assert_eq!(refused(&["--prompt", "hi"]), "--prompt belongs to brindle agent: brindle agent [PROFILE] --prompt PROMPT");
        assert_eq!(
            refused(&["terminal", "--prompt", "hi"]),
            "--prompt belongs to brindle agent: brindle agent [PROFILE] --prompt PROMPT"
        );
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn attach_with_the_agent_subcommand_is_refused() {
        assert_eq!(
            refused(&["agent", "Fake", "--attach", "7"]),
            "--attach opens a tab of its own, so it can't be given with brindle agent"
        );
    }

    #[test]
    fn a_prompt_from_standard_input_is_checked() {
        assert_eq!(FirstPrompt::from_stdin(None), Err(PromptError::Absent));
        assert_eq!(FirstPrompt::from_stdin(Some(b"")), Err(PromptError::Blank));
        assert_eq!(FirstPrompt::from_stdin(Some(b" \n\t\r\n")), Err(PromptError::Blank));
        assert_eq!(FirstPrompt::from_stdin(Some(b"\xff\xfe hi")), Err(PromptError::NotUtf8));
        assert_eq!(FirstPrompt::from_stdin(Some(b"task\n")).map(FirstPrompt::into_text), Ok("task".into()));
        assert_eq!(FirstPrompt::from_stdin(Some(b"task\r\n")).map(FirstPrompt::into_text), Ok("task".into()));
        assert_eq!(
            FirstPrompt::from_stdin(Some(b"two\nlines\n\n")).map(FirstPrompt::into_text),
            Ok("two\nlines\n".into()),
            "one line ending is dropped, nothing else"
        );
        assert_eq!(FirstPrompt::from_stdin(Some(b" task ")).map(FirstPrompt::into_text), Ok(" task ".into()));
        let words = [
            (PromptError::Absent, "-p - needs a file or pipe on standard input"),
            (PromptError::TooLong, "the prompt is over the 256 KiB limit"),
            (PromptError::NotUtf8, "the prompt isn't UTF-8"),
            (PromptError::Blank, "the prompt is blank"),
        ];
        for (error, text) in words {
            assert_eq!(error.to_string(), text);
        }
    }

    /// At most 256 KiB + 1 bytes are read: 256 KiB is a prompt, one byte
    /// more is too long, whatever it is (a line ending included).
    #[test]
    fn a_prompt_from_standard_input_is_at_most_256_kib() {
        let at = "x".repeat(PROMPT_LIMIT);
        assert_eq!(FirstPrompt::from_stdin(Some(at.as_bytes())).map(|p| p.text().len()), Ok(PROMPT_LIMIT));
        for over in [format!("{at}x"), format!("{at}\n")] {
            assert_eq!(FirstPrompt::from_stdin(Some(over.as_bytes())), Err(PromptError::TooLong));
        }
        let under = format!("{}\n", "x".repeat(PROMPT_LIMIT - 1));
        assert_eq!(FirstPrompt::from_stdin(Some(under.as_bytes())).map(|p| p.text().len()), Ok(PROMPT_LIMIT - 1));
        assert_eq!(FirstPrompt::new(at), Ok(FirstPrompt("x".repeat(PROMPT_LIMIT))));
        assert_eq!(FirstPrompt::new("x".repeat(PROMPT_LIMIT + 1)), Err(PromptError::TooLong));
    }

    #[test]
    fn another_bare_word_points_at_the_terminal_subcommand() {
        assert_eq!(refused(&["work"]), "unknown argument \"work\": to open a profile, run brindle terminal work");
        assert_eq!(
            refused(&["Terminal"]),
            "unknown argument \"Terminal\": to open a profile, run brindle terminal Terminal",
            "subcommands are matched case-sensitively"
        );
        assert_eq!(
            refused(&["my work"]),
            "unknown argument \"my work\": to open a profile, run brindle terminal 'my work'"
        );
        assert_eq!(refused(&["--frobnicate"]), "unknown argument \"--frobnicate\"");
    }

    #[test]
    fn the_flat_launch_options_say_what_to_type_instead() {
        let cases: &[(&[&str], &str)] = &[
            (&["-p", "work"], "-p was removed: name the profile after the subcommand, as brindle terminal work"),
            (&["--profile", "my work"], "--profile was removed: name the profile after the subcommand, as brindle terminal 'my work'"),
            (&["-p"], "-p was removed: name the profile after the subcommand, as brindle terminal NAME"),
            (&["terminal", "-p", "work"], "-p was removed: name the profile after the subcommand, as brindle terminal work"),
            (&["-d", "/srv"], "-d belongs to a subcommand now: brindle terminal -d /srv"),
            (&["--working-directory", "/srv"], "--working-directory belongs to a subcommand now: brindle terminal --working-directory /srv"),
            (&["-d"], "-d belongs to a subcommand now: brindle terminal -d DIR"),
            (&["-e", "htop"], "-e belongs to a subcommand now: brindle terminal -e htop"),
            (&["--command", "sh", "-c", "echo hi"], "--command belongs to a subcommand now: brindle terminal --command sh -c 'echo hi'"),
            (&["-e"], "-e belongs to a subcommand now: brindle terminal -e COMMAND"),
            (&["-d", "/srv", "terminal"], "-d belongs to a subcommand now: brindle terminal -d /srv"),
        ];
        for (args, why) in cases {
            assert_eq!(refused(args), *why, "{args:?}");
        }
    }

    #[test]
    fn informational_options_print_wherever_they_are() {
        assert!(matches!(parsed(&["terminal", "--version"]), Ok(Parsed::Print(Info::Version))));
        assert!(matches!(parsed(&["--help"]), Ok(Parsed::Print(Info::Help))));
        assert!(matches!(parsed(&["terminal", "Work", "--list-actions"]), Ok(Parsed::Print(Info::Actions))));
        assert!(matches!(parsed(&["--shell-integration", "bash"]), Ok(Parsed::Print(Info::ShellScript(_)))));
        assert!(refused(&["--shell-integration", "tcsh"]).starts_with("--shell-integration needs a shell: "));
    }

    /// `--config` is handed back for `main` to set, never set here.
    #[test]
    fn the_config_option_is_returned() {
        let before = std::env::var_os("BRINDLE_CONFIG");
        assert_eq!(parse(&["--config", "/tmp/x.toml", "terminal"]).config, Some(PathBuf::from("/tmp/x.toml")));
        assert_eq!(std::env::var_os("BRINDLE_CONFIG"), before);
        assert_eq!(parse(&[]).config, None);
    }

    #[test]
    fn the_help_names_the_subcommand_and_not_the_flat_options() {
        for named in ["brindle terminal", "-d, --working-directory", "-e, --command", "--attach"] {
            assert!(HELP.contains(named), "{named}");
        }
        for named in [
            "brindle agent [PROFILE] [-d DIR] [-p PROMPT] [-o KEY=VALUE]... [OPTIONS]",
            "\nAGENT:\n",
            "-p, --prompt <PROMPT>",
            "-o, --option <KEY=VALUE>",
        ] {
            assert!(HELP.contains(named), "{named}");
        }
        assert!(!HELP.contains("-p, --profile"));
    }

    /// agents-profiles 6.10: the README's `brindle agent` lines are the
    /// help's: the usage block's form, and the lines it quotes from
    /// `--help` verbatim.
    #[test]
    fn the_readme_quotes_the_agent_help() {
        let readme = include_str!("../README.md");
        assert!(readme.contains("\nbrindle agent [PROFILE] [-d DIR] [-p PROMPT] "), "the usage block's line");
        let opening = "From `brindle --help`:\n\n```\n";
        let start = readme.find(opening).expect("the quoted help") + opening.len();
        let quoted = &readme[start..];
        let quoted = &quoted[..quoted.find("```").expect("its end")];
        assert!(quoted.lines().any(|line| line.contains("brindle agent")), "{quoted}");
        assert!(HELP.contains(quoted), "README quotes {quoted:?}, which `--help` doesn't print");
    }

    #[test]
    fn an_unknown_action_is_a_usage_error() {
        let why = refused(&["--action", "split_zone_rihgt", "--dump-screen-after", "3"]);
        assert!(why.contains("--action") && why.contains("\"split_zone_rihgt\""), "{why}");
        assert!(matches!(&parse(&["--action", "split_zone_right"]).steps[..], [Step::Action(name)] if name == "split_zone_right"));
    }

    #[test]
    fn a_bad_key_is_a_usage_error() {
        let why = refused(&["--key", "ctrl-a-b"]);
        assert!(why.starts_with("--key: ") && why.contains("ctrl-a-b"), "{why}");
    }

    #[test]
    fn a_bad_pointer_position_is_a_usage_error() {
        for (option, position) in
            [
            ("--hover", "3"),
            ("--click", "hyper-3,0"),
            ("--click", "a,b"),
            ("--right-click", "3"),
            ("--right-click", "hyper-3,0"),
            ("--press", "3"),
            ("--release", "a,b"),
            ("--double-click", "3"),
            ("--click", "@copy-mesage:1"),
            ("--click", "@tab:0+2,0"),
            ("--hover", "@tab:0+0.5"),
            ("--double-click", "hyper-@tab:0"),
            ("--right-click", "@"),
            ("--press", "@2/tab:0"),
        ]
        {
            let why = refused(&[option, position]);
            assert!(why.starts_with(&format!("{option}: ")), "{option} {position}: {why}");
        }
        assert!(refused(&["--click", "@copy-mesage:1"]).contains("copy-mesage"));
        assert!(refused(&["--click", "@tab:0+2,0"]).contains("\"2\""));
        assert!(refused(&["--double-click", "hyper-@tab:0"]).contains("hyper"));
        // Holds are checked once every option is read, naming the step.
        let why = refused(&["--release", "@tab:0"]);
        assert!(why.contains("--release @tab:0"), "{why}");
        let why = refused(&["--press", "0,0", "--press", "@tab:1"]);
        assert!(why.contains("--press @tab:1"), "{why}");
        assert!(parse(&["--press", "0,0", "--hover", "@tab:1", "--release", "@tab:1"]).has_element_steps());
        assert!(!parse(&["--press", "0,0", "--hover", "4,1", "--release", "4,1"]).has_element_steps());
        assert!(!parse(&["--send", "x"]).has_element_steps());
        let args = parse(&["--double-click", "ctrl-@2/stop+0,1", "--hover", "@settings-row:my shell"]);
        let [Step::Pointer(double), Step::Pointer(hover)] = &args.steps[..] else { panic!("{:?}", args.steps) };
        assert_eq!((double.action, double.modifiers.control, double.pos.as_str()), (PointerAction::DoubleClick, true, "ctrl-@2/stop+0,1"));
        assert!(matches!(&double.target, PointerTarget::Element { zone: Some(ids::ZoneId(2)), .. }), "{double:?}");
        assert!(matches!(&hover.target, PointerTarget::Element { name: pointer_hook::HitName::SettingsRow(row), .. } if row == "my shell"));
        let args = parse(&["--click", "ctrl-3,1"]);
        let [Step::Pointer(step)] = &args.steps[..] else { panic!("{:?}", args.steps) };
        assert_eq!((&step.target, step.action, step.modifiers.control), (&PointerTarget::Cell { col: 3, row: 1 }, PointerAction::Click(PointerButton::Left), true));
        let args = parse(&["--right-click", "shift-5,2"]);
        let [Step::Pointer(step)] = &args.steps[..] else { panic!("{:?}", args.steps) };
        assert_eq!((&step.target, step.action, step.modifiers.shift), (&PointerTarget::Cell { col: 5, row: 2 }, PointerAction::Click(PointerButton::Right), true));
        let args = parse(&["--press", "0,0", "--release", "alt-4,1"]);
        let [Step::Pointer(press), Step::Pointer(release)] = &args.steps[..] else { panic!("{:?}", args.steps) };
        assert_eq!((&press.target, press.action), (&PointerTarget::Cell { col: 0, row: 0 }, PointerAction::Press));
        assert_eq!((&release.target, release.action, release.modifiers.alt), (&PointerTarget::Cell { col: 4, row: 1 }, PointerAction::Release, true));
    }

    #[test]
    fn a_tilde_in_a_path_argument_is_the_home_directory() {
        assert_eq!(terminal(&["terminal", "-d", "~/src"]).cwd, Some(PathBuf::from("/home/u/src")));
        assert_eq!(terminal(&["terminal", "-d", "~"]).cwd, Some(PathBuf::from("/home/u")));
        assert_eq!(parse(&["--latency-log", "~/l.tsv"]).latency_log, Some(PathBuf::from("/home/u/l.tsv")));
        assert_eq!(terminal(&["terminal", "-d", "/srv"]).cwd, Some(PathBuf::from("/srv")));
    }

    /// Bare `brindle` opens nothing of its own; `brindle terminal` and
    /// `brindle agent`, even alone, ask for a tab; `--attach` for its
    /// session.
    #[test]
    fn what_a_launch_opens_as_its_active_tab() {
        let here = || Some(PathBuf::from("/work"));
        for args in [&[][..], &["--send", "x", "--dump-screen-after", "3"], &["--no-restore"]] {
            assert!(parse(args).opening(0, here()).is_none(), "{args:?}");
        }
        let Some(Opening::Tab(tab)) = parse(&["terminal"]).opening(3, here()) else {
            panic!("brindle terminal opens a tab")
        };
        assert_eq!((tab.profile, tab.with, tab.cwd), (3, LaunchWith::Scripted, None));
        let Some(Opening::Tab(tab)) = parse(&["terminal", "-d", "/tmp", "-e", "htop", "-d", "1"]).opening(1, here())
        else {
            panic!("a command opens a tab")
        };
        assert_eq!(
            (tab.profile, tab.with, tab.cwd),
            (1, LaunchWith::Command("htop".into(), vec!["-d".into(), "1".into()]), Some("/tmp".into()))
        );
        // An agent launch: the directory it runs in, `-d` relative to it,
        // and its first prompt.
        let Some(Opening::Tab(tab)) = parse(&["agent"]).opening(2, here()) else { panic!("brindle agent opens a tab") };
        assert_eq!(
            (tab.profile, tab.with, tab.cwd),
            (2, LaunchWith::Agent { launched_in: here(), first: None, choose: None, options: Vec::new() }, None)
        );
        let Some(Opening::Tab(tab)) = parse(&["agent", "Fake", "-d", "src", "-p", "hi"]).opening(1, here()) else {
            panic!("brindle agent opens a tab")
        };
        let first = FirstPrompt::new("hi".into()).ok();
        assert_eq!(
            (tab.profile, tab.with, tab.cwd),
            (1, LaunchWith::Agent { launched_in: here(), first, choose: None, options: Vec::new() }, Some("/work/src".into()))
        );
        // `-c` and `-r` ask the tab to choose its conversation
        // (`agent-conversations-cli`).
        for (args, choose) in [(["agent", "-c"], LaunchChoice::Last), (["agent", "-r"], LaunchChoice::List)] {
            let Some(Opening::Tab(tab)) = parse(&args).opening(0, here()) else { panic!("{args:?} opens a tab") };
            let with = LaunchWith::Agent { launched_in: here(), first: None, choose: Some(choose), options: Vec::new() };
            assert_eq!(tab.with, with, "{args:?}");
        }
        // `-o`'s values go with the tab (`agents-option-flags`).
        let Some(Opening::Tab(tab)) = parse(&["agent", "-o", "mode=plan"]).opening(0, here()) else { panic!("a tab") };
        let options = vec![parse_launch_option("mode=plan").unwrap()];
        assert_eq!(tab.with, LaunchWith::Agent { launched_in: here(), first: None, choose: None, options });
        #[cfg(any(target_os = "linux", windows))]
        assert!(matches!(parse(&["--attach", "7"]).opening(0, here()), Some(Opening::Attach(7))));
    }

    #[test]
    fn debug_options_make_a_debug_run() {
        assert!(!parse(&["terminal", "work", "-e", "htop"]).is_debug_run());
        for args in [
            &["--send", "x"][..],
            &["--action", "new_tab"],
            &["--dump-screen-after", "2"],
            &["--latency-bench", "5"],
            &["--modality", "pointer"],
            &["--hover", "@tab:0"],
            &["--double-click", "1,0"],
        ] {
            assert!(parse(args).is_debug_run(), "{args:?}");
        }
    }

    #[test]
    fn the_wait_limit_is_thirty_step_intervals() {
        assert_eq!(wait_for_limit(Duration::from_secs(1)), Duration::from_secs(30), "the default interval");
        assert_eq!(wait_for_limit(Duration::from_secs(2)), Duration::from_secs(60));
        assert_eq!(wait_for_limit(Duration::from_secs_f64(0.1)), Duration::from_secs(3));
        let stretched = parse(&["--step-interval", "2", "--wait-for", "x"]);
        assert_eq!(wait_for_limit(Duration::from_secs_f64(stretched.step_interval.unwrap_or(1.0))), Duration::from_secs(60));
    }

    #[test]
    fn the_wait_log_describes_pending_and_timed_out_waits() {
        let waits = WaitLog::default();
        assert_eq!(waits.describe(), "", "no wait step, no line");
        let found = waits.begin(WaitTarget::Screen, "found");
        waits.clear(found);
        assert_eq!(waits.describe(), "", "a wait that found its text leaves nothing");
        let first = waits.begin(WaitTarget::Screen, "NEVER");
        assert_eq!(waits.describe(), "--- wait-for pending \"NEVER\"\n");
        waits.set(first, WaitState::TimedOut);
        waits.begin(WaitTarget::Screen, "two\nlines \"q\"");
        assert_eq!(
            waits.describe(),
            "--- wait-for timeout \"NEVER\"\n--- wait-for pending \"two\\nlines \\\"q\\\"\"\n",
            "text is escaped onto one line"
        );
    }

    /// A handle is given out once: a wait that ended, its entry cleared,
    /// can't mark or clear a later wait, even the next one begun.
    #[test]
    fn the_wait_log_never_reuses_a_handle() {
        let waits = WaitLog::default();
        let first = waits.begin(WaitTarget::Screen, "one");
        waits.clear(first);
        let second = waits.begin(WaitTarget::Screen, "two");
        assert_ne!(first, second);
        waits.set(first, WaitState::TimedOut);
        waits.clear(first);
        assert_eq!(waits.describe(), "--- wait-for pending \"two\"\n");
        waits.clear(second);
        let third = waits.begin(WaitTarget::Screen, "three");
        assert!(third != first && third != second);
        waits.set(third, WaitState::TimedOut);
        assert_eq!(waits.describe(), "--- wait-for timeout \"three\"\n");
    }

    /// A pointer step that pressed nothing is a line after the wait lines
    /// and before the steps left (`debug-pointer-hook`, decision 6).
    #[test]
    fn the_pointer_misses_follow_the_wait_lines() {
        let waits = WaitLog::default();
        waits.plan(4);
        waits.start_step();
        waits.begin(WaitTarget::Screen, "x");
        let step = PointerStep::parse("@confirm:cancel", PointerAction::Click(PointerButton::Left)).expect("parses");
        waits.miss(&step, pointer_hook::Miss::Absent);
        let cell = PointerStep::parse("3,1", PointerAction::Hover).expect("parses");
        waits.miss(&cell, pointer_hook::Miss::NoTerminal);
        assert_eq!(
            waits.describe(),
            "--- wait-for pending \"x\"\n\
             --- pointer-step missed \"@confirm:cancel\" reason=absent\n\
             --- pointer-step missed \"3,1\" reason=no-terminal\n\
             --- steps unstarted 3\n"
        );
    }

    /// A dump taken before the last steps started says how many are left,
    /// after the wait lines; once every step started it says nothing.
    #[test]
    fn the_wait_log_counts_the_steps_not_started() {
        let waits = WaitLog::default();
        waits.plan(3);
        assert_eq!(waits.describe(), "--- steps unstarted 3\n");
        waits.start_step();
        let id = waits.begin(WaitTarget::Screen, "x");
        assert_eq!(waits.describe(), "--- wait-for pending \"x\"\n--- steps unstarted 2\n");
        waits.clear(id);
        waits.start_step();
        waits.start_step();
        assert_eq!(waits.describe(), "", "every step started");
        waits.start_step();
        assert_eq!(waits.describe(), "", "never below none");
    }

    /// A `--dump-when` run's ready dump is checked only once the step loop
    /// has started every step, so it never reports steps left, however
    /// many steps ready pacing ran at once; its deadline dump, taken while
    /// a wait still runs, reports the steps after that wait as any early
    /// dump does.
    #[test]
    fn a_ready_dump_has_no_steps_left_but_a_deadline_dump_may() {
        let steps = [send("one"), wait("a"), send("two"), wait("b")];
        let waits = WaitLog::default();
        waits.plan(steps.len());
        let mut previous = None;
        for step in &steps[..2] {
            assert_eq!(step_delay(Pacing::Ready, previous, step, Duration::from_secs(1)).is_zero(), step.wait().is_some());
            previous = Some(step);
            waits.start_step();
        }
        waits.begin(WaitTarget::Screen, "a");
        assert_eq!(
            waits.describe(),
            "--- wait-for pending \"a\"\n--- steps unstarted 2\n",
            "the deadline's dump during the first wait"
        );

        let waits = WaitLog::default();
        waits.plan(steps.len());
        for _ in &steps {
            waits.start_step();
        }
        assert_eq!(waits.describe(), "", "the ready dump, after the loop");
    }

    #[test]
    fn a_dump_wait_has_lines_of_its_own() {
        let waits = WaitLog::default();
        let first = waits.begin(WaitTarget::Dump, "--- focus palette");
        waits.begin(WaitTarget::Screen, "x");
        waits.begin(WaitTarget::Dump, "two\nlines");
        waits.set(first, WaitState::TimedOut);
        assert_eq!(
            waits.describe(),
            "--- wait-for-dump timeout \"--- focus palette\"\n--- wait-for pending \"x\"\n\
             --- wait-for-dump pending \"two\\nlines\"\n"
        );
    }

    #[test]
    fn polls_back_off_from_ten_milliseconds_to_a_hundred() {
        let ms = Duration::from_millis;
        let mut gap = None;
        let mut gaps = Vec::new();
        for _ in 0..6 {
            let next = next_poll(gap);
            gaps.push(next);
            gap = Some(next);
        }
        assert_eq!(gaps, [ms(10), ms(20), ms(40), ms(80), ms(100), ms(100)]);
        for previous in [None, Some(ms(1)), Some(ms(60)), Some(ms(100)), Some(Duration::from_secs(5))] {
            assert!(next_poll(previous) <= POLL_CAP, "{previous:?}");
        }
    }

    fn send(text: &str) -> Step {
        Step::Send(text.into())
    }

    fn wait(text: &str) -> Step {
        Step::Wait(WaitTarget::Screen, text.into())
    }

    #[test]
    fn fixed_pacing_keeps_the_interval_before_every_step() {
        let i = Duration::from_secs(2);
        let fixed = |previous: Option<&Step>, step: &Step| step_delay(Pacing::Fixed, previous, step, i);
        assert_eq!(fixed(None, &send("a")), Duration::from_secs(3), "one and a half intervals first");
        assert_eq!(fixed(None, &wait("a")), Duration::from_secs(3));
        assert_eq!(fixed(Some(&send("a")), &wait("a")), i, "a wait too");
        assert_eq!(fixed(Some(&wait("a")), &send("a")), i, "the step after a wait too");
        assert_eq!(fixed(Some(&send("a")), &send("b")), i);
    }

    #[test]
    fn ready_pacing_runs_a_wait_and_the_step_after_it_at_once() {
        let i = Duration::from_secs(2);
        let ready = |previous: Option<&Step>, step: &Step| step_delay(Pacing::Ready, previous, step, i);
        let dump_wait = Step::Wait(WaitTarget::Dump, "x".into());
        assert_eq!(ready(None, &wait("a")), Duration::ZERO, "a first wait");
        assert_eq!(ready(Some(&send("a")), &wait("a")), Duration::ZERO);
        assert_eq!(ready(Some(&send("a")), &dump_wait), Duration::ZERO);
        assert_eq!(ready(Some(&wait("a")), &send("a")), Duration::ZERO, "the step after a wait");
        assert_eq!(ready(Some(&dump_wait), &wait("b")), Duration::ZERO);
        assert_eq!(ready(None, &send("a")), Duration::from_secs(3), "a plain first step as before");
        assert_eq!(ready(Some(&send("a")), &send("b")), i, "plain steps keep the interval");
    }

    #[test]
    fn missing_texts_are_those_the_dump_lacks_in_order() {
        let texts = vec!["b-4".to_string(), "a-2".to_string(), "NEVER".to_string()];
        assert_eq!(missing_texts("a-2\nb-4\n", &texts), ["NEVER"]);
        assert_eq!(missing_texts("", &texts), ["b-4", "a-2", "NEVER"]);
        assert!(missing_texts("a-2 b-4 NEVER", &texts).is_empty());
    }

    #[test]
    fn dump_when_timeouts_are_escaped_onto_one_line() {
        assert_eq!(dump_when_lines(&[]), "");
        assert_eq!(
            dump_when_lines(&["NEVER", "two\nlines \"q\""]),
            "--- dump-when timeout \"NEVER\"\n--- dump-when timeout \"two\\nlines \\\"q\\\"\"\n"
        );
    }

    #[test]
    fn the_dump_note_says_when_and_why() {
        let note = dump_when_note(Duration::from_millis(3240), Duration::from_secs(10), DumpCause::Matched);
        assert_eq!(note, "--dump-when: dumped 3.2 s after the window opened (deadline 10.0 s): matched");
        assert!(dump_when_note(Duration::from_secs(10), Duration::from_secs(10), DumpCause::Deadline).ends_with(": deadline"));
    }

    #[test]
    fn a_plain_step_expects_the_waits_up_to_the_next_plain_step() {
        let dump_texts = vec!["done".to_string()];
        let steps = [send("one"), wait("a"), Step::Wait(WaitTarget::Dump, "b".into()), send("two"), wait("c")];
        assert_eq!(
            expected_after(&steps, 0, &dump_texts),
            [Expected::Wait(WaitTarget::Screen, "a"), Expected::Wait(WaitTarget::Dump, "b")],
            "not the --dump-when texts while a plain step follows"
        );
        assert!(expected_after(&steps, 1, &dump_texts).is_empty(), "a wait expects nothing");
        assert_eq!(
            expected_after(&steps, 3, &dump_texts),
            [Expected::Wait(WaitTarget::Screen, "c"), Expected::DumpWhen("done")],
            "the last plain step expects the --dump-when texts too"
        );
        assert_eq!(expected_after(&[send("x")], 0, &dump_texts), [Expected::DumpWhen("done")]);
        assert!(expected_after(&steps, 9, &dump_texts).is_empty());
    }

    #[test]
    fn stale_texts_are_only_those_already_showing() {
        let expected = [
            Expected::Wait(WaitTarget::Screen, "mark-6"),
            Expected::Wait(WaitTarget::Screen, "fresh"),
            Expected::Wait(WaitTarget::Dump, "--- focus terminal"),
            Expected::DumpWhen("mark-6"),
        ];
        let screen = "$ echo mark-6\nmark-6\n";
        let dump = "--- screen\nmark-6\n--- focus terminal modality=keyboard\n";
        assert_eq!(
            stale_texts(&expected, screen, dump),
            [expected[0], expected[2], expected[3]],
            "screen waits read the screen, the others the dump"
        );
        assert_eq!(stale_texts(&expected[..1], "", "mark-6"), [], "a screen wait doesn't read the dump");
        let warning = Expected::DumpWhen("mark-6").stale_warning();
        assert!(warning.starts_with("--dump-when \"mark-6\" already showed"), "{warning}");
        let warning = Expected::Wait(WaitTarget::Dump, "x").stale_warning();
        assert!(warning.starts_with("--wait-for-dump \"x\" already showed"), "{warning}");
    }

    #[test]
    fn dump_when_and_wait_for_dump_are_parsed() {
        let args = parse(&["--wait-for-dump", r"a\nb", "--dump-when", r"x\r", "--dump-when", "y", "--dump-screen-after", "4"]);
        assert!(matches!(&args.steps[..], [Step::Wait(WaitTarget::Dump, text)] if text == "a\nb"));
        let deadline = Duration::from_secs(4);
        assert_eq!(args.dump, Some(DumpTrigger::When { texts: vec!["x\r".into(), "y".into()], deadline }));
        assert_eq!(args.dump.as_ref().map(DumpTrigger::pacing), Some(Pacing::Ready));
        assert!(args.is_debug_run());
        let fixed = parse(&["--dump-screen-after", "4"]).dump;
        assert_eq!(fixed.as_ref().map(DumpTrigger::pacing), Some(Pacing::Fixed));
        assert!(parse(&["--wait-for-dump", "x"]).is_debug_run());
        assert!(refused(&["--wait-for-dump"]).starts_with("--wait-for-dump needs "));
        assert!(refused(&["--dump-when"]).starts_with("--dump-when needs "));
    }

    #[test]
    fn dump_when_needs_a_deadline_and_no_latency_bench() {
        let why = refused(&["--dump-when", "ready"]);
        assert!(why.starts_with("--dump-when needs --dump-screen-after"), "{why}");
        let why = refused(&["--latency-bench", "10", "--dump-when", "ready", "--dump-screen-after", "5"]);
        assert!(why.starts_with("--dump-when can't be given with --latency-bench"), "{why}");
        let why = refused(&["--dump-when", "ready", "--dump-screen-after", "5", "--latency-bench", "10"]);
        assert!(why.starts_with("--dump-when can't"), "in any order: {why}");
        assert!(parse(&["--latency-bench", "10", "--dump-screen-after", "5"]).dump.is_some());
    }

    /// `--send` and `--wait-for` text: `\r`, `\n`, `\e` and `\t` become
    /// the controls; a lone backslash and any other text stay as they are.
    #[test]
    fn step_text_turns_four_escapes_into_controls() {
        assert_eq!(unescape(r"echo hi\r"), "echo hi\r");
        assert_eq!(unescape(r"one\ntwo"), "one\ntwo");
        assert_eq!(unescape(r"\e[A"), "\x1b[A");
        assert_eq!(unescape(r"a\tb"), "a\tb");
        assert_eq!(unescape(r"\r\n\e\t"), "\r\n\x1b\t");
        assert_eq!(unescape("\\"), "\\");
        assert_eq!(unescape(r"C:\Users"), r"C:\Users");
        assert_eq!(unescape(r"\a \x41 \0"), r"\a \x41 \0");
        assert_eq!(unescape("plain text, ünïcode"), "plain text, ünïcode");
        assert_eq!(unescape(""), "");
    }

    #[test]
    fn key_and_modality_steps_keep_their_order() {
        let args =
            parse(&["--key", "shift-tab", "--modality", "pointer", "--action", "new_tab", "--modality", "keyboard"]);
        assert!(args.is_debug_run());
        let steps: Vec<String> = args
            .steps
            .iter()
            .map(|s| match s {
                Step::Key(keystroke) => format!("Key({})", keystroke.unparse(actions::host_os())),
                other => format!("{other:?}"),
            })
            .collect();
        assert_eq!(steps, ["Key(shift-tab)", "Modality(Pointer)", r#"Action("new_tab")"#, "Modality(Keyboard)"]);
    }

    /// `agents-prompt-images` 6.5: `--attach-file` takes a readable file as
    /// a step, in order, and makes a debug run; a missing file, a directory
    /// and a missing value are usage errors naming the option.
    #[test]
    fn attach_file_is_a_step_and_an_unreadable_file_a_usage_error() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        let args = parse(&["--send", "x", "--attach-file", file]);
        assert!(args.is_debug_run());
        let steps: Vec<String> = args.steps.iter().map(|s| format!("{s:?}")).collect();
        assert_eq!(steps, [r#"Send("x")"#.to_string(), format!("AttachFile({file:?})")]);
        let missing = concat!(env!("CARGO_MANIFEST_DIR"), "/no-such-file.png");
        assert!(refused(&["--attach-file", missing]).starts_with("--attach-file: "), "a missing file");
        let dir = env!("CARGO_MANIFEST_DIR");
        assert_eq!(refused(&["--attach-file", dir]), format!("--attach-file: {dir} is a directory"));
        assert!(refused(&["--attach-file"]).contains("--attach-file"), "no value");
    }

    #[test]
    fn a_launch_becomes_a_request_for_the_instance() {
        let here = PathBuf::from("/home/u/src");
        let request = parse(&["terminal", "work", "-d", "rel", "-e", "htop", "-d", "1"])
            .instance_request(Some(here.clone()), Some("tok".into()));
        assert_eq!(request.kind.as_deref(), Some("terminal"));
        assert_eq!(request.profile.as_deref(), Some("work"));
        assert_eq!(request.cwd, Some(here.join("rel")), "-d is made absolute here");
        assert_eq!(request.command, Some(vec!["htop".into(), "-d".into(), "1".into()]));
        assert_eq!((request.launch_dir, request.activation_token.as_deref()), (Some(here), Some("tok")));
        // A bare launch stays as older Brindles read it, and `brindle
        // terminal` alone names only its kind.
        assert_eq!(parse(&[]).instance_request(None, None).encode(), "{}\n");
        assert_eq!(parse(&["terminal"]).instance_request(None, None).encode(), "{\"kind\":\"terminal\"}\n");
        #[cfg(any(target_os = "linux", windows))]
        assert_eq!(parse(&["--attach", "7"]).instance_request(None, None).encode(), "{\"attach\":7}\n");
    }

    #[test]
    fn a_launch_that_opens_its_own_tab_checks_its_profile() {
        let config = Config::parse("default_profile = \"b\"\n[[profiles]]\nname = \"a\"\n[[profiles]]\nname = \"b\"\n").unwrap().config;
        assert_eq!(launch_profile(&parse(&[]).asked, &config, false), Ok(1));
        assert_eq!(launch_profile(&parse(&["terminal"]).asked, &config, false), Ok(1));
        assert_eq!(launch_profile(&parse(&["terminal", "A"]).asked, &config, false), Ok(0));
        let refusal = launch_profile(&parse(&["terminal", "wrk"]).asked, &config, false).unwrap_err();
        assert_eq!(refusal.to_string(), "no profile is named \"wrk\" (the profiles are: a, b)");
        let refusal = launch_profile(&parse(&["agent"]).asked, &config, false).unwrap_err();
        assert!(refusal.to_string().starts_with("the config has no agent profile"), "{refusal}");
        let config = Config::parse(
            "default_profile = \"fake\"\n[[profiles]]\nname = \"a\"\n[[profiles]]\nname = \"fake\"\ntype = \"agent\"\ncommand = \"f\"\n",
        )
        .unwrap()
        .config;
        assert_eq!(launch_profile(&parse(&[]).asked, &config, false), Ok(1), "bare brindle: the default, whatever its kind");
        assert_eq!(launch_profile(&parse(&["agent"]).asked, &config, false), Ok(1));
        assert_eq!(launch_profile(&parse(&["terminal"]).asked, &config, false), Ok(0), "the first terminal profile");
        let refusal = launch_profile(&parse(&["agent", "a"]).asked, &config, false).unwrap_err();
        assert_eq!(refusal.to_string(), "\"a\" is a terminal profile: open it with brindle terminal a");
    }

    /// `agents-option-flags` 2.5: the profile's `options` and the launch's
    /// `-o` values together name at most 32 keys, a key both name counting
    /// once; past that the launch is refused, as an unknown profile is,
    /// whether it opens its own tab or is handed to a running Brindle.
    #[test]
    fn a_launch_naming_too_many_starting_values_with_its_profiles_is_refused() {
        let thirty: Vec<String> = (0..30).map(|n| format!("k{n} = \"v\"")).collect();
        let toml = format!("[[profiles]]\nname = \"Claude\"\ntype = \"agent\"\ncommand = \"c\"\noptions = {{ {} }}\n", thirty.join(", "));
        let config = Config::parse(&toml).unwrap().config;
        let args = |extra: &[&str]| {
            let mut args = vec!["agent", "Claude"];
            for option in extra {
                args.extend(["-o", option]);
            }
            parse(&args).asked
        };
        assert_eq!(launch_profile(&args(&["a=1", "b=2"]), &config, false), Ok(0), "32 keys");
        assert_eq!(launch_profile(&args(&["K0=x", "k1=y", "a=1", "b=2"]), &config, false), Ok(0), "keys both name count once");
        let refusal = launch_profile(&args(&["a=1", "b=2", "c=3"]), &config, false).unwrap_err();
        assert_eq!(
            refusal.to_string(),
            "a conversation takes at most 32 starting values; Claude's options and the -o values name 33"
        );
        let request = parse(&["agent", "Claude", "-o", "a=1", "-o", "b=2", "-o", "c=3"]).instance_request(None, None);
        let Err(refused) = forwarded_launch(&request, &Listing::Skipped, &config, false) else { panic!("refused") };
        assert_eq!(
            instance::Answer::line(&refused.answer()),
            "usage: a conversation takes at most 32 starting values; Claude's options and the -o values name 33\n"
        );
        // Within the bound, the running Brindle opens the tab with them.
        let request = parse(&["agent", "Claude", "-o", "mode=plan"]).instance_request(None, None);
        let opened = forwarded_launch(&request, &Listing::Skipped, &config, false);
        let Ok(Some(Launch::Request(LaunchRequest { with: LaunchWith::Agent { options, .. }, .. }))) = opened else {
            panic!("an agent tab")
        };
        assert_eq!(options, vec![parse_launch_option("mode=plan").unwrap()]);
    }

    #[test]
    fn forwarded_requests_open_tabs() {
        let config = Config::parse("default_profile = \"a\"\n[[profiles]]\nname = \"a\"\n[[profiles]]\nname = \"b\"\n").unwrap().config;
        let request = |r: instance::Request| forwarded_launch(&r, &Listing::Skipped, &config, false).map(|l| l.map(opens));
        assert_eq!(request(instance::Request { launch_dir: Some("/x".into()), ..Default::default() }), Ok(None), "a plain launch only raises");
        assert_eq!(
            request(instance::Request { command: Some(vec!["htop".into()]), launch_dir: Some("/srv".into()), ..Default::default() }),
            Ok(Some(Opens::Tab(0, Some(("htop".into(), vec![])), Some("/srv".into())))),
            "an older launch's command opens a tab where it was typed"
        );
        assert_eq!(
            request(instance::Request { profile: Some("b".into()), launch_dir: Some("/srv".into()), ..Default::default() }),
            Ok(Some(Opens::Tab(1, None, None))),
            "only a command starts where it was typed"
        );
        assert_eq!(
            request(instance::Request { kind: Some("terminal".into()), ..Default::default() }),
            Ok(Some(Opens::Tab(0, None, None))),
            "brindle terminal alone opens a default-profile tab"
        );
        let Ok(Some(Opens::Attach(7, Err(_)))) = request(instance::Request { attach: Some(7), ..Default::default() }) else {
            panic!("--attach without a listing says why")
        };
    }

    /// A forwarded `brindle agent` opens an agent tab: the instance checks
    /// the profile against its own config (each refusal a usage error), and
    /// the tab starts in `-d`, else as the profile and the directory the
    /// launch ran in say, with the launch's first prompt.
    #[test]
    fn forwarded_agent_requests_open_agent_tabs() {
        let config = Config::parse(
            "default_profile = \"a\"\n[[profiles]]\nname = \"a\"\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"f\"\n",
        )
        .unwrap()
        .config;
        let request = |r: instance::Request| forwarded_launch(&r, &Listing::Skipped, &config, false).map(|l| l.map(opens));
        let agent = |profile: Option<&str>, cwd: Option<&str>, prompt: Option<&str>| instance::Request {
            kind: Some("agent".into()),
            launch_dir: Some("/work".into()),
            agent: Some(instance::AgentRequest {
                profile: profile.map(str::to_string),
                cwd: cwd.map(PathBuf::from),
                prompt: prompt.map(str::to_string),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            request(agent(None, None, Some("hi"))),
            Ok(Some(Opens::Agent(1, Some("/work".into()), Some("hi".into()), None))),
            "the first agent profile, opened by the command"
        );
        assert_eq!(
            request(agent(Some("Fake"), Some("/srv"), None)),
            Ok(Some(Opens::Agent(1, Some("/work".into()), None, Some("/srv".into()))))
        );
        for (profile, says) in [
            ("wrk", "no profile is named \"wrk\" (the profiles are: a, Fake)"),
            ("a", "\"a\" is a terminal profile: open it with brindle terminal a"),
        ] {
            let Err(Refusal::Usage(refusal)) = request(agent(Some(profile), None, None)) else {
                panic!("{profile}: a usage error")
            };
            assert_eq!(refusal.to_string(), says);
        }
        let shells = Config::parse("[[profiles]]\nname = \"a\"\n").unwrap().config;
        let Err(Refusal::Usage(refusal)) = forwarded_launch(&agent(None, None, None), &Listing::Skipped, &shells, false)
        else {
            panic!("no agent profile: a usage error")
        };
        assert!(refusal.to_string().starts_with("the config has no agent profile"), "{refusal}");
    }

    #[test]
    fn a_forwarded_unknown_profile_or_kind_is_refused() {
        let config = Config::parse("[[profiles]]\nname = \"Shell\"\n").unwrap().config;
        let request = |r: instance::Request, error| forwarded_launch(&r, &Listing::Skipped, &config, error).err();
        let wrk = || instance::Request { kind: Some("terminal".into()), profile: Some("wrk".into()), ..Default::default() };
        let Some(Refusal::Usage(refusal)) = request(wrk(), false) else { panic!("an unknown profile is a usage error") };
        assert_eq!(refusal.to_string(), "no profile is named \"wrk\" (the profiles are: Shell)");
        let Some(Refusal::Usage(refusal)) = request(wrk(), true) else { panic!("an unknown profile is a usage error") };
        assert!(refusal.to_string().contains("the config has an error"), "{refusal}");
        let answer = Refusal::Usage(refusal).answer();
        assert!(matches!(answer, instance::Answer::Usage(_)), "{answer:?}");
        let agent = instance::Request { kind: Some("agent".into()), ..Default::default() };
        let Some(Refusal::Unasked(instance::Unasked::Refused(why))) = request(agent, false) else {
            panic!("an agent kind without its fields")
        };
        assert_eq!(why, "an agent request needs its agent fields");
        let chat = instance::Request { kind: Some("chat".into()), ..Default::default() };
        let Some(Refusal::Unasked(instance::Unasked::Refused(why))) = request(chat, false) else {
            panic!("an unknown kind is refused")
        };
        assert!(why.contains("can't open chat tabs"), "{why}");
    }

    /// Every [`workspace::LaunchRefusal`] a forwarded agent launch meets is
    /// a `usage:` answer, which the launch prints and exits 2 on.
    #[test]
    fn a_forwarded_agent_launchs_refusals_are_usage_answers() {
        let config = Config::parse("[[profiles]]\nname = \"Shell\"\n").unwrap().config;
        let agent = |profile: Option<&str>| instance::Request {
            kind: Some("agent".into()),
            agent: Some(instance::AgentRequest { profile: profile.map(Into::into), ..Default::default() }),
            ..Default::default()
        };
        let cases = [
            (agent(Some("wrk")), "usage: no profile is named \"wrk\" (the profiles are: Shell)\n"),
            (agent(Some("shell")), "usage: \"Shell\" is a terminal profile: open it with brindle terminal Shell\n"),
            (agent(None), "usage: the config has no agent profile (add one with type = \"agent\"; the profiles are: Shell)\n"),
        ];
        for (request, line) in cases {
            let Err(refusal @ Refusal::Usage(_)) = forwarded_launch(&request, &Listing::Skipped, &config, false) else {
                panic!("{request:?} is a usage error")
            };
            assert_eq!(instance::Answer::line(&refusal.answer()), line);
        }
        let terminal = |profile: &str| instance::Request {
            kind: Some("terminal".into()),
            profile: Some(profile.into()),
            ..Default::default()
        };
        let config = Config::parse("[[profiles]]\nname = \"Shell\"\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"f\"\n")
            .unwrap()
            .config;
        let Err(refusal) = forwarded_launch(&terminal("fake"), &Listing::Skipped, &config, false) else {
            panic!("a terminal launch naming an agent profile is refused")
        };
        assert_eq!(
            instance::Answer::line(&refusal.answer()),
            "usage: \"Fake\" is an agent profile: open it with brindle agent Fake\n"
        );
    }

    /// An agent launch's request carries its own fields and fills none of a
    /// terminal launch's.
    #[test]
    fn an_agent_launch_becomes_a_request_with_its_own_fields() {
        let here = PathBuf::from("/home/u/src");
        let request =
            parse(&["agent", "Fake", "-d", "rel", "-p", "hi"]).instance_request(Some(here.clone()), None);
        assert_eq!(request.kind.as_deref(), Some("agent"));
        assert_eq!(
            request.agent,
            Some(instance::AgentRequest {
                profile: Some("Fake".into()),
                cwd: Some(here.join("rel")),
                prompt: Some("hi".into()),
                ..Default::default()
            }),
            "-d is made absolute here"
        );
        assert_eq!((request.profile, request.cwd, request.command), (None, None, None));
        assert_eq!(parse(&["agent"]).instance_request(None, None).encode(), "{\"kind\":\"agent\",\"agent\":{}}\n");
    }

    #[test]
    fn forwarded_attach_says_why_listing_failed() {
        let config = Config::parse("[[profiles]]\nname = \"a\"\n").unwrap().config;
        let attach = instance::Request { attach: Some(7), ..Default::default() };
        let opened = |listing: &Listing| forwarded_launch(&attach, listing, &config, false).ok().flatten().map(opens);
        assert_eq!(
            opened(&Listing::Failed("timed out".into())),
            Some(Opens::Attach(7, Err("Brindle could not list the terminal server's sessions: timed out".into())))
        );
        assert_eq!(
            opened(&Listing::Listed(vec![listed(7, "g", false)])),
            Some(Opens::Attach(7, Ok(listed(7, "g", false))))
        );
        assert_eq!(
            opened(&Listing::Listed(Vec::new())),
            Some(Opens::Attach(7, Err("the terminal server has no session 7".into()))),
            "only a listing that answered says the session doesn't exist"
        );
    }

    /// A [`Launch`] as a value to compare.
    #[derive(Debug, PartialEq)]
    #[allow(
        clippy::large_enum_variant,
        reason = "a test's value to compare, built once per case: `Attach` holds a whole `SessionInfo`"
    )]
    enum Opens {
        Tab(usize, Option<(String, Vec<String>)>, Option<PathBuf>),
        /// An agent tab: its profile, the directory the launch ran in, its
        /// first prompt and its `-d`.
        Agent(usize, Option<PathBuf>, Option<String>, Option<PathBuf>),
        Restore(WindowState),
        Attach(u32, Result<SessionInfo, String>),
    }

    fn opens(launch: Launch) -> Opens {
        match launch {
            Launch::Request(LaunchRequest { profile, with, cwd }) => match with {
                // The default profile's tab is the window's; `brindle
                // terminal`'s is scripted (`what_a_launch_opens_as_its_active_tab`).
                LaunchWith::Profile | LaunchWith::Scripted => Opens::Tab(profile, None, cwd),
                LaunchWith::Command(program, args) => Opens::Tab(profile, Some((program, args)), cwd),
                LaunchWith::Agent { launched_in, first, choose: _, options: _ } => {
                    Opens::Agent(profile, launched_in, first.map(|first| first.text().to_string()), cwd)
                }
            },
            Launch::Restore(window) => Opens::Restore(window),
            Launch::Attach { session, target } => Opens::Attach(session, *target),
        }
    }

    /// What [`startup_launch`] gives, as values to compare.
    fn startup(
        listing: &Listing,
        recorded: Option<WindowState>,
        restoring: bool,
        attach: Option<u32>,
        asked: Option<LaunchRequest>,
    ) -> (Vec<u32>, Opens, Option<Opens>) {
        let asked = match (attach, asked) {
            (Some(_), Some(_)) => panic!("the parser refuses --attach with a subcommand"),
            (Some(session), None) => Some(Opening::Attach(session)),
            (None, asked) => asked.map(Opening::Tab),
        };
        let startup = startup_launch(listing, recorded, restoring, asked, 2);
        (startup.detached.iter().map(|s| s.session).collect(), opens(startup.first), startup.then.map(opens))
    }

    fn listed(session: u32, key: &str, attached: bool) -> SessionInfo {
        SessionInfo { session, key: key.into(), attached, ..Default::default() }
    }

    /// A local tab that recorded session `id` with `key`.
    fn tab(id: u32, key: &str) -> session::TabState {
        session::TabState::Local {
            profile: "Shell".into(),
            remote: None,
            cwd: Some(PathBuf::from(format!("/t{id}"))),
            title: None,
            zones: None,
            session: Some(session::ServerSession { id, key: key.into() }),
        }
    }

    fn window(tabs: Vec<session::TabState>) -> WindowState {
        WindowState { width: Some(800.0), height: Some(600.0), maximized: false, active: 0, tabs }
    }

    fn htop() -> LaunchRequest {
        LaunchRequest { profile: 1, with: LaunchWith::Command("htop".into(), vec![]), cwd: None }
    }

    #[test]
    fn a_listing_restores_live_zones_and_sweeps_the_rest() {
        let listing = Listing::Listed(vec![
            listed(1, "a", false),
            listed(2, "new", false),
            listed(3, "c", true),
            listed(4, "d", false),
        ]);
        // Zone 1's session is detached; zone 2's id was reused by another
        // session; zone 3's is shown by another Brindle.
        let recorded = window(vec![tab(1, "a"), tab(2, "old"), tab(3, "c")]);
        let (detached, first, then) = startup(&listing, Some(recorded), true, None, None);
        assert_eq!(first, Opens::Restore(window(vec![tab(1, "a")])), "only the live zone is restored");
        assert_eq!(detached, [1, 2, 4], "every detached session, the restored zone's included, and no attached one");
        assert_eq!(then, None);
    }

    #[test]
    fn a_failed_listing_keeps_every_zone_and_sweeps_nothing() {
        let recorded = window(vec![tab(1, "a"), tab(2, "b")]);
        for listing in [Listing::Failed("refused".into()), Listing::Skipped] {
            let (detached, first, then) = startup(&listing, Some(recorded.clone()), true, None, Some(htop()));
            assert_eq!(first, Opens::Restore(recorded.clone()), "{listing:?}: nothing tells a lost zone from a live one");
            assert!(detached.is_empty(), "{listing:?}");
            assert_eq!(then, Some(Opens::Tab(1, Some(("htop".into(), vec![])), None)), "{listing:?}");
        }
    }

    #[test]
    fn a_launch_that_restores_nothing_opens_the_asked_tab_or_a_default_one() {
        // `--no-restore`, or a Brindle that doesn't own the state.
        let (detached, first, then) = startup(&Listing::Skipped, None, false, None, Some(htop()));
        assert_eq!((detached.is_empty(), first, then), (true, Opens::Tab(1, Some(("htop".into(), vec![])), None), None));
        let (_, first, then) = startup(&Listing::Skipped, None, false, None, None);
        assert_eq!((first, then), (Opens::Tab(2, None, None), None), "the default profile's tab");
        // Not restoring: a recorded window is never opened.
        let (_, first, _) = startup(&Listing::Skipped, Some(window(vec![tab(1, "a")])), false, None, None);
        assert_eq!(first, Opens::Tab(2, None, None));
        // No state file: the asked tab, and the detached sessions still
        // open after it.
        let listing = Listing::Listed(vec![listed(5, "e", false)]);
        let (detached, first, then) = startup(&listing, None, true, None, Some(htop()));
        assert_eq!((detached, first, then), (vec![5], Opens::Tab(1, Some(("htop".into(), vec![])), None), None));
        // Every recorded zone lost.
        let (_, first, then) = startup(&Listing::Listed(Vec::new()), Some(window(vec![tab(1, "a")])), true, None, None);
        assert_eq!((first, then), (Opens::Tab(2, None, None), None));
    }

    #[test]
    fn attach_opens_after_the_restored_tabs_and_is_not_swept() {
        let listing = Listing::Listed(vec![listed(1, "a", false), listed(7, "g", false), listed(8, "h", false)]);
        let (detached, first, then) = startup(&listing, Some(window(vec![tab(1, "a")])), true, Some(7), None);
        assert_eq!(first, Opens::Restore(window(vec![tab(1, "a")])));
        assert_eq!(then, Some(Opens::Attach(7, Ok(listed(7, "g", false)))));
        assert_eq!(detached, [1, 8], "--attach's session isn't swept into a tab of its own");
        // `--no-restore --attach 7`: the attached session is the window's.
        let (detached, first, then) = startup(&listing, None, false, Some(7), None);
        assert_eq!((detached.is_empty(), first, then), (true, Opens::Attach(7, Ok(listed(7, "g", false))), None));
    }

    #[test]
    fn attach_without_a_listing_says_why() {
        let failed = Listing::Failed("timed out".into());
        let why = "Brindle could not list the terminal server's sessions: timed out";
        let (_, first, then) = startup(&failed, None, false, Some(7), None);
        assert_eq!((first, then), (Opens::Attach(7, Err(why.into())), None));
        let recorded = window(vec![tab(1, "a")]);
        let (detached, first, then) = startup(&failed, Some(recorded.clone()), true, Some(7), None);
        assert_eq!((detached.is_empty(), first, then), (true, Opens::Restore(recorded), Some(Opens::Attach(7, Err(why.into())))));
    }

    /// A state directory whose `session.toml` is `text`.
    fn state_dir(name: &str, text: &str) -> crate::test_support::TempDir {
        let dir = crate::test_support::TempDir::new(name);
        std::fs::write(session::state_path(&dir), text).unwrap();
        dir
    }

    /// A recorded local tab of the `Shell` profile titled `title`.
    fn titled(title: &str) -> String {
        format!("[[windows.tabs]]\nkind = \"local\"\nprofile = \"Shell\"\ntitle = \"{title}\"\n")
    }

    /// The titles of `window`'s tabs, and its active tab's index.
    fn titles(window: &WindowState) -> (Vec<&str>, usize) {
        let titles = window
            .tabs
            .iter()
            .map(|tab| match tab {
                session::TabState::Local { title, .. } => title.as_deref().unwrap_or("-"),
                session::TabState::Skipped => "skipped",
            })
            .collect();
        (titles, window.active)
    }

    /// `restore-merge-windows`: a state file from before Brindle had one
    /// window, recording two, is read as the one window a launch restores:
    /// every window's tabs in order, with the first window's active tab and
    /// size.
    #[test]
    fn a_state_file_of_two_windows_restores_as_one() {
        let window = |active: usize| format!("[[windows]]\nwidth = 1000.0\nheight = 660.0\nactive = {active}\n\n");
        let text = format!("version = 1\n\n{}{}{}\n{}{}", window(1), titled("one"), titled("two"), window(0), titled("three"));
        let dir = state_dir("merge-windows", &text);
        let restored = recorded_window(&dir).expect("a window to restore");
        assert_eq!(titles(&restored), (vec!["one", "two", "three"], 1));
        assert_eq!((restored.width, restored.height), (Some(1000.0), Some(660.0)));
    }

    /// `tmux-legacy-config`'s state file: a control-mode session's entry,
    /// as a version with tmux support wrote it, between two local tabs, the
    /// first active. The two local tabs restore in order, the first active.
    #[test]
    fn a_state_file_with_a_tmux_entry_restores_its_local_tabs() {
        let tmux = "[[windows.tabs]]\nkind = \"tmux\"\nprofile = \"tmux\"\nsession = \"work\"\n";
        let text = format!("version = 1\n\n[[windows]]\nactive = 0\n\n{}\n{tmux}\n{}", titled("one"), titled("two"));
        let dir = state_dir("tmux-legacy", &text);
        let restored = recorded_window(&dir).expect("a window to restore");
        assert_eq!(titles(&restored), (vec!["one", "two"], 0));
    }

    /// `restore-fallbacks`' bad state files: a corrupt one and one of an
    /// unknown version restore no window, so the launch opens its one tab,
    /// and what `recorded_window` logs says why.
    #[test]
    fn bad_state_files_restore_nothing_and_say_why() {
        for (name, text, why) in [
            ("corrupt-state", "this is [not a state file", "not a valid state file"),
            ("version-state", "version = 99\n[[windows]]\n", "unknown format version 99"),
        ] {
            let dir = state_dir(name, text);
            assert!(recorded_window(&dir).is_none(), "{name}: a window to restore");
            let logged = session::load(&dir).expect_err(name);
            assert!(logged.contains(why), "{name}: {logged:?}");
        }
    }

    /// `brindle secret …` is its own command, parsed before any launch
    /// (OpenSpec change `env-secrets`).
    #[test]
    fn the_secret_subcommand_is_parsed_before_any_launch() {
        use secrets::cli::SecretCommand;
        let parsed = |words: &[&str]| parse_args_from(words.iter().map(|word| word.to_string()), None);
        assert!(matches!(parsed(&["secret", "list"]), Ok(Parsed::Secret(SecretCommand::List))));
        assert!(matches!(parsed(&["secret", "set", "openai"]), Ok(Parsed::Secret(SecretCommand::Set(_)))));
        assert!(matches!(parsed(&["secret", "rm", "openai"]), Ok(Parsed::Secret(SecretCommand::Remove(_)))));
        let refused = |words: &[&str]| match parsed(words) {
            Err(message) => message,
            Ok(_) => panic!("{words:?} was taken"),
        };
        assert!(refused(&["secret", "set", "openai", "sk-123"]).contains("only from standard input"));
        assert!(refused(&["secret", "set", "my key"]).contains("may only hold"));
    }

    #[test]
    fn fault_switches_are_listed_only_in_debug_builds() {
        let listed = fault_switches();
        if cfg!(debug_assertions) {
            assert_eq!(
                listed,
                [
                    "BRINDLE_TEST_SINK_PANIC",
                    "BRINDLE_TEST_LAUNCH_LISTING",
                    "BRINDLE_TEST_SESSION_START_DELAY",
                    "BRINDLE_TEST_SECRET_STORE",
                    "BRINDLE_TEST_BASE_ENV"
                ]
            );
        } else {
            assert!(listed.is_empty(), "{listed:?}");
        }
        assert!(listed.iter().all(|name| name.starts_with("BRINDLE_TEST_")));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn the_launch_listing_switch_reads_fail_and_a_delay() {
        assert_eq!(test_listing(Some("fail")), Some(TestListing::Fail));
        assert_eq!(test_listing(Some("3000")), Some(TestListing::Delay(Duration::from_secs(3))));
        assert_eq!(test_listing(Some("0")), Some(TestListing::Delay(Duration::ZERO)));
        for other in ["", "FAIL", "1.5", "-1", "+5", " 300", "3s", "99999999999999999999999"] {
            assert_eq!(test_listing(Some(other)), None, "{other:?}");
        }
        assert_eq!(test_listing(None), None, "unset");
    }

    #[test]
    fn reload_renames_keep_their_order() {
        let pair = |from: &str, to: &str| (from.to_string(), to.to_string());
        let merged = merge_renames(vec![vec![pair("a", "b")], Vec::new(), vec![pair("b", "c"), pair("x", "y")]]);
        assert_eq!(merged, [pair("a", "b"), pair("b", "c"), pair("x", "y")], "two steps, in request order");
        assert!(merge_renames(Vec::new()).is_empty());
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn attach_takes_a_session_id() {
        let args = parse(&["--attach", "7", "--dump-screen-after", "2"]);
        assert_eq!((args.attach(), args.asked), (Some(7), Asked::Attach(7)));
        assert_eq!(parse(&[]).attach(), None);
        assert_eq!(parse(&["terminal"]).attach(), None);
    }

    gpui::actions!(dispatch_test, [Hit]);

    /// As the workspace: the listener on the root view's div, and focusable
    /// children (tabs) added over time.
    struct Tabs {
        tabs: Vec<gpui::FocusHandle>,
        hits: usize,
    }

    impl gpui::Render for Tabs {
        fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            use gpui::{InteractiveElement as _, ParentElement as _};
            gpui::div()
                .id("workspace")
                .on_action(cx.listener(|this, _: &Hit, _, _| this.hits += 1))
                .children(self.tabs.iter().enumerate().map(|(i, tab)| gpui::div().id(i).track_focus(tab)))
        }
    }

    /// An action step right after focus moved to a tab no frame has drawn
    /// yet (a window the platform stopped drawing, as on CI's Xvfb) still
    /// reaches the workspace's listener: `agent-continue-load`'s dropped
    /// `activate_tab_1`.
    #[gpui::test]
    fn an_action_step_reaches_a_tab_no_frame_has_drawn(cx: &mut gpui::TestAppContext) {
        let (tabs, cx) = cx.add_window_view(|_, cx| Tabs { tabs: vec![cx.focus_handle()], hits: 0 });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let tab = tabs.update(cx, |tabs, cx| {
                let tab = cx.focus_handle();
                tabs.tabs.push(tab.clone());
                cx.notify();
                tab
            });
            window.focus(&tab, cx);
            dispatch_step_action(window, Box::new(Hit), cx);
        });
        cx.run_until_parked();
        assert_eq!(tabs.read_with(cx, |tabs, _| tabs.hits), 1);
    }
}
