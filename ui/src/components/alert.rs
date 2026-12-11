//! Follows: https://ui.shadcn.com/docs/components/alert
//!
//! `Alert`: shadcn's alert, a bordered block with an icon, a title and a
//! description.
//!
//! The default variant is on the card in the card's colours with a muted
//! description; the destructive variant draws its title and icon in the
//! destructive colour and its description in it at nine tenths. The
//! description is the children, so it can hold more than a line of text
//! (a command in the monospace font on a line of its own). It takes no
//! focus. shadcn clamps the title to one line; here it wraps, since an
//! app's titles name a failure and its cause and are read whole.
//!
//! `AlertAction` (shadcn's action slot): outline `sm` buttons at the
//! alert's top end, in the owner's order, each a keyboard stop through the
//! focus handle the owner passes (enter, space or a primary press
//! activates it) and asking the owner for its action by key
//! (`on_action`), so a press names the action the person saw even when the
//! alert is rebuilt. shadcn's slot is absolute (`top-2.5 right-3`) over an
//! alert padded `pr-18` for one small button; here it is the row's last
//! item at the same place, since gpui can't pad the text by the slot's
//! measured width, and an absolute slot of several buttons would cover the
//! title.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, FontWeight, Hsla, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window, div, rems,
};
use gpui::InteractiveElement;

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::components::{Button, ItemKey};
use crate::icon::Icon;
use crate::primitives::hit_targets::HitTargetExt;
use crate::style::{ButtonSize, ButtonVariant};
use crate::theme::{ActiveTheme, Tokens};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlertVariant {
    #[default]
    Default,
    Destructive,
}

/// An alert's colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlertStyle {
    pub background: Hsla,
    pub border: Hsla,
    pub title: Hsla,
    pub icon: Hsla,
    pub description: Hsla,
}

/// shadcn's variants: `bg-card text-card-foreground` with
/// `text-muted-foreground` descriptions, or `text-destructive bg-card`
/// with `text-destructive/90` descriptions.
pub fn alert_style(variant: AlertVariant, t: &Tokens) -> AlertStyle {
    match variant {
        AlertVariant::Default => AlertStyle {
            background: t.card,
            border: t.border,
            title: t.card_foreground,
            icon: t.card_foreground,
            description: t.muted_foreground,
        },
        AlertVariant::Destructive => AlertStyle {
            background: t.card,
            border: t.border,
            title: t.destructive,
            icon: t.destructive,
            description: t.destructive.opacity(0.9),
        },
    }
}

/// One button of an alert's action slot (shadcn's `AlertAction` holding a
/// `Button variant=outline size=sm`).
pub struct AlertAction {
    pub key: ItemKey,
    pub label: SharedString,
    pub focus: Option<FocusHandle>,
}

impl AlertAction {
    /// An action keyed by its label.
    pub fn new(label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self { key: ItemKey::new(label.clone()), label, focus: None }
    }

    pub fn key(mut self, key: impl Into<ItemKey>) -> Self {
        self.key = key.into();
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
pub struct Alert {
    id: ElementId,
    title: Option<SharedString>,
    icon: Icon,
    variant: AlertVariant,
    actions: Vec<AlertAction>,
    on_action: Option<OnAction>,
    hit_targets: Option<KeyNamer>,
    children: Vec<AnyElement>,
}

/// How an owner names the buttons it keyed, as hit targets.
type KeyNamer = Rc<dyn Fn(&ItemKey) -> SharedString + 'static>;

impl Alert {
    /// An alert with lucide `circle-alert`. `id` gives it its node, so it
    /// is unique among its siblings (gpui rejects two nodes with one id).
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self { title: Some(title.into()), ..Self::untitled(id) }
    }

    /// An alert with no title: its icon and the description alone
    /// (shadcn's `AlertTitle` is optional).
    pub fn untitled(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            title: None,
            icon: Icon::CircleAlert,
            variant: AlertVariant::Default,
            actions: Vec::new(),
            on_action: None,
            hit_targets: None,
            children: Vec::new(),
        }
    }

    /// Records each action's button as a hit target under the name `name`
    /// gives its key (`primitives::hit_targets`, test instrumentation:
    /// nothing drawn changes). Without it, none is.
    pub fn hit_targets(mut self, name: impl Fn(&ItemKey) -> SharedString + 'static) -> Self {
        self.hit_targets = Some(Rc::new(name));
        self
    }

    /// A button in the action slot, after those given before.
    pub fn action(mut self, action: AlertAction) -> Self {
        self.actions.push(action);
        self
    }

    /// Called with the pressed action's key.
    pub fn on_action(mut self, on_action: impl Fn(&ItemKey, &mut Window, &mut App) + 'static) -> Self {
        self.on_action = Some(Rc::new(on_action));
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = icon;
        self
    }

    pub fn variant(mut self, variant: AlertVariant) -> Self {
        self.variant = variant;
        self
    }

    /// A description of plain text.
    pub fn description(self, text: impl Into<SharedString>) -> Self {
        self.child(text.into())
    }
}

impl ParentElement for Alert {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// The alert's node: shadcn's `role="alert"`, named by its title when it
/// has one.
pub fn alert_semantics(title: Option<&SharedString>) -> Semantics {
    Semantics::new(Role::Alert).maybe_name(title.cloned())
}

impl RenderOnce for Alert {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &cx.ui_theme();
        let style = alert_style(self.variant, t);
        let on_action = self.on_action;
        let hit_targets = self.hit_targets;
        let buttons: Vec<_> = self
            .actions
            .into_iter()
            .enumerate()
            .map(|(ix, action)| {
                let id = ElementId::NamedInteger("alert-action".into(), ix as u64);
                let name = hit_targets.as_ref().map(|name| name(&action.key));
                let mut button = Button::new(id, action.label).variant(ButtonVariant::Outline).size(ButtonSize::Sm);
                if let Some(handle) = action.focus.as_ref() {
                    button = button.focus(handle);
                }
                if let Some(on_action) = on_action.clone() {
                    let key = action.key;
                    button = button.on_click(move |_, window, cx| on_action(&key, window, cx));
                }
                div().debug_selector(move || format!("alert-action-{ix}")).flex_none().child(button).maybe_hit_target(name)
            })
            .collect();
        // The slot at `top-2.5 right-3`: the alert's padding less 0.125rem
        // above and 0.25rem at the end.
        let actions = (!buttons.is_empty()).then(|| {
            div()
                .debug_selector(|| "alert-actions".into())
                .flex()
                .flex_none()
                .gap_2()
                .mt(rems(-0.125))
                .mr(rems(-0.25))
                .children(buttons)
        });
        // rounded-lg border px-4 py-3 text-sm, a 1rem icon column and
        // gap-x-3 gap-y-0.5. The alert's node holds its text and buttons.
        div()
            .id(self.id)
            .semantics(&alert_semantics(self.title.as_ref()))
            .debug_selector(|| "alert".into())
            .flex()
            .items_start()
            .gap_3()
            .w_full()
            .min_w_0()
            .px_4()
            .py_3()
            .rounded(t.radius_lg())
            .border_1()
            .border_color(style.border)
            .bg(style.background)
            .text_size(rems(0.875))
            // translate-y-0.5: the icon on the title's first line.
            .child(div().pt_0p5().child(self.icon.size(rems(1.)).color(style.icon)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .flex_1()
                    .min_w_0()
                    .children(self.title.map(|title| {
                        div()
                            .debug_selector(|| "alert-title".into())
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(style.title)
                            .child(title)
                    }))
                    .child(div().flex().flex_col().gap_1().text_color(style.description).children(self.children)),
            )
            .children(actions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The spec's "Destructive alert": title and icon in the destructive
    /// colour; the default variant in the card's.
    #[test]
    fn the_destructive_variant_draws_in_the_destructive_colour() {
        for t in [Tokens::neutral_light(), Tokens::neutral_dark()] {
            let destructive = alert_style(AlertVariant::Destructive, &t);
            assert_eq!((destructive.title, destructive.icon), (t.destructive, t.destructive));
            assert_eq!(destructive.description, t.destructive.opacity(0.9));
            let default = alert_style(AlertVariant::Default, &t);
            assert_eq!((default.title, default.icon, default.description), (t.card_foreground, t.card_foreground, t.muted_foreground));
            assert_eq!((default.background, destructive.background), (t.card, t.card));
        }
    }

    struct Host;

    impl gpui::Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div().w(gpui::px(300.)).child(Alert::untitled("note").icon(Icon::Info).description("Reconnecting…"))
        }
    }

    /// The spec's "No title": the icon and the description, no title line.
    #[test]
    fn an_alert_without_a_title_shows_its_description() {
        let mut app = crate::test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host);
        cx.run_until_parked();
        assert!(cx.debug_bounds("alert").is_some());
        assert!(cx.debug_bounds("alert-title").is_none());
    }

    struct WithActions {
        retry: gpui::FocusHandle,
        fresh: gpui::FocusHandle,
        asked: Rc<std::cell::RefCell<Vec<ItemKey>>>,
    }

    impl gpui::Render for WithActions {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            let asked = self.asked.clone();
            div().w(gpui::px(480.)).child(
                Alert::new("limit", "Rate limit reached")
                    .variant(AlertVariant::Destructive)
                    .description("Try again in a few minutes.")
                    .action(AlertAction::new("Retry").key("retry").focus(&self.retry))
                    .action(AlertAction::new("New conversation").key("new").focus(&self.fresh))
                    .on_action(move |key, _, _| asked.borrow_mut().push(key.clone())),
            )
        }
    }

    /// The spec's "Alert actions": the buttons sit at the alert's top end
    /// after its text, in the owner's order; enter on a focused one and a
    /// press on another ask the owner by key.
    #[test]
    fn an_alerts_actions_ask_the_owner_by_key() {
        let mut app = crate::test_support::app();
        let asked = Rc::new(std::cell::RefCell::new(Vec::new()));
        let asked2 = asked.clone();
        let (host, cx) = app.add_window_view(move |_, cx| WithActions {
            retry: cx.focus_handle(),
            fresh: cx.focus_handle(),
            asked: asked2,
        });
        cx.run_until_parked();
        let title = cx.debug_bounds("alert-title").expect("the title");
        let retry = cx.debug_bounds("alert-action-0").expect("Retry shows");
        let fresh = cx.debug_bounds("alert-action-1").expect("New conversation shows");
        assert!(title.right() <= retry.left(), "the slot after the text: {title:?}, {retry:?}");
        assert!(retry.right() <= fresh.left(), "in the owner's order");
        assert!(retry.top() < title.bottom(), "at the alert's top");
        let handle = host.read_with(cx, |host, _| host.retry.clone());
        cx.update(|window, cx| handle.focus(window, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        assert_eq!(*asked.borrow(), [ItemKey::from("retry")]);
        cx.simulate_click(fresh.center(), gpui::Modifiers::none());
        assert_eq!(*asked.borrow(), [ItemKey::from("retry"), ItemKey::from("new")]);
    }
}
