//! The background indicator (OpenSpec change `server-tray-indicator`): an
//! icon, or on Linux without a tray a notification, that shows this
//! machine's terminal server has sessions no Brindle window shows.
//!
//! It is its own process, `brindle --tray --app PATH`, which `main` runs
//! before the instance lock and GPUI: one per server directory (the
//! `tray.lock` there), detached as the server's roles are, and a plain
//! client of the core that owns no session (`server::client::Lister`).
//! Brindle starts one with [`ensure`] when a local zone opens; it exits
//! once the server has no sessions, is gone for [`model::GONE_LIMIT`], or
//! the config turns it off. Its decisions are `model`'s and `start`'s; the
//! platform's icon is `sys`'s, or, when `BRINDLE_TRAY_LOG` names a file,
//! the stand-in's lines in that file.
//!
//! Two threads: the main one runs the icon's loop and applies
//! [`model::step`]; the poll thread owns the core connection, lists every
//! [`model::POLL`], ends sessions and stops the server when asked, and
//! hands each result over in a one-slot mailbox with a wake.

pub mod model;
pub mod start;
mod sys;

use std::fs::File;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Instant, SystemTime};

use brindle_remote_protocol::client::SessionInfo;

use crate::config::Config;
use crate::server::LocalServer;
use crate::server::client::Lister;
use model::{Effect, ExitReason, Launch, Life, Observation, Step, View};
use start::StartPlan;

/// The test stand-in: a file the tray appends its lines to instead of
/// showing an icon or a notification.
pub const LOG_ENV: &str = "BRINDLE_TRAY_LOG";

/// The tray's lock and log, in the server directory.
const LOCK_NAME: &str = "tray.lock";
const LOG_NAME: &str = "tray.log";
/// Where the Linux glyphs are written for the panel, in the server directory.
const ICONS_DIR: &str = "tray-icons";

/// How the binary was asked to run as the tray.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// `--tray --app PATH`: the tray itself.
    Tray { app: PathBuf },
    /// `--tray-launch --app PATH`: Windows' launch step, which starts the
    /// tray detached and exits.
    Launch { app: PathBuf },
}

/// The tray's request in `args` (the arguments after the program), `None`
/// when the first isn't `--tray` or `--tray-launch`, or the usage error.
pub fn request(args: &[String]) -> Option<Result<Request, String>> {
    let (first, rest) = args.split_first()?;
    let tray = match first.as_str() {
        "--tray" => true,
        "--tray-launch" => false,
        _ => return None,
    };
    Some(match rest {
        [option, app] if option == "--app" && !app.is_empty() => {
            let app = PathBuf::from(app);
            Ok(if tray { Request::Tray { app } } else { Request::Launch { app } })
        }
        _ => Err(format!("{first} takes exactly --app PATH")),
    })
}

/// Runs the tray's request, returning the process's exit code.
pub fn run(request: &Request) -> i32 {
    match request {
        Request::Launch { app } => match current_exe().and_then(|exe| sys::launch_step(&exe, app)) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("brindle --tray-launch: {error}");
                1
            }
        },
        Request::Tray { app } => match run_tray(app) {
            Ok(()) => 0,
            Err(error) => {
                log::error!("the tray stopped: {error}");
                1
            }
        },
    }
}

fn current_exe() -> io::Result<PathBuf> {
    std::env::current_exe()
}

/// The tray's lock in `dir`: taken without waiting and held for the
/// process's life, or `None` when another process holds it.
fn take_lock(dir: &Path) -> io::Result<Option<File>> {
    let file = File::options().write(true).create(true).truncate(false).open(dir.join(LOCK_NAME))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(error)) => Err(error),
    }
}

/// The tray process.
fn run_tray(app: &Path) -> io::Result<()> {
    let dir = LocalServer::from_env().dir().map_err(io::Error::other)?;
    if !dir.is_dir() {
        // No server has run here: nothing to show, and nothing to start.
        return Ok(());
    }
    // Taken before the daemon step, whose child keeps it: the start Brindle
    // waits for returns with the lock held, so a second start finds it.
    let Some(lock) = take_lock(&dir)? else {
        return Ok(());
    };
    let log = File::options().create(true).append(true).open(dir.join(LOG_NAME))?;
    sys::daemonize(&log)?;
    init_log(&log);
    log::info!("tray {} for {} started", std::process::id(), dir.display());
    let face = Face::open(&dir.join(ICONS_DIR));
    let reason = Tray::new(app.to_path_buf(), dir, lock, face).run();
    log::info!("tray {} exits: {}", std::process::id(), reason.word());
    Ok(())
}

/// Logs to `tray.log` (`RUST_LOG` as Brindle's).
fn init_log(log: &File) {
    let target = log.try_clone().map(|file| env_logger::Target::Pipe(Box::new(file))).unwrap_or(env_logger::Target::Stderr);
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("brindle=info,warn"))
        .target(target)
        .format_timestamp_millis()
        .try_init()
        .ok();
}

/// What the tray shows itself with.
enum Face {
    /// The stand-in: lines appended to this file.
    Log { file: PathBuf, rx: mpsc::Receiver<()>, tx: mpsc::Sender<()> },
    /// The platform's icon or notification.
    Icon(sys::Indicator),
    /// Neither could be had (no session bus): the tray stays, showing
    /// nothing, so Brindle's probes find it and start no other.
    Blind { rx: mpsc::Receiver<()>, tx: mpsc::Sender<()> },
}

/// Wakes the tray's loop.
#[derive(Clone)]
enum Wake {
    Channel(mpsc::Sender<()>),
    Icon(sys::Waker),
}

impl Wake {
    fn wake(&self) {
        match self {
            Wake::Channel(tx) => {
                tx.send(()).ok();
            }
            Wake::Icon(waker) => waker.wake(),
        }
    }
}

impl Face {
    fn open(icons: &Path) -> Face {
        let (tx, rx) = mpsc::channel();
        if let Some(file) = std::env::var_os(LOG_ENV).filter(|file| !file.is_empty()) {
            return Face::Log { file: PathBuf::from(file), rx, tx };
        }
        match sys::Indicator::new(icons) {
            Ok(indicator) => Face::Icon(indicator),
            Err(error) => {
                log::warn!("the tray can't show anything: {error}");
                Face::Blind { rx, tx }
            }
        }
    }

    fn wake(&self) -> Wake {
        match self {
            Face::Log { tx, .. } | Face::Blind { tx, .. } => Wake::Channel(tx.clone()),
            Face::Icon(indicator) => Wake::Icon(indicator.waker()),
        }
    }

    fn next(&mut self) -> sys::Event {
        match self {
            Face::Log { rx, .. } | Face::Blind { rx, .. } => {
                rx.recv().ok();
                sys::Event::Woken
            }
            Face::Icon(indicator) => indicator.next(),
        }
    }

    fn show(&mut self, view: &View) {
        match self {
            Face::Log { file, .. } => append(file, &model::log_lines(view)),
            Face::Icon(indicator) => indicator.show(view),
            Face::Blind { .. } => {}
        }
    }

    fn fail(&mut self, text: &str) {
        log::warn!("{text}");
        match self {
            Face::Log { file, .. } => append(file, &[format!("failed {text}")]),
            Face::Icon(indicator) => indicator.fail(text),
            Face::Blind { .. } => {}
        }
    }

    /// Removes the icon and withdraws the notification, or writes the
    /// stand-in's `exit` line: every exit does this explicitly.
    fn close(&mut self, reason: ExitReason) {
        match self {
            Face::Log { file, .. } => append(file, &[model::exit_line(reason)]),
            Face::Icon(indicator) => indicator.close(),
            Face::Blind { .. } => {}
        }
    }
}

/// Appends `lines` to the stand-in's file.
fn append(file: &Path, lines: &[String]) {
    let written = File::options().create(true).append(true).open(file).and_then(|mut out| {
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        out.write_all(text.as_bytes())
    });
    if let Err(error) = written {
        log::warn!("can't write {}: {error}", file.display());
    }
}

/// What the main loop asks the poll thread to do.
enum Ask {
    /// List now, not at the next poll.
    List,
    Kill(Vec<brindle_remote_protocol::SessionId>),
    Stop,
}

/// What the poll thread hands over: the newest observation of each kind
/// (a newer one replaces one not yet read) and the actions' results.
#[derive(Default)]
struct Mailbox {
    listing: Option<Observation>,
    config: Option<Observation>,
    done: Vec<Done>,
}

/// An action the poll thread ran, and how it went.
type Done = (Effect, Result<(), String>);

impl Mailbox {
    /// The observations to step through, the config's first, and the
    /// actions' results, each read once.
    fn take(&mut self) -> (Vec<Observation>, Vec<Done>) {
        let observations = self.config.take().into_iter().chain(self.listing.take()).collect();
        (observations, std::mem::take(&mut self.done))
    }
}

struct Tray {
    app: PathBuf,
    dir: PathBuf,
    lock: Option<File>,
    face: Face,
    life: Life,
    shown: View,
    latest: Vec<SessionInfo>,
    mailbox: Arc<Mutex<Mailbox>>,
    asks: mpsc::Sender<Ask>,
}

impl Tray {
    fn new(app: PathBuf, dir: PathBuf, lock: File, face: Face) -> Tray {
        let mailbox = Arc::new(Mutex::new(Mailbox::default()));
        let (asks, asked) = mpsc::channel();
        let poll = Poll { dir: dir.clone(), config: Config::path(), mailbox: mailbox.clone(), wake: face.wake() };
        if let Err(error) = std::thread::Builder::new().name("tray-poll".into()).spawn(move || poll.run(&asked)) {
            log::error!("can't start the tray's poll thread: {error}");
        }
        Tray {
            app,
            dir,
            lock: Some(lock),
            face,
            life: Life::new(Instant::now()),
            shown: View::Hidden,
            latest: Vec::new(),
            mailbox,
            asks,
        }
    }

    /// Runs until the tray exits, and says why.
    fn run(mut self) -> ExitReason {
        loop {
            let event = self.face.next();
            let exit = match event {
                sys::Event::Woken => self.woken(),
                sys::Event::Pick { pick, token } => {
                    let effect = model::on_pick(&pick, &self.latest);
                    self.apply(effect, token.as_deref());
                    None
                }
            };
            if let Some(reason) = exit {
                self.show(&View::Hidden);
                self.face.close(reason);
                return reason;
            }
        }
    }

    /// Handles what the poll thread handed over.
    fn woken(&mut self) -> Option<ExitReason> {
        let (observations, done) = self.mailbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        for (effect, result) in done {
            match (&effect, result) {
                (Effect::Stop, Ok(())) => return Some(ExitReason::Stopped),
                (_, Ok(())) => self.ask(Ask::List),
                (_, Err(cause)) => {
                    let text = model::failure_text(&effect, &self.app.display().to_string(), &cause);
                    self.face.fail(&text);
                }
            }
        }
        for observation in observations {
            if let Observation::Listed(listing) = &observation {
                self.latest.clone_from(listing);
            }
            let (life, step) = model::step(self.life, &observation, Instant::now());
            self.life = life;
            if let Some(reason) = self.apply_step(step) {
                return Some(reason);
            }
        }
        None
    }

    fn apply_step(&mut self, step: Step) -> Option<ExitReason> {
        match step {
            Step::Show(view) => self.show(&view),
            Step::Keep => {}
            Step::Leave => {
                self.show(&View::Hidden);
                // Released, so a Brindle starting a session now starts a
                // tray of its own if this one goes; then a last listing.
                self.lock = None;
                self.ask(Ask::List);
            }
            Step::Retake(view) => match take_lock(&self.dir) {
                Ok(Some(lock)) => {
                    self.lock = Some(lock);
                    self.show(&view);
                }
                Ok(None) | Err(_) => {
                    let (life, step) = model::step(self.life, &Observation::LockLost, Instant::now());
                    self.life = life;
                    return self.apply_step(step);
                }
            },
            Step::Exit(reason) => return Some(reason),
        }
        None
    }

    fn show(&mut self, view: &View) {
        if *view != self.shown {
            self.face.show(view);
            self.shown = view.clone();
        }
    }

    fn ask(&self, ask: Ask) {
        self.asks.send(ask).ok();
    }

    /// Runs a pick's effect.
    fn apply(&mut self, effect: Effect, token: Option<&str>) {
        match &effect {
            Effect::Launch(launch) => {
                let args = match launch {
                    Launch::Plain => Vec::new(),
                    Launch::Attach(id) => vec!["--attach".to_string(), id.to_string()],
                };
                if let Err(error) = sys::launch(&self.app, &args, token) {
                    let text = model::failure_text(&effect, &self.app.display().to_string(), &error.to_string());
                    self.face.fail(&text);
                }
            }
            Effect::Kill(ids) => self.ask(Ask::Kill(ids.clone())),
            Effect::Stop => self.ask(Ask::Stop),
            Effect::Refresh => self.ask(Ask::List),
        }
    }
}

/// The poll thread: one connection to the core, connect-only.
struct Poll {
    dir: PathBuf,
    config: PathBuf,
    mailbox: Arc<Mutex<Mailbox>>,
    wake: Wake,
}

impl Poll {
    fn run(self, asked: &mpsc::Receiver<Ask>) {
        let mut lister: Option<Lister> = None;
        let mut config_time: Option<SystemTime> = None;
        let mut ask = Some(Ask::List);
        loop {
            if let Some(observation) = self.config_change(&mut config_time) {
                self.post(|mailbox| mailbox.config = Some(observation));
            }
            if lister.is_none() {
                lister = Lister::connect(&self.dir, model::POLL * 5).unwrap_or_else(|error| {
                    log::debug!("the tray can't reach the terminal server: {error:#}");
                    None
                });
            }
            match (ask.take(), lister.as_mut()) {
                (Some(Ask::Kill(ids)), Some(connection)) => {
                    let result = ids.iter().try_for_each(|id| connection.kill(*id)).map_err(|error| format!("{error:#}"));
                    self.post(|mailbox| mailbox.done.push((Effect::Kill(ids), result)));
                }
                (Some(Ask::Stop), Some(connection)) => {
                    let result = connection.stop().map_err(|error| format!("{error:#}"));
                    self.post(|mailbox| mailbox.done.push((Effect::Stop, result)));
                }
                (Some(Ask::Kill(ids)), None) => {
                    self.post(|mailbox| mailbox.done.push((Effect::Kill(ids), Err("the terminal server isn't running".into()))));
                }
                (Some(Ask::Stop), None) => {
                    self.post(|mailbox| mailbox.done.push((Effect::Stop, Err("the terminal server isn't running".into()))));
                }
                (Some(Ask::List) | None, _) => {}
            }
            let observation = match lister.as_mut().map(Lister::list) {
                Some(Ok(listing)) => Observation::Listed(listing),
                Some(Err(error)) => {
                    log::info!("the tray lost the terminal server: {error:#}");
                    lister = None;
                    Observation::Unreachable
                }
                None => Observation::Unreachable,
            };
            let wait = if lister.is_some() { model::POLL } else { model::RECONNECT };
            self.post(|mailbox| mailbox.listing = Some(observation));
            match asked.recv_timeout(wait) {
                Ok(next) => ask = Some(next),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                // The tray is exiting: the connection ends with this thread.
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn post(&self, put: impl FnOnce(&mut Mailbox)) {
        put(&mut self.mailbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        self.wake.wake();
    }

    /// The config's `[server] tray`, when the file changed since `seen`
    /// (and on the first look). A file that can't be read or parsed is the
    /// default, on.
    fn config_change(&self, seen: &mut Option<SystemTime>) -> Option<Observation> {
        let modified = std::fs::metadata(&self.config).and_then(|meta| meta.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        if *seen == Some(modified) {
            return None;
        }
        *seen = Some(modified);
        let tray = std::fs::read_to_string(&self.config)
            .ok()
            .and_then(|text| Config::parse(&text).ok())
            .is_none_or(|loaded| loaded.config.server.tray);
        Some(Observation::Config { tray })
    }
}

/// [`ensure`] on the background executor, for a zone on this machine's
/// server that just opened or attached, or a reload: nothing waits on it.
/// Unit tests' windows start no tray (it would run the test binary).
pub fn ensure_soon(tray: bool, cx: &gpui::App) {
    if cfg!(test) || !tray {
        return;
    }
    let local = cx.global::<LocalServer>().clone();
    cx.background_executor().spawn(async move { ensure(tray, &local) }).detach();
}

/// Makes sure a tray runs for this machine's server, as a local zone opens
/// or attaches, or a reload turns `tray` on. It blocks (a probe, on
/// Windows a copy, and the start), so callers run it on the background
/// executor (`process R13`). A failure is logged once per process.
pub fn ensure(tray: bool, local: &LocalServer) {
    static ENSURING: Mutex<()> = Mutex::new(());
    static FAILED: AtomicBool = AtomicBool::new(false);

    if let StartPlan::Skip(skip) = start::start_plan(tray, sys::elevated(), true, sys::SUPPORTED) {
        log::debug!("no tray: {skip:?}");
        return;
    }
    // One probe and start at a time in this process, so five tabs opening
    // at once start one tray.
    let _one = ENSURING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // The process's connection to the local core, which the zone's session
    // makes or is making (this waits for it): the core makes the server
    // directory the lock is in, and a tray started before there is a core
    // would find none and leave.
    let connected = crate::server::client::shared(&crate::server::Host::Local, local).map(drop);
    let started = connected.and_then(|()| local.dir()).map_err(io::Error::other).and_then(|dir| {
        match take_lock(&dir)? {
            // A tray holds it.
            None => Ok(()),
            Some(probe) => {
                drop(probe);
                let exe = current_exe()?;
                sys::start_detached(&exe, &exe)
            }
        }
    });
    if let Err(error) = started
        && !FAILED.swap(true, Ordering::Relaxed)
    {
        log::warn!("can't start the background sessions' indicator: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn the_tray_modes_arguments() {
        assert_eq!(request(&args(&[])), None);
        assert_eq!(request(&args(&["--attach", "4"])), None, "not the tray");
        assert_eq!(request(&args(&["--tray", "--app", "/opt/b"])), Some(Ok(Request::Tray { app: "/opt/b".into() })));
        assert_eq!(request(&args(&["--tray-launch", "--app", "b"])), Some(Ok(Request::Launch { app: "b".into() })));
        for bad in [&["--tray"][..], &["--tray", "--app"], &["--tray", "--app", ""], &["--tray", "--app", "a", "b"], &["--tray", "a"]] {
            let error = request(&args(bad)).unwrap().unwrap_err();
            assert!(error.contains("--app PATH"), "{error}");
        }
    }

    #[test]
    fn the_mailbox_keeps_the_newest_of_each_kind() {
        let mut mailbox = Mailbox {
            listing: Some(Observation::Listed(Vec::new())),
            config: Some(Observation::Config { tray: false }),
            done: Vec::new(),
        };
        let (observations, done) = mailbox.take();
        assert_eq!(observations, [Observation::Config { tray: false }, Observation::Listed(Vec::new())]);
        assert!(done.is_empty());
        assert!(mailbox.take().0.is_empty(), "read once");
    }
}
