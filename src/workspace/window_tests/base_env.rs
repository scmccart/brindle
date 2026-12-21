//! A start that waits while the Windows environment can't be read (OpenSpec
//! change `windows-env-from-registry`, task 2.3, decision 4): a tab opened
//! while the base environment can't be read starts nothing and shows the
//! overlay with Check again. The seam is stood in
//! ([`BaseSource::standing_in`]), failing until a test lets it work, so the
//! tests need no core: no session starts here, the overlay and what answers
//! the waiting starts are what is read. That a program then starts with the
//! base is `started.rs`'s, over a real core.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::*;
use crate::secrets::Secrets;
use crate::secrets::store::Store;
use crate::secrets::store::stand_in::{Fixture, Outcome};
use crate::session_env::{BaseEnvError, LocalBase};
use crate::terminal::start_base::{BaseSource, BaseWaits};

/// A base source that fails, each read with its own number in the reason,
/// until `works` is set.
fn reads_that_fail_until(works: &Arc<AtomicBool>) -> BaseSource {
    let (works, reads) = (works.clone(), AtomicU32::new(0));
    BaseSource::standing_in(move || {
        let read = reads.fetch_add(1, Ordering::SeqCst) + 1;
        if works.load(Ordering::SeqCst) {
            Ok(LocalBase::of(vec![("FROM_BASE".into(), "1".into())]))
        } else {
            Err(BaseEnvError::Block(std::io::Error::other(format!("read {read} failed"))))
        }
    })
}

/// A window of one message-terminal tab, the base source failing until the
/// returned flag is set.
fn window() -> (Window, Arc<AtomicBool>) {
    let launch = Launch::Attach { session: 1, target: Box::new(Err("first".into())) };
    let w = Window::launched_with(SHELL, launch, Starts::Server, LocalServer::unused(), None);
    let works = Arc::new(AtomicBool::new(false));
    w.cx.update(|_, cx| cx.set_global(reads_that_fail_until(&works)));
    (w, works)
}

impl Window {
    /// The active zone's overlay line, `--- waiting-env reason="…"`, if it
    /// waits for the base environment.
    fn waiting_env(&mut self) -> Option<String> {
        self.dump().lines().find(|line| line.starts_with("--- waiting-env")).map(str::to_string)
    }

    /// How many starts wait for the base environment, in every window.
    fn waiting_for_base(&mut self) -> usize {
        self.cx.update(|_, cx| BaseWaits::global(cx).map_or(0, |waits| waits.read(cx).waiting_len()))
    }
}

/// "The environment can't be read" and "Check again while the read still
/// fails": a tab opened while the base can't be read waits behind the
/// overlay naming the reason, with Check again (`@unlock-waiting`); pressing
/// it while the read still fails keeps the tab waiting, with the new
/// reason.
#[test]
fn a_tab_opened_while_the_base_cant_be_read_waits_and_check_again_shows_the_new_reason() {
    let (mut w, _) = window();
    assert_eq!(w.waiting_env(), None, "a message terminal wants nothing");
    w.action("new_tab");
    w.settle();
    let first = w.waiting_env().expect("the new tab waits");
    assert!(first.contains("building the environment block failed: read 1 failed"), "{first}");
    assert_eq!(w.waiting_for_base(), 1);
    assert!(w.hit("unlock-waiting").is_ok(), "Check again is offered");
    w.press("unlock-waiting");
    let second = w.waiting_env().expect("still waiting");
    assert!(second.contains("read 2 failed"), "the new reason: {second}");
    assert_eq!(w.waiting_for_base(), 1);
}

/// "Check again after the read works": once it does, one press starts
/// every waiting start of the app, a split's too, and the overlay goes.
#[test]
fn check_again_once_the_read_works_starts_every_waiting_zone() {
    let (mut w, works) = window();
    w.action("new_tab");
    w.settle();
    w.action("split_terminal_right");
    w.settle();
    assert_eq!(w.waiting_for_base(), 2, "the split waits too");
    works.store(true, Ordering::SeqCst);
    w.press("unlock-waiting");
    assert_eq!(w.waiting_env(), None, "no overlay once the read worked");
    assert_eq!(w.waiting_for_base(), 0, "both went on");
}

/// "Check again after the read works" in two windows: one press in one
/// window starts the waiting tab of the other too.
#[test]
fn one_check_again_starts_the_waiting_zones_of_two_windows() {
    let (mut w, works) = window();
    w.action("new_tab");
    w.settle();
    let launch = Launch::Attach { session: 2, target: Box::new(Err("second".into())) };
    let mut app = w.cx.cx.clone();
    let (second, second_cx) = app.add_window_view(|window, cx| Workspace::new(launch, "second".into(), Starts::Server, window, cx));
    second.update_in(second_cx, |ws, window, cx| ws.new_tab(&crate::actions::NewTab, window, cx));
    second_cx.run_until_parked();
    let waits = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        let ws = ws.clone();
        cx.update(|window, cx| ws.read(cx).dump_active_screen(window, cx).lines().any(|line| line.starts_with("--- waiting-env")))
    };
    let first = w.ws.clone();
    assert!(waits(&first, w.cx) && waits(&second, second_cx), "a tab waits in each window");
    assert_eq!(w.waiting_for_base(), 2);
    works.store(true, Ordering::SeqCst);
    w.press("unlock-waiting");
    second_cx.run_until_parked();
    assert!(!waits(&first, w.cx) && !waits(&second, second_cx), "both zones went on");
    assert_eq!(w.waiting_for_base(), 0);
}

/// A tab closed while it waits starts nothing: it no longer waits, and the
/// read that works after answers nobody.
#[test]
fn a_closed_waiting_tab_no_longer_waits() {
    let (mut w, works) = window();
    w.action("new_tab");
    w.settle();
    assert_eq!(w.waiting_for_base(), 1);
    w.action("close_tab");
    w.settle();
    assert_eq!(w.waiting_env(), None, "closed");
    works.store(true, Ordering::SeqCst);
    w.cx.update(|_, cx| BaseWaits::ask_recheck(cx));
    w.settle();
    assert_eq!(w.waiting_for_base(), 0, "a closed zone's start is dropped");
}

/// "Restored tabs wait too": a window restored from state records a tab as
/// its profile and directory, and starts its program anew, which waits when
/// the base can't be read.
#[test]
fn a_restored_tab_waits_too() {
    let (mut w, works) = window();
    w.action("new_tab");
    w.settle();
    let recorded = {
        let ws = w.ws.clone();
        w.cx.update(|window, cx| ws.read(cx).snapshot(window, cx))
    };
    let text = crate::session::State::new(vec![recorded]).to_text().expect("the state's text");
    let window = crate::session::State::parse(&text).expect("the recorded state").windows.remove(0);
    // A second window of the app restores it, the base still unreadable.
    w.action("close_tab");
    w.settle();
    let mut app = w.cx.cx.clone();
    let (restored, restored_cx) =
        app.add_window_view(|win, cx| Workspace::new(Launch::Restore(window), "restored".into(), Starts::Server, win, cx));
    restored_cx.run_until_parked();
    let waits = restored_cx.update(|win, cx| restored.read(cx).dump_active_screen(win, cx).contains("--- waiting-env"));
    assert!(waits, "the restored tab waits");
    assert_eq!(w.waiting_for_base(), 1);
    works.store(true, Ordering::SeqCst);
    w.cx.update(|_, cx| BaseWaits::ask_recheck(cx));
    restored_cx.run_until_parked();
    assert_eq!(w.waiting_for_base(), 0, "it went on once a read worked");
}

/// "A start held by secrets shows the secrets overlay first": a start that
/// maps a secret while the store is locked shows the secrets overlay, with
/// Unlock, though the base can't be read either; after the unlock it shows
/// the environment overlay, and Check again once the read works starts it.
#[test]
fn a_start_held_by_secrets_shows_the_secrets_overlay_first() {
    let fixture = Fixture {
        locked: true,
        prompts: vec![Outcome::Accept],
        secrets: [("openai".to_string(), "sk-1".to_string())].into_iter().collect(),
        ..Default::default()
    };
    let launch = Launch::Attach { session: 1, target: Box::new(Err("first".into())) };
    let toml = format!("global_secrets = [\"openai\"]\n{SHELL}");
    let mut w = Window::launched_with(&toml, launch, Starts::Server, LocalServer::unused(), Some(Store::stand_in(fixture)));
    let works = Arc::new(AtomicBool::new(false));
    w.cx.update(|_, cx| cx.set_global(reads_that_fail_until(&works)));
    w.action("new_tab");
    w.settle();
    let dump = w.dump();
    assert!(dump.contains("--- waiting-secrets vars=openai reason=locked"), "{dump}");
    assert!(!dump.contains("--- waiting-env"), "the secrets overlay first: {dump}");
    assert_eq!(w.waiting_for_base(), 1, "the base was asked for all the same");

    w.press("unlock-waiting");
    let dump = w.dump();
    assert!(!dump.contains("--- waiting-secrets"), "unlocked: {dump}");
    assert!(dump.contains("--- waiting-env reason="), "the environment overlay now: {dump}");
    assert!(w.cx.update(|_, cx| Secrets::global(cx).unwrap().read(cx).waiting_len()) == 0);

    works.store(true, Ordering::SeqCst);
    w.press("unlock-waiting");
    let dump = w.dump();
    assert!(!dump.contains("--- waiting-"), "started: {dump}");
}
