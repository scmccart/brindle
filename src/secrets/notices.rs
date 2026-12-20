//! What secrets say (OpenSpec change `env-secrets`, decision 7): the line
//! naming the variables a start went without and why, and the window
//! warning. They name variables and secrets, never a value.
//!
//! Pure.

use super::lock::{Unavailable, UnlockFailure, WindowWarning};
use super::plan::{Unset, UnsetReason};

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

/// The window warning's text.
pub fn warning_text(warning: &WindowWarning) -> String {
    match warning {
        WindowWarning::Locked(None | Some(UnlockFailure::Dismissed)) => {
            "Secrets are locked: programs start without them until they are unlocked".into()
        }
        WindowWarning::Locked(Some(UnlockFailure::Failed(cause))) => {
            format!("Secrets are locked (the unlock failed: {cause}): programs start without them until they are unlocked")
        }
        WindowWarning::Unavailable(why) if why.passes() => format!(
            "Secrets aren't available: {}; programs start without them until a start or Unlock finds the store",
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

    #[test]
    fn the_window_warning_says_locked_or_why_there_is_no_store() {
        assert_eq!(
            warning_text(&WindowWarning::Locked(Some(UnlockFailure::Dismissed))),
            "Secrets are locked: programs start without them until they are unlocked"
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
