//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/confirmation
//!
//! `Confirmation`: AI Elements' confirmation, an inline request asking the
//! person to approve something (a tool call's permission).
//!
//! While [`ConfirmationState::Requested`] it is an outline [`Item`] at the
//! small size: the owner's media icon (`.icon`, `shield-check` unless given), the title, an optional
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
//! Brindle addition (G50): `Confirmation::label_below`, an answered request's
//! label on a line of its own below the title, wrapped and never cut (the
//! rules that answered it).
//!
//! The owner keys each action ([`ItemKey`]), so a press names the action
//! the person saw even when the list is rebuilt.
//!
//! A double click asks once: the second click of a run asks nothing, since
//! an answered request may leave the list and bring another one's button
//! under the pointer (OpenSpec change `agents-breadcrumb-menus`). Slower
//! clicks are the owner's to judge, from where each frame put the buttons
//! ([`Confirmation::on_placed`]): a press it holds back
//! ([`Confirmation::holds_back`]) goes nowhere (OpenSpec change
//! `agents-moved-request-guard`).
//!
//! An action's label wraps (G43, OpenSpec change `agents-permission-looks`):
//! on as many lines as it takes up to [`ACTION_LINES`], never wider than the
//! row, short ones side by side as before. shadcn's `Button` is
//! `whitespace-nowrap`, so a long one ran out of its border at both ends. A
//! label is cut when the font and the width it is drawn in make it need more
//! lines ([`Cut`], not an estimate from its characters). Then the
//! confirmation draws the label whole as a line of its own in its detail,
//! above what the owner puts there ([`in_full`]), so nothing depends on a
//! hover; its tooltip repeats it up to [`TIP_LEN`] characters, and a screen
//! reader reads it whole, since the button is named by its text. The owner
//! gives a label on one line: it is drawn as it is given.
//!
//! An action may be disabled (drawn muted, no stop, asking nothing). The
//! described, stacked actions the login row used are gone: the login is a
//! questionnaire on [`RadioGroup`](crate::RadioGroup) (G1).

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Point, RenderOnce, SharedString, Styled, Window, canvas, div,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::components::item::{Item, ItemSize, ItemVariant};
use crate::components::trace::{TraceIcon, TraceLine};
use crate::components::tooltip::{Tooltip, TooltipFor as _};
use crate::components::{Button, Cut, ItemKey, TraceText};
use crate::icon::Icon;
use crate::primitives::hit_targets::HitTargetExt;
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
pub fn confirmation_frame(tone: ConfirmationTone, state: &ConfirmationState, t: &Tokens) -> ConfirmationFrame {
    match (tone, state.outcome()) {
        (ConfirmationTone::Destructive, None) => {
            ConfirmationFrame { warning: true, background: t.destructive_tint, border: t.destructive }
        }
        (ConfirmationTone::Default, _) | (ConfirmationTone::Destructive, Some(_)) => {
            ConfirmationFrame { warning: false, background: t.card, border: t.border }
        }
    }
}

/// The media icon of a requested confirmation: the owner's (`shield-check`
/// unless it gives one, OpenSpec change `agents-ui-reference-gaps`), or the
/// warning icon over it in the destructive tone.
pub fn confirmation_icon(frame: &ConfirmationFrame, owner: Icon) -> Icon {
    if frame.warning { Icon::TriangleAlert } else { owner }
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
    pub disabled: bool,
    /// The label is only the start of what the agent sent (its end was
    /// dropped at a bound), so it is said above with words that don't claim
    /// it is whole ([`in_full`]).
    pub incomplete: bool,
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
            disabled: false,
            incomplete: false,
        }
    }

    /// Marks the label as the start of a longer text: it is said above in
    /// the detail whether or not its button cut it.
    pub fn incomplete(mut self, incomplete: bool) -> Self {
        self.incomplete = incomplete;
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

/// The most lines an action's label shows; the last is cut with an
/// ellipsis. Codex's longest, of 198 characters, shows whole at the width of
/// a small window.
pub const ACTION_LINES: usize = 6;

/// The most characters of a label its tooltip holds (cut with an ellipsis);
/// the button's name, read by a screen reader, is whole.
pub const TIP_LEN: usize = 800;

/// The tooltip of an action reading `label`, which is `cut` at its last
/// line: the label, up to [`TIP_LEN`] characters. A label that is whole on
/// its button has none.
pub fn action_tip(label: &str, cut: bool) -> Option<SharedString> {
    if !cut {
        return None;
    }
    let tip: String = match label.char_indices().nth(TIP_LEN) {
        Some((end, _)) => label[..end].chars().chain(['\u{2026}']).collect(),
        None => label.to_string(),
    };
    Some(tip.into())
}

/// The line that says a cut label whole, in the detail above the owner's
/// children.
///
/// A label the owner has only the start of (`incomplete`) says so instead,
/// since nobody who reads it has read all of it.
pub fn in_full(label: &str, incomplete: bool) -> SharedString {
    match incomplete {
        true => format!("Option (the rest of it isn't kept): {label}").into(),
        false => format!("Option, in full: {label}").into(),
    }
}

type OnAction = Rc<dyn Fn(&ItemKey, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Confirmation {
    id: ElementId,
    title: SharedString,
    description: Option<SharedString>,
    spoken: Option<SharedString>,
    state: ConfirmationState,
    tone: ConfirmationTone,
    icon: Icon,
    label_below: bool,
    actions: Vec<ConfirmationAction>,
    on_action: Option<OnAction>,
    hit_targets: Option<KeyNamer>,
    on_placed: Option<OnPlaced>,
    holds_back: Option<HoldsBack>,
    children: Vec<AnyElement>,
}

/// How an owner names the buttons it keyed, as hit targets.
type KeyNamer = Rc<dyn Fn(&ItemKey) -> SharedString + 'static>;

type OnPlaced = Rc<dyn Fn(&ItemKey, Bounds<Pixels>) + 'static>;
type HoldsBack = Rc<dyn Fn(Point<Pixels>, &App) -> bool + 'static>;

impl Confirmation {
    /// `id` is unique among the confirmations of one list.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, state: ConfirmationState) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: None,
            spoken: None,
            state,
            tone: ConfirmationTone::Default,
            icon: Icon::ShieldCheck,
            label_below: false,
            actions: Vec::new(),
            on_action: None,
            hit_targets: None,
            on_placed: None,
            holds_back: None,
            children: Vec::new(),
        }
    }

    /// Tells the owner where each frame paints each action's button, while
    /// it is requested, in window coordinates and unclipped. Nothing drawn
    /// changes.
    pub fn on_placed(mut self, on_placed: impl Fn(&ItemKey, Bounds<Pixels>) + 'static) -> Self {
        self.on_placed = Some(Rc::new(on_placed));
        self
    }

    /// Asks the owner, as the primary button goes down on an action,
    /// whether to hold the press back (a request that has only just come
    /// under the pointer). One held back goes nowhere: it asks for nothing,
    /// and nothing takes focus from it. Enter, space, and assistive
    /// technology are never held back.
    pub fn holds_back(mut self, holds_back: impl Fn(Point<Pixels>, &App) -> bool + 'static) -> Self {
        self.holds_back = Some(Rc::new(holds_back));
        self
    }

    /// Records each action's button, while it is requested, as a hit
    /// target under the name `name` gives its key (`primitives::hit_targets`,
    /// test instrumentation: nothing drawn changes). Without it, none is.
    pub fn hit_targets(mut self, name: impl Fn(&ItemKey) -> SharedString + 'static) -> Self {
        self.hit_targets = Some(Rc::new(name));
        self
    }

    /// How it reads while requested ([`ConfirmationTone`]); its actions
    /// keep the variants the owner gives them.
    pub fn tone(mut self, tone: ConfirmationTone) -> Self {
        self.tone = tone;
        self
    }

    /// The media icon while requested, such as the tool call's (`terminal`
    /// for a command); `shield-check` unless given. The destructive tone's
    /// warning icon takes its place.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = icon;
        self
    }

    /// Once answered, whether its label stands on a line of its own below
    /// the title, wrapped ([`TraceLine::below`]), and not after the title on
    /// one line: a label that isn't an action's and may be long.
    pub fn label_below(mut self, below: bool) -> Self {
        self.label_below = below;
        self
    }

    /// What the detail in its children reads to a screen reader, as the
    /// alert's text while requested (a code block's text is no node of its
    /// own). Nothing drawn changes.
    pub fn spoken(mut self, text: Option<SharedString>) -> Self {
        self.spoken = text;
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
    pub fn on_action(mut self, on_action: impl Fn(&ItemKey, &mut Window, &mut App) + 'static) -> Self {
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

/// A requested confirmation's node: an alert named by its title, the
/// description its description.
pub fn confirmation_semantics(title: &SharedString, description: Option<&SharedString>) -> Semantics {
    Semantics::new(Role::Alert).name(title.clone()).maybe_description(description.cloned())
}

/// Whether `event` presses an action: any press but a double click's second
/// click, or a later one of the same run. An answered request may leave the
/// owner's list, which moves another request's button under a pointer that
/// hasn't moved, and the run's next click was meant for the first. A key's
/// press, and assistive technology's, which comes as one, is always a first.
fn first_press(event: &ClickEvent) -> bool {
    event.click_count() <= 1
}

impl RenderOnce for Confirmation {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let frame = confirmation_frame(self.tone, &self.state, &t);
        // Answered: a trace line, the shield and the outcome.
        if let Some((icon, label)) = self.state.outcome() {
            let line = TraceLine::new(TraceIcon::Icon(icon), self.title);
            return div()
                .id(self.id)
                .debug_selector(|| "confirmation-outcome".into())
                .w_full()
                .min_w_0()
                .child(if self.label_below { line.below(label) } else { line.description(label) })
                .into_any_element();
        }
        let on_action = self.on_action;
        let hit_targets = self.hit_targets;
        let (on_placed, holds_back) = (self.on_placed, self.holds_back);
        // Whether each label was cut as the frame before drew it, kept by
        // the action's key between frames.
        let cuts: Vec<Cut> = self
            .actions
            .iter()
            .enumerate()
            .map(|(ix, action)| {
                // By place as well as key: options an agent keyed alike
                // each have their own.
                let id = ElementId::NamedChild(Arc::new(self.id.clone()), format!("cut-{ix}-{}", action.key.as_str()).into());
                window.use_keyed_state(id, cx, |_, _| Cut::default()).read(cx).clone()
            })
            .collect();
        let lines: Vec<AnyElement> = self
            .actions
            .iter()
            .zip(&cuts)
            .enumerate()
            .filter(|(_, (action, cut))| cut.get() || action.incomplete)
            .map(|(ix, (action, _))| {
                div()
                    .debug_selector(move || format!("confirmation-option-in-full-{ix}"))
                    .child(TraceText::new(in_full(&action.label, action.incomplete)))
                    .into_any_element()
            })
            .collect();
        let buttons = self.actions.into_iter().zip(cuts).enumerate().map(|(ix, (action, cut))| {
            let id = ElementId::NamedInteger("confirmation-action".into(), ix as u64);
            let name = hit_targets.as_ref().map(|name| name(&action.key));
            let placed = on_placed.clone().map(|on_placed| {
                let key = action.key.clone();
                canvas(|_, _, _| (), move |bounds, _, _, _| on_placed(&key, bounds)).absolute().top_0().left_0().size_full()
            });
            let holds_back = holds_back.clone();
            let tip = action_tip(&action.label, cut.get());
            let mut button = Button::new(id, action.label)
                .variant(action.variant)
                .size(ButtonSize::Sm)
                .disabled(action.disabled)
                .wrap(ACTION_LINES)
                .cut(&cut);
            if let Some(tip) = tip {
                button = button.tooltip_with(move |_, _| Tooltip::new(tip.clone()).wide());
            }
            if let Some(handle) = action.focus.as_ref().filter(|_| !action.disabled) {
                button = button.focus(handle);
            }
            if let Some(on_action) = on_action.clone().filter(|_| !action.disabled) {
                let key = action.key;
                button = button.on_click(move |event, window, cx| {
                    if first_press(event) {
                        on_action(&key, window, cx);
                    }
                });
            }
            div()
                .debug_selector(move || format!("confirmation-action-{ix}"))
                .min_w_0()
                .child(
                    div()
                        .debug_selector(move || format!("confirmation-button-{ix}"))
                        .relative()
                        // Ahead of the button's own handlers, and of every
                        // one around it but another capturing one.
                        .when_some(holds_back, |button, holds_back| {
                            button.capture_any_mouse_down(move |event, window, cx| {
                                if event.button == MouseButton::Left && holds_back(event.position, cx) {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                }
                            })
                        })
                        .child(button)
                        .children(placed)
                        .maybe_hit_target(name),
                )
        });
        let icon = confirmation_icon(&frame, self.icon);
        let color = frame.warning.then_some(t.destructive);
        let has_detail = !self.children.is_empty() || !lines.is_empty();
        let mut item = Item::new()
            .variant(ItemVariant::Outline)
            .size(ItemSize::Sm)
            .media(icon, color)
            .title(self.title.clone())
            .surface(frame.warning.then_some(frame.background), frame.warning.then_some(frame.border))
            .debug_selector(if frame.warning { "confirmation-destructive" } else { "confirmation" })
            .children(lines)
            .children(self.children);
        let semantics = confirmation_semantics(&self.title, self.description.as_ref());
        if let Some(description) = self.description {
            item = item.description(description);
        }
        // A detail puts the actions in the footer under it (G3).
        let item = buttons.fold(item.footer(has_detail), |item, button| item.action(button));
        // A request is an alert holding its buttons; an answered one is a
        // trace line, as read.
        div().id(self.id).semantics(&semantics).text_child(self.spoken).w_full().min_w_0().child(item).into_any_element()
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
            ConfirmationState::Accepted { label: "Allow once".into() }.outcome(),
            Some((Icon::ShieldCheck, "Allow once".into()))
        );
        assert_eq!(
            ConfirmationState::Rejected { label: "Reject".into() }.outcome(),
            Some((Icon::ShieldX, "Reject".into()))
        );
        assert_eq!(ConfirmationState::Cancelled.outcome(), Some((Icon::ShieldX, "Cancelled".into())));
    }

    #[test]
    fn the_destructive_tone_draws_only_while_requested() {
        let t = Tokens::neutral_light();
        let requested = ConfirmationState::Requested;
        let rejected = ConfirmationState::Rejected { label: "Reject".into() };
        let plain = ConfirmationFrame { warning: false, background: t.card, border: t.border };
        assert_eq!(confirmation_frame(ConfirmationTone::Default, &requested, &t), plain);
        assert_eq!(
            confirmation_frame(ConfirmationTone::Destructive, &requested, &t),
            ConfirmationFrame { warning: true, background: t.destructive_tint, border: t.destructive }
        );
        for answered in [rejected, ConfirmationState::Accepted { label: "Allow".into() }, ConfirmationState::Cancelled] {
            assert_eq!(confirmation_frame(ConfirmationTone::Destructive, &answered, &t), plain, "{answered:?}");
            assert_eq!(confirmation_frame(ConfirmationTone::Default, &answered, &t), plain, "{answered:?}");
        }
    }

    /// The spec's "Requested" with the `terminal` icon (OpenSpec change
    /// `agents-ui-reference-gaps`): the owner's icon shows, the destructive
    /// tone's warning icon over it, `shield-check` when none is given.
    #[test]
    fn a_requested_confirmation_shows_its_owners_icon() {
        let t = Tokens::neutral_light();
        let requested = ConfirmationState::Requested;
        let plain = confirmation_frame(ConfirmationTone::Default, &requested, &t);
        let warning = confirmation_frame(ConfirmationTone::Destructive, &requested, &t);
        assert_eq!(confirmation_icon(&plain, Icon::Terminal), Icon::Terminal);
        assert_eq!(confirmation_icon(&warning, Icon::Terminal), Icon::TriangleAlert);
        let given = Confirmation::new("c", "Run cargo test", requested.clone()).icon(Icon::Terminal);
        assert_eq!(given.icon, Icon::Terminal);
        assert_eq!(Confirmation::new("c", "Run", requested).icon, Icon::ShieldCheck);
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
                    .action(ConfirmationAction::new("Allow once").key("allow").variant(ButtonVariant::Destructive)),
            )
        }
    }

    /// The spec's "Destructive tone" and "Destructive tone once answered":
    /// requested, the warning icon sits before the title inside the tinted
    /// frame; rejected, neither is drawn.
    #[test]
    fn a_destructive_confirmation_warns_until_answered() {
        let mut app = test_support::app();
        let (host, cx) = app.add_window_view(|_, _| Toned { state: ConfirmationState::Requested });
        cx.run_until_parked();
        let frame = cx.debug_bounds("confirmation-destructive").expect("the tinted frame");
        let icon = cx.debug_bounds("item-media").expect("the warning icon");
        let actions = cx.debug_bounds("item-actions").expect("the buttons");
        assert!(icon.left() > frame.left() && icon.right() <= actions.left(), "{icon:?} in {frame:?}, before {actions:?}");
        cx.update(|_, cx| {
            host.update(cx, |host, cx| {
                host.state = ConfirmationState::Rejected { label: "Reject".into() };
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("confirmation-outcome").is_some(), "the outcome shows");
        assert_eq!(cx.debug_bounds("confirmation-destructive"), None, "no icon once answered");
        assert_eq!(cx.debug_bounds("confirmation-destructive"), None, "no tint once answered");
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
                    .action(ConfirmationAction::new("Allow once").key("allow").variant(ButtonVariant::Default).focus(&self.allow))
                    .action(ConfirmationAction::new("Reject").key("reject").focus(&self.reject))
                    .on_action(move |key, _, _| asked.borrow_mut().push(key.clone()))
                    .child({
                        let drawn = self.footer_drawn.clone();
                        let state = self.state.clone();
                        gpui::canvas(|_, _, _| {}, move |_, _, _, _| {
                            drawn.borrow_mut().push(if state.outcome().is_some() { "answered" } else { "requested" })
                        })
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
        let allow = cx.debug_bounds("confirmation-action-0").expect("Allow once shows");
        let reject_button = cx.debug_bounds("confirmation-action-1").expect("Reject shows");
        assert!(allow.right() <= reject_button.left(), "in the owner's order");
        let reject = host.read_with(cx, |host, _| host.reject.clone());
        cx.update(|window, cx| reject.focus(window, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("space");
        assert_eq!(*asked.borrow(), [ItemKey::from("reject")]);
        cx.simulate_click(allow.center(), gpui::Modifiers::none());
        assert_eq!(*asked.borrow(), [ItemKey::from("reject"), ItemKey::from("allow")]);
        drawn.borrow_mut().clear();
        cx.update(|_, cx| {
            host.update(cx, |host, cx| {
                host.state = ConfirmationState::Accepted { label: "Allow once".into() };
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(drawn.borrow().is_empty(), "answered, one trace line: the detail goes");
        let outcome = cx.debug_bounds("confirmation-outcome").expect("the outcome shows");
        assert!(outcome.size.width > px(0.));
        // No buttons: space on the old handle asks nothing.
        cx.update(|window, cx| reject.focus(window, cx));
        cx.simulate_keystrokes("space");
        cx.simulate_click(allow.center(), gpui::Modifiers::none());
        assert_eq!(asked.borrow().len(), 2);
    }

    /// A double click asks for its action once: the list under the pointer
    /// may have moved another request there by its second click. Enter,
    /// space, and an assistive press ask each time, as they carry no count.
    #[test]
    fn a_double_clicks_second_click_asks_nothing() {
        let mut app = test_support::app();
        let asked = Rc::new(RefCell::new(Vec::new()));
        let asked2 = asked.clone();
        let (host, cx) = app.add_window_view(move |_, cx| Host {
            state: ConfirmationState::Requested,
            allow: cx.focus_handle(),
            reject: cx.focus_handle(),
            asked: asked2,
            footer_drawn: Rc::default(),
        });
        cx.run_until_parked();
        let at = cx.debug_bounds("confirmation-action-0").expect("Allow once shows").center();
        let (button, modifiers) = (gpui::MouseButton::Left, gpui::Modifiers::none());
        for (click_count, want) in [(1, 1), (2, 1), (3, 1), (1, 2)] {
            cx.simulate_event(gpui::MouseDownEvent { button, position: at, modifiers, click_count, first_mouse: false });
            cx.simulate_event(gpui::MouseUpEvent { button, position: at, modifiers, click_count });
            assert_eq!(asked.borrow().len(), want, "click {click_count}");
        }
        let allow = host.read_with(cx, |host, _| host.allow.clone());
        cx.update(|window, cx| allow.focus(window, cx));
        cx.run_until_parked();
        for (key, want) in [("enter", 3), ("space", 4), ("enter", 5)] {
            cx.simulate_keystrokes(key);
            assert_eq!(asked.borrow().len(), want, "{key}");
        }
    }

    /// A confirmation 400 pixels wide with the options of a request: two
    /// short ones, Codex's long one of 198 characters, and one of 5,000.
    struct Long {
        labels: Vec<String>,
        width: f32,
        /// A key every action has, when the owner gives the same to all.
        key: Option<&'static str>,
        /// The actions whose label is not whole as it was given.
        incomplete: Vec<usize>,
    }

    impl Render for Long {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let mut confirmation = Confirmation::new("permission", "Run?", ConfirmationState::Requested);
            for (ix, label) in self.labels.iter().enumerate() {
                let key = self.key.map_or_else(|| format!("option-{ix}"), str::to_owned);
                confirmation = confirmation
                    .action(ConfirmationAction::new(label.clone()).key(key).incomplete(self.incomplete.contains(&ix)));
            }
            // With a detail, as a request has, the buttons sit in the footer.
            div().w(px(self.width)).child(confirmation.child(div().h(px(10.))))
        }
    }

    /// OpenSpec change `agents-permission-looks`: a long label wraps inside
    /// its button, which is never wider than the row; short ones stay side
    /// by side; a label of thousands of characters is cut at its last line,
    /// so the buttons after it stay in reach.
    #[test]
    fn a_long_action_wraps_and_stays_in_its_row() {
        let codex = "Yes, and don't ask again for commands that start with `Get-Content -LiteralPath \"C:\\\\Users\\\\user\\\\AppData\\\\Local\\\\brindle-capture-33aa3211\\\\cache\\\\attachments\\\\20261128-18ec3b74e239dba8\\\\1\" -Tail 5`";
        let hostile = "word ".repeat(1000);
        let mut app = test_support::app();
        let labels = vec!["No".to_string(), codex.to_string(), "Yes".to_string(), hostile.clone(), "Last".to_string()];
        let (_, cx) = app.add_window_view(move |_, _| Long { labels, width: 400., key: None, incomplete: Vec::new() });
        cx.simulate_resize(gpui::size(px(800.), px(2000.)));
        cx.run_until_parked();
        let row = cx.debug_bounds("item-actions").expect("the buttons");
        let at = |cx: &mut gpui::VisualTestContext, ix: usize| button_at(cx, ix);
        let bounds: Vec<Bounds<Pixels>> = (0..5).map(|ix| at(cx, ix)).collect();
        for (ix, button) in bounds.iter().enumerate() {
            assert!(button.left() >= row.left() && button.right() <= row.right(), "button {ix} at {button:?} runs out of its row {row:?}");
        }
        let short = bounds[0].size.height;
        assert!(bounds[1].size.height > short, "Codex's option wraps: {:?} against {short:?}", bounds[1].size.height);
        assert!(bounds[1].size.height < short * 7., "and shows in a few lines: {:?}", bounds[1].size.height);
        assert!(bounds[3].size.height < short * 7., "the 5,000 characters are cut: {:?} against {short:?}", bounds[3].size.height);
        assert!(bounds[3].size.height > bounds[1].size.height || bounds[3].size.height >= short * 3., "the hostile one fills its lines: {:?}", bounds[3].size.height);
        // The one after the hostile option is in reach: below it, inside the row.
        assert!(bounds[4].top() >= bounds[3].bottom() - px(1.) && bounds[4].bottom() <= row.bottom() + px(1.), "{:?} after {:?}", bounds[4], bounds[3]);
        assert!(row.size.height < short * 20., "the whole row is bounded: {row:?}");
        // Short ones sit side by side as before.
        let side_by_side = |a: Bounds<Pixels>, b: Bounds<Pixels>| a.top() == b.top() && a.right() < b.left();
        let (no, yes) = (at(cx, 0), at(cx, 2));
        assert!(!side_by_side(no, bounds[1]), "the long one has a line of its own");
        assert!(no.size.height == yes.size.height, "short buttons keep the size's height");
    }

    fn button_at(cx: &mut gpui::VisualTestContext, ix: usize) -> Bounds<Pixels> {
        let name = ["confirmation-button-0", "confirmation-button-1", "confirmation-button-2", "confirmation-button-3", "confirmation-button-4"][ix];
        cx.debug_bounds(name).expect("a button")
    }

    /// Short labels keep the size's height, side by side.
    #[test]
    fn short_actions_are_as_they_were() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Long { labels: vec!["No".into(), "Yes".into()], width: 400., key: None, incomplete: Vec::new() });
        cx.simulate_resize(gpui::size(px(800.), px(600.)));
        cx.run_until_parked();
        let (a, b) = (button_at(cx, 0), button_at(cx, 1));
        assert!(a.top() == b.top() && a.right() < b.left(), "{a:?} {b:?}");
        let rem = f32::from(cx.update(|window, _| window.rem_size()));
        assert_eq!(f32::from(a.size.height), 2. * rem, "the small size's h-8");
    }

    /// A tooltip only for a label that is cut, with its text up to a bound.
    #[test]
    fn a_cut_label_has_a_tooltip() {
        assert_eq!(action_tip("Allow once", false), None);
        let long = "x".repeat(5000);
        assert_eq!(action_tip(&long, false), None, "whole on its button: nothing to add");
        let codex = "x".repeat(198);
        assert_eq!(action_tip(&codex, true).as_deref(), Some(codex.as_str()));
        let hostile = "\u{e9}".repeat(5000);
        let tip = action_tip(&hostile, true).expect("a tip");
        assert_eq!(tip.chars().count(), TIP_LEN + 1);
        assert!(tip.ends_with('\u{2026}'));
    }

    /// OpenSpec change `agents-permission-looks`: whether a label is cut is
    /// what its button drew in the font and the width it has, and a cut one
    /// is said whole in a line of the confirmation's detail, with no hover:
    /// not a short label, not Codex's in a row it fits, Codex's in a narrow
    /// one, and a label of thousands of characters in any.
    #[test]
    fn a_cut_label_is_said_whole_above_the_detail() {
        let codex = "Yes, and don't ask again for commands that start with `Get-Content -LiteralPath \"C:\\Users\\user\\AppData\\Local\\brindle-capture-33aa3211\\cache\\attachments\\20261128-18ec3b74e239dba8\\1\" -Tail 5`";
        let hostile = "word ".repeat(1000);
        for (width, says) in [(400., [false, false, true]), (700., [false, false, true]), (170., [false, true, true])] {
            let mut app = test_support::app();
            let labels = vec!["No".to_string(), codex.to_string(), hostile.clone()];
            let (_, cx) = app.add_window_view(move |_, _| Long { labels, width, key: None, incomplete: Vec::new() });
            cx.simulate_resize(gpui::size(px(800.), px(4000.)));
            // The frame after the first one draws what the first one found.
            cx.run_until_parked();
            cx.run_until_parked();
            for (ix, cut) in says.into_iter().enumerate() {
                let name = ["confirmation-option-in-full-0", "confirmation-option-in-full-1", "confirmation-option-in-full-2"][ix];
                assert_eq!(cx.debug_bounds(name).is_some(), cut, "option {ix} at {width}");
            }
            if says[1] {
                // Above what the owner put in the detail.
                let line = cx.debug_bounds("confirmation-option-in-full-1").expect("the line");
                let buttons = cx.debug_bounds("item-actions").expect("the buttons");
                assert!(line.bottom() <= buttons.top(), "{line:?} above {buttons:?}");
            }
        }
        assert_eq!(in_full("Yes, always", false).as_ref(), "Option, in full: Yes, always");
        assert_eq!(in_full("Yes, always", true).as_ref(), "Option (the rest of it isn't kept): Yes, always");
    }

    /// Options the owner keyed alike keep a state each, by their place: the
    /// long one is cut and said, the short one that shares its key is not.
    #[test]
    fn two_actions_with_one_key_are_each_judged_by_their_own_button() {
        let mut app = test_support::app();
        let labels = vec!["word ".repeat(1000), "Allow".to_string()];
        let (_, cx) = app.add_window_view(move |_, _| Long { labels, width: 400., key: Some("same"), incomplete: Vec::new() });
        cx.simulate_resize(gpui::size(px(800.), px(4000.)));
        cx.run_until_parked();
        cx.run_until_parked();
        assert!(cx.debug_bounds("confirmation-option-in-full-0").is_some(), "the long one is said whole");
        assert!(cx.debug_bounds("confirmation-option-in-full-1").is_none(), "the short one is not said, though its key is the same");
    }

    /// A label the owner has only the start of is said above even where its
    /// button draws all of it, in words that don't claim it is whole.
    #[test]
    fn a_label_that_is_not_whole_is_said_so_even_where_its_button_shows_all() {
        let mut app = test_support::app();
        let labels = vec!["No".to_string(), "Yes, and always".to_string(), "Allow".to_string()];
        let (_, cx) = app.add_window_view(move |_, _| Long { labels, width: 700., key: None, incomplete: vec![1] });
        cx.simulate_resize(gpui::size(px(800.), px(4000.)));
        cx.run_until_parked();
        cx.run_until_parked();
        assert!(cx.debug_bounds("confirmation-option-in-full-0").is_none());
        assert!(cx.debug_bounds("confirmation-option-in-full-1").is_some(), "the cut one is said, though it fits");
        assert!(cx.debug_bounds("confirmation-option-in-full-2").is_none());
    }

        type Places = Vec<(ItemKey, Bounds<Pixels>)>;

    /// An owner that holds presses back: the last places it was told, what
    /// it was asked for, and whether it holds.
    struct Guarded {
        allow: FocusHandle,
        holds: Rc<std::cell::Cell<bool>>,
        placed: Rc<RefCell<Places>>,
        asked: Rc<RefCell<Vec<ItemKey>>>,
        around: Rc<std::cell::Cell<usize>>,
    }

    impl Render for Guarded {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (holds, placed, asked, around) = (self.holds.clone(), self.placed.clone(), self.asked.clone(), self.around.clone());
            placed.borrow_mut().clear();
            div().w(px(400.)).on_any_mouse_down(move |_, _, _| around.set(around.get() + 1)).child(
                Confirmation::new("permission", "Run?", ConfirmationState::Requested)
                    .action(ConfirmationAction::new("Reject").key("reject"))
                    .action(ConfirmationAction::new("Allow once").key("allow").focus(&self.allow))
                    .on_placed(move |key, bounds| placed.borrow_mut().push((key.clone(), bounds)))
                    .holds_back(move |_, _| holds.get())
                    .on_action(move |key, _, _| asked.borrow_mut().push(key.clone())),
            )
        }
    }

    /// The spec's "Held back": the press asks for nothing, focuses nothing,
    /// and reaches nothing around it; enter asks all the same, and so does
    /// the next press the owner lets through. The owner knows each button's
    /// place by its key.
    #[test]
    fn a_press_its_owner_holds_back_goes_nowhere() {
        let mut app = test_support::app();
        let holds = Rc::new(std::cell::Cell::new(true));
        let holding = holds.clone();
        let (host, cx) = app.add_window_view(move |_, cx| Guarded {
            allow: cx.focus_handle(),
            holds: holding,
            placed: Rc::default(),
            asked: Rc::default(),
            around: Rc::default(),
        });
        cx.run_until_parked();
        let (allow, placed, asked, around) =
            host.read_with(cx, |host, _| (host.allow.clone(), host.placed.clone(), host.asked.clone(), host.around.clone()));
        let button = cx.debug_bounds("confirmation-button-1").expect("Allow once shows");
        let keys: Vec<ItemKey> = placed.borrow().iter().map(|(key, _)| key.clone()).collect();
        assert_eq!(keys, [ItemKey::from("reject"), ItemKey::from("allow")]);
        assert_eq!(placed.borrow()[1].1, button);

        cx.simulate_click(button.center(), gpui::Modifiers::none());
        assert!(asked.borrow().is_empty());
        assert_eq!((around.get(), cx.update(|window, cx| window.focused(cx))), (0, None));
        cx.update(|window, cx| allow.focus(window, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        assert_eq!(asked.borrow().len(), 1, "a key is never held back");
        holds.set(false);
        cx.simulate_click(button.center(), gpui::Modifiers::none());
        assert_eq!(asked.borrow().len(), 2);
    }

    /// A press by key, or by assistive technology (which a control answers
    /// as one), is a first press.
    #[test]
    fn only_a_repeated_click_is_a_repeat() {
        use gpui::{KeyboardClickEvent, MouseClickEvent, MouseUpEvent};
        let click = |click_count| {
            ClickEvent::Mouse(MouseClickEvent { up: MouseUpEvent { click_count, ..Default::default() }, ..Default::default() })
        };
        assert!(first_press(&ClickEvent::Keyboard(KeyboardClickEvent::default())));
        assert!(first_press(&click(0)) && first_press(&click(1)));
        assert!(!first_press(&click(2)) && !first_press(&click(3)));
    }
}
