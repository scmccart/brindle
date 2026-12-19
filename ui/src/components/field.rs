//! Follows: https://ui.shadcn.com/docs/components/field
//!
//! shadcn's Field parts (`apps/v4/registry/bases/radix/ui/field.tsx`, Vega's
//! `cn-field-*`):
//!
//! - `FieldSet`: a column of fields under an optional legend (`flex
//!   flex-col gap-6`, `gap-3` holding a checkbox or radio group).
//! - `FieldLegend`: the set's legend, `font-medium` at `text-base`
//!   (`FieldLegendVariant::Legend`) or `text-sm` (`Label`), wrapping.
//! - `FieldGroup`: a column of fields (`flex flex-col gap-7`), `gap-3` as a
//!   checkbox group (`FieldGroup::checkbox_group`).
//! - `Field`: one field, its label over its control (`flex flex-col
//!   gap-3`), or in a row beside it (`FieldOrientation::Horizontal`, a
//!   checkbox's: `flex-row items-center`).
//! - `FieldLabel`: the label, `text-sm font-medium leading-snug`, wrapping;
//!   a required field's ends with ` *` ([`label_text`]).
//! - `FieldDescription`: muted `text-sm leading-normal`, wrapping.
//! - `FieldError`: the error, in the destructive colour at `text-sm`,
//!   wrapping.
//!
//! Brindle addition (G32): `FieldGroup::checkbox_keys`, a checkbox group's keys: up and down move focus between its checkboxes, wrapping, and 1 to 9 toggle and focus the Nth ([`checkbox_key`]), nothing while focus is outside them (in the `Other` row's input).
//!
//! Accessibility: a `FieldSet` given a name is a group named by it (its
//! legend's text: gpui has no `aria-labelledby`); the other parts add no
//! node, and the owner names each field's control by its label and gives
//! it the description and the error as its description.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    RenderOnce, SharedString, Styled, Window, div, prelude::FluentBuilder, rems,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::theme::ActiveTheme;

/// A field set: fields under an optional legend.
#[derive(IntoElement)]
pub struct FieldSet {
    id: ElementId,
    name: Option<SharedString>,
    choices: bool,
    required: bool,
    error: Option<SharedString>,
    children: Vec<AnyElement>,
}

impl FieldSet {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), name: None, choices: false, required: false, error: None, children: Vec::new() }
    }

    /// A named set its form needs answered (a required checkbox group):
    /// read as required to assistive technology. Nothing is drawn for it.
    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// Why its form refuses a named set's value, as its `FieldError` shows
    /// it: read in the description ([`crate::a11y::spoken_description`]).
    /// Nothing is drawn for it.
    pub fn error(mut self, error: Option<SharedString>) -> Self {
        self.error = error;
        self
    }

    /// What assistive technology calls the set: its legend's text. A named
    /// set is a group.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// The set holds a checkbox or radio group: its parts sit closer
    /// (`has-[>[data-slot=checkbox-group]]:gap-3`).
    pub fn choices(mut self, choices: bool) -> Self {
        self.choices = choices;
        self
    }
}

impl ParentElement for FieldSet {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// A named field set's node: a group named by its legend, required or not.
pub fn field_set_semantics(name: &SharedString, required: bool) -> Semantics {
    Semantics::new(Role::Group).name(name.clone()).required(required)
}

impl RenderOnce for FieldSet {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let semantics = self.name.as_ref().map(|name| field_set_semantics(name, self.required).error(self.error.clone()));
        let set = div()
            .id(self.id)
            .debug_selector(|| "field-set".into())
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .when(self.choices, |d| d.gap_3())
            .when(!self.choices, |d| d.gap(rems(1.5)))
            .children(self.children);
        match semantics {
            Some(semantics) => set.semantics(&semantics),
            None => set,
        }
    }
}

/// A legend's size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldLegendVariant {
    #[default]
    Legend,
    Label,
}

/// A field set's legend.
#[derive(IntoElement)]
pub struct FieldLegend {
    text: SharedString,
    variant: FieldLegendVariant,
}

impl FieldLegend {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), variant: FieldLegendVariant::Legend }
    }

    pub fn variant(mut self, variant: FieldLegendVariant) -> Self {
        self.variant = variant;
        self
    }
}

impl RenderOnce for FieldLegend {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let size = match self.variant {
            FieldLegendVariant::Legend => rems(1.),
            FieldLegendVariant::Label => rems(0.875),
        };
        div()
            .debug_selector(|| "field-legend".into())
            .text_size(size)
            .font_weight(FontWeight::MEDIUM)
            .whitespace_normal()
            .child(self.text)
    }
}

/// What a key does in a checkbox group of `count` checkboxes (G32).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckboxKey {
    /// Focus moves to this checkbox.
    Move(usize),
    /// This checkbox is toggled and focused.
    Toggle(usize),
}

/// The key `key` pressed with focus on checkbox `focused` of `count`:
/// up and down move to the previous and next checkbox, wrapping as the
/// radio group's arrows do; `1` to `9` toggle the Nth. None for any other
/// key, a digit past the last checkbox, or no checkbox focused.
pub fn checkbox_key(count: usize, focused: Option<usize>, key: &str) -> Option<CheckboxKey> {
    let at = focused.filter(|at| *at < count)?;
    match key {
        "up" => Some(CheckboxKey::Move((at + count - 1) % count)),
        "down" => Some(CheckboxKey::Move((at + 1) % count)),
        _ => {
            let mut chars = key.chars();
            let digit = chars.next().filter(|_| chars.next().is_none())?.to_digit(10).filter(|digit| *digit >= 1)? as usize;
            (digit <= count).then_some(CheckboxKey::Toggle(digit - 1))
        }
    }
}

/// What toggling the Nth checkbox asks of the owner.
type OnToggle = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

/// A checkbox group's keys: its checkboxes' focus handles in order, and
/// what toggling the Nth asks of the owner.
#[derive(Clone)]
struct CheckboxKeys {
    handles: Vec<FocusHandle>,
    on_toggle: OnToggle,
}

/// A group of fields.
#[derive(IntoElement, Default)]
pub struct FieldGroup {
    checkbox_group: bool,
    keys: Option<CheckboxKeys>,
    children: Vec<AnyElement>,
}

impl FieldGroup {
    pub fn new() -> Self {
        Self::default()
    }

    /// A checkbox group's fields sit closer (`data-slot=checkbox-group`).
    pub fn checkbox_group(mut self) -> Self {
        self.checkbox_group = true;
        self
    }

    /// A checkbox group's keys (G32): while focus is on one of `handles`
    /// (the group's checkboxes in order), up and down move focus between
    /// them, wrapping, and 1 to 9 focus the Nth and ask the owner to
    /// toggle it (`on_toggle`, the checkbox's index). Keys typed in an
    /// input of the group (the `Other` row's) are left alone.
    pub fn checkbox_keys(
        mut self,
        handles: Vec<FocusHandle>,
        on_toggle: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.keys = Some(CheckboxKeys { handles, on_toggle: Rc::new(on_toggle) });
        self
    }
}

impl ParentElement for FieldGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for FieldGroup {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .debug_selector(|| "field-group".into())
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .when(self.checkbox_group, |d| d.gap_3())
            .when(!self.checkbox_group, |d| d.gap(rems(1.75)))
            .when_some(self.keys, |d, keys| {
                d.on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let keystroke = &event.keystroke;
                    if keystroke.modifiers.modified() {
                        return;
                    }
                    let focused = keys.handles.iter().position(|handle| handle.is_focused(window));
                    let Some(key) = checkbox_key(keys.handles.len(), focused, &keystroke.key) else { return };
                    match key {
                        CheckboxKey::Move(to) => window.focus(&keys.handles[to], cx),
                        CheckboxKey::Toggle(at) => {
                            window.focus(&keys.handles[at], cx);
                            (keys.on_toggle)(at, window, cx);
                        }
                    }
                    cx.stop_propagation();
                })
            })
            .children(self.children)
    }
}

/// How a field lays out its label and control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldOrientation {
    /// The label over the control.
    #[default]
    Vertical,
    /// The control and the label in a row (a checkbox's field).
    Horizontal,
}

/// One field: its label, description, control and error, in the order the
/// owner gives them.
#[derive(IntoElement, Default)]
pub struct Field {
    orientation: FieldOrientation,
    children: Vec<AnyElement>,
}

impl Field {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn orientation(mut self, orientation: FieldOrientation) -> Self {
        self.orientation = orientation;
        self
    }
}

impl ParentElement for Field {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Field {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let field = div().debug_selector(|| "field".into()).flex().w_full().min_w_0().gap_3();
        match self.orientation {
            FieldOrientation::Vertical => field.flex_col(),
            FieldOrientation::Horizontal => field.flex_row().items_center(),
        }
        .children(self.children)
    }
}

/// What a label reads: its text, and ` *` after a required field's.
pub fn label_text(text: &str, required: bool) -> SharedString {
    if required { format!("{text} *").into() } else { text.to_string().into() }
}

/// A field's label.
#[derive(IntoElement)]
pub struct FieldLabel {
    text: SharedString,
    required: bool,
}

impl FieldLabel {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), required: false }
    }

    /// Marks a required field's label ([`label_text`]).
    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }
}

impl RenderOnce for FieldLabel {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .debug_selector(|| "field-label".into())
            .min_w_0()
            .text_size(rems(0.875))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_normal()
            .child(label_text(&self.text, self.required))
    }
}

/// A field's description.
#[derive(IntoElement)]
pub struct FieldDescription {
    text: SharedString,
}

impl FieldDescription {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }
}

impl RenderOnce for FieldDescription {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        div()
            .debug_selector(|| "field-description".into())
            .text_size(rems(0.875))
            .text_color(t.muted_foreground)
            .whitespace_normal()
            .child(self.text)
    }
}

/// The error under a field (or a row that asks something): what went wrong.
#[derive(IntoElement)]
pub struct FieldError {
    text: SharedString,
}

impl FieldError {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }
}

impl RenderOnce for FieldError {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        div()
            .debug_selector(|| "field-error".into())
            .text_size(rems(0.875))
            .text_color(t.destructive)
            .whitespace_normal()
            .child(self.text)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, px};

    use super::*;
    use crate::test_support;

    struct Host;

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(120.)).child(FieldError::new("the browser login timed out after a while"))
        }
    }

    /// A long error wraps inside its width rather than running past it.
    #[test]
    fn a_long_error_wraps() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host);
        cx.run_until_parked();
        let error = cx.debug_bounds("field-error").expect("the error shows");
        assert!(error.size.width <= px(120.), "{error:?}");
        assert!(error.size.height > px(30.), "more than one line: {error:?}");
    }

    struct Form;

    impl Render for Form {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(320.)).child(
                FieldSet::new("set")
                    .name("Targets")
                    .child(FieldLegend::new("Targets"))
                    .child(
                        Field::new()
                            .child(FieldLabel::new("Name").required(true))
                            .child(FieldDescription::new("Your full name"))
                            .child(div().debug_selector(|| "control".into()).h(px(36.)))
                            .child(FieldError::new("Required")),
                    ),
            )
        }
    }

    /// The spec's "Label, description and error" and "A field set": the
    /// legend over the field, the label over its description, the control
    /// under them and the error under the control.
    #[test]
    fn a_field_stacks_its_label_description_control_and_error() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Form);
        cx.run_until_parked();
        let mut bounds = |selector: &'static str| cx.debug_bounds(selector).expect(selector);
        let legend = bounds("field-legend");
        let label = bounds("field-label");
        let description = bounds("field-description");
        let control = bounds("control");
        let error = bounds("field-error");
        assert!(legend.bottom() <= label.top(), "{legend:?} over {label:?}");
        assert!(label.bottom() <= description.top(), "{label:?} over {description:?}");
        assert!(description.bottom() <= control.top(), "{description:?} over {control:?}");
        assert!(control.bottom() <= error.top(), "{control:?} over {error:?}");
    }

    /// A named set is a group named by its legend, read required when its
    /// form needs it answered; a required label's text ends with its mark.
    #[test]
    fn a_named_set_is_a_group_and_a_required_label_is_marked() {
        let set = field_set_semantics(&"Targets".into(), false);
        assert_eq!((set.role, set.name.as_deref(), set.state.required), (Role::Group, Some("Targets"), Some(false)));
        assert_eq!(field_set_semantics(&"Targets".into(), true).state.required, Some(true));
        assert_eq!(label_text("Name", true), "Name *");
        assert_eq!(label_text("Name", false), "Name");
    }

    struct Row;

    impl Render for Row {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(320.)).child(
                Field::new()
                    .orientation(FieldOrientation::Horizontal)
                    .child(div().debug_selector(|| "box".into()).size(px(16.)))
                    .child(FieldLabel::new("Linux")),
            )
        }
    }

    struct Boxes {
        handles: Vec<FocusHandle>,
        input: gpui::Entity<crate::text_input::TextInput>,
        toggled: Rc<std::cell::RefCell<Vec<usize>>>,
    }

    impl Render for Boxes {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let toggled = self.toggled.clone();
            let boxes = ["Linux", "Windows", "macOS"]
                .into_iter()
                .zip(&self.handles)
                .map(|(name, handle)| crate::Checkbox::new(name, name, false).focus(handle).into_any_element());
            div().w(px(320.)).child(
                FieldGroup::new()
                    .checkbox_group()
                    .checkbox_keys(self.handles.clone(), move |at, _, _| toggled.borrow_mut().push(at))
                    .children(boxes)
                    .child(crate::Input::new(&self.input)),
            )
        }
    }

    /// G32: up and down move focus between the checkboxes, wrapping; a
    /// digit focuses and toggles the Nth; a digit past the last, a modified
    /// one and one typed in the group's input do nothing to the group.
    #[test]
    fn a_checkbox_groups_arrows_and_digits() {
        use gpui::AppContext as _;
        assert_eq!(checkbox_key(3, Some(0), "up"), Some(CheckboxKey::Move(2)), "wraps up");
        assert_eq!(checkbox_key(3, Some(2), "down"), Some(CheckboxKey::Move(0)), "wraps down");
        assert_eq!(checkbox_key(3, Some(1), "3"), Some(CheckboxKey::Toggle(2)));
        for none in ["4", "0", "a", "space", "enter", "left"] {
            assert_eq!(checkbox_key(3, Some(1), none), None, "{none}");
        }
        assert_eq!(checkbox_key(3, None, "down"), None, "focus outside the checkboxes");

        let mut app = test_support::app();
        let toggled = Rc::new(std::cell::RefCell::new(Vec::new()));
        let (host, cx) = app.add_window_view({
            let toggled = toggled.clone();
            move |_, cx| Boxes {
                handles: (0..3).map(|_| cx.focus_handle()).collect(),
                input: cx.new(|cx| crate::text_input::TextInput::new("", cx).with_name("Other")),
                toggled,
            }
        });
        let (handles, input) = host.read_with(cx, |host, _| (host.handles.clone(), host.input.clone()));
        let focused = |cx: &mut gpui::VisualTestContext| {
            cx.update(|window, _| handles.iter().position(|handle| handle.is_focused(window)))
        };
        cx.update(|window, cx| window.focus(&handles[0], cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("down");
        assert_eq!(focused(cx), Some(1));
        cx.simulate_keystrokes("down down");
        assert_eq!(focused(cx), Some(0), "wrapped");
        cx.simulate_keystrokes("up");
        assert_eq!(focused(cx), Some(2), "wrapped back");
        cx.simulate_keystrokes("2");
        assert_eq!((focused(cx), toggled.borrow().clone()), (Some(1), vec![1]), "the Nth focused and toggled");
        cx.simulate_keystrokes("9 0 ctrl-3");
        assert_eq!(toggled.borrow().len(), 1, "past the last, and modified: ignored");

        let handle = input.read_with(cx, |input, cx| gpui::Focusable::focus_handle(input, cx));
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.simulate_keystrokes("2 down");
        assert_eq!(toggled.borrow().len(), 1, "the input's keys aren't the group's");
        assert_eq!(input.read_with(cx, |input, _| input.text().to_string()), "2");
    }

    /// A horizontal field puts its control beside its label.
    #[test]
    fn a_horizontal_field_puts_its_control_beside_its_label() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Row);
        cx.run_until_parked();
        let control = cx.debug_bounds("box").expect("the box");
        let label = cx.debug_bounds("field-label").expect("the label");
        assert!(control.right() <= label.left(), "{control:?} beside {label:?}");
    }
}
