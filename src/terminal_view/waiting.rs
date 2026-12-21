//! The overlay of a zone whose program waits for its secrets (OpenSpec
//! change `secrets-editors-and-global-switch`, decision 3): a `brindle-ui`
//! `Empty` with a lock, the variables it waits for and why, and the one
//! action the reason offers (Unlock, or Check again), as the model says
//! them ([`notices::waiting_text`], [`notices::wait_action`]). A terminal
//! and an agent zone show the same one. It composes components and sets
//! no styling (`design R5`), and shows no value: it never has one.

use gpui::{AnyElement, ClickEvent, IntoElement as _, ParentElement as _};

use brindle_ui::{Button, Empty, HitTargetExt as _, Icon};

use crate::pointer_hook::HitName;
use crate::secrets::notices::{self, WaitAction};
use crate::secrets::{Secrets, WaitingFor};

/// The overlay's button: the pointer steps name it `@unlock-waiting`, apart
/// from the window warning's `@unlock-secrets`, which shows beside it.
const ACTION: &str = "secrets-waiting-action";

/// The overlay for a start that waits as `waiting` says.
pub fn overlay(waiting: &WaitingFor) -> AnyElement {
    let text = notices::waiting_text(&waiting.vars, &waiting.reason);
    let action = notices::wait_action(&waiting.reason);
    let button = action.label().map(|label| {
        Button::new(ACTION, label)
            .on_click(move |_: &ClickEvent, _, cx| match action {
                WaitAction::Unlock => Secrets::ask_unlock(cx),
                WaitAction::CheckAgain => Secrets::ask_recheck(cx),
                WaitAction::None => {}
            })
            .hit_target(HitName::UnlockWaiting.to_string())
    });
    Empty::new(text.title).icon(Icon::Lock).description(text.description).children(button).into_any_element()
}
