//! Follows: https://ui.shadcn.com/docs/components/radio-group
//!
//! `RadioGroup`: shadcn's radio group, a column of rows, each a round
//! `size-4` radio in the input colour (a `primary` dot when chosen) beside
//! its label (`text-sm font-medium`) and an optional muted description
//! under it. A disabled row is drawn at half strength and never chosen.
//!
//! As Radix's: the group is one keyboard stop (the owner's focus handle);
//! its focused row is the chosen one, else the first enabled one, and
//! shows the ring while the group has keyboard focus. Up and left, down
//! and right move to the previous or next enabled row, wrapping, and
//! choose it ([`radio_step`]); space chooses the focused row. A press on
//! an enabled row focuses the group and chooses that row. The owner holds
//! the choice: every choice asks it ([`RadioGroup::on_choose`]).

use std::rc::Rc;

use gpui::{
    App, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, prelude::FluentBuilder, rems,
};

use crate::a11y::{Assistive, Role, Semantic as _, Semantics, SetPosition};
use crate::components::FocusRing;
use crate::primitives::focus_visible::{focus_from_pointer, modality, shows_ring};
use crate::primitives::hit_targets::HitTargetExt;
use crate::style::focus_ring;
use crate::theme::ActiveTheme;

/// One row of a radio group: the owner's key, its label, an optional
/// description, and whether it is disabled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RadioItem {
    pub key: SharedString,
    pub label: SharedString,
    pub description: Option<SharedString>,
    pub disabled: bool,
}

/// The row an arrow moves to from `current` among rows `enabled` (true
/// for an enabled row): the next enabled one (`forward`) or the previous,
/// wrapping; from none, the first enabled one going forward and the last
/// going back. `None` when no row is enabled.
pub fn radio_step(enabled: &[bool], current: Option<usize>, forward: bool) -> Option<usize> {
    let count = enabled.len();
    if count == 0 {
        return None;
    }
    let start = match (current, forward) {
        (Some(at), _) => at,
        (None, true) => count - 1,
        (None, false) => 0,
    };
    (1..=count)
        .map(|step| if forward { (start + step) % count } else { (start + count - step % count) % count })
        .find(|&at| enabled.get(at).copied().unwrap_or(false))
}

/// The row the group's focus is on: the chosen one when it is enabled,
/// else the first enabled one.
pub fn radio_focused(enabled: &[bool], chosen: Option<usize>) -> Option<usize> {
    chosen.filter(|&at| enabled.get(at).copied().unwrap_or(false)).or_else(|| enabled.iter().position(|&on| on))
}

type OnChoose = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;

/// A radio group.
#[derive(IntoElement)]
pub struct RadioGroup {
    id: ElementId,
    name: SharedString,
    focus: FocusHandle,
    items: Vec<RadioItem>,
    chosen: Option<SharedString>,
    on_choose: Option<OnChoose>,
    hit_targets: Option<KeyNamer>,
}

/// How an owner names the rows it keyed, as hit targets.
type KeyNamer = Rc<dyn Fn(&SharedString) -> SharedString + 'static>;

impl RadioGroup {
    /// A group of `items`, its one stop `focus`, named `name` for
    /// assistive technology (its field's label).
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, focus: &FocusHandle, items: Vec<RadioItem>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            focus: focus.clone(),
            items,
            chosen: None,
            on_choose: None,
            hit_targets: None,
        }
    }

    /// Records each row as a hit target under the name `name` gives its
    /// key (`primitives::hit_targets`, test instrumentation: nothing drawn
    /// changes). Without it, none is.
    pub fn hit_targets(mut self, name: impl Fn(&SharedString) -> SharedString + 'static) -> Self {
        self.hit_targets = Some(Rc::new(name));
        self
    }

    /// The chosen row's key.
    pub fn chosen(mut self, chosen: Option<SharedString>) -> Self {
        self.chosen = chosen;
        self
    }

    /// Asked with a row's key whenever the person chooses it.
    pub fn on_choose(mut self, on_choose: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_choose = Some(Rc::new(on_choose));
        self
    }
}

/// The group's node: Radix's `radiogroup`, named by its owner.
pub fn radio_group_semantics(name: &SharedString) -> Semantics {
    Semantics::new(Role::RadioGroup).name(name.clone())
}

/// A row's node: Radix's `radio`, named by its label, checked when chosen,
/// at its place among `count` rows; the row the group's focus is on is the
/// focused group's active descendant.
pub fn radio_semantics(label: &SharedString, chosen: bool, focused: bool, ix: usize, count: usize) -> Semantics {
    Semantics::new(Role::RadioButton)
        .name(label.clone())
        .checked(chosen)
        .set(SetPosition::of_index(ix, count))
        .active_descendant(focused)
}

impl RenderOnce for RadioGroup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let count = self.items.len();
        let enabled: Vec<bool> = self.items.iter().map(|item| !item.disabled).collect();
        let chosen_at = self.chosen.as_ref().and_then(|key| self.items.iter().position(|item| item.key == *key));
        let focused_at = radio_focused(&enabled, chosen_at);
        let ring = shows_ring(self.focus.is_focused(window), modality(window, cx), true);
        let keys: Vec<SharedString> = self.items.iter().map(|item| item.key.clone()).collect();
        let on_choose = self.on_choose.clone();
        let rows = self.items.into_iter().enumerate().map(|(ix, item)| {
            let chosen = chosen_at == Some(ix);
            let selector: SharedString = format!("radio-item-{ix}").into();
            let radio = div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .mt(rems(0.125))
                .size(rems(1.))
                .rounded_full()
                .border_1()
                .border_color(if chosen { t.primary } else { t.input })
                .when(t.dark, |d| d.bg(t.input.opacity(0.3)))
                .when(chosen, |d| {
                    d.child(div().debug_selector(|| "radio-indicator".into()).size(rems(0.5)).rounded_full().bg(t.primary))
                })
                .focus_ring(ring && focused_at == Some(ix), focus_ring(&t), window);
            // Grows into the row: a `min-w-0` column left at its content
            // size is laid out at no width in some hosts (a fixed column
            // in a flex row), its label a letter a line.
            let text = div()
                .flex()
                .flex_col()
                .flex_1()
                .gap_1()
                .min_w_0()
                .child(div().text_size(rems(0.875)).font_weight(gpui::FontWeight::MEDIUM).child(item.label.clone()))
                .when_some(item.description, |d, description| {
                    d.child(
                        div().text_size(rems(0.875)).text_color(t.muted_foreground).whitespace_normal().child(description),
                    )
                });
            let (focus, on_choose, key) = (self.focus.clone(), on_choose.clone(), item.key.clone());
            let name = self.hit_targets.as_ref().map(|name| name(&item.key));
            let semantics = radio_semantics(&item.label, chosen, focused_at == Some(ix), ix, count);
            let (assistive_choose, assistive_key) = (on_choose.clone(), item.key.clone());
            // Keyed by the row's key, so its node keeps its identity when
            // rows around it change.
            div()
                .id(ElementId::Name(format!("radio-{}", item.key).into()))
                .semantics(&semantics)
                // Assistive technology's click chooses the row, as space on
                // it does.
                .when(!item.disabled, |d| {
                    d.when_some(assistive_choose, |d, on_choose| {
                        d.on_assistive(Assistive::Click, move |window, cx| on_choose(&assistive_key, window, cx))
                    })
                })
                .debug_selector(move || selector.to_string())
                .flex()
                .items_start()
                .gap_3()
                .min_w_0()
                .when(item.disabled, |d| d.opacity(0.5))
                .when(!item.disabled, |d| {
                    d.cursor_pointer().on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        focus_from_pointer(&focus, window, cx);
                        if let Some(on_choose) = &on_choose {
                            on_choose(&key, window, cx);
                        }
                        cx.stop_propagation();
                    })
                })
                .child(radio)
                .child(text)
                .maybe_hit_target(name)
        });
        let on_key = self.on_choose;
        div()
            .id(self.id)
            .semantics(&radio_group_semantics(&self.name))
            .debug_selector(|| "radio-group".into())
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .gap_3()
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let keystroke = &event.keystroke;
                if keystroke.modifiers.modified() {
                    return;
                }
                let target = match keystroke.key.as_str() {
                    "up" | "left" => radio_step(&enabled, focused_at, false),
                    "down" | "right" => radio_step(&enabled, focused_at, true),
                    "space" => focused_at,
                    _ => return,
                };
                if let (Some(at), Some(on_choose)) = (target, &on_key) {
                    on_choose(&keys[at], window, cx);
                }
                cx.stop_propagation();
            })
            .children(rows)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{Context, Focusable, Render, px};

    use super::*;
    use crate::test_support;

    /// Task 2.7's keys: the arrows move to the next enabled row, wrapping,
    /// skipping disabled ones.
    #[test]
    fn the_arrows_move_to_the_next_enabled_row_wrapping() {
        let enabled = [true, false, true];
        assert_eq!(radio_step(&enabled, Some(0), true), Some(2), "past a disabled row");
        assert_eq!(radio_step(&enabled, Some(2), true), Some(0), "wrapping");
        assert_eq!(radio_step(&enabled, Some(0), false), Some(2), "wrapping back");
        assert_eq!(radio_step(&enabled, None, true), Some(0), "from none, the first");
        assert_eq!(radio_step(&enabled, None, false), Some(2), "from none back, the last");
        assert_eq!(radio_step(&[false, false], None, true), None);
        assert_eq!(radio_step(&[], None, true), None);
        assert_eq!(radio_step(&[true], Some(0), true), Some(0), "one row stays");
        assert_eq!(radio_focused(&enabled, None), Some(0));
        assert_eq!(radio_focused(&enabled, Some(2)), Some(2));
        assert_eq!(radio_focused(&enabled, Some(1)), Some(0), "a disabled choice focuses the first");
    }

    #[test]
    fn rows_are_radios_at_their_place_in_a_named_group() {
        use crate::a11y::Checked;
        assert_eq!(radio_group_semantics(&"Shell".into()).name.as_deref(), Some("Shell"));
        let s = radio_semantics(&"fish".into(), true, true, 1, 3);
        assert_eq!((s.role, s.name.as_deref(), s.state.checked), (Role::RadioButton, Some("fish"), Some(Checked::On)));
        assert_eq!((s.set, s.active_descendant), (SetPosition::new(2, 3), true));
        assert_eq!(radio_semantics(&"bash".into(), false, false, 0, 3).state.checked, Some(Checked::Off));
    }

    struct Host {
        focus: FocusHandle,
        chosen: Option<SharedString>,
        log: std::rc::Rc<RefCell<Vec<SharedString>>>,
    }

    impl Focusable for Host {
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.focus.clone()
        }
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let items = ["a", "b", "c"]
                .map(|key| RadioItem {
                    key: key.into(),
                    label: key.to_uppercase().into(),
                    description: (key == "b").then(|| "not here".into()),
                    disabled: key == "b",
                })
                .to_vec();
            let log = self.log.clone();
            let this = cx.weak_entity();
            div().w(px(300.)).child(RadioGroup::new("group", "Choice", &self.focus, items).chosen(self.chosen.clone()).on_choose(
                move |key, _, cx| {
                    log.borrow_mut().push(key.clone());
                    let key = key.clone();
                    this.update(cx, |host, cx| {
                        host.chosen = Some(key);
                        cx.notify();
                    })
                    .ok();
                },
            ))
        }
    }

    /// The spec's "Radio groups": one stop; the arrows choose, skipping
    /// the disabled row; a press chooses; a disabled row can't be chosen.
    #[test]
    fn the_arrows_and_a_press_choose_and_the_disabled_row_is_skipped() {
        let mut app = test_support::app();
        let log = std::rc::Rc::new(RefCell::new(Vec::new()));
        let (host, cx) = app.add_window_view({
            let log = log.clone();
            move |_, cx| Host { focus: cx.focus_handle(), chosen: None, log }
        });
        let focus = host.read_with(cx, |host, _| host.focus.clone());
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("radio-indicator").is_none(), "nothing chosen at first");
        cx.simulate_keystrokes("down");
        assert_eq!(log.borrow().as_slice(), ["c"], "from the first, past the disabled row");
        cx.simulate_keystrokes("down");
        assert_eq!(log.borrow().last().map(|k| k.as_ref()), Some("a"), "wrapping");
        let disabled = cx.debug_bounds("radio-item-1").expect("drawn");
        cx.simulate_click(disabled.center(), gpui::Modifiers::none());
        assert_eq!(log.borrow().len(), 2, "a disabled row is never chosen");
        let third = cx.debug_bounds("radio-item-2").expect("drawn");
        cx.simulate_click(third.center(), gpui::Modifiers::none());
        assert_eq!(log.borrow().last().map(|k| k.as_ref()), Some("c"));
        assert!(cx.debug_bounds("radio-indicator").is_some());
    }

    struct LoginHost(FocusHandle);

    impl Render for LoginHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let item = RadioItem {
                key: "google".into(),
                label: "Log in with Google".into(),
                description: None,
                disabled: false,
            };
            let choices = crate::Confirmation::new("login", "Log in to continue", crate::ConfirmationState::Requested)
                .child(RadioGroup::new("group", "Login method", &self.0, vec![item]));
            // The gallery's place for it: a fixed-width column in a row.
            div().flex().child(div().w(px(380.)).flex().flex_col().child(choices))
        }
    }

    /// A choice's label is laid out across its row, not squeezed into a
    /// letter-wide column a letter a line: in a Confirmation's item, in a
    /// column in a flex row, its row is one line tall.
    #[test]
    fn a_label_in_a_confirmation_is_one_line() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, cx| LoginHost(cx.focus_handle()));
        cx.run_until_parked();
        let row = cx.debug_bounds("radio-item-0").expect("the choice");
        assert!(row.size.height < px(30.), "the choice is {row:?}: its label wrapped");
    }
}
