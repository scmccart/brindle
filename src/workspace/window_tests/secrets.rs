//! The secrets' window warning and Unlock Secrets (OpenSpec changes
//! `env-secrets`, task 5.3, and `secrets-unlock-on-request`, task 4.2),
//! over the test stand-in: the warning each lock state shows, its Unlock
//! button, and the palette offering Unlock Secrets only while secrets are
//! locked with one held, or the store is missing for a reason that can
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

/// `secrets`' "Restore with the store locked", in the window: before any
/// start wants a secret, nothing shows. A start that wants one goes
/// without, with no prompt; the warning then says secrets are locked and
/// offers Unlock, and so does the palette. The warning's Unlock prompts
/// once, and passing it clears the warning and the palette's command.
#[test]
fn a_locked_start_warns_with_unlock_and_only_the_button_prompts() {
    let mut w = window(fixture(vec![Outcome::Accept]));
    assert_eq!(w.line("secrets"), None);
    assert!(!w.palette_offers_unlock(), "nothing asked for yet");
    w.start_wanting_a_secret();
    assert_eq!(w.prompts(), 0, "a start never prompts");
    let warning = w.line("secrets").expect("the warning");
    assert!(warning.starts_with("warning=\"Secrets are locked"), "{warning}");
    assert!(warning.ends_with("unlock=true"), "{warning}");
    assert!(w.palette_offers_unlock(), "locked with a secret held: Unlock Secrets is offered");
    w.press("unlock-secrets");
    assert_eq!(w.prompts(), 1);
    assert_eq!(w.line("secrets"), None, "unlocked: the warning went");
    assert!(!w.palette_offers_unlock(), "unlocked: no Unlock Secrets");
}

/// A dismissed Unlock leaves the warning and the palette's command; the
/// next Unlock prompts again.
#[test]
fn a_dismissed_unlock_keeps_the_warning_and_the_palettes_command() {
    let mut w = window(fixture(vec![Outcome::Dismiss, Outcome::Accept]));
    w.start_wanting_a_secret();
    w.press("unlock-secrets");
    assert_eq!(w.prompts(), 1);
    let warning = w.line("secrets").expect("the warning");
    assert!(warning.starts_with("warning=\"Secrets are locked") && warning.ends_with("unlock=true"), "{warning}");
    assert!(w.palette_offers_unlock());
    w.press("unlock-secrets");
    assert_eq!(w.prompts(), 2);
    assert_eq!(w.line("secrets"), None);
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

/// No store on a platform that has none: the warning names why, without
/// Unlock, and the palette doesn't offer Unlock Secrets.
#[test]
fn no_store_warns_without_unlock() {
    let mut missing = fixture(Vec::new());
    missing.unavailable = Some(Missing::Unsupported);
    let mut w = window(missing);
    w.start_wanting_a_secret();
    let warning = w.line("secrets").expect("the warning");
    assert!(warning.ends_with("unlock=false"), "{warning}");
    assert!(warning.contains("no secret store"), "{warning}");
    assert!(!w.palette_offers_unlock(), "unavailable: no Unlock Secrets");
    assert_eq!(w.prompts(), 0);
}

/// No Secret Service (a provider not started yet): the warning offers
/// Unlock, which checks again, and so does the palette (S1). Once the
/// provider is there and holds a secret, Unlock prompts.
#[test]
fn no_secret_service_warns_with_unlock_that_checks_again() {
    let mut missing = fixture(vec![Outcome::Accept]);
    missing.unavailable = Some(Missing::NoSecretService);
    let mut w = window(missing);
    w.start_wanting_a_secret();
    let warning = w.line("secrets").expect("the warning");
    assert!(warning.contains("Secret Service") && warning.ends_with("unlock=true"), "{warning}");
    assert!(w.palette_offers_unlock(), "a reason that can pass: Unlock Secrets is offered");
    w.cx.update(|_, cx| Secrets::global(cx).unwrap().read(cx).store().as_stand_in().unwrap().appear());
    w.press("unlock-secrets");
    assert_eq!(w.prompts(), 1, "the store is there now, holding a secret: its prompt shows");
    assert_eq!(w.line("secrets"), None, "unlocked: the warning went");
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
