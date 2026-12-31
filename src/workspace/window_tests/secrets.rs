//! The secrets' window warning, the waiting zones' covers, and Unlock
//! Secrets (OpenSpec changes `env-secrets`, task 5.3,
//! `secrets-unlock-on-request`, task 4.2, and `fewer-notices`), over the
//! test stand-in: the warning only a store that can't come shows, what the
//! cover says, and the palette offering Unlock Secrets only while secrets
//! are locked with one held, or the store is missing for a reason that can
//! pass. No start prompts. A start's resolution is asked of the app's
//! `Secrets` directly, as a tab's start asks it; what a real session's tab
//! shows is `live.rs`'s.

use super::*;
use crate::secrets::Secrets;
use crate::secrets::names::{EnvVar, SecretName};
use crate::secrets::store::Store;
use crate::secrets::store::stand_in::{Fixture, Missing, Outcome};

/// A window of one message-terminal tab, its app's secrets over the
/// stand-in `fixture`.
fn window(fixture: Fixture) -> Window {
    let launch = Launch::Attach { session: 1, target: Box::new(Err("first".into())) };
    Window::launched_with(SHELL, launch, Starts::Server, LocalServer::unused(), Some(Store::stand_in(fixture)))
}

/// A locked store holding `openai`, whose prompts go as `prompts` say.
fn fixture(prompts: Vec<Outcome>) -> Fixture {
    Fixture {
        unavailable: None,
        locked: true,
        prompts,
        secrets: [("openai".to_string(), "sk-1".to_string())].into_iter().collect(),
        ..Default::default()
    }
}

impl Window {
    /// A start that maps `OPENAI_API_KEY` to `openai`, as a tab's start
    /// asks it, settled.
    fn start_wanting_a_secret(&mut self) {
        let wanted = vec![(EnvVar::parse("OPENAI_API_KEY").unwrap(), SecretName::parse("openai").unwrap())];
        let _answer = self.cx.update(|_, cx| Secrets::resolve(wanted, cx));
        self.settle();
    }

    /// Whether the command palette lists Unlock Secrets; it is closed again.
    fn palette_offers_unlock(&mut self) -> bool {
        self.action("open_command_palette");
        let (_, rows) = self.block("palette").expect("the palette is open");
        self.action("picker_cancel");
        rows.iter().any(|row| row.starts_with("Unlock Secrets"))
    }

    fn prompts(&mut self) -> usize {
        self.cx.update(|_, cx| {
            let secrets = Secrets::global(cx).expect("secrets installed");
            secrets.read(cx).store().as_stand_in().expect("the stand-in").prompts_shown()
        })
    }
}

/// Before any start wants a secret, nothing is offered. A start that wants
/// one waits with no prompt and no window warning, and the palette offers
/// Unlock Secrets, with no waiting zone to see in this window's tab. It
/// prompts once, and passing it takes the command away.
#[test]
fn a_locked_start_has_no_window_warning_and_the_palette_unlocks() {
    let mut w = window(fixture(vec![Outcome::Accept]));
    assert!(!w.palette_offers_unlock(), "nothing asked for yet");
    w.start_wanting_a_secret();
    assert_eq!(w.prompts(), 0, "a start never prompts");
    assert_eq!(w.line("secrets"), None, "locked: no window warning");
    assert!(w.cx.debug_bounds("alert").is_none(), "no alert");
    assert!(w.palette_offers_unlock(), "locked with a secret held: Unlock Secrets is offered");
    w.action("unlock_secrets");
    assert_eq!(w.prompts(), 1);
    assert!(!w.palette_offers_unlock(), "unlocked: no Unlock Secrets");
}

/// The warning's alert stands the zone cards' margin off the window's
/// edges, the tab strip above it and the content below it, in a wide window
/// and a narrow one, where its text wraps. Over zones the margin below is
/// the cards' own; the settings have none, so it is the warning's. It has no
/// action.
#[test]
fn the_warning_stands_off_the_strip_the_edges_and_the_content() {
    let gap = px(ZONE_GAP);
    let mut unsupported = fixture(Vec::new());
    unsupported.unavailable = Some(Missing::Unsupported);
    let mut w = window(unsupported);
    w.start_wanting_a_secret();
    for (tab, below) in [("zones", px(0.)), ("settings", gap)] {
        if tab == "settings" {
            w.action("open_settings");
        }
        for width in [1000., 360.] {
            w.cx.simulate_resize(gpui::size(px(width), px(600.)));
            w.settle();
            let at = format!("over {tab}, {width}px wide");
            let mut bounds = |name| w.cx.debug_bounds(name);
            let alert = bounds("alert").unwrap_or_else(|| panic!("no alert, {at}"));
            let content = bounds("tab-content").unwrap_or_else(|| panic!("no content, {at}"));
            assert_eq!((alert.left(), px(width) - alert.right()), (gap, gap), "the window's edges, {at}");
            assert_eq!(alert.top() - px(tab_bar_height()), gap, "the strip, {at}");
            assert_eq!(content.top() - alert.bottom(), below, "the content, {at}");
            assert_eq!(content.bottom(), px(600.), "the content keeps the rest of the window, {at}");
            assert!(bounds("alert-action-0").is_none(), "no action, {at}");
        }
    }
}

/// A dismissed Unlock leaves the palette's command, with nothing said; the
/// next Unlock prompts again.
#[test]
fn a_dismissed_unlock_keeps_the_palettes_command() {
    let mut w = window(fixture(vec![Outcome::Dismiss, Outcome::Accept]));
    w.start_wanting_a_secret();
    w.action("unlock_secrets");
    assert_eq!(w.prompts(), 1);
    assert_eq!(w.line("secrets"), None);
    assert!(w.palette_offers_unlock());
    w.action("unlock_secrets");
    assert_eq!(w.prompts(), 2);
    assert!(!w.palette_offers_unlock());
}

/// `secrets`' "A failed unlock": the waiting cover says why as part of why
/// secrets are locked, and a dismissed one adds nothing.
#[test]
fn a_failed_unlocks_cause_is_in_the_cover() {
    let mut w = mapped_window(fixture(vec![Outcome::Fail, Outcome::Dismiss, Outcome::Accept]));
    w.action("new_tab");
    w.settle();
    let cover = |w: &mut Window| {
        let terminal = w.terminal();
        w.cx.update(|_, cx| terminal.read(cx).waiting(cx).expect("the zone waits").text().description)
    };
    assert!(cover(&mut w).contains("secrets are locked."), "{}", cover(&mut w));
    w.press("unlock-waiting");
    let failed = cover(&mut w);
    assert!(failed.contains("secrets are locked (the unlock failed: ") && failed.contains("the stand-in failed"), "{failed}");
    assert_eq!(w.line("secrets"), None, "no window warning");
    assert_eq!(w.line("config"), None, "the cover says it: no notice");
    w.press("unlock-waiting");
    assert_eq!(w.prompts(), 2);
    assert!(cover(&mut w).contains("secrets are locked."), "dismissed: {}", cover(&mut w));
    w.press("unlock-waiting");
    assert_eq!(w.waiting_line(), None);
}

/// `secrets`' "A failed unlock with nothing waiting": the palette's Unlock
/// fails with no zone waiting in either of two windows, and one notice says
/// why, kept by the window that asked alone (every window draws the one
/// config line).
#[test]
fn a_failed_unlock_with_no_waiting_zone_is_said_once_on_the_notice_line() {
    let mut w = window(fixture(vec![Outcome::Fail]));
    w.start_wanting_a_secret();
    let launch = Launch::Attach { session: 2, target: Box::new(Err("second".into())) };
    let mut app = w.cx.cx.clone();
    let (second, second_cx) = app.add_window_view(|window, cx| Workspace::new(launch, "second".into(), Starts::Server, window, cx));
    w.activate();
    w.action("unlock_secrets");
    w.settle();
    second_cx.run_until_parked();
    assert_eq!(w.prompts(), 1);
    let said = w.line("config").expect("the notice");
    assert!(said.contains("Secrets couldn't be unlocked: ") && said.contains("the stand-in failed"), "{said}");
    let held = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        let ws = ws.clone();
        cx.update(|_, cx| ws.read(cx).notices.texts().count())
    };
    let first = w.ws.clone();
    assert_eq!((held(&first, w.cx), held(&second, second_cx)), (1, 0), "said twice");
}

/// A dismissed Unlock with no zone waiting says nothing.
#[test]
fn a_dismissed_unlock_with_no_waiting_zone_says_nothing() {
    let mut w = window(fixture(vec![Outcome::Dismiss]));
    w.start_wanting_a_secret();
    w.activate();
    w.action("unlock_secrets");
    w.settle();
    assert_eq!(w.prompts(), 1);
    assert_eq!((w.line("config"), w.line("secrets")), (None, None));
}

/// `secrets`' "No secrets set": a locked store that holds no Brindle
/// secret gives no warning and no Unlock Secrets, even after a start that
/// maps one, and nothing prompts.
#[test]
fn a_locked_store_with_no_secrets_shows_no_warning_and_no_unlock() {
    let mut empty = fixture(vec![Outcome::Accept]);
    empty.secrets.clear();
    let mut w = window(empty);
    w.start_wanting_a_secret();
    assert_eq!(w.line("secrets"), None, "no secret held: no warning");
    assert!(!w.palette_offers_unlock(), "no secret held: no Unlock Secrets");
    assert_eq!(w.prompts(), 0);
}

/// No store on a platform that has none: the warning names why, and the
/// palette doesn't offer Unlock Secrets.
#[test]
fn no_store_warns_without_unlock() {
    let mut missing = fixture(Vec::new());
    missing.unavailable = Some(Missing::Unsupported);
    let mut w = window(missing);
    w.start_wanting_a_secret();
    let warning = w.line("secrets").expect("the warning");
    assert!(warning.starts_with("warning=\"Secrets aren't available") && warning.contains("no secret store"), "{warning}");
    assert!(!w.palette_offers_unlock(), "unavailable: no Unlock Secrets");
    assert_eq!(w.prompts(), 0);
}

/// No Secret Service (a provider not started yet): no window warning, and
/// the palette offers Unlock Secrets, which checks again (S1). Once the
/// provider is there and holds a secret, it prompts.
#[test]
fn no_secret_service_has_no_warning_and_the_palette_checks_again() {
    let mut missing = fixture(vec![Outcome::Accept]);
    missing.unavailable = Some(Missing::NoSecretService);
    let mut w = window(missing);
    w.start_wanting_a_secret();
    assert_eq!(w.line("secrets"), None, "a reason that can pass: no window warning");
    assert!(w.palette_offers_unlock(), "a reason that can pass: Unlock Secrets is offered");
    w.cx.update(|_, cx| Secrets::global(cx).unwrap().read(cx).store().as_stand_in().unwrap().appear());
    w.action("unlock_secrets");
    assert_eq!(w.prompts(), 1, "the store is there now, holding a secret: its prompt shows");
}

/// While the prompt shows (asked, and the stand-in's prompt hasn't
/// answered yet), the palette doesn't offer Unlock Secrets: the prompt is
/// already up.
#[test]
fn while_prompting_the_palette_doesnt_offer_unlock() {
    let mut w = window(fixture(vec![Outcome::Dismiss]));
    w.start_wanting_a_secret();
    // Asked without letting the background prompt run.
    let offered = w.cx.update(|_, cx| {
        Secrets::ask_unlock(cx);
        Secrets::global(cx).expect("secrets installed").read(cx).offers_unlock()
    });
    assert!(!offered, "prompting: Unlock Secrets isn't offered");
}

/// A window whose config maps a secret globally (the secret `openai` sets
/// the variable `openai`), one message-terminal tab, its app's secrets over
/// the stand-in `fixture`.
fn mapped_window(fixture: Fixture) -> Window {
    let launch = Launch::Attach { session: 1, target: Box::new(Err("first".into())) };
    let toml = format!("global_secrets = [\"openai\"]\n{SHELL}");
    Window::launched_with(&toml, launch, Starts::Server, LocalServer::unused(), Some(Store::stand_in(fixture)))
}

impl Window {
    /// The active zone's overlay line, `--- waiting-secrets …`, if it waits.
    fn waiting_line(&mut self) -> Option<String> {
        self.dump().lines().find(|line| line.starts_with("--- waiting-secrets")).map(str::to_string)
    }
}

/// `secrets-editors-and-global-switch` task 3.1 and 3.2: a tab opened while
/// secrets are locked starts no program and shows an overlay naming the
/// variable and offering Unlock only. The overlay's Unlock is a button
/// `@unlock-waiting`; one unlock prompts once and starts the program, and the
/// overlay goes.
#[test]
fn a_tab_opened_while_locked_waits_and_the_overlays_unlock_starts_it() {
    let mut w = mapped_window(fixture(vec![Outcome::Accept]));
    assert_eq!(w.waiting_line(), None, "a message terminal wants nothing");
    w.action("new_tab");
    w.settle();
    assert_eq!(w.waiting_line().as_deref(), Some("--- waiting-secrets vars=openai reason=locked\n".trim_end()));
    assert_eq!(w.prompts(), 0, "a start never prompts");
    assert_eq!(w.line("secrets"), None, "the cover, and no window warning");
    assert!(w.cx.debug_bounds("alert").is_none(), "no alert");
    w.press("unlock-waiting");
    assert_eq!(w.prompts(), 1);
    assert_eq!(w.waiting_line(), None, "unlocked: the start went on");
}

/// A dismissed unlock leaves the tab waiting, with Unlock still offered; the
/// next one starts it. A tab closed while it waits starts nothing.
#[test]
fn a_dismissed_unlock_keeps_the_tab_waiting_and_a_closed_tab_starts_nothing() {
    let mut w = mapped_window(fixture(vec![Outcome::Dismiss, Outcome::Accept]));
    w.action("new_tab");
    w.settle();
    w.press("unlock-waiting");
    assert_eq!(w.prompts(), 1);
    assert_eq!(w.waiting_line().as_deref(), Some("--- waiting-secrets vars=openai reason=locked"), "still waiting");
    w.action("close_tab");
    w.settle();
    assert_eq!(w.waiting_line(), None, "closed");
    let waiting = |w: &mut Window| w.cx.update(|_, cx| Secrets::global(cx).unwrap().read(cx).waiting_len());
    assert_eq!(waiting(&mut w), 0, "a closed zone no longer waits");
    // The unlock that comes after has no tab to start: it answers nothing
    // and shows no overlay (that no program starts is `live.rs`'s).
    w.action("unlock_secrets");
    w.settle();
    assert_eq!((w.prompts(), waiting(&mut w), w.waiting_line()), (2, 0, None));
}

/// "Two windows waiting": a tab waits in each of two windows of one app;
/// one unlock prompts once and starts both.
#[test]
fn one_unlock_starts_the_waiting_zones_of_two_windows() {
    let mut w = mapped_window(fixture(vec![Outcome::Accept]));
    w.action("new_tab");
    w.settle();
    let launch = Launch::Attach { session: 2, target: Box::new(Err("second".into())) };
    let mut app = w.cx.cx.clone();
    let (second, second_cx) = app.add_window_view(|window, cx| Workspace::new(launch, "second".into(), Starts::Server, window, cx));
    second.update_in(second_cx, |ws, window, cx| ws.new_tab(&crate::actions::NewTab, window, cx));
    second_cx.run_until_parked();
    let waits = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        let ws = ws.clone();
        cx.update(|window, cx| ws.read(cx).dump_active_screen(window, cx).lines().any(|line| line.starts_with("--- waiting-secrets")))
    };
    let first = w.ws.clone();
    assert!(waits(&first, w.cx) && waits(&second, second_cx), "a tab waits in each window");
    assert_eq!(w.cx.update(|_, cx| Secrets::global(cx).unwrap().read(cx).waiting_len()), 2);
    w.action("unlock_secrets");
    w.settle();
    second_cx.run_until_parked();
    assert_eq!(w.prompts(), 1, "one prompt for both windows");
    assert!(!waits(&first, w.cx) && !waits(&second, second_cx), "both zones started");
    assert_eq!(w.cx.update(|_, cx| Secrets::global(cx).unwrap().read(cx).waiting_len()), 0);
}

/// The overlay's one action follows the reason it waits for
/// (`notices::wait_action`): Unlock while locked, none while the prompt
/// shows, and Check again while the store is missing for a reason that can
/// pass, which prompts nothing; once the store is there, Unlock does. No
/// value is on the dump or the screen.
#[test]
fn the_overlays_action_follows_the_reason_and_shows_no_value() {
    let mut w = mapped_window(fixture(vec![Outcome::Accept]));
    w.action("new_tab");
    w.settle();
    assert!(w.hit("unlock-waiting").is_ok(), "locked: Unlock");
    // Asked, with the prompt not answered yet: nothing to press.
    w.cx.update(|_, cx| Secrets::ask_unlock(cx));
    w.cx.update(|window, _| window.refresh());
    assert_eq!(w.waiting_line().as_deref(), Some("--- waiting-secrets vars=openai reason=unlocking"));
    assert!(w.hit("unlock-waiting").is_err(), "unlocking: no action");
    w.settle();
    assert_eq!(w.waiting_line(), None);
    let dump = w.dump();
    assert!(!dump.contains("sk-1"), "no value: {dump}");

    let mut missing = fixture(vec![Outcome::Accept]);
    missing.unavailable = Some(Missing::NoSecretService);
    let mut w = mapped_window(missing);
    w.action("new_tab");
    w.settle();
    assert_eq!(w.waiting_line().as_deref(), Some("--- waiting-secrets vars=openai reason=unavailable"));
    w.cx.update(|_, cx| Secrets::global(cx).unwrap().read(cx).store().as_stand_in().unwrap().appear());
    w.press("unlock-waiting");
    assert_eq!(w.prompts(), 0, "Check again prompts nothing");
    assert_eq!(w.waiting_line().as_deref(), Some("--- waiting-secrets vars=openai reason=locked"), "found, locked");
    w.press("unlock-waiting");
    assert_eq!(w.prompts(), 1);
    assert_eq!(w.waiting_line(), None);
}

/// Task 3.3: a tab that waits is recorded for restore as its profile and
/// directory with no session (none was started), so a quit while it waits
/// restores it, waiting again; a split of a waiting zone waits too (its own
/// start wants the same secret), and both are recorded the same way.
#[test]
fn a_waiting_zone_is_recorded_without_a_session_and_its_split_waits_too() {
    let mut w = mapped_window(fixture(vec![Outcome::Accept]));
    w.action("new_tab");
    w.settle();
    let waiting = |w: &mut Window| w.cx.update(|_, cx| Secrets::global(cx).unwrap().read(cx).waiting_len());
    assert_eq!(waiting(&mut w), 1);
    let recorded = |w: &mut Window| {
        let ws = w.ws.clone();
        w.cx.update(|window, cx| ws.read(cx).snapshot(window, cx))
    };
    let text = crate::session::State::new(vec![recorded(&mut w)]).to_text().expect("the state's text");
    assert!(text.contains("profile = \"Shell\""), "the profile is recorded:\n{text}");
    assert!(!text.contains("session"), "no session was started:\n{text}");
    // Fed back through a restore, as the next run does, the zone waits again.
    let window = crate::session::State::parse(&text).expect("the recorded state").windows.remove(0);
    let toml = format!("global_secrets = [\"openai\"]\n{SHELL}");
    let store = Store::stand_in(fixture(vec![Outcome::Accept]));
    let mut restored = Window::launched_with(&toml, Launch::Restore(window), Starts::Server, LocalServer::unused(), Some(store));
    assert!(
        restored.waiting_line().is_some_and(|line| line.contains("vars=openai reason=locked")),
        "the restored zone waits: {}",
        restored.dump()
    );
    w.action("split_terminal_right");
    w.settle();
    assert_eq!(waiting(&mut w), 2, "the split's start waits too");
    let text = crate::session::State::new(vec![recorded(&mut w)]).to_text().expect("the state's text");
    assert!(!text.contains("session"), "still no session:\n{text}");
    w.press("unlock-waiting");
    assert_eq!(waiting(&mut w), 0, "one unlock answers both");
}
