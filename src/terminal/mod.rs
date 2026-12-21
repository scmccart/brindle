//! The terminal model: an alacritty `Term` grid plus the backend feeding it.
//!
//! The backends:
//! - `Server` (Linux and Windows): a session of a terminal server, on this
//!   machine or at a remote endpoint (its [`Host`], through
//!   [`crate::server::client`]), whose output the connection's reader thread
//!   parses. Every tab with a program uses it. What assumes the program
//!   runs here (its pid, its directory checked on disk, its console window)
//!   is for [`Host::Local`] only; a remote session's program is what its
//!   host reports.
//! - `Remote`: a read-only message (an error shown in a tab), fed in with
//!   [`Terminal::feed`]; it has no program, so input goes nowhere.

pub mod cmdline;
mod dir_check;
pub mod events;
pub mod feedback;
pub mod keys;
pub mod mouse;
pub mod pointer;
pub mod process;
pub mod search;
pub mod start_base;
pub mod start_secrets;
#[cfg(any(target_os = "linux", windows))]
mod server;
/// The sink a fed terminal's output goes through ([`Terminal::fed`]).
#[cfg(all(test, any(target_os = "linux", windows)))]
pub(crate) use self::server::Sink;
pub use crate::grid_size::GridSize;
// Moved to `brindle-term-core`, which the server core shares.
pub use brindle_term_core::emulator::MIN_COLS;
pub use brindle_term_core::{context, progress, shell_integration, status};

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event as AlacEvent, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as GridPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{self, ClipboardType, Term, TermMode};
use alacritty_terminal::vte::ansi::{self, NamedColor, Rgb};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::StreamExt as _;
use gpui::{ClipboardItem, Context, EventEmitter, Task, WeakEntity};
use parking_lot::Mutex;

use self::events::{EventGate, Merge, Recovered};
use self::context::{Badge, Contexts, Elevation};
use self::progress::Progress;
use self::shell_integration::{Marks, Parser};

use crate::config::{Config, CursorShapeConfig, Profile};
use crate::latency::Latency;
use crate::links;
use crate::notify::osc::{Found, Notice};
use crate::notify::{Notifier, kitty};
use crate::server::{Host, SessionSink};
#[cfg(any(target_os = "linux", windows))]
use crate::start_dir::{Inputs, Requested, Source, local_start, remote_default, remote_start};
use crate::settings::Settings;
use crate::tab_note;
use crate::theme::{Color, Theme};
use crate::zone_feed::pace::{self, Pace};

/// What reaches the UI thread from the emulator and output scanner.
pub enum ChannelEvent {
    Alac(AlacEvent),
    /// A sequence the scanner found in the output (on the thread reading it).
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    Osc(Found),
    /// An `OSC 22` pointer shape op, with the screen that was active where
    /// it sat in the output: the reader tags each [`Found::Pointer`] with
    /// it, and this is the only way an op reaches the terminal.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    Pointer(pointer::Screen, pointer::Op),
    /// A replay of a server session starts (`true`) or ends. In between,
    /// the state updates but no attention is raised.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    Replay(bool),
    /// The server session can't be got back; the reason is on the screen.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    Lost,
    /// The session never started or attached; the reason is on the screen.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    Failed,
    /// A remote session's host reported another foreground program, which
    /// a title may show.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    Foreground,
    /// A merged event's marker: its latest value, if it has one, is in the
    /// gate's slot ([`events::EventGate`]).
    Merged(Merge),
    /// Brindle's emulator failed on the session's output, saying this: the
    /// session was let go, detached, and the tab can't show it any more.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    Broken(String),
    /// Input was refused, the first time since input was last taken: too
    /// much of the tab's earlier input still waits to reach its session.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    InputRefused,
    /// The server session's program exited, with its status (`None`: ended
    /// by a signal), which a terminal login's zone reports.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    Exited(Option<i32>),
}

/// Where a terminal's events go: through its [`EventGate`] onto the
/// channel its event task drains, on whichever thread produced them (the
/// connection's reader while it parses, or the UI thread).
#[derive(Clone)]
pub struct Listener {
    tx: UnboundedSender<ChannelEvent>,
    output: Arc<OutputMarker>,
    /// A leaf lock: taken last, with the parser and term locks held when
    /// alacritty sends mid-parse, and nothing taken under it.
    gate: Arc<Mutex<EventGate>>,
}

impl Listener {
    /// A listener, and the channel its events arrive on.
    fn channel() -> (Self, UnboundedReceiver<ChannelEvent>) {
        let (tx, rx) = unbounded();
        let listener = Self { tx, output: Arc::default(), gate: Arc::default() };
        (listener, rx)
    }

    /// Queues `event` for the UI thread as the gate says: a merged one's
    /// marker only when none waits, a side one dropped past the gate's
    /// marks. The channel is unbounded; the gate is what bounds it.
    pub fn send(&self, event: ChannelEvent) {
        let mut gate = self.gate.lock();
        if let Some(event) = events::pass(&mut gate, event) {
            // Under the gate's lock, so the channel's order is the gate's.
            self.tx.unbounded_send(event).ok();
        }
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: AlacEvent) {
        if matches!(event, AlacEvent::Wakeup) {
            // On the thread that parsed new output, right after it did.
            self.output.advance(Instant::now());
        }
        self.send(ChannelEvent::Alac(event));
    }
}

/// Counts output reaching a terminal, and when the latest arrived. Latency
/// probes compare it with the generation a paint showed (see
/// [`crate::latency`]).
#[derive(Default)]
pub struct OutputMarker {
    generation: AtomicU64,
    /// Nanoseconds after [`epoch`].
    at: AtomicU64,
}

fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

impl OutputMarker {
    fn advance(&self, now: Instant) {
        let nanos = now.saturating_duration_since(epoch()).as_nanos() as u64;
        self.at.store(nanos, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// When the latest output arrived.
    pub fn at(&self) -> Instant {
        epoch() + Duration::from_nanos(self.at.load(Ordering::Relaxed))
    }
}

/// An OSC 99 request that needs `Notifier`, with the terminal its replies
/// and reports go to. Shows, closes and alives travel as one event kind, so
/// they reach `Notifier` in stream order: a close right after its show
/// finds it open.
#[derive(Clone, Debug, PartialEq)]
pub struct Notify99 {
    pub request: Request99,
    pub terminal: WeakEntity<Terminal>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Request99 {
    /// A finished notification.
    Show(kitty::Notice99),
    /// `p=close` of this id.
    Close(kitty::KittyId),
    /// `p=alive`, answered under this id.
    Alive(kitty::KittyId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TerminalEvent {
    TitleChanged,
    Bell,
    /// A program asked for a desktop notification (OSC 9 / OSC 777).
    Notify(Notice),
    /// A program finished an OSC 99 notification, or closed or listed its
    /// notifications.
    Notify99(Box<Notify99>),
    /// The child process exited (PTY) or the pane closed (remote).
    Exited,
    /// The program status records (OSC 7501) changed. The notice is set
    /// when a record now needs the user: blocked, done or error.
    Status(Option<Notice>),
}

enum Backend {
    /// A session of `host`'s terminal server.
    #[cfg(any(target_os = "linux", windows))]
    Server {
        session: crate::server::client::Session,
        closing: Closing,
        host: Host,
        /// Whether a layout has sized the term, which the session's sink
        /// reads to feed a replay ([`server::Sink`]); set under the term's
        /// lock.
        laid_out: Arc<AtomicBool>,
    },
    /// A read-only message with no program behind it.
    Remote,
}

/// What happens to a terminal's program, local or remote, when Brindle
/// goes away without closing it (quit, a crash, the desktop stopping
/// Brindle). The user closing the terminal always ends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    /// It keeps running, detached, and the next launch attaches it.
    Keeps,
    /// It ends: a command given instead of the profile's program
    /// (`brindle terminal -e`),
    /// which is never restored or reattached.
    Ends,
}

impl Closing {
    pub fn new(command_override: bool) -> Self {
        if command_override { Self::Ends } else { Self::Keeps }
    }

    #[cfg(any(target_os = "linux", windows))]
    fn policy(self) -> brindle_remote_protocol::client::Policy {
        match self {
            Self::Ends => brindle_remote_protocol::client::Policy::Kill,
            Self::Keeps => brindle_remote_protocol::client::Policy::Detach,
        }
    }
}

pub struct Terminal {
    term: Arc<FairMutex<Term<Listener>>>,
    /// What `term` was made with, for the one that replaces it when
    /// Brindle's emulator fails ([`Terminal::broken`]).
    term_config: term::Config,
    backend: Backend,
    /// The term's listener: the UI thread's own events (a refused input's
    /// line) go through it too.
    listener: Listener,
    output: Arc<OutputMarker>,
    /// The vte processor and OSC 133 scanner. Locked before `term`; a server
    /// session's reader thread uses it too (see `server.rs`).
    parser: Arc<Mutex<Parser>>,
    /// Shell-integration marks. Locked after `term`.
    marks: Arc<Mutex<Marks>>,
    size: GridSize,
    title: Option<String>,
    /// Whether its program runs, ended, or never started; moved on only by
    /// [`Life::after`].
    life: Life,
    /// Its program's exit status, once it exited with one.
    exit_code: Option<i32>,
    /// Whether it started its session or attached a detached one
    /// ([`Terminal::attach`]).
    origin: Origin,
    /// Notices ([`Terminal::note`]) due before the attached session's first
    /// replay ends, which would wipe them: `Some` until then, written when
    /// the replay ends, or after the line that says the attach failed or
    /// the session was lost.
    held_notes: Option<Vec<String>>,
    /// Between a server replay's start and end: events that would raise
    /// attention are dropped ([`quiet`]).
    replaying: bool,
    /// Program status records (OSC 7501).
    status: status::Records,
    /// The program's progress (OSC 9;4), until a clear report, a new
    /// prompt, a reset or the program's end.
    progress: Option<Progress>,
    /// The program's open contexts (OSC 3008), until they end, the program
    /// ends, or a replay begins (which rebuilds them); its foreground
    /// process's elevation, as the title tick last read it
    /// ([`Terminal::set_detected`]), until the program ends; and the badge
    /// the two give.
    notable: Notable,
    /// Its foreground process's name, as the title tick last found it
    /// ([`Terminal::set_detected`]), where the tick looks for it
    /// ([`process::LocalForeground::Descendant`]), until the program ends.
    foreground: Option<String>,
    /// The program's pointer shapes (OSC 22), one stack per screen, until a
    /// full reset, the program's end or a replay's start: the server keeps
    /// none, so an attach starts with both empty.
    pointer: pointer::Stacks,
    /// The program's incomplete OSC 99 notifications, until they complete,
    /// the program ends or a replay begins.
    notices99: kitty::Assembly,
    /// Whether the directory the program reports exists, where that is the
    /// terminal's directory ([`Terminal::follows_reported_dir`]). It is
    /// refreshed when output brings another report, by a check off the UI
    /// thread ([`Terminal::follow_reported_dir`]).
    dir_check: dir_check::DirCheck,
    pub theme: Theme,
    /// Updated whenever there is output; drives the cursor blink reset.
    pub last_activity: Instant,
    /// Pending flush of a synchronized update (mode 2026).
    sync_flush: Option<Task<()>>,
    /// The start's secrets on their way to its session's thread
    /// ([`start_secrets`]), while they are: dropped with the terminal, which
    /// drops the start.
    _secrets_wait: Option<Task<()>>,
    /// The start's id while its secrets haven't come ([`start_secrets`]):
    /// what [`Terminal::waiting_for_secrets`] asks the secrets about.
    secrets_start: Option<crate::secrets::StartId>,
    /// Redraws the terminal as the lock changes while its start waits.
    _secrets_watch: Option<gpui::Subscription>,
    /// What [`Terminal::write`] gave a message or fed terminal, which has
    /// no program to take it: the stand-in a unit test reads in place of a
    /// session's input ([`Terminal::written`]).
    #[cfg(test)]
    written: Mutex<Vec<u8>>,
    _events: Task<()>,
}

impl EventEmitter<TerminalEvent> for Terminal {}

fn term_config(config: &Config) -> term::Config {
    term::Config {
        scrolling_history: config.scrollback_lines,
        osc52: if config.osc52_paste {
            term::Osc52::CopyPaste
        } else {
            term::Osc52::OnlyCopy
        },
        default_cursor_style: ansi::CursorStyle {
            shape: match config.cursor.shape {
                CursorShapeConfig::Block => ansi::CursorShape::Block,
                CursorShapeConfig::Beam => ansi::CursorShape::Beam,
                CursorShapeConfig::Underline => ansi::CursorShape::Underline,
            },
            blinking: config.cursor.blink,
        },
        ..Default::default()
    }
}

impl Terminal {
    /// Drains the terminal's events in chunks, paced ([`pace`]), and applies
    /// them in order. The gate learns once per chunk what was taken, before
    /// its markers read their slots, so a value put after that has a marker
    /// of its own.
    fn spawn_events(rx: UnboundedReceiver<ChannelEvent>, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut rx = rx.ready_chunks(1024);
            let mut pace = Pace::default();
            while let Some(chunk) = rx.next().await {
                pace.wait(cx).await;
                let alive = this.update(cx, |this, cx| {
                    pace::drain(&mut rx, chunk, |chunk| {
                        let recovered = this.listener.gate.lock().took(chunk.iter().map(events::kind_of));
                        for event in chunk {
                            this.apply(event, cx);
                        }
                        if let Some(recovered) = recovered {
                            this.recovered(recovered, cx);
                        }
                    });
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
                pace.updated();
            }
        })
    }

    /// Acts on one event from the channel.
    fn apply(&mut self, event: ChannelEvent, cx: &mut Context<Self>) {
        match event {
            ChannelEvent::Alac(event) => self.handle_event(event, cx),
            ChannelEvent::Osc(found) => self.handle_found(found, cx),
            ChannelEvent::Pointer(screen, op) => self.apply_pointer(screen, op),
            ChannelEvent::Merged(merge) => self.merged(merge, cx),
            // Never queued as itself: the gate turns it into its marker.
            ChannelEvent::Foreground => self.merged(Merge::Foreground, cx),
            ChannelEvent::Replay(active) => {
                self.replaying = active;
                // A replay's `ESC c` ends no context, and it carries the
                // session's open ones, so the old stack goes first.
                // Nor does it carry a pointer shape: the attached terminal
                // starts with Brindle's own.
                if active {
                    self.pointer.clear();
                    self.notices99 = kitty::Assembly::default();
                }
                if active && self.notable.clear_contexts() {
                    cx.emit(TerminalEvent::Status(None));
                }
                if !active {
                    self.release_notes(cx);
                }
            }
            ChannelEvent::Lost => {
                self.mark_lost(cx);
                self.release_notes(cx);
            }
            ChannelEvent::Failed => {
                self.mark_failed(cx);
                self.release_notes(cx);
            }
            ChannelEvent::Broken(reason) => self.broken(&reason, cx),
            ChannelEvent::InputRefused => self.show(INPUT_REFUSED, cx),
            ChannelEvent::Exited(code) => {
                self.exit_code = code;
                self.mark_exited(cx);
            }
        }
    }

    /// A merged event's marker: its slot's latest value, if any.
    fn merged(&mut self, merge: Merge, cx: &mut Context<Self>) {
        match merge {
            Merge::Wakeup => self.handle_event(AlacEvent::Wakeup, cx),
            Merge::Title => {
                let title = self.listener.gate.lock().take_title();
                if let Some(title) = title {
                    self.set_title(title, cx);
                }
            }
            Merge::Foreground => cx.emit(TerminalEvent::TitleChanged),
            Merge::Clipboard(ty) => {
                let text = self.listener.gate.lock().take_clipboard(ty);
                if let Some(text) = text {
                    self.store_clipboard(ty, text, cx);
                }
            }
        }
    }

    /// The gate dropped side events while the UI thread was behind, and is
    /// back under its marks. A dropped status or progress report leaves the
    /// records or the progress stale, so both start over and the tab's dot
    /// and bar are recomputed.
    fn recovered(&mut self, recovered: Recovered, cx: &mut Context<Self>) {
        let Recovered { dropped, statuses } = recovered;
        log::warn!(
            "a terminal's events came faster than the window took them: {dropped} were dropped{}",
            if statuses { ", status reports among them, so its status starts over" } else { "" }
        );
        if statuses {
            self.status.reset();
            self.progress = None;
            self.notable.clear_contexts();
            self.pointer.clear();
            cx.emit(TerminalEvent::Status(None));
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "private, built only by the constructors below from values each already has (the term, the listener and its event channel, parser, marks and backend); a parameter struct would be built just to be unpacked here"
    )]
    fn new(
        term: Arc<FairMutex<Term<Listener>>>,
        listener: Listener,
        rx: UnboundedReceiver<ChannelEvent>,
        backend: Backend,
        parser: Arc<Mutex<Parser>>,
        marks: Arc<Mutex<Marks>>,
        size: GridSize,
        theme: Theme,
        config: &Config,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            _events: Self::spawn_events(rx, cx),
            term,
            term_config: term_config(config),
            backend,
            output: listener.output.clone(),
            listener,
            parser,
            marks,
            size,
            title: None,
            life: Life::Running,
            exit_code: None,
            origin: Origin::Spawned,
            held_notes: None,
            replaying: false,
            status: status::Records::default(),
            progress: None,
            notable: Notable::default(),
            foreground: None,
            pointer: pointer::Stacks::default(),
            notices99: kitty::Assembly::default(),
            dir_check: dir_check::DirCheck::default(),
            theme,
            last_activity: Instant::now(),
            sync_flush: None,
            _secrets_wait: None,
            secrets_start: None,
            _secrets_watch: None,
            #[cfg(test)]
            written: Mutex::default(),
        }
    }

    /// Starts `profile`'s program (or `command_override`) in a new session
    /// of `host`'s terminal server: the host of the tab it opens in, which
    /// stays its own whatever the profile targets later. It returns at
    /// once; if the session can't start, the terminal shows why.
    pub fn spawn(
        profile: &Profile,
        host: &Host,
        command_override: Option<(String, Vec<String>)>,
        cwd_override: Option<Requested>,
        config: &Config,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(any(target_os = "linux", windows))]
        {
            let local = crate::server::client::LocalServer::get(cx).clone();
            let to = host.clone();
            let connect = move || crate::server::client::shared(&to, &local);
            Self::spawn_with(profile, host, command_override, cwd_override, config, connect, cx)
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = (host, command_override, cwd_override);
            log::error!("failed to start a terminal: terminals run in the terminal server, which needs Linux or Windows");
            let text = "\x1b[31mBrindle could not start a terminal:\x1b[0m\r\n\
                        terminals run in the terminal server, which needs Linux or Windows\r\n";
            Self::message(text, config.profile_theme(profile), config, cx)
        }
    }

    /// [`Terminal::spawn`], its session started in the connection `connect`
    /// gives, in the background ([`crate::server::client::Session::start`],
    /// which calls `connect` there): `spawn` passes the process's
    /// connection to `host`'s server, and a test one of its own (the
    /// `RealCore` fixture's, OpenSpec change `e2e-move-down`). The directory
    /// of a request for this machine is checked there too, on the thread
    /// that starts the session and not on this one, which a path that takes
    /// long to answer would hold up ([`with_checked_dir`]). A remote host's
    /// is a path on that host, which the host resolves.
    #[cfg(any(target_os = "linux", windows))]
    pub(crate) fn spawn_with(
        profile: &Profile,
        host: &Host,
        command_override: Option<(String, Vec<String>)>,
        cwd_override: Option<Requested>,
        config: &Config,
        connect: impl FnOnce() -> anyhow::Result<Arc<crate::server::client::Connection>> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = config.profile_theme(profile);
        // A command given instead of the profile's program (`brindle
        // terminal -e`) is never restored or reattached, so it ends with its tab and with
        // Brindle. Everything else keeps running when Brindle goes away
        // without closing it.
        let closing = Closing::new(command_override.is_some());
        let home = dirs::home_dir();
        let (request, doing) = spawn_request(profile, host, command_override, cwd_override, config, home.clone());
        let (listener, rx) = Listener::channel();
        let size = GridSize::default();
        let term = Arc::new(FairMutex::new(Term::new(term_config(config), &size, listener.clone())));
        let parser = Arc::new(Mutex::new(parser_for(host)));
        let marks = Arc::new(Mutex::new(Marks::default()));
        let laid_out = Arc::new(AtomicBool::new(false));
        let sink = server::Sink::new(term.clone(), parser.clone(), marks.clone(), listener.clone(), doing, laid_out.clone())
            .on(host.label());
        // A local start reads its base environment on the session's thread
        // (`windows-env-from-registry`, decision 2), and tells the tab
        // there when it couldn't read the user's variables: the thread
        // writes that line through a sink of its own, ahead of the
        // program's output.
        let base = start_base::BaseSource::get(cx);
        let mut notes =
            server::Sink::new(term.clone(), parser.clone(), marks.clone(), listener.clone(), String::new(), laid_out.clone());
        // A start that wants secrets waits on the session's thread for
        // the store's read, which never prompts; one that wants none
        // starts as it always did.
        let secrets = start_secrets::wanted(config, profile, host).map(|wanted| start_secrets::ask(wanted, cx));
        let (session, asked) = match (host, secrets) {
            (Host::Local, None) => (
                crate::server::client::Session::start(
                    connect,
                    move || {
                        let request = on_session_thread(request, &base, &Host::Local, |text| SessionSink::note(&mut notes, text));
                        let is_dir = request.cwd.as_deref().is_some_and(|dir| std::path::Path::new(dir).is_dir());
                        with_checked_dir(request, is_dir, home.as_deref())
                    },
                    Box::new(sink),
                ),
                None,
            ),
            (Host::Remote { .. }, None) => {
                (crate::server::client::Session::start(connect, move || request, Box::new(sink)), None)
            }
            (Host::Local, Some((asked, on_thread))) => (
                crate::server::client::Session::start_waiting(
                    connect,
                    move || {
                        // The base first, the secrets over it.
                        let mut request = on_session_thread(request, &base, &Host::Local, |text| SessionSink::note(&mut notes, text));
                        on_thread.fill(&mut request.env)?;
                        let is_dir = request.cwd.as_deref().is_some_and(|dir| std::path::Path::new(dir).is_dir());
                        Some(with_checked_dir(request, is_dir, home.as_deref()))
                    },
                    Box::new(sink),
                ),
                Some(asked),
            ),
            (Host::Remote { .. }, Some((asked, on_thread))) => (
                crate::server::client::Session::start_waiting(
                    connect,
                    move || {
                        let mut request = request;
                        on_thread.fill(&mut request.env)?;
                        Some(request)
                    },
                    Box::new(sink),
                ),
                Some(asked),
            ),
        };
        let backend = Backend::Server { session, closing, host: host.clone(), laid_out };
        let mut this = Self::new(term, listener, rx, backend, parser, marks, size, theme, config, cx);
        if let Some(asked) = asked {
            let answered = |this: &mut Self, line: Option<&str>, cx: &mut Context<Self>| {
                this.secrets_start = None;
                this._secrets_watch = None;
                if let Some(line) = line {
                    this.note(line, cx);
                }
                cx.notify();
            };
            this.secrets_start = Some(asked.id());
            this._secrets_watch = crate::secrets::Secrets::global(cx).map(|secrets| cx.observe(&secrets, |_, _, cx| cx.notify()));
            this._secrets_wait = Some(start_secrets::forward(asked, answered, cx));
        }
        this
    }

    /// What this terminal's start waits for, and why, while its program
    /// isn't started for want of secrets: what its overlay says
    /// (`secrets-editors-and-global-switch`, decision 3). Reads the
    /// secrets' entity, no store.
    pub fn waiting_for_secrets(&self, cx: &gpui::App) -> Option<crate::secrets::WaitingFor> {
        start_secrets::waiting(self.secrets_start?, cx)
    }

    /// Attaches a detached session of `host`'s terminal server: its replay,
    /// quiet (no bell or notification), then its live output. It closes as
    /// a spawned profile terminal does. Returns at once, like a spawn; a
    /// refused attach shows in the terminal, which then only shows that
    /// message ([`Terminal::shows_only_message`]). A session a restored
    /// zone recorded (`Attaching::Recorded`) is attached once its endpoint's
    /// listing confirms it, at the size listed; meanwhile a remote one says
    /// it is connecting, until the replay's `ESC c` clears the line.
    #[cfg(any(target_os = "linux", windows))]
    pub fn attach(
        host: &Host,
        request: crate::server::client::AttachRequest,
        what: String,
        profile: &Profile,
        config: &Config,
        cx: &mut Context<Self>,
    ) -> Self {
        let (listener, rx) = Listener::channel();
        let (size, recorded) = attach_size(request.when);
        let term = Arc::new(FairMutex::new(Term::new(term_config(config), &size, listener.clone())));
        let parser = Arc::new(Mutex::new(parser_for(host)));
        let marks = Arc::new(Mutex::new(Marks::default()));
        if !host.is_local() {
            // Before the session's thread starts, so before any replay.
            let line = format!("\x1b[2mconnecting to {}…\x1b[22m\r\n", host.name());
            parser.lock().advance(&mut *term.lock_unfair(), &marks, line.as_bytes());
        }
        let doing = if recorded {
            format!("restore session {} on {}", request.session, host.name())
        } else {
            format!("attach session {} ({what})", request.session)
        };
        let laid_out = Arc::new(AtomicBool::new(false));
        let mut sink =
            server::Sink::new(term.clone(), parser.clone(), marks.clone(), listener.clone(), doing, laid_out.clone());
        if !recorded {
            sink = sink.replayed_at(size);
        }
        let local = crate::server::client::LocalServer::get(cx).clone();
        let session = crate::server::client::Session::attach(host.clone(), local, request, Box::new(sink));
        let backend = Backend::Server { session, closing: Closing::Keeps, host: host.clone(), laid_out };
        let theme = config.profile_theme(profile);
        let mut this = Self::new(term, listener, rx, backend, parser, marks, size, theme, config, cx);
        this.origin = Origin::Attached;
        this.held_notes = Some(Vec::new());
        this
    }

    /// A read-only terminal showing `text` (used to report errors in a tab).
    pub fn message(text: &str, theme: Theme, config: &Config, cx: &mut Context<Self>) -> Self {
        let (listener, rx) = Listener::channel();
        let size = GridSize::default();
        let term = Arc::new(FairMutex::new(Term::new(term_config(config), &size, listener.clone())));
        let parser = Arc::new(Mutex::new(Parser::new(process::LOCAL_PATH_STYLE)));
        let marks = Arc::new(Mutex::new(Marks::default()));
        let mut this = Self::new(term, listener, rx, Backend::Remote, parser, marks, size, theme, config, cx);
        this.origin = Origin::Message;
        this.feed(text.as_bytes(), cx);
        this
    }

    /// A terminal whose output comes from a test (OpenSpec change
    /// `e2e-move-down`, design D5), through the returned [`server::Sink`]:
    /// the sink a session's connection feeds, so what the test writes to
    /// it (`SessionSink::output`) is scanned, parsed and sent on as a
    /// session's output is, and its finds, marks, status records and
    /// replies are the production ones. It has no program and no
    /// connection: what it would send its program (query replies, typed
    /// input) is read from [`Terminal::written`]. The sink's terminal
    /// counts as laid out, as one in a test window is.
    #[cfg(all(test, any(target_os = "linux", windows)))]
    pub(crate) fn fed(theme: Theme, config: &Config, cx: &mut gpui::App) -> (gpui::Entity<Self>, server::Sink) {
        let (listener, rx) = Listener::channel();
        let size = GridSize::default();
        let term = Arc::new(FairMutex::new(Term::new(term_config(config), &size, listener.clone())));
        let parser = Arc::new(Mutex::new(parser_for(&Host::Local)));
        let marks = Arc::new(Mutex::new(Marks::default()));
        let laid_out = Arc::new(AtomicBool::new(true));
        let sink =
            server::Sink::new(term.clone(), parser.clone(), marks.clone(), listener.clone(), "feed a test".into(), laid_out);
        let terminal = gpui::AppContext::new(cx, |cx| Self::new(term, listener, rx, Backend::Remote, parser, marks, size, theme, config, cx));
        (terminal, sink)
    }

    /// Feeds a message terminal its text. A server session's output is
    /// parsed on its connection's reader thread instead, so it is ignored
    /// here.
    pub fn feed(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        #[cfg(any(target_os = "linux", windows))]
        if let Backend::Server { .. } = self.backend {
            return;
        }
        {
            let mut parser = self.parser.lock();
            let mut term = self.term.lock_unfair();
            parser.advance(&mut *term, &self.marks, bytes);
            self.output.advance(Instant::now());
        }
        self.last_activity = Instant::now();
        Latency::output(cx.entity_id(), self.output.generation(), self.output.at(), cx);
        self.schedule_sync_flush(cx);
        cx.notify();
    }

    /// A synchronized update (mode 2026) may be buffering output; make sure
    /// it is flushed once its timeout passes even if no more output arrives.
    fn schedule_sync_flush(&mut self, cx: &mut Context<Self>) {
        if self.sync_flush.is_some() {
            return;
        }
        let Some(deadline) = self.parser.lock().sync_deadline() else { return };
        let wait = deadline.saturating_duration_since(Instant::now());
        self.sync_flush = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| this.flush_sync(cx)).ok();
        }));
    }

    fn flush_sync(&mut self, cx: &mut Context<Self>) {
        self.sync_flush = None;
        let pending = {
            let mut parser = self.parser.lock();
            match parser.sync_deadline() {
                Some(t) if t <= Instant::now() => {
                    parser.stop_sync(&mut *self.term.lock_unfair(), &self.marks);
                    cx.notify();
                    false
                }
                Some(_) => true,
                None => false,
            }
        };
        if pending {
            self.schedule_sync_flush(cx);
        }
    }

    /// How much output has arrived; see [`OutputMarker`].
    pub fn output_marker(&self) -> &OutputMarker {
        &self.output
    }

    pub fn term(&self) -> &Arc<FairMutex<Term<Listener>>> {
        &self.term
    }

    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    pub fn size(&self) -> GridSize {
        self.size
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub fn set_title(&mut self, title: Option<String>, cx: &mut Context<Self>) {
        if self.title != title {
            self.title = title;
            cx.emit(TerminalEvent::TitleChanged);
        }
    }

    /// Its program's exit status, once it exited with one (`None` while it
    /// runs, or when a signal ended it).
    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    /// The program exited: the terminal has ended, which its tab hears once.
    pub fn mark_exited(&mut self, cx: &mut Context<Self>) {
        if self.end(LifeEvent::Exited, cx) {
            cx.emit(TerminalEvent::Exited);
        }
    }

    /// The server session can't be got back, or Brindle can't show it any
    /// more (its line is on the screen): the terminal has ended, but the tab
    /// stays open on its last screen, so no `Exited`.
    fn mark_lost(&mut self, cx: &mut Context<Self>) {
        self.replaying = false;
        self.end(LifeEvent::Lost, cx);
    }

    /// The session never started or attached (its line is on the screen):
    /// as [`Terminal::mark_lost`], and an attached terminal then shows only
    /// that line ([`Terminal::shows_only_message`]).
    fn mark_failed(&mut self, cx: &mut Context<Self>) {
        self.replaying = false;
        self.end(LifeEvent::Failed, cx);
    }

    /// Moves the terminal's life on by `event`. True when that ended a
    /// running terminal, whose status activity, progress, contexts and
    /// detected foreground process then end.
    fn end(&mut self, event: LifeEvent, cx: &mut Context<Self>) -> bool {
        let was = self.life;
        self.life = was.after(event);
        let ended = was == Life::Running;
        if ended {
            let activity = self.status.end_activity();
            let progress = self.progress.take().is_some();
            let contexts = self.notable.hang_up();
            self.foreground = None;
            // Its pointer shapes go too; the grid repaints anyway. So do
            // its unfinished notifications.
            self.pointer.clear();
            self.notices99 = kitty::Assembly::default();
            if activity || progress || contexts {
                cx.emit(TerminalEvent::Status(None));
            }
        }
        ended
    }

    /// The program status records (OSC 7501).
    pub fn status(&self) -> &status::Records {
        &self.status
    }

    /// The program's progress (OSC 9;4), if it reported one.
    pub fn progress(&self) -> Option<Progress> {
        self.progress
    }

    /// The program's open contexts (OSC 3008), outermost first.
    pub fn contexts(&self) -> &Contexts {
        self.notable.contexts()
    }

    /// The badge its tab face and zone header show, if any: from its
    /// foreground process's detected elevation and its program's notable
    /// context ([`context::badge`]).
    pub fn badge(&self) -> Option<&Badge> {
        self.notable.badge()
    }

    /// The program's pointer shape stacks (OSC 22).
    pub fn pointer(&self) -> &pointer::Stacks {
        &self.pointer
    }

    /// The screen the grid shows now, whose stack the pointer follows. It
    /// takes the term lock: a caller holding it reads the mode it has.
    pub fn pointer_screen(&self) -> pointer::Screen {
        pointer::Screen::of(self.mode().contains(TermMode::ALT_SCREEN))
    }

    /// A pointer shape op from the output, on the screen it arrived on. A
    /// query's reply goes to this terminal's program only, and the event
    /// task repaints after every chunk, so a new top shows.
    fn apply_pointer(&mut self, screen: pointer::Screen, op: pointer::Op) {
        if let Some(reply) = self.pointer.apply(screen, op) {
            self.write(reply.into_bytes());
        }
    }

    /// Emits an event the output caused, quietly during a replay.
    fn emit_from_output(&mut self, event: TerminalEvent, cx: &mut Context<Self>) {
        let event = if self.replaying { quiet(event) } else { Some(event) };
        if let Some(event) = event {
            cx.emit(event);
        }
    }

    /// Acts on a sequence the scanner found in the output, in stream order.
    fn handle_found(&mut self, found: Found, cx: &mut Context<Self>) {
        // The same rule the server's emulator follows, so a replay agrees.
        let progress = found.progress_after(self.progress);
        let progress_changed = progress != self.progress;
        self.progress = progress;
        let changed = match found {
            Found::Notice(notice) => {
                self.emit_from_output(TerminalEvent::Notify(notice), cx);
                return;
            }
            Found::Kitty(chunk) => {
                self.handle_kitty(chunk, cx);
                return;
            }
            Found::Status(status::Message::Query) => {
                self.write(status::QUERY_REPLY);
                return;
            }
            Found::Status(message) => {
                let update = self.status.apply(&message);
                if update.changed {
                    self.emit_from_output(TerminalEvent::Status(update.notice), cx);
                }
                return;
            }
            Found::Progress(_) => false,
            // The same stack the server's emulator keeps, so a replay
            // agrees; resets and prompts leave it.
            Found::Context(message) => self.notable.apply(message),
            Found::PromptStart => self.status.end_activity(),
            Found::Reset => {
                // A full reset empties both pointer stacks too.
                self.pointer.clear();
                self.status.reset()
            }
            // Never queued: the reader sends it tagged with its screen
            // (`ChannelEvent::Pointer`), and the gate ignores it alone.
            Found::Pointer(_) => false,
        };
        if changed || progress_changed {
            cx.emit(TerminalEvent::Status(None));
        }
    }

    /// A chunk of kitty's OSC 99 from the output: assembled, and a finished
    /// notification, a close or an alive sent on to `Notifier` (through the
    /// workspace, in stream order); a query answered at once, to this
    /// terminal's program only, so its reply comes before the answer to any
    /// request that follows it. A replay recreates a screen, not a
    /// program's requests, so its chunks are dropped, and with `osc99` off
    /// Brindle answers nothing, as a terminal without OSC 99.
    fn handle_kitty(&mut self, chunk: kitty::Chunk, cx: &mut Context<Self>) {
        let enabled = cx.try_global::<Settings>().is_none_or(|s| s.config.notifications.osc99);
        if self.replaying || !enabled {
            return;
        }
        let request = match self.notices99.feed(chunk) {
            kitty::Step::Pending | kitty::Step::Ignored => return,
            kitty::Step::Query(id) => {
                self.write(kitty::reply_query(id.as_ref(), Notifier::caps(cx)).into_bytes());
                return;
            }
            kitty::Step::Show(notice) => Request99::Show(notice),
            kitty::Step::Close(id) => Request99::Close(id),
            kitty::Step::Alive(id) => Request99::Alive(id),
        };
        let terminal = cx.entity().downgrade();
        self.emit_from_output(TerminalEvent::Notify99(Box::new(Notify99 { request, terminal })), cx);
    }

    #[allow(
        clippy::wildcard_enum_match_arm,
        reason = "foreign enum: alacritty_terminal::event::Event, of which the rest need no action here"
    )]
    fn handle_event(&mut self, event: AlacEvent, cx: &mut Context<Self>) {
        match event {
            AlacEvent::Wakeup => {
                self.last_activity = Instant::now();
                Latency::output(cx.entity_id(), self.output.generation(), self.output.at(), cx);
                self.schedule_sync_flush(cx);
                // Output is what brings a directory report.
                self.follow_reported_dir(cx);
            }
            AlacEvent::Title(title) => self.set_title(Some(title), cx),
            AlacEvent::ResetTitle => self.set_title(None, cx),
            AlacEvent::ClipboardStore(kind, text) => self.store_clipboard(kind, text, cx),
            // Only sent when the config allows OSC 52 reads (see `term_config`).
            AlacEvent::ClipboardLoad(kind, format) => {
                let item = match kind {
                    ClipboardType::Clipboard => cx.read_from_clipboard(),
                    ClipboardType::Selection => crate::primary::read_primary(cx),
                };
                let text = item.and_then(|i| i.text()).unwrap_or_default();
                self.write(format(&text).into_bytes());
            }
            AlacEvent::ColorRequest(index, format) => {
                let set = self.term.lock().colors()[index];
                self.write(format(set.unwrap_or_else(|| self.default_color(index))).into_bytes());
            }
            AlacEvent::PtyWrite(text) => self.write(text.into_bytes()),
            AlacEvent::TextAreaSizeRequest(format) => self.write(format(self.size.into()).into_bytes()),
            AlacEvent::Bell => self.emit_from_output(TerminalEvent::Bell, cx),
            AlacEvent::Exit | AlacEvent::ChildExit(_) => self.mark_exited(cx),
            // Never queued: the gate ignores them (`events::kind_of`).
            AlacEvent::MouseCursorDirty | AlacEvent::CursorBlinkingChange => {}
        }
    }

    /// A program's clipboard write (OSC 52).
    fn store_clipboard(&mut self, kind: ClipboardType, text: String, cx: &mut Context<Self>) {
        let item = ClipboardItem::new_string(text);
        match kind {
            ClipboardType::Clipboard => cx.write_to_clipboard(item),
            ClipboardType::Selection => crate::primary::write_primary(cx, item),
        }
    }

    /// Writes Brindle's own `text` into the terminal as output is written,
    /// under parser → term → marks, so it lands between the program's reads.
    /// Shows `text` as one dim line (`tab_note`): a failure that belongs to
    /// this tab and doesn't end its session. While an attached session's
    /// first replay is still to come, it is held and written after it.
    pub fn note(&mut self, text: &str, cx: &mut Context<Self>) {
        match &mut self.held_notes {
            Some(held) => held.push(text.to_string()),
            None => self.show(&tab_note::line(text), cx),
        }
    }

    /// Writes the notices [`Terminal::note`] held, after what the terminal
    /// shows now.
    fn release_notes(&mut self, cx: &mut Context<Self>) {
        for text in self.held_notes.take().unwrap_or_default() {
            self.show(&tab_note::line(&text), cx);
        }
    }

    fn show(&mut self, text: &str, cx: &mut Context<Self>) {
        {
            let mut parser = self.parser.lock();
            let mut term = self.term.lock_unfair();
            parser.advance(&mut *term, &self.marks, text.as_bytes());
        }
        cx.notify();
    }

    /// Brindle's emulator failed on the session's output, which the
    /// connection let go, detached: the program runs on, but this tab
    /// can't show it. A panic in the middle of a `Term` update can leave
    /// its grid inconsistent, and painting it could end Brindle, so the
    /// emulator's state is replaced, not kept as a lost tab's last screen
    /// is. The tab stays open, saying why and how to get the session back,
    /// and counts as ended: nothing records it, and closing it sends
    /// nothing.
    fn broken(&mut self, reason: &str, cx: &mut Context<Self>) {
        let (fresh_parser, fresh_term) =
            (self.fresh_parser(), Term::new(self.term_config.clone(), &self.size, self.listener.clone()));
        {
            let mut parser = self.parser.lock();
            let mut term = self.term.lock_unfair();
            *parser = fresh_parser;
            *term = fresh_term;
            *self.marks.lock() = Marks::default();
        }
        // The marks' directory report went with them.
        self.follow_reported_dir(cx);
        self.status.reset();
        cx.emit(TerminalEvent::Status(None));
        self.show(&broken_line(reason), cx);
        self.mark_lost(cx);
    }

    /// A parser like the one the terminal was made with.
    fn fresh_parser(&self) -> Parser {
        match &self.backend {
            #[cfg(any(target_os = "linux", windows))]
            Backend::Server { host, .. } => parser_for(host),
            Backend::Remote => Parser::new(process::LOCAL_PATH_STYLE),
        }
    }

    /// Theme color for an xterm color index (0-255 palette, then the named
    /// colors alacritty uses for foreground/background/cursor).
    pub fn default_color(&self, index: usize) -> Rgb {
        palette_color(&self.theme, index).into()
    }

    /// Writes raw bytes to the program: input, and the replies the emulator
    /// generates (device, color and size reports), all counted against the
    /// session's input budget. The first refusal of a crossing puts a line
    /// in the tab (through the event task, as this has no context); later
    /// ones add nothing. A message terminal has no program, so they go
    /// nowhere.
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if bytes.is_empty() {
            return;
        }
        match &self.backend {
            #[cfg(any(target_os = "linux", windows))]
            Backend::Server { session, .. } => {
                use crate::server::budget::{Delivery, Refusal};
                match session.input(&bytes) {
                    Delivery::Refused(Refusal::First) => self.listener.send(ChannelEvent::InputRefused),
                    Delivery::Queued | Delivery::Refused(Refusal::Again) | Delivery::Discarded => {}
                }
            }
            Backend::Remote => {
                #[cfg(test)]
                self.written.lock().extend_from_slice(&bytes);
            }
        }
    }

    /// The bytes [`Terminal::write`] has given this message or fed
    /// terminal ([`Terminal::fed`]).
    #[cfg(test)]
    pub fn written(&self) -> Vec<u8> {
        self.written.lock().clone()
    }

    /// Writes user input: snaps the view back to the prompt and drops the
    /// selection, like every other terminal. The user has now seen the
    /// program's `done` and `error` status records.
    pub fn input(&mut self, bytes: impl Into<Cow<'static, [u8]>>, cx: &mut Context<Self>) {
        if self.status.seen() {
            cx.emit(TerminalEvent::Status(None));
        }
        {
            let mut term = self.term.lock();
            if term.grid().display_offset() != 0 {
                term.scroll_display(Scroll::Bottom);
                cx.notify();
            }
            if term.selection.take().is_some() {
                cx.notify();
            }
        }
        self.write(bytes);
    }

    pub fn paste(&mut self, text: &str, cx: &mut Context<Self>) {
        let bracketed = self.mode().contains(TermMode::BRACKETED_PASTE);
        let bytes = paste_bytes(text, bracketed);
        self.input(bytes, cx);
    }

    pub fn resize(&mut self, size: GridSize) {
        if size.cols == 0 || size.rows == 0 {
            return;
        }
        let size = size.clamped();
        let mut term = self.term.lock();
        match &self.backend {
            // Under the term's lock, which the sink feeds a replay under.
            #[cfg(any(target_os = "linux", windows))]
            Backend::Server { laid_out, .. } => laid_out.store(true, Ordering::Relaxed),
            Backend::Remote => {}
        }
        let grid = (term.columns() as u16, term.screen_lines() as u16);
        if !resize_due(size, self.size, grid) {
            return;
        }
        self.size = size;
        self.marks.lock().resize(&mut *term, size);
        drop(term);
        match &self.backend {
            #[cfg(any(target_os = "linux", windows))]
            Backend::Server { session, .. } => {
                session.resize(size.cols, size.rows, size.cell_width, size.cell_height)
            }
            Backend::Remote => {}
        }
    }

    pub fn scroll(&mut self, scroll: Scroll, cx: &mut Context<Self>) {
        self.term.lock().scroll_display(scroll);
        cx.notify();
    }

    pub fn clear_scrollback(&mut self, cx: &mut Context<Self>) {
        let mut term = self.term.lock();
        term.grid_mut().clear_history();
        self.marks.lock().prune(&term);
        cx.notify();
    }

    // ---- shell integration ----------------------------------------------------

    /// The shell-integration marks; lock only after (or without) the term.
    pub fn marks(&self) -> &Arc<Mutex<Marks>> {
        &self.marks
    }

    /// Scrolls the view so the previous (or next) prompt is its top line.
    /// Returns `false`, doing nothing, when the terminal has no prompt marks.
    pub fn jump_to_prompt(&mut self, previous: bool, cx: &mut Context<Self>) -> bool {
        let mut term = self.term.lock();
        let offset = term.grid().display_offset() as i64;
        let target = {
            let marks = self.marks.lock();
            if marks.prompt_lines().next().is_none() {
                return false;
            }
            marks.jump_target(-offset, previous)
        };
        let history = term.grid().history_size() as i64;
        let new_offset = match target {
            Some(line) => (-line).clamp(0, history),
            None if previous => offset,
            None => 0,
        };
        if new_offset != offset {
            term.scroll_display(Scroll::Delta((new_offset - offset) as i32));
            cx.notify();
        }
        true
    }

    /// Selects the last command's output. Returns `false` when there is none,
    /// and until a prompt mark has been seen ([`Self::has_prompt_marks`]).
    pub fn select_last_output(&mut self, to_clipboard: bool, cx: &mut Context<Self>) -> bool {
        let mut term = self.term.lock();
        let Some((start, end)) = last_output_span(&term, &self.marks.lock()) else { return false };
        let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
        selection.update(end, Side::Right);
        term.selection = Some(selection);
        drop(term);
        self.finish_selection(to_clipboard, cx);
        cx.notify();
        true
    }

    /// The last command's output as text to copy ([`copied_text`]), leaving
    /// the selection alone. `None` until a prompt mark has been seen
    /// ([`Self::has_prompt_marks`]).
    pub fn last_output_text(&self) -> Option<String> {
        let term = self.term.lock();
        last_output_string(&term, &self.marks.lock()).map(|text| copied_text(&text, process::LOCAL_LINE_END))
    }

    /// The last command's output for an agent's prompt (OpenSpec change
    /// `agents-prompt-context`, decision 8): the text Copy Last Command
    /// Output copies, with its lines joined by `\n` on every platform, and
    /// the command line that made it; else why there is none
    /// ([`output_to_send`]).
    pub fn last_output_to_send(&self) -> Result<(String, Option<String>), NoOutput> {
        let text = {
            let term = self.term.lock();
            output_to_send(&term, &self.marks.lock())?
        };
        let command = self.last_command_line_text().map(|line| line.trim().to_string()).filter(|line| !line.is_empty());
        Ok((text, command))
    }

    /// The last command's line as text: the line its shell reported (OSC
    /// 633 `E`), else what is between its `B` and `C` marks
    /// ([`Marks::last_command_line`]), as text to copy ([`copied_text`]).
    /// `None` until a prompt mark has been seen ([`Self::has_prompt_marks`]):
    /// without one, a program's stray `B`/`E` marks aren't a shell's.
    pub fn last_command_line_text(&self) -> Option<String> {
        let term = self.term.lock();
        let marks = self.marks.lock();
        if !marks.prompt_seen() {
            return None;
        }
        let source = marks.last_command_line(&term)?;
        source.text(&term).map(|text| copied_text(&text, process::LOCAL_LINE_END))
    }

    /// Whether the program has sent a prompt mark (OSC 133/633 `A`): a shell
    /// with integration runs here. Commands that need one are hidden until.
    pub fn has_prompt_marks(&self) -> bool {
        self.marks.lock().prompt_seen()
    }

    // ---- selection ----------------------------------------------------------

    /// Converts a viewport cell to a grid point (accounting for scrollback).
    pub fn viewport_to_grid(&self, col: usize, line: usize) -> GridPoint {
        let offset = self.term.lock().grid().display_offset();
        term::viewport_to_point(offset, GridPoint::new(line, Column(col)))
    }

    /// The link at a viewport cell, if any (see [`link_at`]).
    pub fn link_at_viewport(&self, col: usize, line: usize) -> Option<Link> {
        let term = self.term.lock();
        let point = term::viewport_to_point(term.grid().display_offset(), GridPoint::new(line, Column(col)));
        link_at(&*term, point)
    }

    pub fn start_selection(&mut self, col: usize, line: usize, side: Side, ty: SelectionType, cx: &mut Context<Self>) {
        let point = self.viewport_to_grid(col, line);
        let mut term = self.term.lock();
        let mut selection = Selection::new(ty, point, side);
        if ty != SelectionType::Simple {
            // Semantic and line selections select their unit immediately.
            selection.include_all();
        }
        term.selection = Some(selection);
        drop(term);
        cx.notify();
    }

    pub fn update_selection(&mut self, col: usize, line: usize, side: Side, cx: &mut Context<Self>) {
        let point = self.viewport_to_grid(col, line);
        let mut term = self.term.lock();
        if let Some(selection) = term.selection.as_mut() {
            selection.update(point, side);
            cx.notify();
        }
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let mut term = self.term.lock();
        let top = term.grid().topmost_line();
        let bottom = term.grid().bottommost_line();
        let last_col = term.grid().last_column();
        let mut selection = Selection::new(SelectionType::Simple, GridPoint::new(top, Column(0)), Side::Left);
        selection.update(GridPoint::new(bottom, last_col), Side::Right);
        term.selection = Some(selection);
        drop(term);
        cx.notify();
    }

    /// The selected text as the grid holds it: rows joined with `\n`.
    pub fn selection_text(&self) -> Option<String> {
        self.term.lock().selection_to_string().filter(|s| !s.is_empty())
    }

    /// The selected text as it is copied: its lines joined with this
    /// machine's line end ([`copied_text`]).
    pub fn selection_copy_text(&self) -> Option<String> {
        self.selection_text().map(|text| copied_text(&text, process::LOCAL_LINE_END))
    }

    /// Called when a mouse selection is finished: the text goes to the
    /// primary selection, and to the clipboard when `to_clipboard` (the
    /// `copy_on_select` setting in effect now) says so. Both get the same
    /// text, as a copy would. Returns whether it wrote the clipboard, which
    /// the view's "Copied" label shows.
    pub fn finish_selection(&mut self, to_clipboard: bool, cx: &mut Context<Self>) -> bool {
        let Some(text) = self.selection_copy_text() else { return false };
        crate::primary::write_primary(cx, ClipboardItem::new_string(text.clone()));
        if to_clipboard {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        to_clipboard
    }

    // ---- process info -------------------------------------------------------

    /// Where its program runs, for what the system says of it.
    fn program(&self) -> Program {
        match &self.backend {
            #[cfg(any(target_os = "linux", windows))]
            Backend::Server { session, host: Host::Local, .. } => Program::Here(session.pid()),
            #[cfg(any(target_os = "linux", windows))]
            Backend::Server { session, .. } => {
                Program::Elsewhere(session.foreground().and_then(|foreground| foreground.name))
            }
            Backend::Remote => Program::Message,
        }
    }

    /// Name of the foreground process on the PTY (e.g. `vim`), for tab
    /// titles. A session on this machine's is read from the system by its
    /// pid where the PTY has a foreground process group, else it is what
    /// the title tick last found ([`Terminal::set_detected`]); a remote
    /// one's is what its host last reported, since its pid is another
    /// machine's.
    pub fn foreground_process_name(&self) -> Option<String> {
        match self.program() {
            Program::Here(pid) => match process::LOCAL_FOREGROUND {
                process::LocalForeground::Group => process::PtyProcess::new(pid?).foreground_name(),
                process::LocalForeground::Descendant => self.foreground.clone(),
            },
            Program::Elsewhere(name) => name,
            Program::Message => None,
        }
    }

    /// The pid of its program, while it runs, when the title tick finds its
    /// foreground process in a look at all processes
    /// ([`process::LocalForeground::Descendant`]: a session on this
    /// machine, on Windows). `None` for every other terminal: a remote
    /// session's pid is another machine's, and on Linux the title reads the
    /// PTY's foreground process group itself, so neither gets a detected
    /// elevation.
    pub fn detection_root(&self) -> Option<u32> {
        if self.life != Life::Running {
            return None;
        }
        match self.program() {
            Program::Here(pid) => match process::LOCAL_FOREGROUND {
                process::LocalForeground::Descendant => pid,
                process::LocalForeground::Group => None,
            },
            Program::Elsewhere(_) | Program::Message => None,
        }
    }

    /// Takes what the title tick found ([`process::detect`]) for the
    /// program it gathered as `root` ([`Terminal::detection_root`]): its
    /// foreground process's name, for the title, and that process's
    /// elevation, for the badge; `None` when the look didn't find the
    /// program. A finding for a program that has ended, or been replaced
    /// since it was gathered, is dropped. The tick refreshes the titles
    /// next; a changed badge is told as a status change, which the zone
    /// header and the tab face copy.
    pub fn set_detected(&mut self, root: u32, detected: Option<process::Detected>, cx: &mut Context<Self>) {
        if self.detection_root() != Some(root) {
            return;
        }
        let (name, elevation) = match detected {
            Some(process::Detected { name, elevation }) => (Some(name), elevation),
            None => (None, Elevation::Unknown),
        };
        self.foreground = name;
        if self.notable.set_elevation(elevation) {
            cx.emit(TerminalEvent::Status(None));
        }
    }

    /// Parents the tab's console window to `window`, so dialogs that console
    /// programs open (credential prompts, for one) belong to Brindle's
    /// window. Tabs never move between windows, so once is enough: the
    /// session sends `REPARENT` once it has started or attached, and again
    /// after each reconnect's replay, since a new core doesn't know the
    /// window. Only a session on this machine has a console here: a remote
    /// one's host is Linux, whose core refuses `REPARENT`.
    #[cfg(windows)]
    pub fn parent_console_to(&self, window: &gpui::Window) {
        let Backend::Server { session, host: Host::Local, .. } = &self.backend else { return };
        let Some(hwnd) = crate::win::hwnd(window) else { return };
        session.reparent(hwnd.0 as usize as u64);
    }

    /// Current working directory of the foreground process (falls back to
    /// the shell). On Windows, where no other process's directory can be
    /// read, it is the directory the program last reported (OSC 7 or 9;9),
    /// if it existed when it was checked: this only reads what the check,
    /// run off the UI thread, found (`dir_check`), so it gives none while
    /// the check is still out. A remote session's is a path on its host,
    /// never checked here: the directory the program reported (OSC 7),
    /// else the one its host last reported.
    pub fn working_directory(&self) -> Option<std::path::PathBuf> {
        match &self.backend {
            #[cfg(any(target_os = "linux", windows))]
            Backend::Server { session, host: Host::Local, .. } => match process::LOCAL_DIRECTORY {
                process::LocalDirectory::Reported => self.dir_check.existing().map(Into::into),
                process::LocalDirectory::Process => {
                    session.pid().and_then(|pid| process::PtyProcess::new(pid).working_directory())
                }
            },
            #[cfg(any(target_os = "linux", windows))]
            Backend::Server { session, host: Host::Remote { .. }, .. } => self
                .marks
                .lock()
                .reported_dir()
                .map(Into::into)
                .or_else(|| session.foreground()?.cwd.map(Into::into)),
            Backend::Remote => None,
        }
    }

    /// Whether the terminal's directory is the one its program reports,
    /// checked on this machine: a session here, where the system gives no
    /// process's directory ([`process::LOCAL_DIRECTORY`]). A remote
    /// session's reported directory is a path on its host, never checked
    /// here, and a message terminal has no program.
    fn follows_reported_dir(&self) -> bool {
        match &self.backend {
            #[cfg(any(target_os = "linux", windows))]
            Backend::Server { host: Host::Local, .. } => {
                process::LOCAL_DIRECTORY == process::LocalDirectory::Reported
            }
            #[cfg(any(target_os = "linux", windows))]
            Backend::Server { host: Host::Remote { .. }, .. } => false,
            Backend::Remote => false,
        }
    }

    /// Tells the directory check which directory the program reports now,
    /// and starts the check it asks for, if any ([`dir_check::DirCheck`]).
    fn follow_reported_dir(&mut self, cx: &mut Context<Self>) {
        if !self.follows_reported_dir() {
            return;
        }
        let to_check = self.dir_check.report(self.marks.lock().reported_dir());
        if let Some(dir) = to_check {
            self.check_dir(dir, cx);
        }
    }

    /// Finds out whether `dir` is a directory on the background executor,
    /// where a path that takes long to answer holds nothing up, and gives
    /// the directory check the answer; it may then ask for the next one.
    fn check_dir(&mut self, dir: std::path::PathBuf, cx: &mut Context<Self>) {
        let probed = dir.clone();
        let is_dir = cx.background_executor().spawn(async move { probed.is_dir() });
        cx.spawn(async move |this, cx| {
            let is_dir = is_dir.await;
            this.update(cx, |this, cx| {
                if let Some(next) = this.dir_check.finished(&dir, is_dir) {
                    this.check_dir(next, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The visible screen as plain text (used by `--dump-screen` and tests).
    pub fn screen_text(&self) -> String {
        screen_text(&self.term.lock())
    }

    /// The user closed the terminal: its program ends. Once is enough:
    /// later calls, and the drop, do nothing.
    pub fn close(&mut self) {
        self.leave(true, None);
    }

    /// Brindle is quitting: the program is left as the terminal's
    /// [`Closing`] says (a profile tab's session is detached, an `-e`
    /// one's ends), as the drop would. It is done explicitly because the
    /// drop can't be relied on: on Windows GPUI keeps the focused
    /// terminal's view alive past the process's exit. Once is enough:
    /// later calls, and the drop, do nothing. A kept session is detached
    /// with `layout`, the layout of the tab it was in (`crate::layout`).
    pub fn quit_with(&mut self, layout: Option<serde_json::Value>) {
        self.leave(false, layout);
    }

    /// Keeps the layout of the tab this terminal is in current on its
    /// server session (`crate::layout`), as it changes, while its program
    /// runs; a message terminal has none.
    pub fn set_layout(&self, layout: Option<serde_json::Value>) {
        match &self.backend {
            #[cfg(any(target_os = "linux", windows))]
            Backend::Server { session, closing: Closing::Keeps, .. } if self.life == Life::Running => {
                session.set_layout(layout)
            }
            // Its program ended, or ends with Brindle: nothing restores it.
            #[cfg(any(target_os = "linux", windows))]
            Backend::Server { closing: Closing::Keeps | Closing::Ends, .. } => {}
            Backend::Remote => drop(layout),
        }
    }

    /// Ends the terminal's connection to its program: `close` ends the
    /// program; otherwise a server session's program is left as its
    /// [`Closing`] says. A message terminal has no program.
    fn leave(&mut self, close: bool, layout: Option<serde_json::Value>) {
        match &self.backend {
            #[cfg(any(target_os = "linux", windows))]
            Backend::Server { session, closing, .. } => match (close, closing) {
                (false, Closing::Keeps) => session.detach_with(layout),
                _ => session.close(),
            },
            Backend::Remote => {}
        }
        let _ = close;
        #[cfg(not(any(target_os = "linux", windows)))]
        let _ = layout;
    }

    /// The terminal server session (id and key, `None` from a core that
    /// predates keys) this terminal shows, once it exists and while its
    /// program runs; an attach reports the session it asked for until it is
    /// answered.
    #[cfg(any(target_os = "linux", windows))]
    pub fn server_session(
        &self,
    ) -> Option<(brindle_remote_protocol::SessionId, Option<crate::server::SessionKey>)> {
        match &self.backend {
            Backend::Server { session, .. } if self.life == Life::Running => session.id_and_key(),
            Backend::Server { .. } | Backend::Remote => None,
        }
    }

    /// An attach that failed (refused, or its session gone): the terminal
    /// only says why, and session restore doesn't record it.
    pub fn shows_only_message(&self) -> bool {
        self.origin.shows_only_message(self.life)
    }

    /// A terminal made by [`Terminal::message`]: it has no session and ran
    /// nothing, on any host. A zone showing one has no endpoint of its own
    /// to keep (`zone_tree::split_host`).
    pub fn is_message(&self) -> bool {
        self.origin == Origin::Message
    }
}

/// Where a terminal's program is in its life (`types R1`): one value, so a
/// terminal can't be both failed and running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Life {
    /// Its program runs, or its session is still starting or attaching.
    Running,
    /// Its program exited, or its session was lost or can't be shown.
    Ended,
    /// Its session never started or attached; the terminal says why.
    Failed,
}

/// What ends a terminal's life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LifeEvent {
    /// Its program exited.
    Exited,
    /// Its session can't be got back, or Brindle's emulator broke on it.
    Lost,
    /// Its session never started or attached.
    Failed,
}

impl Life {
    /// The life after `event`: any of them ends a running terminal, a
    /// failure is final, and a session that failed after it ended failed.
    fn after(self, event: LifeEvent) -> Self {
        match self {
            Self::Failed => Self::Failed,
            Self::Running | Self::Ended => match event {
                LifeEvent::Exited | LifeEvent::Lost => Self::Ended,
                LifeEvent::Failed => Self::Failed,
            },
        }
    }
}

/// How a terminal came by its session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    /// It started it.
    Spawned,
    /// It attached a detached one.
    Attached,
    /// [`Terminal::message`]: it shows a message and has no session, on any
    /// host.
    Message,
}

impl Origin {
    /// Whether a terminal of this origin, in `life`, only says why it has
    /// no session: an attach that failed, which restore doesn't record.
    fn shows_only_message(self, life: Life) -> bool {
        self == Self::Attached && life == Life::Failed
    }
}

/// Where a terminal's program runs, for what the system says of it
/// ([`Terminal::program`]).
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code, reason = "only Linux and Windows have sessions"))]
enum Program {
    /// A session on this machine: its program's pid, once it has started.
    Here(Option<u32>),
    /// A session on another host: the foreground process name the host
    /// last reported.
    Elsewhere(Option<String>),
    /// A message terminal, with no program.
    Message,
}

/// A terminal's program contexts (OSC 3008), its foreground process's
/// elevation as the title tick last read it, and the badge the two give
/// ([`context::badge`]). The badge is recomputed whenever either changes,
/// so the chrome never computes it while drawing.
#[derive(Debug)]
struct Notable {
    contexts: Contexts,
    elevation: Elevation,
    badge: Option<Badge>,
}

impl Default for Notable {
    fn default() -> Self {
        Self { contexts: Contexts::default(), elevation: Elevation::Unknown, badge: None }
    }
}

impl Notable {
    fn contexts(&self) -> &Contexts {
        &self.contexts
    }

    fn badge(&self) -> Option<&Badge> {
        self.badge.as_ref()
    }

    /// Applies a context message; true when the stack changed.
    fn apply(&mut self, message: context::Message) -> bool {
        let changed = self.contexts.apply(message);
        if changed {
            self.rebadge();
        }
        changed
    }

    /// Takes the elevation the title tick read; true when the badge
    /// changed.
    fn set_elevation(&mut self, elevation: Elevation) -> bool {
        self.elevation = elevation;
        self.rebadge()
    }

    /// Drops every context: a replay is about to rebuild them, or status
    /// reports were dropped. The elevation stays, since the same program
    /// still runs. True when there were any, or the badge changed.
    fn clear_contexts(&mut self) -> bool {
        let had = self.contexts.clear();
        self.rebadge() || had
    }

    /// The program ended (UAPI's hangup reset): its contexts and its
    /// elevation go. True when there were any contexts, or the badge
    /// changed.
    fn hang_up(&mut self) -> bool {
        self.elevation = Elevation::Unknown;
        self.clear_contexts()
    }

    /// Recomputes the badge; true when it changed.
    fn rebadge(&mut self) -> bool {
        let badge = context::badge(self.contexts.notable(), self.elevation);
        let changed = badge != self.badge;
        self.badge = badge;
        changed
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.leave(false, None);
    }
}

pub fn screen_text<T>(term: &Term<T>) -> String {
    let grid = term.grid();
    let mut out = String::new();
    for line in 0..grid.screen_lines() {
        let row = &grid[Line(line as i32 - grid.display_offset() as i32)];
        let mut text: String = (0..grid.columns())
            .filter(|&c| {
                !row[Column(c)].flags.contains(term::cell::Flags::WIDE_CHAR_SPACER)
            })
            .map(|c| row[Column(c)].c)
            .collect();
        text.truncate(text.trim_end().len());
        out.push_str(&text);
        out.push('\n');
    }
    out
}

/// A link found in a terminal: its URI and the cells it covers, as
/// inclusive column ranges per row in grid coordinates (scrollback lines are
/// negative), so it stays on its text while the view scrolls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub uri: String,
    pub spans: Vec<(Line, Column, Column)>,
}

impl Link {
    pub fn contains(&self, point: GridPoint) -> bool {
        self.spans.iter().any(|&(line, first, last)| line == point.line && (first..=last).contains(&point.column))
    }
}

/// How many wrapped rows above and below the pointer are joined when looking
/// for a URL, so a pathological line can't stall the UI.
const MAX_WRAPPED_ROWS: i32 = 32;

/// The link at `point`: the cell's OSC 8 hyperlink if it has one, otherwise
/// a URL detected in the logical line (rows joined where the terminal
/// wrapped them).
pub fn link_at<T>(term: &Term<T>, point: GridPoint) -> Option<Link> {
    use term::cell::Flags;
    let grid = term.grid();
    let cols = grid.columns();
    if point.line < grid.topmost_line() || point.line > grid.bottommost_line() || point.column.0 >= cols {
        return None;
    }
    let mut point = point;
    // The spacer after a wide character belongs to that character.
    if grid[point].flags.contains(Flags::WIDE_CHAR_SPACER) && point.column.0 > 0 {
        point.column -= 1;
    }

    // OSC 8: every visible cell carrying the same hyperlink.
    if let Some(hyperlink) = grid[point].hyperlink() {
        let offset = grid.display_offset() as i32;
        let mut spans = Vec::new();
        for row in 0..grid.screen_lines() as i32 {
            let line = Line(row - offset);
            let mut first = None;
            for col in 0..=cols {
                let linked = col < cols && grid[line][Column(col)].hyperlink().as_ref() == Some(&hyperlink);
                match (linked, first) {
                    (true, None) => first = Some(col),
                    (false, Some(start)) => {
                        spans.push((line, Column(start), Column(col - 1)));
                        first = None;
                    }
                    _ => {}
                }
            }
        }
        return Some(Link { uri: hyperlink.uri().to_string(), spans });
    }

    // Detection over the logical line around `point`.
    let wraps = |line: Line| grid[line][Column(cols - 1)].flags.contains(Flags::WRAPLINE);
    let mut top = point.line;
    while top > grid.topmost_line() && point.line.0 - top.0 < MAX_WRAPPED_ROWS && wraps(Line(top.0 - 1)) {
        top = Line(top.0 - 1);
    }
    let mut bottom = point.line;
    while bottom < grid.bottommost_line() && bottom.0 - point.line.0 < MAX_WRAPPED_ROWS && wraps(bottom) {
        bottom = Line(bottom.0 + 1);
    }
    let mut chars = Vec::new();
    let mut cells = Vec::new();
    let mut at = None;
    for line in top.0..=bottom.0 {
        let row = &grid[Line(line)];
        for col in 0..cols {
            let cell = &row[Column(col)];
            if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let here = GridPoint::new(Line(line), Column(col));
            if here == point {
                at = Some(chars.len());
            }
            chars.push(cell.c);
            let width = if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
            cells.push((here, width));
        }
    }
    let range = links::find_url(&chars, at?)?;
    let uri: String = chars[range.clone()].iter().collect();
    let mut spans: Vec<(Line, Column, Column)> = Vec::new();
    for &(p, width) in &cells[range] {
        let last = Column(p.column.0 + width - 1);
        match spans.last_mut() {
            Some((line, _, end)) if *line == p.line => *end = last,
            _ => spans.push((p.line, p.column, last)),
        }
    }
    Some(Link { uri, spans })
}

/// The color for an xterm palette index or one of the named colors
/// alacritty uses after it (foreground, background, cursor, dim colors).
fn palette_color(t: &Theme, index: usize) -> Color {
    let (fg, bg) = (t.foreground, t.background);
    match index {
        0..=255 => t.indexed(index as u8),
        i if i == NamedColor::Foreground as usize => fg,
        i if i == NamedColor::Background as usize => bg,
        i if i == NamedColor::Cursor as usize => t.cursor,
        i if i == NamedColor::BrightForeground as usize => fg,
        i if i == NamedColor::DimForeground as usize => fg.mix(bg, DIM_FACTOR),
        i if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&i) => {
            t.ansi[i - NamedColor::DimBlack as usize].mix(bg, DIM_FACTOR)
        }
        _ => fg,
    }
}

/// What a server replay may emit. A replay recreates a session's state, so
/// it may change status dots and titles, but it raises no attention: no
/// bell, no notification, and no status notice.
fn quiet(event: TerminalEvent) -> Option<TerminalEvent> {
    match event {
        TerminalEvent::Bell | TerminalEvent::Notify(_) | TerminalEvent::Notify99(_) => None,
        TerminalEvent::Status(Some(_)) => Some(TerminalEvent::Status(None)),
        other @ (TerminalEvent::TitleChanged | TerminalEvent::Exited | TerminalEvent::Status(_)) => Some(other),
    }
}

/// How far dim text and dim palette colors fade towards the background.
pub const DIM_FACTOR: f32 = 0.4;

/// What a tab says, once per crossing of its input budget, when input is
/// refused ([`crate::server::budget`]).
const INPUT_REFUSED: &str =
    "\r\n\x1b[2minput not sent: 4 MiB of earlier input is still waiting to reach this session\x1b[22m\r\n";

/// What a tab whose emulator failed says in place of its screen.
fn broken_line(reason: &str) -> String {
    format!(
        "\x1b[31mBrindle can't show this session any more:\x1b[0m {}\r\n\
         It keeps running, detached: attach it again from Attach Session…\r\n",
        reason.replace('\n', "\r\n")
    )
}

/// What a new terminal of `profile` on `host` asks that host's server to
/// run, and what starting it is called in an error. A remote host's session
/// is left to it: its login shell when the profile names no command, a
/// directory ([`remote_start`]: the asked one or the active zone's, else
/// the profile's, else the remote's `cwd`, else `~`, which its holder
/// expands, falling back to home for one that isn't there), and its own
/// environment under the profile's
/// ([`SpawnRequest::remote`](crate::server::client::SpawnRequest::remote)).
/// This machine's is resolved here: the program, the directory it is to
/// start in ([`local_start`]: the asked one or the active zone's, else the
/// profile's with `~` as `home`, else `home`), and Brindle's own
/// environment under the profile's. Which one depends on `host` alone, not
/// on what the profile targets.
///
/// This machine's directory is named, not checked: whether it exists is
/// found out on the thread that starts the session, and
/// [`with_checked_dir`] then says what is sent.
#[cfg(any(target_os = "linux", windows))]
pub(crate) fn spawn_request(
    profile: &Profile,
    host: &Host,
    command_override: Option<(String, Vec<String>)>,
    cwd_override: Option<Requested>,
    config: &Config,
    home: Option<std::path::PathBuf>,
) -> (crate::server::client::SpawnRequest, String) {
    let policy = Closing::new(command_override.is_some()).policy();
    let size = GridSize::default();
    let scrollback = u32::try_from(config.scrollback_lines).unwrap_or(u32::MAX);
    if !host.is_local() {
        let inputs = Inputs { requested: cwd_override.as_ref(), profile_cwd: profile.cwd.as_deref() };
        let start = remote_start(&inputs, remote_default(config, host));
        // A directory chosen in the palette is required: the core refuses
        // it rather than start in home (`profiles-ask-directory`).
        let required = start.source == Source::Chosen;
        let request = crate::server::client::SpawnRequest::remote(
            profile,
            command_override,
            start.dir,
            required,
            size,
            scrollback,
            policy,
        );
        let doing = match &request.command {
            None => format!("open a shell on {}", host.name()),
            Some(command) => format!("start {command:?} on {}", host.name()),
        };
        return (request, doing);
    }
    // The program is always resolved here (on Windows from `PATH` and
    // `%COMSPEC%`), so `SPAWN` never leaves it to the server.
    let (program, args) = command_override.unwrap_or_else(|| match &profile.command {
        Some(program) => (program.clone(), profile.args.clone()),
        None => default_program(&profile.args),
    });
    // The profile's `~` is this machine's home. With no home known (none on
    // this machine), a start that would have been in it names no directory,
    // as it always did.
    let profile_dir = profile.working_directory(home.as_deref()).map(|dir| dir.to_string_lossy().into_owned());
    let home_text = home.as_deref().map(|home| home.to_string_lossy().into_owned());
    let inputs = Inputs { requested: cwd_override.as_ref(), profile_cwd: profile_dir.as_deref() };
    let start = local_start(&inputs, home_text.as_deref());
    let doing = format!("start {program:?}");
    let cwd_required = start.as_ref().is_some_and(|start| start.source == Source::Chosen);
    let request = crate::server::client::SpawnRequest {
        // A profile's empty `command` is none.
        command: Some(program).filter(|program| !program.is_empty()),
        args,
        cwd: start.map(|start| start.dir),
        // Only what Brindle sets over the base environment: the thread
        // that starts the session reads the base and lays this over it
        // ([`with_local_env`]).
        env: crate::session_env::child_env(profile).into_iter().collect(),
        cols: size.cols,
        rows: size.rows,
        cell_w: size.cell_width,
        cell_h: size.cell_height,
        scrollback,
        policy,
        profile: Some(profile.name.clone()),
        cwd_required,
    };
    (request, doing)
}

/// A request for this machine ([`spawn_request`]) as it is sent, once its
/// directory has been looked at: `is_dir` is whether `request.cwd` is a
/// directory here. One that isn't is replaced by `home`, so the program
/// starts in the home directory and not in its server's own (OpenSpec
/// change `remotes-default-directory`, decision 3); with no home it is
/// left out. A directory a person chose ([`Source::Chosen`], sent as
/// `cwd_required`) is left as it is, for the core to refuse as a remote's
/// is (`profiles-ask-directory`, decision 4).
#[cfg(any(target_os = "linux", windows))]
pub(crate) fn with_checked_dir(
    mut request: crate::server::client::SpawnRequest,
    is_dir: bool,
    home: Option<&std::path::Path>,
) -> crate::server::client::SpawnRequest {
    if !is_dir && !request.cwd_required {
        request.cwd = home.map(|home| home.to_string_lossy().into_owned());
    }
    request
}

/// Whether a layout's grid `asked` resizes the term and its session: when
/// it isn't the size the last layout gave (`last`), or the term's grid
/// (`grid`, columns and rows) has another size, as one a replay left at
/// its session's size before any layout has ([`server::Sink`]).
fn resize_due(asked: GridSize, last: GridSize, grid: (u16, u16)) -> bool {
    asked != last || (asked.cols, asked.rows) != grid
}

/// The grid an attach starts with, and whether its session's size is still
/// to come with a listing (a recorded session's). A session just listed is
/// attached at its own size, so its replay, rendered at that size, lands
/// as it was drawn and the first layout resizes the session only if the
/// window's grid differs. The size is the caller's (`GridSize::listed`),
/// taken within the limits every grid keeps whatever it says.
#[cfg(any(target_os = "linux", windows))]
fn attach_size(when: crate::server::client::Attaching) -> (GridSize, bool) {
    match when {
        crate::server::client::Attaching::Now { cols, rows } => {
            (GridSize { cols, rows, ..GridSize::default() }.clamped(), false)
        }
        crate::server::client::Attaching::Recorded => (GridSize::default(), true),
    }
}

/// The parser for a terminal on `host`, reading directory reports in the
/// host's path style ([`Host::path_style`]).
#[cfg(any(target_os = "linux", windows))]
fn parser_for(host: &Host) -> Parser {
    Parser::new(host.path_style(process::LOCAL_PATH_STYLE))
}

/// The program a profile with no `command` runs, with the profile's `args`:
/// `$SHELL`, then `/bin/sh` (`cmdline::unix_default_program`).
#[cfg(unix)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn default_program(args: &[String]) -> (String, Vec<String>) {
    cmdline::unix_default_program(std::env::var("SHELL").ok(), args)
}

/// The program a profile with no `command` runs, with the profile's `args`
/// after its own: PowerShell 7, Windows PowerShell, `%COMSPEC%` or `cmd.exe`.
#[cfg(windows)]
fn default_program(args: &[String]) -> (String, Vec<String>) {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let comspec = std::env::var("COMSPEC").ok();
    let (program, mut own) = cmdline::windows_default_program(
        std::env::split_paths(&path),
        comspec.as_deref(),
        |path: &std::path::Path| path.is_file(),
    );
    own.extend_from_slice(args);
    (program, own)
}

/// The whole environment of a local server session's program: `base` (the
/// start's base environment, [`start_base::BaseSource`]) with `request`'s own
/// entries (what [`spawn_request`] put there: [`crate::session_env::child_env`],
/// the terminal defaults and the profile's `env`) laid over it. The server
/// adds nothing, so this is what the program sees. Variables that aren't
/// UTF-8 can't travel in `SPAWN` and are left out, as are the
/// startup-notification tokens that were for Brindle's own launch.
///
/// On Windows names are compared case-insensitively, as Windows does: a
/// profile's `path` replaces the base's `Path`, under the profile's spelling.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
pub(crate) fn with_local_env(
    mut request: crate::server::client::SpawnRequest,
    base: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
) -> crate::server::client::SpawnRequest {
    let own = std::mem::take(&mut request.env).into_iter().collect();
    request.env = crate::session_env::merged_env(base, own, crate::session_env::LOCAL_ENV_IGNORES_CASE);
    request
}

/// What the thread that starts a local session does with its `request`:
/// reads the base environment from `source` and lays the request's entries
/// over it ([`with_local_env`]). When the user's current variables couldn't
/// be read, the program gets Brindle's own environment, and `note` is told
/// why, to show on the tab (OpenSpec change `windows-env-from-registry`,
/// decision 4).
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
pub(crate) fn on_session_thread(
    request: crate::server::client::SpawnRequest,
    source: &start_base::BaseSource,
    host: &Host,
    note: impl FnOnce(&str),
) -> crate::server::client::SpawnRequest {
    let crate::session_env::LocalBase { vars, failed } = source.read_for(host);
    if let Some(error) = &failed {
        note(&crate::session_env::base_failed_line(error));
    }
    with_local_env(request, vars)
}

/// How lines are joined in text copied from the grid: what the platform's
/// applications expect on the clipboard ([`process::LOCAL_LINE_END`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnd {
    /// `\n`.
    #[cfg_attr(windows, allow(dead_code, reason = "Windows copies CRLF"))]
    Lf,
    /// `\r\n`.
    #[cfg_attr(not(windows), allow(dead_code, reason = "only Windows copies CRLF"))]
    CrLf,
}

/// Grid text (rows joined with `\n`) as it is copied: its lines joined with
/// `end`. A line end already `\r\n` isn't doubled. Text a program sets
/// through OSC 52 and a link's address are written as they are, not through
/// this.
pub fn copied_text(text: &str, end: LineEnd) -> String {
    match end {
        LineEnd::Lf => text.to_string(),
        LineEnd::CrLf => {
            let mut out = String::with_capacity(text.len());
            let mut previous = None;
            for c in text.chars() {
                if c == '\n' && previous != Some('\r') {
                    out.push('\r');
                }
                out.push(c);
                previous = Some(c);
            }
            out
        }
    }
}

/// The span of the last command's output, once a prompt mark has been seen:
/// without one, a program's stray `C`/`D` marks aren't a shell's.
fn last_output_span<T>(term: &Term<T>, marks: &Marks) -> Option<(GridPoint, GridPoint)> {
    if !marks.prompt_seen() {
        return None;
    }
    marks.last_output(term)
}

/// The last command's output as the grid holds it ([`last_output_span`]).
fn last_output_string<T>(term: &Term<T>, marks: &Marks) -> Option<String> {
    let (start, end) = last_output_span(term, marks)?;
    Some(term.bounds_to_string(start, end)).filter(|s| !s.is_empty())
}

/// Why Send Last Command Output to Agent has nothing to send (OpenSpec
/// change `agents-prompt-context`): the notice line says which.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoOutput {
    /// No prompt mark has arrived: the shell runs no integration script, so
    /// nothing says where a command's output starts.
    NoPromptMarks,
    /// No output of the last command is left: it scrolled out of the
    /// scrollback (more lines at once than it holds forget the marks with
    /// them), the screen was cleared, or the command printed nothing.
    NotInScrollback,
}

impl NoOutput {
    /// The notice line's words.
    pub fn notice(self) -> &'static str {
        match self {
            NoOutput::NoPromptMarks => "no command output to send: the shell sends no prompt marks (no shell integration)",
            NoOutput::NotInScrollback => {
                "no command output to send: the last command's output has left the scrollback, or it printed nothing"
            }
        }
    }
}

/// The last command's output as Send Last Command Output to Agent sends it
/// (the text [`last_output_string`] reads, its lines joined by `\n`), or why
/// there is none.
fn output_to_send<T>(term: &Term<T>, marks: &Marks) -> Result<String, NoOutput> {
    if !marks.prompt_seen() {
        return Err(NoOutput::NoPromptMarks);
    }
    last_output_string(term, marks)
        .map(|text| copied_text(&text, LineEnd::Lf))
        .filter(|text| !text.is_empty())
        .ok_or(NoOutput::NotInScrollback)
}

/// Prepares clipboard text for the PTY.
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed {
        // Strip anything that could terminate the paste early.
        let clean = text.replace('\x1b', "");
        let mut out = b"\x1b[200~".to_vec();
        out.extend_from_slice(clean.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

/// Resolves a cell color against the term's dynamic palette (the colors
/// the program set, OSC 4, 10, 11 and 12) and then `theme`, the terminal's
/// own ([`Terminal::default_color`]).
pub fn resolve_color(color: ansi::Color, colors: &term::color::Colors, theme: &Theme) -> Rgb {
    match color {
        ansi::Color::Spec(rgb) => rgb,
        ansi::Color::Named(named) => {
            colors[named as usize].unwrap_or_else(|| palette_color(theme, named as usize).into())
        }
        ansi::Color::Indexed(i) => {
            colors[i as usize].unwrap_or_else(|| palette_color(theme, i as usize).into())
        }
    }
}

/// Sends focus in/out reports when the app asked for them (mode 1004).
pub fn report_focus(terminal: &Terminal, focused: bool) {
    if let Some(seq) = mouse::focus_report(focused, terminal.mode()) {
        terminal.write(seq);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    /// A layout resizes when its grid is new, in cells or in pixels, or
    /// when the term's grid isn't its size: a background tab's replay left
    /// it at the session's 120x30 while the terminal still records the
    /// placeholder 80x24, and a first layout at 80x24 must still resize.
    #[test]
    fn a_layout_resizes_when_its_grid_or_the_terms_differs() {
        let last = GridSize::default();
        let wider = GridSize { cols: 120, ..last };
        let taller_cells = GridSize { cell_height: 20, ..last };
        assert!(!resize_due(last, last, (80, 24)), "the same layout, the same grid");
        assert!(resize_due(wider, last, (80, 24)), "more columns");
        assert!(resize_due(taller_cells, last, (80, 24)), "other cells");
        assert!(resize_due(last, last, (120, 30)), "the term's grid at a replay's size");
    }

    /// A session an endpoint lists at 65535×65535 has no usable size: its
    /// tab starts at the default grid, as a session listed with no size
    /// does. One listed within the limits is attached at its own size.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_session_listed_past_the_grid_limits_attaches_at_the_default_size() {
        use crate::server::ListedSession;
        use crate::server::client::Attaching;
        use brindle_remote_protocol::client::SessionInfo;

        // As `Workspace::attached_terminal` asks for the attach.
        let attach = |cols, rows| {
            let listed = ListedSession::of(&SessionInfo { session: 3, cols, rows, ..Default::default() });
            let size = GridSize::listed(listed.size);
            attach_size(Attaching::Now { cols: size.cols, rows: size.rows })
        };
        let default = GridSize::default();
        assert_eq!(attach(65535, 65535), (default, false));
        assert_eq!(attach(2049, 24), (default, false));
        assert_eq!(attach(80, 1025), (default, false));
        // A core that predates sizes lists none.
        assert_eq!(attach(0, 0), (default, false));
        assert_eq!(attach(120, 40), (GridSize { cols: 120, rows: 40, ..default }, false));
        assert_eq!(attach(2048, 1024), (GridSize { cols: 2048, rows: 1024, ..default }, false));
    }

    /// Whatever size an attach is asked at, its grid stays within the
    /// limits; a recorded session's size comes later, with its listing.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn an_attach_never_starts_past_the_grid_limits() {
        use crate::server::client::Attaching;

        let default = GridSize::default();
        assert_eq!(
            attach_size(Attaching::Now { cols: 65535, rows: 65535 }),
            (GridSize { cols: 2048, rows: 1024, ..default }, false)
        );
        assert_eq!(attach_size(Attaching::Now { cols: 1, rows: 5 }), (GridSize { cols: MIN_COLS, rows: 5, ..default }, false));
        assert_eq!(attach_size(Attaching::Recorded), (default, true));
    }

    /// 6.1/6.2: what a new terminal runs follows the host it opens on, not
    /// what its profile targets. A remote host's session is left to it (the
    /// directory unchecked here); this machine's is resolved here, a
    /// directory that isn't here dropped. A profile tab detaches, `-e` kills.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_spawn_request_follows_its_host() {
        use crate::config::RemoteTarget;
        use brindle_remote_protocol::client::Policy;

        use std::path::{Path, PathBuf};

        let a8 = RemoteTarget::Ssh { host: "A8".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() };
        let profile = Profile {
            name: "htop".into(),
            command: Some("htop".into()),
            cwd: Some("/srv/logs".into()),
            remote: Some(crate::config::RemoteRef::Named("A8".into())),
            ..Default::default()
        };
        let config = Config::default();
        let remote_host = Host::named("A8", a8);
        // The request as it is sent: this machine's with its directory
        // checked against `here`, the directories this machine has, as the
        // thread that starts the session checks it; a remote host's as it
        // is.
        let request = |profile: &Profile, host: &Host, command, cwd, here: &[&str]| {
            let home = Some(PathBuf::from("/home/me"));
            let (request, doing) = spawn_request(profile, host, command, cwd, &config, home.clone());
            let request = match host {
                Host::Local => {
                    // As paths: Windows joins with `\`.
                    let is_dir =
                        request.cwd.as_deref().is_some_and(|dir| here.iter().any(|here| Path::new(dir) == Path::new(here)));
                    with_checked_dir(request, is_dir, home.as_deref())
                }
                Host::Remote { .. } => request,
            };
            (request, doing)
        };

        let (remote, doing) = request(&profile, &remote_host, None, None, &[]);
        assert_eq!((remote.command.as_deref(), doing.as_str()), (Some("htop"), "start \"htop\" on A8"));
        assert_eq!(remote.cwd.as_deref(), Some("/srv/logs"));
        assert_eq!(remote.policy, Policy::Detach);

        let (local, doing) = request(&profile, &Host::Local, None, None, &["/home/me"]);
        assert_eq!((local.command.as_deref(), doing.as_str()), (Some("htop"), "start \"htop\""));
        assert_eq!(local.cwd.as_deref(), Some("/home/me"), "the profile's directory isn't here, so home");
        assert_eq!(local.policy, Policy::Detach);
        let (local, _) = request(&profile, &Host::Local, None, None, &["/srv/logs"]);
        assert_eq!(local.cwd.as_deref(), Some("/srv/logs"));
        let (split, _) = request(&profile, &Host::Local, None, Some(Requested::path("/srv/old")), &["/srv/old", "/srv/logs"]);
        assert_eq!(split.cwd.as_deref(), Some("/srv/old"), "the asked directory wins");

        // A local profile's `~` is this machine's home, and with no
        // directory it starts in home, if there is one.
        let local_profile = Profile { cwd: Some("~/src".into()), remote: None, ..profile.clone() };
        let (local, _) = request(&local_profile, &Host::Local, None, None, &["/home/me/src"]);
        assert_eq!(local.cwd.as_deref().map(Path::new), Some(Path::new("/home/me/src")));
        let no_dir = Profile { cwd: None, ..local_profile };
        assert_eq!(request(&no_dir, &Host::Local, None, None, &["/home/me"]).0.cwd.as_deref(), Some("/home/me"));
        assert_eq!(request(&no_dir, &Host::Local, None, None, &[]).0.cwd.as_deref(), Some("/home/me"));

        let shell = Profile { command: None, ..profile.clone() };
        let (_, doing) = request(&shell, &remote_host, None, None, &[]);
        assert_eq!(doing, "open a shell on A8");
        let empty = Profile { command: Some(String::new()), ..profile.clone() };
        let (empty, doing) = request(&empty, &remote_host, None, None, &[]);
        assert_eq!((empty.command, doing.as_str()), (None, "open a shell on A8"));

        let (command, _) = request(&profile, &remote_host, Some(("top".into(), vec!["-b".into()])), None, &[]);
        assert_eq!((command.command.as_deref(), command.args.as_slice()), (Some("top"), ["-b".to_string()].as_slice()));
        assert_eq!(command.policy, Policy::Kill);
    }

    /// A request for this machine names the directory it is to start in
    /// without looking at it. What the thread that starts the session then
    /// finds decides what is sent: a directory that isn't there is
    /// replaced by the home directory (OpenSpec change
    /// `remotes-default-directory` 2.2), and nothing else of the request
    /// changes.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_local_requests_directory_is_named_unchecked_and_is_home_when_it_is_not_there() {
        use std::path::{Path, PathBuf};

        let profile =
            Profile { name: "sh".into(), command: Some("sh".into()), cwd: Some("/srv/logs".into()), ..Default::default() };
        let home = Some(PathBuf::from("/home/me"));
        let request = |cwd: Option<&str>| {
            spawn_request(&profile, &Host::Local, None, cwd.map(Requested::path), &Config::default(), home.clone())
        };
        // The asked directory, else the profile's: neither is looked at.
        let (asked, _) = request(Some("/gone/away"));
        assert_eq!(asked.cwd.as_deref(), Some("/gone/away"));
        let (pinned, _) = request(None);
        assert_eq!(pinned.cwd.as_deref(), Some("/srv/logs"));

        // A removed profile `cwd` gives home; a present one is kept.
        let (there, _) = request(Some("/gone/away"));
        let there = with_checked_dir(there, true, home.as_deref());
        assert_eq!(there.cwd.as_deref(), Some("/gone/away"));
        let (gone, _) = request(None);
        let gone = with_checked_dir(gone, false, home.as_deref());
        assert_eq!(gone.cwd.as_deref().map(Path::new), Some(Path::new("/home/me")), "the profile's directory is gone, so home");
        assert_eq!((gone.command.as_deref(), &gone.profile), (Some("sh"), &Some("sh".to_string())));
        // A requested directory that isn't there is home too.
        let (asked, _) = request(Some("/gone/away"));
        let asked = with_checked_dir(asked, false, home.as_deref());
        assert_eq!(asked.cwd.as_deref().map(Path::new), Some(Path::new("/home/me")));
        // With no home there is nothing to fall back to: none, as before.
        let none = Profile { cwd: None, ..profile.clone() };
        let (bare, _) = spawn_request(&none, &Host::Local, None, None, &Config::default(), None);
        assert_eq!(bare.cwd.as_deref(), None, "no home and nothing named: no directory, never a placeholder");
        assert_eq!(with_checked_dir(bare, false, None).cwd, None);
        let (bare, _) = spawn_request(&profile, &Host::Local, None, None, &Config::default(), None);
        assert_eq!(with_checked_dir(bare, false, None).cwd, None);
    }

    /// `remotes-default-directory` decision 5: a new tab that follows the
    /// active zone reaches the request as [`Requested::Active`], which the
    /// order treats as a pin-stopped default: it wins over the remote's
    /// `cwd` and home, and a profile that sets a `cwd` (a blank one is none)
    /// keeps its own.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_new_tab_follows_the_active_zone_unless_its_profile_pins_a_directory() {
        use std::path::PathBuf;

        let config = Config::parse(
            "[remotes.A8]\ntype = \"ssh\"\nhost = \"a8\"\ncwd = \"/srv/app\"\n\
             [[profiles]]\nname = \"A8 shell\"\nremote = \"A8\"\n\
             [[profiles]]\nname = \"A8 logs\"\nremote = \"A8\"\ncwd = \"/var/log\"\n\
             [[profiles]]\nname = \"A8 blank\"\nremote = \"A8\"\ncwd = \"\"\n\
             [[profiles]]\nname = \"here\"\n\
             [[profiles]]\nname = \"here logs\"\ncwd = \"/var/log\"\n",
        )
        .unwrap()
        .config;
        let [shell, logs, blank, here, here_logs] = [0, 1, 2, 3, 4].map(|ix| config.profiles[ix].clone());
        let home = Some(PathBuf::from("/home/me"));
        let sent = |profile: &Profile| {
            let host = Host::of(&config, profile).unwrap();
            let active = Some(Requested::active("/srv/web"));
            spawn_request(profile, &host, None, active, &config, home.clone()).0.cwd
        };
        let some = |dir: &str| Some(dir.to_string());
        assert_eq!(sent(&shell), some("/srv/web"), "over the remote's default");
        assert_eq!(sent(&blank), some("/srv/web"), "a blank `cwd` doesn't pin");
        assert_eq!(sent(&logs), some("/var/log"), "a pin stops following");
        assert_eq!(sent(&here), some("/srv/web"), "over home");
        assert_eq!(sent(&here_logs), some("/var/log"));
    }

    /// `remotes-default-directory` 2.1 and 2.3: a remote terminal always
    /// names a directory, in the order the change gives: the asked one (a
    /// split's, a restore's), the profile's `cwd`, the remote's `cwd`, `~`.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_remote_request_always_names_a_directory_in_the_order_the_change_gives() {
        let config = Config::parse(
            "[remotes.A8]\ntype = \"ssh\"\nhost = \"a8\"\ncwd = \"/srv/app\"\n\
             [remotes.plain]\ntype = \"ssh\"\nhost = \"plain\"\n\
             [[profiles]]\nname = \"A8 shell\"\nremote = \"A8\"\n\
             [[profiles]]\nname = \"A8 logs\"\nremote = \"A8\"\ncwd = \"/var/log\"\n\
             [[profiles]]\nname = \"plain shell\"\nremote = \"plain\"\n",
        )
        .unwrap()
        .config;
        let [shell, logs, plain] = [0, 1, 2].map(|ix| config.profiles[ix].clone());
        let host = |profile: &Profile| Host::of(&config, profile).unwrap();
        let sent = |profile: &Profile, cwd: Option<&str>| {
            let (request, _) = spawn_request(profile, &host(profile), None, cwd.map(Requested::path), &config, None);
            request.cwd
        };
        let some = |dir: &str| Some(dir.to_string());
        // The remote's default, the profile's over it, and what was asked over both.
        assert_eq!(sent(&shell, None), some("/srv/app"));
        assert_eq!(sent(&logs, None), some("/var/log"));
        assert_eq!(sent(&shell, Some("/srv/web")), some("/srv/web"));
        assert_eq!(sent(&logs, Some("/srv/web")), some("/srv/web"));
        // Nothing at all: `~`, never no directory (which leaves `/`).
        assert_eq!(sent(&plain, None), some("~"));
        // An empty request is none (a restored zone with no record).
        assert_eq!(sent(&plain, Some("")), some("~"));
        assert_eq!(sent(&shell, Some("")), some("/srv/app"));
    }

    /// `profiles-ask-directory` 2.5: a directory chosen in the palette goes
    /// required, on this machine and on a remote, over the profile's `cwd`;
    /// this machine leaves a chosen one that isn't there for the core to
    /// refuse rather than swap it for home. The home row's directory and
    /// anything not chosen go as before, unrequired.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_chosen_directory_is_required_and_never_swapped_for_home() {
        use std::path::{Path, PathBuf};

        let config = Config::parse(
            "[remotes.A8]\ntype = \"ssh\"\nhost = \"a8\"\ncwd = \"/srv/app\"\n\
             [[profiles]]\nname = \"A8 project\"\nremote = \"A8\"\ncwd = \"/srv/old\"\n\
             [[profiles]]\nname = \"Project\"\ncwd = \"/srv/logs\"\n",
        )
        .unwrap()
        .config;
        let [remote, local] = [0, 1].map(|ix| config.profiles[ix].clone());
        let home = Some(PathBuf::from("/home/me"));
        let sent = |profile: &Profile, cwd: Requested| {
            let host = Host::of(&config, profile).unwrap();
            spawn_request(profile, &host, None, Some(cwd), &config, home.clone()).0
        };
        let remote_chosen = sent(&remote, Requested::chosen("/srv/web"));
        assert_eq!((remote_chosen.cwd.as_deref(), remote_chosen.cwd_required), (Some("/srv/web"), true));
        let remote_home = sent(&remote, Requested::path("~"));
        assert_eq!((remote_home.cwd.as_deref(), remote_home.cwd_required), (Some("~"), false));
        let remote_asked = sent(&remote, Requested::path("/srv/web"));
        assert!(!remote_asked.cwd_required, "a split's or a restore's directory isn't required");

        let chosen = sent(&local, Requested::chosen("/srv/gone"));
        assert_eq!((chosen.cwd.as_deref(), chosen.cwd_required), (Some("/srv/gone"), true));
        let checked = with_checked_dir(chosen, false, home.as_deref());
        assert_eq!(checked.cwd.as_deref(), Some("/srv/gone"), "left for the core to refuse");
        let local_home = sent(&local, Requested::path("/home/me"));
        assert!(!local_home.cwd_required);
        let asked = with_checked_dir(sent(&local, Requested::path("/srv/gone")), false, home.as_deref());
        assert_eq!(asked.cwd.as_deref().map(Path::new), Some(Path::new("/home/me")), "not chosen: home");
    }

    /// A local session's request is built with only what Brindle sets (its
    /// terminal defaults and the profile's `env`), reading no environment
    /// on the UI thread; the thread that starts the session lays it over
    /// the base environment it reads there (`windows-env-from-registry`,
    /// decision 2). A program in a tab finds its terminal server through
    /// that base, as `brindle-remote list` does (e2e `local-server-manage`,
    /// now `remote-agent/tests/manage.rs`'s
    /// `the_helper_run_in_a_session_lists_that_session_attached`).
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_local_request_holds_only_what_brindle_sets_until_its_thread_reads_the_base() {
        let profile = Profile { env: [("FROM_THE_PROFILE".into(), "1".into())].into(), ..Profile::default_shell() };
        let (request, _) = spawn_request(&profile, &Host::Local, None, None, &Config::default(), None);
        assert_eq!(request.env.get("FROM_THE_PROFILE").map(String::as_str), Some("1"));
        assert_eq!(request.env.get("TERM_PROGRAM").map(String::as_str), Some("Brindle"));
        assert!(!request.env.keys().any(|name| name.eq_ignore_ascii_case("PATH")), "{:?}", request.env);

        // On its thread, over the real base: this machine's `PATH`, by any
        // case (Windows names it `Path`), and the profile's entry.
        let sent = on_session_thread(request, &start_base::BaseSource::real(), &Host::Local, |text| panic!("noted: {text}"));
        let path = |mut vars: Box<dyn Iterator<Item = (String, String)> + '_>| {
            vars.find(|(name, _)| name.eq_ignore_ascii_case("PATH")).map(|(_, value)| value)
        };
        assert!(path(Box::new(sent.env.clone().into_iter())).is_some_and(|path| !path.is_empty()), "the request's PATH");
        assert_eq!(sent.env.get("FROM_THE_PROFILE").map(String::as_str), Some("1"));
    }

    /// Decisions 2 and 4: the base comes from the source on the thread, the
    /// request's entries go over it, and a base that couldn't be read is
    /// Brindle's own environment, with the reason told for the tab.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_start_on_its_thread_lays_its_entries_over_the_base_and_tells_why_one_fell_back() {
        use crate::session_env::{BaseEnvError, LocalBase};
        use start_base::BaseSource;
        let os = |pairs: &[(&str, &str)]| -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
            pairs.iter().map(|(k, v)| (k.into(), v.into())).collect()
        };
        let profile = Profile { env: [("MODE".into(), "profile".into())].into(), ..Profile::default_shell() };
        let request = || spawn_request(&profile, &Host::Local, None, None, &Config::default(), None).0;

        let read = BaseSource::standing_in(|| LocalBase::of(vec![("FROM_BASE".into(), "1".into()), ("MODE".into(), "base".into())]));
        let mut told = Vec::new();
        let sent = on_session_thread(request(), &read, &Host::Local, |text| told.push(text.to_owned()));
        assert_eq!(sent.env.get("FROM_BASE").map(String::as_str), Some("1"));
        assert_eq!(sent.env.get("MODE").map(String::as_str), Some("profile"), "the profile over the base");
        assert_eq!(sent.env.get("TERM").map(String::as_str), Some("xterm-256color"));
        assert!(told.is_empty(), "{told:?}");

        let failing = BaseSource::standing_in(move || LocalBase {
            vars: os(&[("OWN", "launch")]),
            failed: Some(BaseEnvError::Token(std::io::Error::other("access is denied"))),
        });
        let sent = on_session_thread(request(), &failing, &Host::Local, |text| told.push(text.to_owned()));
        assert_eq!(sent.env.get("OWN").map(String::as_str), Some("launch"), "Brindle's own environment");
        assert_eq!(sent.env.get("MODE").map(String::as_str), Some("profile"));
        assert_eq!(
            told,
            ["couldn't read your current environment variables, so this program got Brindle's own: \
              opening the process token failed: access is denied"]
        );

        // Nothing is read for another machine's start.
        let never = BaseSource::standing_in(|| panic!("a remote start reads no local base"));
        let remote = Host::named(
            "A8",
            crate::config::RemoteTarget::Ssh { host: "A8".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() },
        );
        let sent = on_session_thread(request(), &never, &remote, |text| panic!("noted: {text}"));
        assert_eq!(sent.env.get("MODE").map(String::as_str), Some("profile"));
    }

    /// What reaches the event task through a listener: its waiting merged
    /// events once each, the latest title in the gate's slot.
    #[test]
    fn a_listener_queues_wakeups_and_titles_once_until_they_are_taken() {
        let (listener, mut rx) = Listener::channel();
        listener.send_event(AlacEvent::Wakeup);
        listener.send_event(AlacEvent::Title("one".into()));
        listener.send_event(AlacEvent::Bell);
        listener.send_event(AlacEvent::Wakeup);
        listener.send_event(AlacEvent::Title("two".into()));
        listener.send(ChannelEvent::Replay(true));
        let queued: Vec<ChannelEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(matches!(
            queued[..],
            [
                ChannelEvent::Merged(Merge::Wakeup),
                ChannelEvent::Merged(Merge::Title),
                ChannelEvent::Alac(AlacEvent::Bell),
                ChannelEvent::Replay(true)
            ]
        ));
        let mut gate = listener.gate.lock();
        assert_eq!(gate.took(queued.iter().map(events::kind_of)), None);
        assert_eq!(gate.take_title(), Some(Some("two".to_string())));
    }

    #[test]
    fn palette_colors_come_from_the_theme() {
        let t = Theme::default();
        assert_eq!(palette_color(&t, NamedColor::Foreground as usize), t.foreground);
        assert_eq!(palette_color(&t, NamedColor::Background as usize), t.background);
        assert_eq!(
            palette_color(&t, NamedColor::DimForeground as usize),
            t.foreground.mix(t.background, DIM_FACTOR)
        );
        assert_eq!(palette_color(&t, 1), t.ansi[1]);
        assert_eq!(palette_color(&t, NamedColor::Cursor as usize), t.cursor);
    }

    /// A cell's colour: an RGB one as it is; a named or indexed one from
    /// the palette entries the program set, else from the theme.
    #[test]
    fn cell_colors_take_the_programs_palette_then_the_theme() {
        let theme = crate::theme::builtin_theme("tokyo-night").unwrap();
        let resolve = |color: ansi::Color, colors: &term::color::Colors| resolve_color(color, colors, &theme);
        let mut colors = term::color::Colors::default();
        let spec = Rgb { r: 1, g: 2, b: 3 };
        assert_eq!(resolve(ansi::Color::Spec(spec), &colors), spec);
        assert_eq!(resolve(ansi::Color::Named(NamedColor::Red), &colors), Rgb::from(theme.ansi[1]));
        assert_eq!(resolve(ansi::Color::Named(NamedColor::Background), &colors), Rgb::from(theme.background));
        assert_eq!(resolve(ansi::Color::Named(NamedColor::Cursor), &colors), Rgb::from(theme.cursor));
        assert_eq!(resolve(ansi::Color::Indexed(4), &colors), Rgb::from(theme.ansi[4]));
        assert_eq!(resolve(ansi::Color::Indexed(196), &colors), Rgb::from(theme.indexed(196)));

        // What the program set (OSC 4, 11) wins over the theme.
        let (red, background) = (Rgb { r: 9, g: 8, b: 7 }, Rgb { r: 6, g: 5, b: 4 });
        colors[NamedColor::Red] = Some(red);
        colors[NamedColor::Background] = Some(background);
        colors[196] = Some(red);
        assert_eq!(resolve(ansi::Color::Named(NamedColor::Red), &colors), red);
        assert_eq!(resolve(ansi::Color::Indexed(1), &colors), red, "index 1 is red");
        assert_eq!(resolve(ansi::Color::Named(NamedColor::Background), &colors), background);
        assert_eq!(resolve(ansi::Color::Indexed(196), &colors), red);
        // The entries it didn't set stay the theme's, and RGB stays RGB.
        assert_eq!(resolve(ansi::Color::Indexed(4), &colors), Rgb::from(theme.ansi[4]));
        assert_eq!(resolve(ansi::Color::Named(NamedColor::Cursor), &colors), Rgb::from(theme.cursor));
        assert_eq!(resolve(ansi::Color::Spec(spec), &colors), spec);
    }

    /// The emulator's settings come from the config: OSC 52 reads only
    /// when `osc52_paste` allows them, the scrollback, and the cursor's
    /// shape and blink.
    #[test]
    fn the_emulator_takes_osc52_scrollback_and_the_cursor_from_the_config() {
        let defaults = term_config(&Config::default());
        assert_eq!(defaults.osc52, term::Osc52::OnlyCopy);
        assert_eq!(defaults.scrolling_history, 10_000);
        assert_eq!(defaults.default_cursor_style.shape, ansi::CursorShape::Block);
        assert!(defaults.default_cursor_style.blinking);

        let mut config = Config::default();
        config.osc52_paste = true;
        config.scrollback_lines = 0;
        config.cursor = crate::config::CursorConfig { shape: CursorShapeConfig::Beam, blink: false };
        let set = term_config(&config);
        assert_eq!(set.osc52, term::Osc52::CopyPaste);
        assert_eq!(set.scrolling_history, 0);
        assert_eq!(set.default_cursor_style.shape, ansi::CursorShape::Beam);
        assert!(!set.default_cursor_style.blinking);

        config.cursor.shape = CursorShapeConfig::Underline;
        assert_eq!(term_config(&config).default_cursor_style.shape, ansi::CursorShape::Underline);
    }

    /// A terminal's parser reads directory reports in its host's path
    /// style: this machine's for a local session, POSIX for a remote
    /// endpoint's. So OSC 7's `/C:/src` is `C:\src`, and OSC 9;9's `C:\src`
    /// a directory at all, only for a Windows session here.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_terminals_parser_reads_directories_in_its_hosts_path_style() {
        use crate::config::RemoteTarget;
        use shell_integration::PathStyle;

        let reported = |host: &Host, report: &[u8]| {
            let mut parser = parser_for(host);
            let size = GridSize { cols: 20, rows: 2, ..Default::default() };
            let mut term = Term::new(term::Config::default(), &size, alacritty_terminal::event::VoidListener);
            let marks = Mutex::new(Marks::default());
            parser.advance(&mut term, &marks, report);
            marks.lock().reported_dir().map(|dir| dir.to_string_lossy().into_owned())
        };
        let osc7: &[u8] = b"\x1b]7;file://host/C:/src\x1b\\";
        let osc9: &[u8] = b"\x1b]9;9;C:\\src\x1b\\";

        let remote = Host::named(
            "A8",
            RemoteTarget::Ssh { host: "A8".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() },
        );
        assert_eq!(reported(&remote, osc7).as_deref(), Some("/C:/src"));
        assert_eq!(reported(&remote, osc9), None);

        let (osc7_here, osc9_here) = match process::LOCAL_PATH_STYLE {
            PathStyle::Posix => (Some("/C:/src"), None),
            PathStyle::Windows => (Some(r"C:\src"), Some(r"C:\src")),
        };
        assert_eq!(reported(&Host::Local, osc7).as_deref(), osc7_here);
        assert_eq!(reported(&Host::Local, osc9).as_deref(), osc9_here);
    }

    #[test]
    fn only_output_advances_the_marker() {
        let (listener, _rx) = Listener::channel();
        let marker = listener.output.clone();
        let before = Instant::now();
        listener.send_event(AlacEvent::Bell);
        listener.send_event(AlacEvent::Title("t".into()));
        assert_eq!(marker.generation(), 0);
        listener.send_event(AlacEvent::Wakeup);
        listener.send_event(AlacEvent::Wakeup);
        assert_eq!(marker.generation(), 2);
        assert!(marker.at() >= before && marker.at() <= Instant::now());
    }

    #[test]
    fn profile_terminals_outlive_brindle_and_commands_end_with_it() {
        assert_eq!(Closing::new(false), Closing::Keeps);
        // `-e` commands are never restored.
        assert_eq!(Closing::new(true), Closing::Ends);
        #[cfg(any(target_os = "linux", windows))]
        {
            use brindle_remote_protocol::client::Policy;
            assert_eq!(Closing::Keeps.policy(), Policy::Detach);
            assert_eq!(Closing::Ends.policy(), Policy::Kill);
        }
    }

    /// Any event ends a running terminal: an exit or a loss as ended, a
    /// failure as failed. An ended terminal stays ended, unless its session
    /// then failed, and a failure is final.
    #[test]
    fn a_terminals_life_moves_on_by_what_ended_it() {
        use LifeEvent::{Exited, Failed, Lost};
        let table = [
            (Life::Running, Exited, Life::Ended),
            (Life::Running, Lost, Life::Ended),
            (Life::Running, Failed, Life::Failed),
            (Life::Ended, Exited, Life::Ended),
            (Life::Ended, Lost, Life::Ended),
            (Life::Ended, Failed, Life::Failed),
            (Life::Failed, Exited, Life::Failed),
            (Life::Failed, Lost, Life::Failed),
            (Life::Failed, Failed, Life::Failed),
        ];
        for (life, event, after) in table {
            assert_eq!(life.after(event), after, "{life:?} after {event:?}");
        }
    }

    /// Only an attach that failed counts as showing nothing but its
    /// message, whatever else ended.
    #[test]
    fn only_a_failed_attach_shows_only_its_message() {
        let table = [
            (Origin::Spawned, Life::Running, false),
            (Origin::Spawned, Life::Ended, false),
            (Origin::Spawned, Life::Failed, false),
            (Origin::Attached, Life::Running, false),
            (Origin::Attached, Life::Ended, false),
            (Origin::Attached, Life::Failed, true),
            (Origin::Message, Life::Running, false),
            (Origin::Message, Life::Failed, false),
        ];
        for (origin, life, only) in table {
            assert_eq!(origin.shows_only_message(life), only, "{origin:?} {life:?}");
        }
    }

    #[test]
    fn a_replay_raises_no_attention_but_keeps_its_state() {
        use crate::notify::osc::Source;
        let notice = Notice { source: Source::Osc9, title: "t".into(), body: "b".into() };
        assert_eq!(quiet(TerminalEvent::Bell), None);
        assert_eq!(quiet(TerminalEvent::Notify(notice.clone())), None);
        assert_eq!(quiet(TerminalEvent::Status(Some(notice))), Some(TerminalEvent::Status(None)));
        assert_eq!(quiet(TerminalEvent::Status(None)), Some(TerminalEvent::Status(None)));
        assert_eq!(quiet(TerminalEvent::TitleChanged), Some(TerminalEvent::TitleChanged));
        assert_eq!(quiet(TerminalEvent::Exited), Some(TerminalEvent::Exited));
    }

    /// The environment a local start sends for `profile` over the base
    /// `vars`, as its thread builds it ([`with_local_env`]).
    #[cfg(any(target_os = "linux", windows))]
    fn server_env(
        vars: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
        profile: &Profile,
    ) -> std::collections::BTreeMap<String, String> {
        let (request, _) = spawn_request(profile, &Host::Local, None, None, &Config::default(), None);
        with_local_env(request, vars).env
    }

    /// A local program gets the base environment with the profile's over it.
    #[cfg(unix)]
    #[test]
    fn server_sessions_get_the_base_environment_with_the_profiles_over_it() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt as _;
        let profile = Profile {
            env: [("FOO".into(), "profile".into()), ("EXTRA".into(), "1".into())].into(),
            ..Profile::default_shell()
        };
        let own = [
            ("PATH", "/usr/bin"),
            ("FOO", "brindle"),
            ("TERM", "dumb"),
            ("XDG_ACTIVATION_TOKEN", "for-brindle"),
            ("DESKTOP_STARTUP_ID", "for-brindle"),
        ]
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let not_utf8 = (OsString::from("RAW"), OsString::from_vec(vec![0xff, 0xfe]));
        let env = server_env(own.into_iter().chain([not_utf8]), &profile);
        assert_eq!(env.get("PATH").map(String::as_str), Some("/usr/bin"));
        // The profile wins over Brindle's own, and Brindle's defaults apply.
        assert_eq!(env.get("FOO").map(String::as_str), Some("profile"));
        assert_eq!(env.get("EXTRA").map(String::as_str), Some("1"));
        assert_eq!(env.get("TERM").map(String::as_str), Some("xterm-256color"));
        assert_eq!(env.get("TERM_PROGRAM").map(String::as_str), Some("Brindle"));
        assert!(!env.contains_key("XDG_ACTIVATION_TOKEN") && !env.contains_key("DESKTOP_STARTUP_ID"));
        assert!(!env.contains_key("RAW"));
        // Without profile entries, Brindle's own value is what the program sees.
        let env = server_env([(OsString::from("FOO"), OsString::from("2"))], &Profile::default_shell());
        assert_eq!(env.get("FOO").map(String::as_str), Some("2"));
    }

    /// The Windows twin of the test above: the base's variables reach the
    /// session, a `BRINDLE_CONPTY=inbox` kept from Brindle's own among them
    /// (so every tab asks the holder for the inbox host, e2e
    /// `windows-conpty-fallback`), and a profile's variable replaces the
    /// base's of the same name in any case.
    #[cfg(windows)]
    #[test]
    fn windows_server_sessions_get_the_base_environment_with_the_profiles_over_it() {
        use std::ffi::OsString;
        let profile = Profile {
            env: [("foo".into(), "profile".into()), ("EXTRA".into(), "1".into())].into(),
            ..Profile::default_shell()
        };
        let own = [("Path", r"C:\Windows"), ("FOO", "brindle"), ("BRINDLE_CONPTY", "inbox")]
            .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let env = server_env(own, &profile);
        assert_eq!(env.get("BRINDLE_CONPTY").map(String::as_str), Some("inbox"));
        assert_eq!(env.get("Path").map(String::as_str), Some(r"C:\Windows"));
        assert_eq!(env.get("foo").map(String::as_str), Some("profile"));
        assert!(!env.contains_key("FOO"), "Brindle's FOO beside the profile's foo: {env:?}");
        assert_eq!(env.get("EXTRA").map(String::as_str), Some("1"));
        assert_eq!(env.get("TERM_PROGRAM").map(String::as_str), Some("Brindle"));
    }

    #[test]
    fn copied_text_joins_lines_with_the_platforms_line_end() {
        assert_eq!(copied_text("one\ntwo", LineEnd::CrLf), "one\r\ntwo");
        assert_eq!(copied_text("one\ntwo", LineEnd::Lf), "one\ntwo");
        assert_eq!(copied_text("one", LineEnd::CrLf), "one");
        assert_eq!(copied_text("a\n\nb\n", LineEnd::CrLf), "a\r\n\r\nb\r\n");
        // A line end that is already CRLF is not doubled, under either.
        assert_eq!(copied_text("one\r\ntwo", LineEnd::CrLf), "one\r\ntwo");
        assert_eq!(copied_text("one\r\ntwo", LineEnd::Lf), "one\r\ntwo");
        assert_eq!(copied_text("é\nü", LineEnd::CrLf), "é\r\nü");
    }

    /// A terminal and its marks after `bytes`, as the parser feeds them.
    fn marked(bytes: &[u8]) -> (Term<alacritty_terminal::event::VoidListener>, Marks) {
        let size = GridSize { cols: 20, rows: 5, ..Default::default() };
        let mut term = Term::new(term::Config::default(), &size, alacritty_terminal::event::VoidListener);
        let marks = Mutex::new(Marks::default());
        Parser::new(process::LOCAL_PATH_STYLE).advance(&mut term, &marks, bytes);
        (term, marks.into_inner())
    }

    /// The output commands act on a shell's marks, so until a prompt mark has
    /// arrived a program's stray output marks select and copy nothing.
    #[test]
    fn the_last_output_is_inert_until_a_prompt_mark() {
        // Marks a program sent on its own, with no prompt mark among them.
        let (term, marks) = marked(b"\x1b]133;B\x07ls\r\n\x1b]133;C\x07one\r\ntwo\r\n\x1b]133;D;0\x07");
        assert!(!marks.prompt_seen());
        assert!(marks.last_output(&term).is_some(), "the marks themselves record it");
        assert_eq!(last_output_span(&term, &marks), None);
        assert_eq!(last_output_string(&term, &marks), None);

        // A shell with integration: the prompt mark first.
        let (term, marks) =
            marked(b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07one\r\ntwo\r\n\x1b]133;D;0\x07\x1b]133;A\x07$ ");
        assert!(marks.prompt_seen());
        assert!(last_output_span(&term, &marks).is_some());
        assert_eq!(last_output_string(&term, &marks).as_deref(), Some("one\ntwo"));
    }

    /// Send Last Command Output to Agent says why it has nothing to send
    /// (`agents-prompt-context` design, As built flag 25): a shell with no
    /// prompt marks, a command whose output left the scrollback in one
    /// burst (as `1..20000` did under 10,000 lines of scrollback, which
    /// cleared the marks), and one that printed nothing.
    #[test]
    fn the_output_to_send_says_why_there_is_none() {
        let fed = |history: usize, bytes: &[u8]| {
            let size = GridSize { cols: 20, rows: 5, ..Default::default() };
            let config = term::Config { scrolling_history: history, ..Default::default() };
            let mut term = Term::new(config, &size, alacritty_terminal::event::VoidListener);
            let marks = Mutex::new(Marks::default());
            Parser::new(process::LOCAL_PATH_STYLE).advance(&mut term, &marks, bytes);
            output_to_send(&term, &marks.into_inner())
        };
        let run = |output: &[u8]| {
            let mut bytes = b"\x1b]133;A\x07$ \x1b]133;B\x07cmd\r\n\x1b]133;C\x07".to_vec();
            bytes.extend_from_slice(output);
            bytes.extend_from_slice(b"\x1b]133;D;0\x07\x1b]133;A\x07$ ");
            bytes
        };
        assert_eq!(fed(100, &run(b"one\r\ntwo\r\n")), Ok("one\ntwo".to_string()));
        // No prompt mark: a program's own marks aren't a shell's.
        assert_eq!(
            fed(100, b"\x1b]133;B\x07ls\r\n\x1b]133;C\x07one\r\n\x1b]133;D;0\x07"),
            Err(NoOutput::NoPromptMarks)
        );
        assert_eq!(fed(100, b"$ ls\r\none\r\n"), Err(NoOutput::NoPromptMarks));
        // More lines than the scrollback holds, in one burst.
        let flood: Vec<u8> = (1..=300).flat_map(|n| format!("{n}\r\n").into_bytes()).collect();
        assert_eq!(fed(100, &run(&flood)), Err(NoOutput::NotInScrollback));
        // The same with room for it is sent, its start kept.
        assert!(fed(1000, &run(&flood)).is_ok_and(|text| text.starts_with("1\n2\n") && text.ends_with("\n300")));
        // A command that printed nothing.
        assert_eq!(fed(100, &run(b"")), Err(NoOutput::NotInScrollback));
        // The notice line's words name each reason.
        assert!(NoOutput::NoPromptMarks.notice().contains("prompt marks"));
        assert!(NoOutput::NotInScrollback.notice().contains("scrollback"));
    }

    #[test]
    fn paste_normalizes_newlines() {
        assert_eq!(paste_bytes("a\nb\r\nc", false), b"a\rb\rc");
    }

    #[test]
    fn bracketed_paste_wraps_and_sanitizes() {
        assert_eq!(paste_bytes("x\x1b[201~y", true), b"\x1b[200~x[201~y\x1b[201~");
    }

    fn term_with(cols: usize, rows: usize, bytes: &[u8]) -> Term<alacritty_terminal::event::VoidListener> {
        let size = GridSize { cols: cols as u16, rows: rows as u16, ..Default::default() };
        let mut term = Term::new(term::Config::default(), &size, alacritty_terminal::event::VoidListener);
        let mut processor: Processor<StdSyncHandler> = Processor::new();
        processor.advance(&mut term, bytes);
        term
    }

    fn at(line: i32, col: usize) -> GridPoint {
        GridPoint::new(Line(line), Column(col))
    }

    #[test]
    fn detected_link_on_one_row() {
        let term = term_with(40, 3, b"see https://example.com/a. ok");
        let link = link_at(&term, at(0, 10)).unwrap();
        assert_eq!(link.uri, "https://example.com/a");
        assert_eq!(link.spans, vec![(Line(0), Column(4), Column(24))]);
        assert!(link.contains(at(0, 4)) && !link.contains(at(0, 25)));
        assert_eq!(link_at(&term, at(0, 1)), None);
        assert_eq!(link_at(&term, at(0, 25)), None);
    }

    #[test]
    fn wrapped_link_is_joined() {
        // A 28-character URL from column 3 of a 20-column terminal wraps onto row 1.
        let term = term_with(20, 4, b"xx https://example.com/abcdefgh end");
        for point in [at(0, 5), at(1, 3)] {
            let link = link_at(&term, point).unwrap();
            assert_eq!(link.uri, "https://example.com/abcdefgh");
            assert_eq!(link.spans, vec![(Line(0), Column(3), Column(19)), (Line(1), Column(0), Column(10))]);
        }
    }

    #[test]
    fn hard_line_breaks_are_not_joined() {
        let term = term_with(40, 3, b"https://example.com/a\r\nbc");
        assert_eq!(link_at(&term, at(0, 3)).unwrap().uri, "https://example.com/a");
        assert_eq!(link_at(&term, at(1, 0)), None);
    }

    #[test]
    fn wide_characters_keep_columns_right() {
        let term = term_with(40, 2, "漢字 https://example.com/漢 x".as_bytes());
        let link = link_at(&term, at(0, 8)).unwrap();
        assert_eq!(link.uri, "https://example.com/漢");
        // 漢字 and a space take columns 0..=4; the URL's last char is wide.
        assert_eq!(link.spans, vec![(Line(0), Column(5), Column(26))]);
        // The spacer half of the wide char belongs to the link too.
        assert_eq!(link_at(&term, at(0, 26)).unwrap().uri, "https://example.com/漢");
    }

    #[test]
    fn osc8_link_wins_and_covers_its_cells() {
        let term = term_with(
            40,
            3,
            b"\x1b]8;id=a;https://a.example\x1b\\https://b.example\x1b]8;;\x1b\\ x\r\n\x1b]8;id=a;https://a.example\x1b\\more\x1b]8;;\x1b\\",
        );
        let link = link_at(&term, at(0, 3)).unwrap();
        assert_eq!(link.uri, "https://a.example");
        assert_eq!(link.spans, vec![(Line(0), Column(0), Column(16)), (Line(1), Column(0), Column(3))]);
        assert_eq!(link_at(&term, at(0, 18)), None);
    }

    #[test]
    fn osc8_links_without_ids_are_separate() {
        let term = term_with(
            40,
            2,
            b"\x1b]8;;https://a.example\x1b\\one\x1b]8;;\x1b\\ \x1b]8;;https://a.example\x1b\\two\x1b]8;;\x1b\\",
        );
        let link = link_at(&term, at(0, 1)).unwrap();
        assert_eq!(link.spans, vec![(Line(0), Column(0), Column(2))]);
    }

    #[test]
    fn screen_text_of_processed_output() {
        let size = GridSize { cols: 10, rows: 3, ..Default::default() };
        let mut term = Term::new(term::Config::default(), &size, alacritty_terminal::event::VoidListener);
        let mut processor: Processor<StdSyncHandler> = Processor::new();
        processor.advance(&mut term, b"hello\r\n\x1b[31mred\x1b[0m");
        assert_eq!(screen_text(&term), "hello\nred\n\n");
    }

    /// A terminal's badge, as its kind and label.
    fn badge_of(notable: &Notable) -> Option<(context::BadgeKind, &str)> {
        notable.badge().map(|badge| (badge.kind(), badge.label()))
    }

    fn feed_context(notable: &mut Notable, payload: &[u8]) -> bool {
        notable.apply(context::parse(payload).expect("an OSC 3008 payload"))
    }

    /// A terminal fed a context, then found elevated: the elevation's badge
    /// shows, and goes back to the context's when the elevated program
    /// leaves the foreground.
    #[test]
    fn a_detected_elevation_badges_a_terminal_over_its_context() {
        use context::BadgeKind::{Elsewhere, Privileged};
        let mut notable = Notable::default();
        assert!(feed_context(&mut notable, b"start=c1;type=container;container=web"));
        assert_eq!(badge_of(&notable), Some((Elsewhere, "web")));
        assert!(notable.set_elevation(Elevation::Elevated));
        assert_eq!(badge_of(&notable), Some((Privileged, "Administrator")));
        assert!(!notable.set_elevation(Elevation::Elevated), "the same reading changes nothing");
        assert!(notable.set_elevation(Elevation::Standard));
        assert_eq!(badge_of(&notable), Some((Elsewhere, "web")));
        assert!(!notable.set_elevation(Elevation::Unknown), "unread, the context still decides");
    }

    /// The reverse: found elevated, then fed contexts, which neither hide
    /// nor relabel the warning; once it isn't elevated the context shows.
    #[test]
    fn a_context_fed_to_an_elevated_terminal_leaves_its_badge() {
        use context::BadgeKind::{Elsewhere, Privileged};
        let mut notable = Notable::default();
        assert_eq!(badge_of(&notable), None);
        assert!(notable.set_elevation(Elevation::Elevated));
        assert_eq!(badge_of(&notable), Some((Privileged, "Administrator")));
        assert!(feed_context(&mut notable, b"start=c1;type=container;container=web"), "the stack changed");
        assert_eq!(badge_of(&notable), Some((Privileged, "Administrator")));
        assert!(feed_context(&mut notable, b"start=e1;type=elevate;targetuser=guest"));
        assert_eq!(badge_of(&notable), Some((Privileged, "Administrator")));
        assert!(notable.set_elevation(Elevation::Standard));
        assert_eq!(badge_of(&notable), Some((Privileged, "guest")));
        assert!(feed_context(&mut notable, b"end=e1"));
        assert_eq!(badge_of(&notable), Some((Elsewhere, "web")));
    }

    /// A replay's start drops the contexts but keeps the elevation, since
    /// the same program runs; the program's end drops both.
    #[test]
    fn a_replay_keeps_the_elevation_and_a_hangup_drops_it() {
        use context::BadgeKind::Privileged;
        let mut notable = Notable::default();
        feed_context(&mut notable, b"start=c1;type=container;container=web");
        notable.set_elevation(Elevation::Elevated);
        assert!(notable.clear_contexts(), "there was a context");
        assert!(notable.contexts().is_empty());
        assert_eq!(badge_of(&notable), Some((Privileged, "Administrator")));
        assert!(!notable.clear_contexts(), "nothing left to drop");
        feed_context(&mut notable, b"start=c1;type=container;container=web");
        assert!(notable.hang_up());
        assert!(notable.contexts().is_empty());
        assert_eq!(badge_of(&notable), None);
        assert_eq!(notable.elevation, Elevation::Unknown);
        assert!(!notable.hang_up());
        // An elevation alone, hung up: the badge goes, though there was no
        // context.
        notable.set_elevation(Elevation::Elevated);
        assert!(notable.hang_up());
        assert_eq!(badge_of(&notable), None);
    }

    // ---- a fed terminal (OpenSpec change `e2e-move-down`, task 5.1) ----

    /// A [`Terminal::fed`] in a test app, its sink, and the app, whose
    /// executor runs the terminal's event task when the test settles it.
    #[cfg(any(target_os = "linux", windows))]
    fn fed() -> (gpui::TestAppContext, gpui::Entity<Terminal>, Sink) {
        let cx = gpui::TestAppContext::single();
        let (terminal, sink) = cx.update(|cx| Terminal::fed(Theme::default(), &Config::default(), cx));
        (cx, terminal, sink)
    }

    /// Output into a fed terminal through its sink, then the terminal's
    /// event task until it has taken it.
    #[cfg(any(target_os = "linux", windows))]
    fn output(cx: &mut gpui::TestAppContext, sink: &mut Sink, bytes: &[u8]) {
        use crate::server::SessionSink as _;
        sink.output(bytes);
        cx.run_until_parked();
    }

    /// An OSC 133 `A` reaches a fed terminal both ways a session's does: as
    /// a mark, which the parser puts on its line, and as a find, which ends
    /// the program's running status records.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_prompt_mark_fed_through_the_sink_reaches_the_terminal() {
        let (mut cx, terminal, mut sink) = fed();
        output(&mut cx, &mut sink, b"\x1b]7501;state=working:id=a:app=cargo\x1b\\");
        let records = terminal.read_with(&cx, |t, _| t.status().describe());
        assert_eq!(records, "--- status state=working id=\"a\" app=\"cargo\"\n");
        output(&mut cx, &mut sink, b"\x1b]133;A\x07$ ");
        terminal.read_with(&cx, |t, _| {
            assert!(t.has_prompt_marks(), "no prompt mark");
            assert_eq!(t.status().describe(), "", "the prompt didn't end the working record");
            assert!(t.screen_text().starts_with("$\n"), "{}", t.screen_text());
        });
    }

    /// An OSC 9;4 report written in two pieces, as two reads of a
    /// connection bring it, is one report: the sink's scanner keeps its
    /// state between writes.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_progress_report_split_across_two_writes_reaches_the_terminal() {
        let (mut cx, terminal, mut sink) = fed();
        output(&mut cx, &mut sink, b"\x1b]9;4;1;3");
        assert_eq!(terminal.read_with(&cx, |t, _| t.progress()), None, "a report before its end");
        output(&mut cx, &mut sink, b"0\x1b\\");
        let progress = terminal.read_with(&cx, |t, _| t.progress().map(|p| p.describe()));
        assert_eq!(progress.as_deref(), Some("state=normal percent=30"));
        assert!(terminal.read_with(&cx, |t, _| t.screen_text()).trim().is_empty(), "the report printed");
    }

    /// An OSC 11 query reaches the emulator, and its reply, the theme's
    /// background, is what the terminal writes back to its program.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_background_query_fed_through_the_sink_is_answered_in_written() {
        let (mut cx, terminal, mut sink) = fed();
        output(&mut cx, &mut sink, b"\x1b]11;?\x07");
        let (written, background) =
            terminal.read_with(&cx, |t, _| (t.written(), t.default_color(NamedColor::Background as usize)));
        let Rgb { r, g, b } = background;
        let want = format!("\x1b]11;rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}\x07");
        assert_eq!(String::from_utf8_lossy(&written), want);
    }

    /// `agent-text-large`: a command's 1 MiB output, 17,477 lines of 60
    /// bytes, past the default 10,000 lines but inside a 20,000-line
    /// scrollback, is read whole to send to an agent, with its command line.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_1_mib_output_inside_the_scrollback_is_sent_whole() {
        let cx = gpui::TestAppContext::single();
        let mut config = Config::default();
        config.scrollback_lines = 20_000;
        let (terminal, mut sink) = cx.update(|cx| Terminal::fed(Theme::default(), &config, cx));
        let mut cx = cx;
        let lines = 17_477;
        let line = format!("{}\r\n", "0".repeat(59));
        output(&mut cx, &mut sink, b"\x1b]133;A\x07$ \x1b]133;B\x07make\r\n\x1b]133;C\x07");
        output(&mut cx, &mut sink, line.repeat(lines).as_bytes());
        output(&mut cx, &mut sink, b"\x1b]133;D;0\x07\x1b]133;A\x07$ ");
        let (text, command) = terminal.read_with(&cx, |t, _| t.last_output_to_send()).expect("the output to send");
        assert_eq!(command.as_deref(), Some("make"));
        assert_eq!(text.len(), lines * 60 - 1, "the output's length (its last newline trimmed)");
        assert!(text.len() > 1 << 20, "not past 1 MiB");
        assert!(text.split('\n').all(|got| got == &line[..59]), "a line isn't 59 zeros");
    }
}
