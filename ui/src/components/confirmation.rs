//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/confirmation
//!
//! `Confirmation`: AI Elements' confirmation, an inline request asking the
//! person to approve something (a tool call's permission).
//!
//! While [`ConfirmationState::Requested`] it is an outline [`Item`] at the
//! small size: a `shield-check` media icon, the title, an optional
//! description, the owner's children (a detail) in its content, and one
//! small button per action the owner gives, in its order, each a keyboard
//! stop through the focus handle the owner passes (enter, space or a
//! primary click activates it) and asking the owner for its action by key
//! (`on_action`). With a detail the actions sit in the item's footer under
//! it (gap G3). Once the owner marks it answered it is a
//! [`TraceLine`](crate::TraceLine): `shield-check` and the chosen action's
//! label as its description when accepted, `shield-x` and the label when
//! rejected, `shield-x` and "Cancelled" when it was withdrawn.
//!
//! Brindle addition (agents-zone-attention): `ConfirmationTone::Destructive`,
//! a pending request's warning icon, tint and destructive border.
//!
//! The owner keys each action ([`ItemKey`]), so a press names the action
//! the person saw even when the list is rebuilt.
//!
//! An action may carry a description (what it does, in plain text) and be
//! disabled (drawn muted, no stop, asking nothing). When any action has a
//! description, the actions stack, each with its description under it,
//! instead of sitting in one row.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, Window, div, prelude::FluentBuilder as _, rems,
};

use crate::components::item::{Item, ItemSize, ItemVariant};
use crate::components::trace::{TraceIcon, TraceLine};
use crate::components::{Button, ItemKey};
use crate::icon::Icon;
use crate::style::{ButtonSize, ButtonVariant};
use crate::theme::{ActiveTheme, Tokens};

/// How a requested confirmation reads: plain, or as a risk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConfirmationTone {
    /// An alert's frame on the card.
    #[default]
    Default,
    /// shadcn's destructive alert while requested: a warning icon in
    /// `destructive` before the title, the frame tinted
    /// (`destructive_tint`) with a `destructive` border. Answered, it reads
    /// as the default tone, so a conversation's history doesn't keep
    /// warning.
    Destructive,
}

/// What a confirmation's frame draws: the warning icon, its background
/// and its border.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConfirmationFrame {
    pub warning: bool,
    pub background: Hsla,
    pub border: Hsla,
}

/// The frame of a confirmation of `tone` in `state`, from `t`: the
/// destructive look only while requested.
pub fn confirmation_frame(
    tone: ConfirmationTone,
    state: &ConfirmationState,
    t: &Tokens,
) -> ConfirmationFrame {
    match (tone, state.outcome()) {
        (ConfirmationTone::Destructive, None) => ConfirmationFrame {
            warning: true,
            background: t.destructive_tint,
            border: t.destructive,
        },
        (ConfirmationTone::Default, _) | (ConfirmationTone::Destructive, Some(_)) => {
            ConfirmationFrame {
                warning: false,
                background: t.card,
                border: t.border,
            }
        }
    }
}

/// Where a confirmation is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmationState {
    /// Waiting for an answer: the buttons show.
    Requested,
    /// Approved with the action labelled `label`.
    Accepted { label: SharedString },
    /// Refused with the action labelled `label`.
    Rejected { label: SharedString },
    /// Withdrawn before an answer.
    Cancelled,
}

impl ConfirmationState {
    /// What an answered confirmation shows: an icon and a label. `None`
    /// while requested.
    pub fn outcome(&self) -> Option<(Icon, SharedString)> {
        match self {
            ConfirmationState::Requested => None,
            ConfirmationState::Accepted { label } => Some((Icon::ShieldCheck, label.clone())),
            ConfirmationState::Rejected { label } => Some((Icon::ShieldX, label.clone())),
            ConfirmationState::Cancelled => Some((Icon::ShieldX, "Cancelled".into())),
        }
    }
}

/// One of a confirmation's actions.
pub struct ConfirmationAction {
    pub key: ItemKey,
    pub label: SharedString,
    pub variant: ButtonVariant,
    pub focus: Option<FocusHandle>,
    pub description: Option<SharedString>,
    pub disabled: bool,
}

impl ConfirmationAction {
    /// An outline button keyed by its label.
    pub fn new(label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self {
            key: ItemKey::new(label.clone()),
            label,
            variant: ButtonVariant::Outline,
            focus: None,
            description: None,
            disabled: false,
        }
    }

    /// Plain text shown under the button, saying what it does.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// A disabled action is drawn muted, is no stop and asks nothing.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn key(mut self, key: impl Into<ItemKey>) -> Self {
        self.key = key.into();
        self
    }

    /// The button's variant (`Default` for the action to take first).
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// The handle that makes the button a keyboard stop.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }
}

type OnAction = Rc<dyn Fn(&ItemKey, &mut Window, &mut App) + 'static>;

/// Whether the actions stack, each with its description under it: when
/// any has one. Otherwise they sit in one row at the end.
pub fn actions_stack(actions: &[ConfirmationAction]) -> bool {
    actions.iter().any(|action| action.description.is_some())
}

#[derive(IntoElement)]
pub struct Confirmation {
    id: ElementId,
    title: SharedString,
    description: Option<SharedString>,
    state: ConfirmationState,
    tone: ConfirmationTone,
    actions: Vec<ConfirmationAction>,
    on_action: Option<OnAction>,
    children: Vec<AnyElement>,
}

impl Confirmation {
    /// `id` is unique among the confirmations of one list.
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        state: ConfirmationState,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: None,
            state,
            tone: ConfirmationTone::Default,
            actions: Vec::new(),
            on_action: None,
            children: Vec::new(),
        }
    }

    /// How it reads while requested ([`ConfirmationTone`]); its actions
    /// keep the variants the owner gives them.
    pub fn tone(mut self, tone: ConfirmationTone) -> Self {
        self.tone = tone;
        self
    }

    /// Muted words under the title, saying what is asked.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn action(mut self, action: ConfirmationAction) -> Self {
        self.actions.push(action);
        self
    }

    /// Called with the pressed action's key.
    pub fn on_action(
        mut self,
        on_action: impl Fn(&ItemKey, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_action = Some(Rc::new(on_action));
        self
    }
}

/// Children go under the title (what is asked about, in detail).
impl ParentElement for Confirmation {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Confirmation {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let frame = confirmation_frame(self.tone, &self.state, &t);
        // Answered: a trace line, the shield and the outcome.
        if let Some((icon, label)) = self.state.outcome() {
            return div()
                .id(self.id)
                .debug_selector(|| "confirmation-outcome".into())
                .w_full()
                .min_w_0()
                .child(TraceLine::new(TraceIcon::Icon(icon), self.title).description(label))
                .into_any_element();
        }
        let stacked = actions_stack(&self.actions);
        let muted = t.muted_foreground;
        let on_action = self.on_action;
        let buttons = self.actions.into_iter().enumerate().map(|(ix, action)| {
            let id = ElementId::NamedInteger("confirmation-action".into(), ix as u64);
            let mut button = Button::new(id, action.label)
                .variant(action.variant)
                .size(ButtonSize::Sm)
                .disabled(action.disabled);
            if let Some(handle) = action.focus.as_ref().filter(|_| !action.disabled) {
                button = button.focus(handle);
            }
            if let Some(on_action) = on_action.clone().filter(|_| !action.disabled) {
                let key = action.key;
                button = button.on_click(move |_, window, cx| on_action(&key, window, cx));
            }
            // Stacked, each action is as wide as the item (a definite
            // width), its button at the button's own width and its
            // description wrapping at the action's (the wrapping text
            // pitfall: never at a measure of its own).
            div()
                .debug_selector(move || format!("confirmation-action-{ix}"))
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                .when(stacked, |d| d.w_full().items_start())
                .child(
                    div()
                        .debug_selector(move || format!("confirmation-button-{ix}"))
                        .child(button),
                )
                .when_some(action.description, |d, description| {
                    d.child(
                        div()
                            .debug_selector(move || format!("confirmation-description-{ix}"))
                            .w_full()
                            .text_size(rems(0.75))
                            .text_color(muted)
                            .whitespace_normal()
                            .child(description),
                    )
                })
        });
        let (icon, color) = if frame.warning {
            (Icon::TriangleAlert, Some(t.destructive))
        } else {
            (Icon::ShieldCheck, None)
        };
        let has_detail = !self.children.is_empty();
        let mut item = Item::new()
            .variant(ItemVariant::Outline)
            .size(ItemSize::Sm)
            .media(icon, color)
            .title(self.title)
            .surface(
                frame.warning.then_some(frame.background),
                frame.warning.then_some(frame.border),
            )
            .debug_selector(if frame.warning {
                "confirmation-destructive"
            } else {
                "confirmation"
            })
            .children(self.children);
        if let Some(description) = self.description {
            item = item.description(description);
        }
        // Described actions stack in the footer, each with its words; a
        // detail puts the actions in the footer under it (G3).
        let item = if stacked {
            item.footer(true).action(
                div()
                    .debug_selector(|| "confirmation-actions".into())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .w_full()
                    .children(buttons),
            )
        } else {
            buttons.fold(item.footer(has_detail), |item, button| item.action(button))
        };
        div()
            .id(self.id)
            .w_full()
            .min_w_0()
            .child(item)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{Context, Focusable, Render, px};

    use super::*;
    use crate::test_support;

    #[test]
    fn answered_shows_the_outcome() {
        assert_eq!(ConfirmationState::Requested.outcome(), None);
        assert_eq!(
            ConfirmationState::Accepted {
                label: "Allow once".into()
            }
            .outcome(),
            Some((Icon::ShieldCheck, "Allow once".into()))
        );
        assert_eq!(
            ConfirmationState::Rejected {
                label: "Reject".into()
            }
            .outcome(),
            Some((Icon::ShieldX, "Reject".into()))
        );
        assert_eq!(
            ConfirmationState::Cancelled.outcome(),
            Some((Icon::ShieldX, "Cancelled".into()))
        );
    }

    #[test]
    fn the_destructive_tone_draws_only_while_requested() {
        let t = Tokens::neutral_light();
        let requested = ConfirmationState::Requested;
        let rejected = ConfirmationState::Rejected {
            label: "Reject".into(),
        };
        let plain = ConfirmationFrame {
            warning: false,
            background: t.card,
            border: t.border,
        };
        assert_eq!(
            confirmation_frame(ConfirmationTone::Default, &requested, &t),
            plain
        );
        assert_eq!(
            confirmation_frame(ConfirmationTone::Destructive, &requested, &t),
            ConfirmationFrame {
                warning: true,
                background: t.destructive_tint,
                border: t.destructive
            }
        );
        for answered in [
            rejected,
            ConfirmationState::Accepted {
                label: "Allow".into(),
            },
            ConfirmationState::Cancelled,
        ] {
            assert_eq!(
                confirmation_frame(ConfirmationTone::Destructive, &answered, &t),
                plain,
                "{answered:?}"
            );
            assert_eq!(
                confirmation_frame(ConfirmationTone::Default, &answered, &t),
                plain,
                "{answered:?}"
            );
        }
    }

    struct Toned {
        state: ConfirmationState,
    }

    impl Render for Toned {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(400.)).child(
                Confirmation::new("permission", "Run cargo test?", self.state.clone())
                    .tone(ConfirmationTone::Destructive)
                    .action(ConfirmationAction::new("Reject").key("reject"))
                    .action(
                        ConfirmationAction::new("Allow once")
                            .key("allow")
                            .variant(ButtonVariant::Destructive),
                    ),
            )
        }
    }

    /// The spec's "Destructive tone" and "Destructive tone once answered":
    /// requested, the warning icon sits before the title inside the tinted
    /// frame; rejected, neither is drawn.
    #[test]
    fn a_destructive_confirmation_warns_until_answered() {
        let mut app = test_support::app();
        let (host, cx) = app.add_window_view(|_, _| Toned {
            state: ConfirmationState::Requested,
        });
        cx.run_until_parked();
        let frame = cx
            .debug_bounds("confirmation-destructive")
            .expect("the tinted frame");
        let icon = cx.debug_bounds("item-media").expect("the warning icon");
        let actions = cx.debug_bounds("item-actions").expect("the buttons");
        assert!(
            icon.left() > frame.left() && icon.right() <= actions.left(),
            "{icon:?} in {frame:?}, before {actions:?}"
        );
        cx.update(|_, cx| {
            host.update(cx, |host, cx| {
                host.state = ConfirmationState::Rejected {
                    label: "Reject".into(),
                };
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("confirmation-outcome").is_some(),
            "the outcome shows"
        );
        assert_eq!(
            cx.debug_bounds("confirmation-destructive"),
            None,
            "no icon once answered"
        );
        assert_eq!(
            cx.debug_bounds("confirmation-destructive"),
            None,
            "no tint once answered"
        );
    }

    #[test]
    fn a_description_stacks_the_actions() {
        assert!(!actions_stack(&[
            ConfirmationAction::new("Allow"),
            ConfirmationAction::new("Reject")
        ]));
        assert!(actions_stack(&[
            ConfirmationAction::new("A"),
            ConfirmationAction::new("B").description("Use a key")
        ]));
    }

    struct Described {
        first: FocusHandle,
        asked: Rc<RefCell<Vec<ItemKey>>>,
    }

    impl Focusable for Described {
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.first.clone()
        }
    }

    impl Render for Described {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let asked = self.asked.clone();
            div().w(px(400.)).child(
                Confirmation::new("login", "Log in to continue", ConfirmationState::Requested)
                    .action(
                        ConfirmationAction::new("Log in with Google")
                            .key("google")
                            .focus(&self.first),
                    )
                    .action(
                        ConfirmationAction::new("API Key")
                            .key("key")
                            .description("Use an API key"),
                    )
                    .action(
                        ConfirmationAction::new("Terminal")
                            .key("terminal")
                            .description("unavailable")
                            .disabled(true),
                    )
                    .on_action(move |key, _, _| asked.borrow_mut().push(key.clone())),
            )
        }
    }

    /// The spec's "Action descriptions": each description sits under its
    /// button, the actions stack in the owner's order, and a disabled one
    /// asks nothing when clicked.
    #[test]
    fn described_actions_stack_and_a_disabled_one_asks_nothing() {
        let mut app = test_support::app();
        let asked = Rc::new(RefCell::new(Vec::new()));
        let asked2 = asked.clone();
        let (_, cx) = app.add_window_view(move |_, cx| Described {
            first: cx.focus_handle(),
            asked: asked2,
        });
        cx.run_until_parked();
        let first = cx
            .debug_bounds("confirmation-action-0")
            .expect("the first action");
        let second = cx
            .debug_bounds("confirmation-action-1")
            .expect("the second action");
        let third = cx
            .debug_bounds("confirmation-action-2")
            .expect("the third action");
        let description = cx
            .debug_bounds("confirmation-description-1")
            .expect("its description");
        assert!(
            first.bottom() <= second.top() && second.bottom() <= third.top(),
            "stacked in order"
        );
        assert!(
            description.top() >= second.top() && description.bottom() <= second.bottom(),
            "under its button"
        );
        cx.simulate_click(
            second.origin + gpui::point(px(4.), px(4.)),
            gpui::Modifiers::none(),
        );
        assert_eq!(*asked.borrow(), [ItemKey::from("key")]);
        cx.simulate_click(
            third.origin + gpui::point(px(4.), px(4.)),
            gpui::Modifiers::none(),
        );
        assert_eq!(
            *asked.borrow(),
            [ItemKey::from("key")],
            "a disabled action asks nothing"
        );
    }

    /// Stacked actions in a 240px confirmation, the second with a
    /// description much longer than that.
    struct Narrow;

    const LONG: &str = "the login can't be run through `cmd /c`, so run it in a terminal of your own and come back";

    impl Render for Narrow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .debug_selector(|| "one-line".into())
                        .text_size(rems(0.75))
                        .child("x"),
                )
                .child(
                    div().w(px(240.)).child(
                        Confirmation::new(
                            "login",
                            "Log in to continue",
                            ConfirmationState::Requested,
                        )
                        .action(ConfirmationAction::new("Log in with Google").key("google"))
                        .action(
                            ConfirmationAction::new("Terminal")
                                .key("terminal")
                                .description(LONG),
                        ),
                    ),
                )
        }
    }

    /// A long description wraps at the confirmation's width (inside its
    /// border and px-4), over several lines, and each button keeps its own
    /// width.
    #[test]
    fn a_long_description_wraps_at_the_confirmations_width() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Narrow);
        cx.run_until_parked();
        let line = cx.debug_bounds("one-line").expect("drawn");
        let description = cx
            .debug_bounds("confirmation-description-1")
            .expect("drawn");
        let google = cx.debug_bounds("confirmation-button-0").expect("drawn");
        let terminal = cx.debug_bounds("confirmation-button-1").expect("drawn");
        let inside = (px(1. + 16.), px(240. - 1. - 16.));
        assert_eq!(
            (description.left(), description.right()),
            inside,
            "{description:?}"
        );
        assert!(
            description.size.height >= line.size.height * 3.,
            "{description:?} isn't wrapped"
        );
        assert!(
            description.top() >= terminal.bottom(),
            "{description:?} under {terminal:?}"
        );
        // Each button at its own width, from the start: Terminal is
        // narrower than Log in with Google.
        assert_eq!(
            (google.left(), terminal.left()),
            (inside.0, inside.0),
            "{google:?} {terminal:?}"
        );
        assert!(google.right() < inside.1, "{google:?} stretched");
        assert!(
            terminal.size.width < google.size.width,
            "{terminal:?} {google:?}"
        );
    }

    struct Host {
        state: ConfirmationState,
        allow: FocusHandle,
        reject: FocusHandle,
        asked: Rc<RefCell<Vec<ItemKey>>>,
        footer_drawn: Rc<RefCell<Vec<&'static str>>>,
    }

    impl Focusable for Host {
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.allow.clone()
        }
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let asked = self.asked.clone();
            div().w(px(400.)).child(
                Confirmation::new("permission", "Run `cargo test`?", self.state.clone())
                    .action(
                        ConfirmationAction::new("Allow once")
                            .key("allow")
                            .variant(ButtonVariant::Default)
                            .focus(&self.allow),
                    )
                    .action(
                        ConfirmationAction::new("Reject")
                            .key("reject")
                            .focus(&self.reject),
                    )
                    .on_action(move |key, _, _| asked.borrow_mut().push(key.clone()))
                    .child({
                        let drawn = self.footer_drawn.clone();
                        let state = self.state.clone();
                        gpui::canvas(
                            |_, _, _| {},
                            move |_, _, _, _| {
                                drawn.borrow_mut().push(if state.outcome().is_some() {
                                    "answered"
                                } else {
                                    "requested"
                                })
                            },
                        )
                        .h(px(1.))
                    }),
            )
        }
    }

    /// The spec's "Requested" and "Answered": space on the focused Reject
    /// asks for it, a click on Allow once for that; answered, the outcome
    /// shows and no buttons.
    #[test]
    fn requested_then_answered() {
        let mut app = test_support::app();
        let asked = Rc::new(RefCell::new(Vec::new()));
        let drawn = Rc::new(RefCell::new(Vec::new()));
        let (asked2, drawn2) = (asked.clone(), drawn.clone());
        let (host, cx) = app.add_window_view(move |_, cx| Host {
            state: ConfirmationState::Requested,
            allow: cx.focus_handle(),
            reject: cx.focus_handle(),
            asked: asked2,
            footer_drawn: drawn2,
        });
        cx.run_until_parked();
        cx.debug_bounds("item-actions").expect("the buttons show");
        let allow = cx
            .debug_bounds("confirmation-action-0")
            .expect("Allow once shows");
        let reject_button = cx
            .debug_bounds("confirmation-action-1")
            .expect("Reject shows");
        assert!(
            allow.right() <= reject_button.left(),
            "in the owner's order"
        );
        let reject = host.read_with(cx, |host, _| host.reject.clone());
        cx.update(|window, _| reject.focus(window));
        cx.run_until_parked();
        cx.simulate_keystrokes("space");
        assert_eq!(*asked.borrow(), [ItemKey::from("reject")]);
        cx.simulate_click(allow.center(), gpui::Modifiers::none());
        assert_eq!(
            *asked.borrow(),
            [ItemKey::from("reject"), ItemKey::from("allow")]
        );
        drawn.borrow_mut().clear();
        cx.update(|_, cx| {
            host.update(cx, |host, cx| {
                host.state = ConfirmationState::Accepted {
                    label: "Allow once".into(),
                };
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(
            drawn.borrow().is_empty(),
            "answered, one trace line: the detail goes"
        );
        let outcome = cx
            .debug_bounds("confirmation-outcome")
            .expect("the outcome shows");
        assert!(outcome.size.width > px(0.));
        // No buttons: space on the old handle asks nothing.
        cx.update(|window, _| reject.focus(window));
        cx.simulate_keystrokes("space");
        cx.simulate_click(allow.center(), gpui::Modifiers::none());
        assert_eq!(asked.borrow().len(), 2);
    }
}
