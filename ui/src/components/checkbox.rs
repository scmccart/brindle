//! Follows: https://ui.shadcn.com/docs/components/checkbox
//!
//! `Checkbox`: shadcn's checkbox, controlled by its owner.
//!
//! The owner holds the value and passes it as `checked`; a primary click,
//! or the space key-down while the checkbox has focus ([`activates`] with
//! [`CHECKBOX_KEYS`]), asks the owner to flip it through `on_click(&new, …)`
//! ([`toggle_request`]), and the box shows the new state once the owner
//! re-renders with it. Enter doesn't toggle it, as in Radix, whose checkbox
//! blocks enter ([`toggles`]), and passes to what is around the checkbox
//! (a [`Switch`] takes enter). A disabled checkbox is drawn at half
//! opacity, asks nothing and tracks no focus ([`interaction`]). The tick is
//! [`Icon::Check`] in the primary foreground; the ring shows when it is
//! focused from the keyboard.
//!
//! Brindle addition (G28): `CheckboxOther`, a checkbox group's last `Other` row: its checkbox, its label and an input inline after the label.
//!
//! [`CheckboxOther`] (OpenSpec change `agents-form-elicitation`, G28) is a
//! checkbox's row in a checkbox group (Field's horizontal orientation)
//! whose label is followed by the owner's `TextInput`, its own keyboard
//! stop after the checkbox; the owner checks the row when the input's text
//! changes (its `TextInputEvent::Changed`), so typing checks it.
//!
//! [`Switch`]: crate::components::Switch

use gpui::{
    App, ClickEvent, ElementId, Entity, FocusHandle, InteractiveElement, IntoElement, KeyboardButton, MouseButton,
    ParentElement, Refineable, RenderOnce, SharedString, StyleRefinement, Styled, Window, div, prelude::FluentBuilder,
    rems,
};
// (`on_click` and the key-down come through `activates`, so the stateful
// trait isn't named here.)

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::components::{CHECKBOX_KEYS, DISABLED_OPACITY, FocusRing, Input, activates, inert_press, interaction};
use crate::text_input::TextInput;
use crate::icon::Icon;
use crate::primitives::focus_visible::{focus_from_pointer, modality, shows_ring};
use crate::primitives::hit_targets::HitTargetExt;
use crate::style::{CHECKBOX_RADIUS, CHECKBOX_SIZE, CHECKBOX_TICK_SIZE, checkbox_style, focus_ring};
use crate::theme::ActiveTheme;

/// The handler a toggle calls with the value it asks for.
pub(crate) type ToggleHandler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

/// A checkbox. Refine its layout through `Styled` (margins, say); it is a
/// fixed square otherwise.
#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    name: SharedString,
    description: Option<SharedString>,
    checked: bool,
    disabled: bool,
    required: bool,
    error: Option<SharedString>,
    focus: Option<FocusHandle>,
    on_click: Option<ToggleHandler>,
    style: StyleRefinement,
}

impl Checkbox {
    /// A checkbox its form needs answered: read as required to assistive
    /// technology (its label shows the mark). Nothing is drawn for it.
    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// Why its form refuses the value, as its field's error shows it: read
    /// in the description ([`crate::a11y::spoken_description`]). Nothing is
    /// drawn for it.
    pub fn error(mut self, error: Option<SharedString>) -> Self {
        self.error = error;
        self
    }

    /// What assistive technology reads after the name: its field's note
    /// (gpui has no described-by). Nothing is drawn for it.
    pub fn description(mut self, description: Option<impl Into<SharedString>>) -> Self {
        self.description = description.map(Into::into);
        self
    }

    /// A checkbox showing `checked`, named `name` for assistive technology
    /// (its field's label: gpui has no labelled-by). `id` is the element id
    /// gpui tracks clicks by, unique among the controls of one parent.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, checked: bool) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            description: None,
            checked,
            disabled: false,
            required: false,
            error: None,
            focus: None,
            on_click: None,
            style: StyleRefinement::default(),
        }
    }

    /// The state the owner holds, when it isn't given to [`Checkbox::new`].
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// A disabled checkbox is drawn muted, asks nothing and takes no focus.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The handle the checkbox is focused through. Without one it can't
    /// take focus, so space can't reach it.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// Called with the value the user asks for: the opposite of `checked`.
    pub fn on_click(mut self, on_click: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(on_click));
        self
    }
}

impl Styled for Checkbox {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What a toggle asks its owner for on a click: the opposite of `checked`,
/// or nothing when it is disabled.
pub fn toggle_request(checked: bool, disabled: bool) -> Option<bool> {
    (!disabled).then_some(!checked)
}

/// Whether a click toggles a control that takes `keys`: a mouse click
/// always does, a keyboard click only for one of `keys` ([`CHECKBOX_KEYS`]:
/// space; [`SWITCH_KEYS`]: enter and space). `key` is the key of a keyboard
/// click, `None` for a mouse click. The controls take only their keys on
/// key-down, so this is the same rule stated over the click that arrives.
///
/// [`SWITCH_KEYS`]: crate::components::SWITCH_KEYS
pub fn toggles(keys: &[KeyboardButton], key: Option<KeyboardButton>) -> bool {
    key.is_none_or(|key| keys.contains(&key))
}

/// The key behind a click, `None` for a mouse or touch click.
pub(crate) fn click_key(event: &ClickEvent) -> Option<KeyboardButton> {
    match event {
        ClickEvent::Keyboard(click) => Some(click.button),
        ClickEvent::Mouse(_) | ClickEvent::Touch(_) => None,
    }
}

/// A checkbox's node: Radix's `checkbox`, named by its owner, checked or
/// not, required or not, with its owner's description.
pub fn checkbox_semantics(name: &SharedString, description: Option<SharedString>, checked: bool, required: bool) -> Semantics {
    Semantics::new(Role::CheckBox).name(name.clone()).maybe_description(description).checked(checked).required(required)
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let semantics =
            checkbox_semantics(&self.name, self.description.clone(), self.checked, self.required).error(self.error.clone());
        let t = &cx.ui_theme();
        let (ring, ring_color) = (t.ring, focus_ring(t));
        let style = checkbox_style(self.checked, t);
        let (checked, disabled) = (self.checked, self.disabled);
        let (focus, on_click) = interaction(disabled, self.focus, self.on_click);
        let focused = focus.as_ref().is_some_and(|handle| handle.is_focused(window));
        let ring_shown = shows_ring(focused, modality(window, cx), false);
        // size-4 shrink-0 rounded-[4px] border border-input
        let mut checkbox = div()
            .id(self.id)
            .semantics(&semantics)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(CHECKBOX_SIZE)
            .rounded(CHECKBOX_RADIUS)
            .border_1()
            .border_color(style.border)
            .when_some(style.background, |d, background| d.bg(background))
            .text_color(style.tick)
            .when(ring_shown, |d| d.border_color(ring))
            .focus_ring(ring_shown, ring_color, window)
            .when(disabled, |d| inert_press(d.opacity(DISABLED_OPACITY).cursor_not_allowed()))
            .when(!disabled, |d| d.cursor_pointer())
            .when_some(focus, |d, handle| {
                d.track_focus(&handle)
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| focus_from_pointer(&handle, window, cx))
            })
            .when_some(on_click, |d, on_click| {
                activates(
                    d,
                    &CHECKBOX_KEYS,
                    Box::new(move |event, window, cx| {
                        if toggles(&CHECKBOX_KEYS, click_key(event))
                            && let Some(value) = toggle_request(checked, disabled)
                        {
                            on_click(&value, window, cx);
                        }
                    }),
                )
            })
            .when(checked, |d| d.child(Icon::Check.size(CHECKBOX_TICK_SIZE)));
        // The owner's layout refinements win over the component's.
        checkbox.style().refine(&self.style);
        checkbox
    }
}

/// A checkbox group's `Other` row (G28): a checkbox named and labelled
/// `label`, and the owner's input inline after the label.
#[derive(IntoElement)]
pub struct CheckboxOther {
    checkbox: Checkbox,
    label: SharedString,
    input: Entity<TextInput>,
    hit_targets: Option<(SharedString, SharedString)>,
}

impl CheckboxOther {
    /// The row of `checkbox` (its id, name, state, focus and handler the
    /// owner's), labelled `label`, with `input` after the label.
    pub fn new(checkbox: Checkbox, label: impl Into<SharedString>, input: &Entity<TextInput>) -> Self {
        Self { checkbox, label: label.into(), input: input.clone(), hit_targets: None }
    }

    /// Records the checkbox and the input as hit targets under these names
    /// (`primitives::hit_targets`, test instrumentation: nothing drawn
    /// changes).
    pub fn hit_targets(mut self, checkbox: impl Into<SharedString>, input: impl Into<SharedString>) -> Self {
        self.hit_targets = Some((checkbox.into(), input.into()));
        self
    }
}

impl RenderOnce for CheckboxOther {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (checkbox_name, input_name) = self.hit_targets.unzip();
        div()
            .debug_selector(|| "checkbox-other".into())
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .w_full()
            .min_w_0()
            .child(self.checkbox.maybe_hit_target(checkbox_name))
            .child(div().flex_none().text_size(rems(0.875)).font_weight(gpui::FontWeight::MEDIUM).child(self.label))
            .child(div().flex_1().min_w_0().child(Input::new(&self.input).maybe_hit_target(input_name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A click asks for the opposite value, and a disabled toggle asks for
    /// nothing.
    #[test]
    fn a_toggle_asks_for_the_opposite_value_unless_disabled() {
        assert_eq!(toggle_request(false, false), Some(true));
        assert_eq!(toggle_request(true, false), Some(false));
        assert_eq!(toggle_request(false, true), None);
        assert_eq!(toggle_request(true, true), None);
    }

    /// A checkbox: mouse clicks and space toggle, enter doesn't. A switch:
    /// mouse clicks, space and enter all toggle, as Radix's button does.
    #[test]
    fn space_and_the_mouse_toggle_and_enter_only_a_switch() {
        use crate::components::SWITCH_KEYS;
        assert!(toggles(&CHECKBOX_KEYS, None));
        assert!(toggles(&CHECKBOX_KEYS, Some(KeyboardButton::Space)));
        assert!(!toggles(&CHECKBOX_KEYS, Some(KeyboardButton::Enter)));
        assert!(toggles(&SWITCH_KEYS, None));
        assert!(toggles(&SWITCH_KEYS, Some(KeyboardButton::Space)));
        assert!(toggles(&SWITCH_KEYS, Some(KeyboardButton::Enter)));
    }

    #[test]
    fn a_checkbox_is_named_by_its_owner_and_reads_its_state() {
        use crate::a11y::Checked;
        let s = checkbox_semantics(&"Run commands".into(), Some("Asks first".into()), true, false);
        assert_eq!((s.role, s.name.as_deref(), s.state.checked), (Role::CheckBox, Some("Run commands"), Some(Checked::On)));
        assert_eq!((s.description.as_deref(), s.state.required), (Some("Asks first"), Some(false)));
        let s = checkbox_semantics(&"x".into(), None, false, true);
        assert_eq!((s.state.checked, s.state.required), (Some(Checked::Off), Some(true)));
    }

    struct OtherHost {
        focus: gpui::FocusHandle,
        input: Entity<TextInput>,
        checked: bool,
    }

    impl gpui::Render for OtherHost {
        fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let this = cx.weak_entity();
            let checkbox = Checkbox::new("other", "Other", self.checked).focus(&self.focus).on_click(move |checked, _, cx| {
                let checked = *checked;
                this.update(cx, |host, cx| {
                    host.checked = checked;
                    cx.notify();
                })
                .ok();
            });
            div().w(gpui::px(300.)).child(CheckboxOther::new(checkbox, "Other", &self.input))
        }
    }

    /// The `Other` row (G28): the checkbox, its label, then the input in
    /// the same row; space on the checkbox asks to check it, and typing in
    /// the input, the owner's, checks it.
    #[test]
    fn the_other_row_holds_its_input_beside_its_label() {
        use gpui::AppContext as _;
        let mut app = crate::test_support::app();
        let (host, cx) = app.add_window_view(|_, cx| {
            let input = cx.new(|cx| TextInput::new("", cx).with_name("Other"));
            cx.subscribe(&input, |host: &mut OtherHost, _, _: &crate::text_input::TextInputEvent, cx| {
                host.checked = true;
                cx.notify();
            })
            .detach();
            OtherHost { focus: cx.focus_handle(), input, checked: false }
        });
        cx.run_until_parked();
        let row = cx.debug_bounds("checkbox-other").expect("the row");
        assert!(row.size.height < gpui::px(40.), "one row: {row:?}");
        let (focus, input) = host.read_with(cx, |host, _| (host.focus.clone(), host.input.clone()));
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.simulate_keystrokes("space");
        assert!(host.read_with(cx, |host, _| host.checked), "space checks it");
        cx.simulate_keystrokes("space");
        assert!(!host.read_with(cx, |host, _| host.checked), "and unchecks it");
        let handle = input.read_with(cx, gpui::Focusable::focus_handle);
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.simulate_input("BSD");
        assert!(host.read_with(cx, |host, _| host.checked), "typing checks it");
    }

    /// A keyboard click carries its key, a mouse click none.
    #[test]
    fn a_click_names_its_key_or_none() {
        use gpui::{Bounds, KeyboardClickEvent, MouseClickEvent};
        for button in [KeyboardButton::Enter, KeyboardButton::Space] {
            let click = ClickEvent::Keyboard(KeyboardClickEvent { button, bounds: Bounds::default() });
            assert_eq!(click_key(&click), Some(button));
        }
        assert_eq!(click_key(&ClickEvent::Mouse(MouseClickEvent::default())), None);
    }
}
