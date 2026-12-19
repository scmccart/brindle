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
//!
//! Brindle addition (G27): `RadioGroup::on_focus_row`, the group telling its owner the row its focus moved to, for a choice preview (`ChoicePreview`).
//! Brindle addition (G28): `RadioGroup::other`, a last `Other` row holding an input inline after its label.
//! Brindle addition (G32): `RadioGroup::number_keys`, digits 1 to 9 choosing the Nth enabled row while the group has focus.
//!
//! Number keys ([`radio_digit`], opted into by [`RadioGroup::number_keys`]):
//! 1 to 9 choose the Nth enabled row, the `Other` row counted last; a digit
//! past the last row, and a digit pressed with a modifier, are left alone,
//! and so is every digit typed in the `Other` row's input (the group's
//! keys run only while the group itself has focus). The owner is told the
//! row a digit chose, so it can focus the `Other` row's input.
//!
//! The `Other` row ([`RadioOther`], OpenSpec change
//! `agents-form-elicitation`, G28) is the last row, reached by the arrows
//! like any other and chosen by its key; its input, the owner's
//! `TextInput`, is its own keyboard stop after the group, and a press in it
//! focuses the input alone. The owner chooses the row when the input's text
//! changes (its `TextInputEvent::Changed`), so typing chooses it.

use std::rc::Rc;

use gpui::{
    App, ElementId, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    RenderOnce, SharedString, Styled, Window, div, prelude::FluentBuilder, rems,
};

use crate::a11y::{Assistive, Role, Semantic as _, Semantics, SetPosition};
use crate::components::{FocusRing, Input};
use crate::text_input::TextInput;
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

/// The row a digit key chooses (G32): `key` `1` to `9` is the Nth enabled
/// row, counting enabled rows only; none for any other key or a digit past
/// the last enabled row.
pub fn radio_digit(enabled: &[bool], key: &str) -> Option<usize> {
    let mut chars = key.chars();
    let digit = chars.next().filter(|_| chars.next().is_none())?.to_digit(10).filter(|digit| *digit >= 1)? as usize;
    enabled.iter().enumerate().filter(|(_, on)| **on).map(|(at, _)| at).nth(digit - 1)
}

/// The row the group's focus is on: the chosen one when it is enabled,
/// else the first enabled one.
pub fn radio_focused(enabled: &[bool], chosen: Option<usize>) -> Option<usize> {
    chosen.filter(|&at| enabled.get(at).copied().unwrap_or(false)).or_else(|| enabled.iter().position(|&on| on))
}

type OnChoose = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;

/// The `Other` row ending a radio group (G28): its key, its label, and the
/// owner's input drawn inline after the label, recorded as a hit target
/// under the name the group's namer gives `input_key`.
#[derive(Clone)]
pub struct RadioOther {
    pub key: SharedString,
    pub label: SharedString,
    pub input: Entity<TextInput>,
    pub input_key: SharedString,
}

/// A radio group.
#[derive(IntoElement)]
pub struct RadioGroup {
    id: ElementId,
    name: SharedString,
    focus: FocusHandle,
    items: Vec<RadioItem>,
    other: Option<RadioOther>,
    chosen: Option<SharedString>,
    on_choose: Option<OnChoose>,
    on_focus_row: Option<OnChoose>,
    on_digit: Option<OnChoose>,
    hit_targets: Option<KeyNamer>,
    required: bool,
    error: Option<SharedString>,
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
            other: None,
            chosen: None,
            on_choose: None,
            on_focus_row: None,
            on_digit: None,
            hit_targets: None,
            required: false,
            error: None,
        }
    }

    /// A group its form needs answered: read as required to assistive
    /// technology (its legend shows the mark). Nothing is drawn for it.
    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// Why its form refuses the choice, as its field's error shows it: read
    /// in the description ([`crate::a11y::spoken_description`]). Nothing is
    /// drawn for it.
    pub fn error(mut self, error: Option<SharedString>) -> Self {
        self.error = error;
        self
    }

    /// Ends the group with an `Other` row (G28), chosen by `other.key`.
    pub fn other(mut self, other: RadioOther) -> Self {
        self.other = Some(other);
        self
    }

    /// Told the key of the row the group's focus moves to as the arrows
    /// move it (G27), before the row is chosen; with focus coming into the
    /// group, the focused row is [`radio_focused`]'s.
    pub fn on_focus_row(mut self, on_focus_row: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_focus_row = Some(Rc::new(on_focus_row));
        self
    }

    /// Turns the number keys on (G32): 1 to 9 choose the Nth enabled row
    /// ([`radio_digit`]) while the group has focus, and `on_digit` is told
    /// the key of the row a digit chose, after the choice, so the owner can
    /// move focus into the `Other` row's input.
    pub fn number_keys(mut self, on_digit: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_digit = Some(Rc::new(on_digit));
        self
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

/// The group's node: Radix's `radiogroup`, named by its owner, required or
/// not.
pub fn radio_group_semantics(name: &SharedString, required: bool) -> Semantics {
    Semantics::new(Role::RadioGroup).name(name.clone()).required(required)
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
        let mut keys: Vec<SharedString> = self.items.iter().map(|item| item.key.clone()).collect();
        let mut enabled: Vec<bool> = self.items.iter().map(|item| !item.disabled).collect();
        // The `Other` row (G28) is the last, always enabled.
        if let Some(other) = &self.other {
            keys.push(other.key.clone());
            enabled.push(true);
        }
        let count = keys.len();
        let chosen_at = self.chosen.as_ref().and_then(|key| keys.iter().position(|own| own == key));
        let focused_at = radio_focused(&enabled, chosen_at);
        let ring = shows_ring(self.focus.is_focused(window), modality(window, cx), true);
        let on_choose = self.on_choose.clone();
        let radio = |ix: usize, window: &mut Window| {
            let chosen = chosen_at == Some(ix);
            div()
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
                .focus_ring(ring && focused_at == Some(ix), focus_ring(&t), window)
        };
        let label = |text: SharedString| div().text_size(rems(0.875)).font_weight(gpui::FontWeight::MEDIUM).child(text);
        let other_row = self.other.clone().map(|other| {
            let ix = count - 1;
            let chosen = chosen_at == Some(ix);
            let semantics = radio_semantics(&other.label, chosen, focused_at == Some(ix), ix, count);
            let (focus, choose, key) = (self.focus.clone(), on_choose.clone(), other.key.clone());
            let (assistive_choose, assistive_key) = (on_choose.clone(), other.key.clone());
            let name = self.hit_targets.as_ref().map(|name| name(&other.key));
            let input_name = self.hit_targets.as_ref().map(|name| name(&other.input_key));
            // The radio and its label choose the row; a press in the input
            // focuses the input alone.
            let choice = div()
                .id(ElementId::Name(format!("radio-{}", other.key).into()))
                .semantics(&semantics)
                .when_some(assistive_choose, |d, on_choose| {
                    d.on_assistive(Assistive::Click, move |window, cx| on_choose(&assistive_key, window, cx))
                })
                .flex()
                .flex_none()
                .items_start()
                .gap_3()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    focus_from_pointer(&focus, window, cx);
                    if let Some(on_choose) = &choose {
                        on_choose(&key, window, cx);
                    }
                    cx.stop_propagation();
                })
                .child(radio(ix, window))
                .child(label(other.label.clone()))
                .maybe_hit_target(name);
            div()
                .debug_selector(|| "radio-other".into())
                .flex()
                .items_center()
                .gap_3()
                .min_w_0()
                .child(choice)
                .child(div().flex_1().min_w_0().child(Input::new(&other.input).maybe_hit_target(input_name)))
        });
        let rows = self.items.into_iter().enumerate().map(|(ix, item)| {
            let chosen = chosen_at == Some(ix);
            let selector: SharedString = format!("radio-item-{ix}").into();
            let radio = radio(ix, window);
            // Grows into the row: a `min-w-0` column left at its content
            // size is laid out at no width in some hosts (a fixed column
            // in a flex row), its label a letter a line.
            let text = div()
                .flex()
                .flex_col()
                .flex_1()
                .gap_1()
                .min_w_0()
                .child(label(item.label.clone()))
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
        let (on_key, on_focus_row, on_digit) = (self.on_choose, self.on_focus_row, self.on_digit);
        let group_focus = self.focus.clone();
        div()
            .id(self.id)
            .semantics(&radio_group_semantics(&self.name, self.required).error(self.error))
            .debug_selector(|| "radio-group".into())
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .gap_3()
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let keystroke = &event.keystroke;
                // The `Other` row's input keeps its own keys.
                if keystroke.modifiers.modified() || !group_focus.is_focused(window) {
                    return;
                }
                let by_digit = on_digit.as_ref().and_then(|_| radio_digit(&enabled, &keystroke.key));
                let target = match keystroke.key.as_str() {
                    "up" | "left" => radio_step(&enabled, focused_at, false),
                    "down" | "right" => radio_step(&enabled, focused_at, true),
                    "space" => focused_at,
                    // A digit past the last row is nobody's.
                    _ if by_digit.is_some() => by_digit,
                    _ => return,
                };
                // G27: the owner hears where the focus went first.
                if let (Some(at), Some(on_focus_row)) = (target, &on_focus_row)
                    && target != focused_at
                {
                    on_focus_row(&keys[at], window, cx);
                }
                if let (Some(at), Some(on_choose)) = (target, &on_key) {
                    on_choose(&keys[at], window, cx);
                }
                if let (Some(at), Some(on_digit)) = (by_digit, &on_digit) {
                    on_digit(&keys[at], window, cx);
                }
                cx.stop_propagation();
            })
            .children(rows)
            .children(other_row)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{AppContext as _, Context, Focusable, Render, px};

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
        assert_eq!(radio_group_semantics(&"Shell".into(), false).name.as_deref(), Some("Shell"));
        assert_eq!(radio_group_semantics(&"Shell".into(), true).state.required, Some(true));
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

    struct OtherHost {
        focus: FocusHandle,
        input: Entity<TextInput>,
        chosen: Option<SharedString>,
        log: std::rc::Rc<RefCell<Vec<String>>>,
    }

    impl Render for OtherHost {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let items = ["small", "large"]
                .map(|key| RadioItem { key: key.into(), label: key.to_uppercase().into(), description: None, disabled: false })
                .to_vec();
            let (chose, moved, digits) = (self.log.clone(), self.log.clone(), self.log.clone());
            let this = cx.weak_entity();
            let other = RadioOther {
                key: "custom".into(),
                label: "Other".into(),
                input: self.input.clone(),
                input_key: "custom-input".into(),
            };
            div().w(px(300.)).child(
                RadioGroup::new("group", "Size", &self.focus, items)
                    .other(other)
                    .chosen(self.chosen.clone())
                    .on_focus_row(move |key, _, _| moved.borrow_mut().push(format!("focus {key}")))
                    .number_keys(move |key, _, _| digits.borrow_mut().push(format!("digit {key}")))
                    .on_choose(move |key, _, cx| {
                        chose.borrow_mut().push(format!("choose {key}"));
                        let key = key.clone();
                        this.update(cx, |host, cx| {
                            host.chosen = Some(key);
                            cx.notify();
                        })
                        .ok();
                    }),
            )
        }
    }

    /// The spec's "Focus moves" and "Typing chooses the row" (G27, G28):
    /// the arrows tell the owner the row focus moves to, then choose it,
    /// the `Other` row among them; the row's input is its own stop, which
    /// takes the arrows and space as text keys, and the owner chooses the
    /// row as its text changes; a press on the row's radio chooses it.
    #[test]
    fn the_other_row_is_chosen_by_its_key_and_its_input_keeps_its_keys() {
        let mut app = test_support::app();
        let log = std::rc::Rc::new(RefCell::new(Vec::new()));
        let (host, cx) = app.add_window_view({
            let log = log.clone();
            move |_, cx| {
                let input = cx.new(|cx| TextInput::new("", cx).with_name("Other"));
                cx.subscribe(&input, move |host: &mut OtherHost, _, _: &crate::text_input::TextInputEvent, cx| {
                    host.chosen = Some("custom".into());
                    cx.notify();
                })
                .detach();
                OtherHost { focus: cx.focus_handle(), input, chosen: Some("small".into()), log }
            }
        });
        let (focus, input) = host.read_with(cx, |host, _| (host.focus.clone(), host.input.clone()));
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("down");
        assert_eq!(log.borrow().as_slice(), ["focus large", "choose large"]);
        cx.simulate_keystrokes("down");
        assert_eq!(log.borrow().last().map(String::as_str), Some("choose custom"), "the Other row is the last");
        cx.simulate_keystrokes("down");
        assert_eq!(log.borrow().last().map(String::as_str), Some("choose small"), "wrapping");
        assert!(cx.debug_bounds("radio-other").is_some(), "the Other row");

        // Its input: a stop of its own whose keys are text keys.
        let handle = input.read_with(cx, |input, cx| input.focus_handle(cx));
        cx.update(|window, cx| window.focus(&handle, cx));
        let before = log.borrow().len();
        cx.simulate_input("Huge");
        cx.simulate_keystrokes("space left");
        assert_eq!(log.borrow().len(), before, "the group took no key from the input");
        assert_eq!(input.read_with(cx, |input, _| input.text().to_string()), "Huge ");
        assert_eq!(host.read_with(cx, |host, _| host.chosen.clone()), Some("custom".into()), "typing chose it");
    }

    /// G32: 1 to 9 choose the Nth enabled row, the `Other` row last, and
    /// tell the owner; a digit past the last row, a digit with a modifier
    /// and a digit typed in the `Other` row's input do nothing to the group.
    #[test]
    fn digits_choose_the_nth_row_and_the_others_input_keeps_them() {
        let enabled = [true, false, true, true];
        assert_eq!([radio_digit(&enabled, "1"), radio_digit(&enabled, "2"), radio_digit(&enabled, "3")], [Some(0), Some(2), Some(3)]);
        for none in ["4", "9", "0", "a", "10", "", "up"] {
            assert_eq!(radio_digit(&enabled, none), None, "{none:?}");
        }

        let mut app = test_support::app();
        let log = std::rc::Rc::new(RefCell::new(Vec::new()));
        let (host, cx) = app.add_window_view({
            let log = log.clone();
            move |_, cx| {
                let input = cx.new(|cx| TextInput::new("", cx).with_name("Other"));
                OtherHost { focus: cx.focus_handle(), input, chosen: Some("small".into()), log }
            }
        });
        let (focus, input) = host.read_with(cx, |host, _| (host.focus.clone(), host.input.clone()));
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("2");
        assert_eq!(log.borrow().as_slice(), ["focus large", "choose large", "digit large"]);
        cx.simulate_keystrokes("3");
        assert_eq!(&log.borrow()[3..], ["focus custom", "choose custom", "digit custom"], "the Other row counts last");
        let before = log.borrow().len();
        cx.simulate_keystrokes("9 4 0 ctrl-1 alt-1");
        assert_eq!(log.borrow().len(), before, "past the last row, and with a modifier: ignored");
        let handle = input.read_with(cx, |input, cx| input.focus_handle(cx));
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.simulate_keystrokes("2 1");
        assert_eq!(log.borrow().len(), before, "digits typed in the input aren't the group's");
        assert_eq!(input.read_with(cx, |input, _| input.text().to_string()), "21");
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
