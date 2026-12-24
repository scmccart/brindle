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
//! An action may be disabled (drawn muted, no stop, asking nothing). The
//! described, stacked actions the login row used are gone: the login is a
//! questionnaire on [`RadioGroup`](crate::RadioGroup) (G1).

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Point, RenderOnce, SharedString, Styled, Window, canvas, div,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::components::item::{Item, ItemSize, ItemVariant};
use crate::components::trace::{TraceIcon, TraceLine};
use crate::components::{Button, ItemKey};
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
        }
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

#[derive(IntoElement)]
pub struct Confirmation {
    id: ElementId,
    title: SharedString,
    description: Option<SharedString>,
    spoken: Option<SharedString>,
    state: ConfirmationState,
    tone: ConfirmationTone,
    icon: Icon,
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
        let on_action = self.on_action;
        let hit_targets = self.hit_targets;
        let (on_placed, holds_back) = (self.on_placed, self.holds_back);
        let buttons = self.actions.into_iter().enumerate().map(|(ix, action)| {
            let id = ElementId::NamedInteger("confirmation-action".into(), ix as u64);
            let name = hit_targets.as_ref().map(|name| name(&action.key));
            let placed = on_placed.clone().map(|on_placed| {
                let key = action.key.clone();
                canvas(|_, _, _| (), move |bounds, _, _, _| on_placed(&key, bounds)).absolute().top_0().left_0().size_full()
            });
            let holds_back = holds_back.clone();
            let mut button =
                Button::new(id, action.label).variant(action.variant).size(ButtonSize::Sm).disabled(action.disabled);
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
        let has_detail = !self.children.is_empty();
        let mut item = Item::new()
            .variant(ItemVariant::Outline)
            .size(ItemSize::Sm)
            .media(icon, color)
            .title(self.title.clone())
            .surface(frame.warning.then_some(frame.background), frame.warning.then_some(frame.border))
            .debug_selector(if frame.warning { "confirmation-destructive" } else { "confirmation" })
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
