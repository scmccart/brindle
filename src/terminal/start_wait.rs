//! What a zone's start waits for, from the one place every zone reads it
//! (OpenSpec changes `secrets-editors-and-global-switch`, decision 3, and
//! `windows-env-from-registry`, decision 4): its secrets, then the base
//! environment. A start held by secrets shows the secrets overlay first,
//! and the environment overlay once secrets no longer hold it back.
//!
//! A terminal's and an agent's zone keep the ids of the waits their start
//! asked for, and ask [`waiting`]; their `render` reads that state only
//! (`process R14`).

use gpui::App;

use crate::secrets::notices::{self, WaitAction, WaitingText};
use crate::secrets::{StartId, WaitingFor};
use crate::session_env::wait;
use crate::terminal::start_base::{self, BaseStartId, BaseWaiting};
use crate::terminal::start_secrets;

/// What a start waits for, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Waiting {
    /// A secret the store can't give yet.
    Secrets(WaitingFor),
    /// The base environment, which couldn't be read.
    Base(BaseWaiting),
}

/// What pressing the overlay's button asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Unlock the secrets.
    Unlock,
    /// Check again whether the secret store is there.
    RecheckSecrets,
    /// Read the base environment again.
    RecheckBase,
    /// Nothing: an unlock is in progress.
    Nothing,
}

impl Waiting {
    /// The overlay's title and line.
    pub fn text(&self) -> WaitingText {
        match self {
            Self::Secrets(secrets) => notices::waiting_text(&secrets.vars, &secrets.reason),
            Self::Base(base) => wait::waiting_text(&base.reason),
        }
    }

    /// The overlay's button label and what pressing it asks for.
    pub fn action(&self) -> (Option<&'static str>, Press) {
        match self {
            Self::Secrets(secrets) => match notices::wait_action(&secrets.reason) {
                WaitAction::Unlock => (WaitAction::Unlock.label(), Press::Unlock),
                WaitAction::CheckAgain => (WaitAction::CheckAgain.label(), Press::RecheckSecrets),
                WaitAction::None => (None, Press::Nothing),
            },
            Self::Base(_) => (WaitAction::CheckAgain.label(), Press::RecheckBase),
        }
    }

    /// The dump's line for a zone that waits.
    pub fn describe(&self) -> String {
        match self {
            Self::Secrets(secrets) => notices::describe_waiting(&secrets.vars, &secrets.reason),
            Self::Base(base) => wait::describe(&base.reason),
        }
    }

    /// The secrets wait, if it is one.
    pub fn secrets(&self) -> Option<&WaitingFor> {
        match self {
            Self::Secrets(secrets) => Some(secrets),
            Self::Base(_) => None,
        }
    }
}

/// What the start whose waits are `secrets` and `base` waits for now:
/// secrets first. Reads the entities; no store, no read, no IO.
pub fn waiting(secrets: Option<StartId>, base: Option<BaseStartId>, cx: &App) -> Option<Waiting> {
    let secrets = secrets.and_then(|id| start_secrets::waiting(id, cx)).map(Waiting::Secrets);
    secrets.or_else(|| base.and_then(|id| start_base::waiting(id, cx)).map(Waiting::Base))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::names::EnvVar;
    use crate::secrets::plan::WaitReason;

    fn secrets(reason: WaitReason) -> Waiting {
        Waiting::Secrets(WaitingFor { vars: vec![EnvVar::parse("OPENAI_API_KEY").unwrap()], reason })
    }

    /// The environment overlay offers Check again whatever the read said,
    /// and names the reason; the secrets overlay keeps its own actions.
    #[test]
    fn each_overlay_offers_the_action_of_what_it_waits_for() {
        let base = Waiting::Base(BaseWaiting { reason: "no profile".into() });
        assert_eq!(base.action(), (Some("Check again"), Press::RecheckBase));
        assert!(base.text().description.contains("no profile"));
        assert_eq!(base.describe(), "--- waiting-env reason=\"no profile\"\n");
        let locked = || secrets(WaitReason::Locked { failed: None });
        assert_eq!(locked().action(), (Some("Unlock"), Press::Unlock));
        assert_eq!(secrets(WaitReason::Unlocking).action(), (None, Press::Nothing));
        let gone = secrets(WaitReason::Unavailable(crate::secrets::lock::Unavailable::NoSecretService));
        assert_eq!(gone.action(), (Some("Check again"), Press::RecheckSecrets));
        assert!(locked().describe().starts_with("--- waiting-secrets vars=OPENAI_API_KEY"));
        assert!(base.secrets().is_none() && locked().secrets().is_some());
    }
}
