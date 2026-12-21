//! What secrets say (OpenSpec change `env-secrets`, decision 7): the line
//! naming the variables a start went without and why, and the window
//! warning. They name variables and secrets, never a value.
//!
//! Pure.

use super::lock::{Unavailable, UnlockFailure, WindowWarning};
use super::names::EnvVar;
use super::plan::{Unset, UnsetReason, WaitReason};

/// Why the store isn't there, in words.
pub fn unavailable_reason(why: &Unavailable) -> String {
    match why {
        Unavailable::NoSecretService => "no program provides the Secret Service".into(),
        Unavailable::NoWindowsHello => "secrets need Windows Hello, which isn't set up".into(),
        Unavailable::StoreFailed(cause) => format!("the secret store failed: {cause}"),
        Unavailable::Unsupported => "this platform has no secret store Brindle uses".into(),
    }
}

/// One line for the variables a start went without: those of one reason
/// together, each `VAR` (secret `NAME`), then why. `None` when it went
/// without none.
pub fn unset_line(unset: &[Unset]) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut seen: Vec<&UnsetReason> = Vec::new();
    for item in unset {
        if seen.contains(&&item.reason) {
            continue;
        }
        seen.push(&item.reason);
        let same: Vec<&Unset> = unset.iter().filter(|other| other.reason == item.reason).collect();
        parts.push(reason_part(&same, &item.reason));
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

/// `same`, which share `reason`, as one clause.
fn reason_part(same: &[&Unset], reason: &UnsetReason) -> String {
    let vars = same.iter().map(|u| u.var.as_str()).collect::<Vec<_>>().join(", ");
    let isnt = if same.len() == 1 { "isn't" } else { "aren't" };
    match reason {
        UnsetReason::Locked => format!("{vars} {isnt} set: secrets are locked"),
        UnsetReason::Unavailable(why) => {
            format!("{vars} {isnt} set: the secret store isn't available ({})", unavailable_reason(why))
        }
        UnsetReason::NotInStore => {
            let named = same.iter().map(|u| format!("{} (secret `{}` doesn't exist)", u.var, u.secret)).collect::<Vec<_>>();
            format!("{} {isnt} set", named.join(", "))
        }
        UnsetReason::Unreadable(cause) => {
            let named = same.iter().map(|u| format!("{} (secret `{}`)", u.var, u.secret)).collect::<Vec<_>>();
            format!("{} {isnt} set: the secret couldn't be read ({cause})", named.join(", "))
        }
    }
}

/// What a zone's waiting overlay says (OpenSpec change
/// `secrets-editors-and-global-switch`, decision 3): a title, and a line
/// naming the variables it waits for and why. Never a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingText {
    pub title: &'static str,
    pub description: String,
}

/// What a waiting overlay offers: its one action, or none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitAction {
    /// Locked: Unlock, [`crate::secrets::Secrets::ask_unlock`].
    Unlock,
    /// No store, for a reason that can pass: Check again,
    /// [`crate::secrets::Secrets::ask_recheck`].
    CheckAgain,
    /// An unlock is in progress.
    None,
}

impl WaitAction {
    /// The action's button label, if it has one.
    pub fn label(self) -> Option<&'static str> {
        match self {
            Self::Unlock => Some("Unlock"),
            Self::CheckAgain => Some("Check again"),
            Self::None => None,
        }
    }
}

/// The action a waiting zone's overlay offers while it waits for `reason`.
pub fn wait_action(reason: &WaitReason) -> WaitAction {
    match reason {
        WaitReason::Locked => WaitAction::Unlock,
        WaitReason::Unavailable(_) => WaitAction::CheckAgain,
        WaitReason::Unlocking => WaitAction::None,
    }
}

/// The overlay's words for a start waiting for `vars`, for `reason`.
pub fn waiting_text(vars: &[EnvVar], reason: &WaitReason) -> WaitingText {
    let names = vars.iter().map(EnvVar::as_str).collect::<Vec<_>>().join(", ");
    let (title, why) = match reason {
        WaitReason::Locked => ("Waiting for secrets", "secrets are locked".to_string()),
        WaitReason::Unlocking => ("Waiting for the unlock", "an unlock is in progress".to_string()),
        WaitReason::Unavailable(why) => {
            ("The secret store isn't available", format!("the secret store isn't available ({})", unavailable_reason(why)))
        }
    };
    let verb = if vars.len() == 1 { "comes" } else { "come" };
    WaitingText { title, description: format!("{names} {verb} from a secret, and {why}. It starts once the secret can be read.") }
}

/// The dump's line for a zone that waits: `--- waiting-secrets vars=A,B
/// reason=locked|unlocking|unavailable`, which names no value.
pub fn describe_waiting(vars: &[EnvVar], reason: &WaitReason) -> String {
    let names = vars.iter().map(EnvVar::as_str).collect::<Vec<_>>().join(",");
    let reason = match reason {
        WaitReason::Locked => "locked",
        WaitReason::Unlocking => "unlocking",
        WaitReason::Unavailable(_) => "unavailable",
    };
    format!("--- waiting-secrets vars={names} reason={reason}\n")
}

/// The window warning's text.
pub fn warning_text(warning: &WindowWarning) -> String {
    match warning {
        WindowWarning::Locked(None | Some(UnlockFailure::Dismissed)) => {
            "Secrets are locked: programs that need them wait until they are unlocked".into()
        }
        WindowWarning::Locked(Some(UnlockFailure::Failed(cause))) => {
            format!("Secrets are locked (the unlock failed: {cause}): programs that need them wait until they are unlocked")
        }
        WindowWarning::Unavailable(why) if why.passes() => format!(
            "Secrets aren't available: {}; programs that need them wait until Unlock finds the store",
            unavailable_reason(why)
        ),
        WindowWarning::Unavailable(why) => {
            format!("Secrets aren't available: {}; programs start without them", unavailable_reason(why))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::names::{EnvVar, SecretName};

    fn unset(var: &str, secret: &str, reason: UnsetReason) -> Unset {
        Unset { var: EnvVar::parse(var).unwrap(), secret: SecretName::parse(secret).unwrap(), reason }
    }

    #[test]
    fn a_locked_start_names_each_variable_it_went_without() {
        let line = unset_line(&[unset("OPENAI_API_KEY", "openai", UnsetReason::Locked)]).unwrap();
        assert_eq!(line, "OPENAI_API_KEY isn't set: secrets are locked");
        let two = unset_line(&[unset("A", "a", UnsetReason::Locked), unset("B", "b", UnsetReason::Locked)]).unwrap();
        assert_eq!(two, "A, B aren't set: secrets are locked");
    }

    #[test]
    fn an_unavailable_store_says_why() {
        let line = unset_line(&[unset("GITHUB_TOKEN", "github", UnsetReason::Unavailable(Unavailable::NoSecretService))]).unwrap();
        assert_eq!(
            line,
            "GITHUB_TOKEN isn't set: the secret store isn't available (no program provides the Secret Service)"
        );
    }

    #[test]
    fn a_missing_secret_names_the_variable_and_the_secret() {
        let line = unset_line(&[unset("OPENAI_API_KEY", "openai", UnsetReason::NotInStore)]).unwrap();
        assert_eq!(line, "OPENAI_API_KEY (secret `openai` doesn't exist) isn't set");
        let mixed = unset_line(&[
            unset("A", "a", UnsetReason::NotInStore),
            unset("B", "b", UnsetReason::Unreadable("re-set it".into())),
        ])
        .unwrap();
        assert_eq!(mixed, "A (secret `a` doesn't exist) isn't set; B (secret `b`) isn't set: the secret couldn't be read (re-set it)");
        assert_eq!(unset_line(&[]), None);
    }

    /// The overlay names each variable and why, and its action follows the
    /// reason alone (`secrets`' "The waiting overlay").
    #[test]
    fn the_waiting_overlay_names_the_variables_and_offers_the_action_of_its_reason() {
        let vars = [EnvVar::parse("OPENAI_API_KEY").unwrap(), EnvVar::parse("GITHUB_TOKEN").unwrap()];
        let locked = waiting_text(&vars, &WaitReason::Locked);
        assert_eq!(locked.title, "Waiting for secrets");
        assert!(locked.description.starts_with("OPENAI_API_KEY, GITHUB_TOKEN come from a secret"), "{}", locked.description);
        assert!(locked.description.contains("secrets are locked"), "{}", locked.description);
        assert_eq!(wait_action(&WaitReason::Locked), WaitAction::Unlock);
        let one = waiting_text(&vars[..1], &WaitReason::Unlocking);
        assert!(one.description.starts_with("OPENAI_API_KEY comes from"), "{}", one.description);
        assert!(one.description.contains("unlock is in progress"), "{}", one.description);
        assert_eq!(wait_action(&WaitReason::Unlocking), WaitAction::None);
        assert_eq!(WaitAction::None.label(), None);
        assert_eq!(describe_waiting(&vars, &WaitReason::Locked), "--- waiting-secrets vars=OPENAI_API_KEY,GITHUB_TOKEN reason=locked\n");
        let gone = WaitReason::Unavailable(Unavailable::NoSecretService);
        let text = waiting_text(&vars, &gone);
        assert!(text.description.contains("no program provides the Secret Service"), "{}", text.description);
        assert_eq!(wait_action(&gone), WaitAction::CheckAgain);
        assert_eq!((WaitAction::Unlock.label(), WaitAction::CheckAgain.label()), (Some("Unlock"), Some("Check again")));
    }

    #[test]
    fn the_window_warning_says_locked_or_why_there_is_no_store() {
        assert_eq!(
            warning_text(&WindowWarning::Locked(Some(UnlockFailure::Dismissed))),
            "Secrets are locked: programs that need them wait until they are unlocked"
        );
        assert_eq!(warning_text(&WindowWarning::Locked(None)), warning_text(&WindowWarning::Locked(Some(UnlockFailure::Dismissed))));
        let failed = warning_text(&WindowWarning::Locked(Some(UnlockFailure::Failed("bus".into()))));
        assert!(failed.contains("the unlock failed: bus"), "{failed}");
        let hello = warning_text(&WindowWarning::Unavailable(Unavailable::NoWindowsHello));
        assert!(hello.contains("Windows Hello"), "{hello}");
        let service = warning_text(&WindowWarning::Unavailable(Unavailable::NoSecretService));
        assert!(service.contains("Secret Service") && service.contains("Unlock finds"), "{service}");
        let none = warning_text(&WindowWarning::Unavailable(Unavailable::Unsupported));
        assert!(!none.contains("Unlock"), "{none}");
    }
}
