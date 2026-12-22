//! The overlay of a zone whose program waits to start (OpenSpec changes
//! `secrets-editors-and-global-switch`, decision 3, and
//! `windows-env-from-registry`, decision 4): a `brindle-ui` `Empty` with an
//! icon, what it waits for and why, and the one action the reason offers
//! (Unlock, or Check again), as the model says them ([`Waiting::text`],
//! [`Waiting::action`]). A terminal and an agent zone show the same one,
//! for secrets and for the base environment. It composes components and sets
//! no styling (`design R5`), and shows no value: it never has one.

use gpui::{AnyElement, ClickEvent, IntoElement as _, ParentElement as _};

use brindle_ui::{Button, Empty, HitTargetExt as _, Icon};

use crate::pointer_hook::HitName;
use crate::secrets::Secrets;
use crate::terminal::start_base::BaseWaits;
use crate::terminal::start_wait::{Press, Waiting};

/// The overlay's button: the pointer steps name it `@unlock-waiting`, apart
/// from the window warning's `@unlock-secrets`, which shows beside it. A
/// zone shows one wait at a time, so the name is the same whatever it waits
/// for.
const ACTION: &str = "secrets-waiting-action";

/// The overlay for a start that waits as `waiting` says.
pub fn overlay(waiting: &Waiting) -> AnyElement {
    let text = waiting.text();
    let (label, press) = waiting.action();
    let icon = match waiting {
        Waiting::Secrets(_) => Icon::Lock,
        Waiting::Base(_) => Icon::TriangleAlert,
    };
    let button = label.map(|label| {
        Button::new(ACTION, label)
            .on_click(move |_: &ClickEvent, _, cx| match press {
                Press::Unlock => Secrets::ask_unlock(cx),
                Press::RecheckSecrets => Secrets::ask_recheck(cx),
                Press::RecheckBase => BaseWaits::ask_recheck(cx),
                Press::Nothing => {}
            })
            .hit_target(HitName::UnlockWaiting.to_string())
    });
    Empty::new(text.title).icon(icon).description(text.description).children(button).into_any_element()
}
