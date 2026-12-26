//! Follows: https://ui.shadcn.com/docs/components/button
//!
//! `Button`: shadcn's button, in its six variants and four sizes.
//!
//! A `RenderOnce` builder. The owner gives it a label and/or a leading
//! [`Icon`], a variant and a size ([`button_style`] turns them into colours
//! and lengths), an `on_click` handler and, to make it focusable, a
//! `FocusHandle`. A click comes from the primary mouse button, or from the
//! key-down of enter or space while the button has focus
//! ([`activates`]; gpui's own keyboard click, on the key-up, is ignored). A
//! disabled button is drawn at half opacity, has no click handler and
//! tracks no focus, so a press on it runs nothing and moves focus nowhere
//! ([`interaction`]). The ring shows when the button is focused from the
//! keyboard ([`shows_ring`]). A tooltip (`.tooltip_for(..)`, [`TooltipFor`])
//! shows only while the button is enabled.
//!
//! Brindle addition (G43): `Button::wrap`, a label that wraps on up to a
//! number of lines (shadcn's button is `whitespace-nowrap`), for the long
//! options of a permission request. The owner may ask whether the label was
//! cut ([`Cut`]), as the font and the width it was drawn in decided.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, ClickEvent, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Pixels, Refineable, Rems, RenderOnce, SharedString, StyleRefinement, Styled, Window, canvas, div,
    prelude::FluentBuilder, rems,
};

use crate::a11y::{Assistive, Role, Semantic as _, Semantics, expand_request};
use crate::components::collapsible::{CollapsibleContext, answers_expand, with_flip};
use crate::components::dropdown_menu::DropdownTrigger;
use crate::components::tooltip::{Tooltip, TooltipFor, TooltipHandler, attach};
use crate::components::{ACTIVATION_KEYS, ClickHandler, DISABLED_OPACITY, FocusRing, activates, inert_press, interaction};
use crate::icon::Icon;
use crate::primitives::focus_visible::{focus_from_pointer, modality, shows_ring};
use crate::style::{ButtonSize, ButtonVariant, button_style};
use crate::theme::{ActiveFont, ActiveTheme};

/// A button. Build it with [`Button::new`] or [`Button::icon_only`], refine
/// its layout through `Styled` (width, margins, flex), and render it.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<Icon>,
    lead: Option<SharedString>,
    trailing_icon: Option<Icon>,
    /// The icon's side and minimum stroke instead of the size's.
    icon_size: Option<Rems>,
    icon_min_stroke: Option<Pixels>,
    /// The icon turned clockwise by this much (1 a whole turn): a spinner.
    icon_turn: f32,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
    tooltip: Option<TooltipHandler>,
    /// The label's colour ([`LabelTone`]); crate-internal.
    label_tone: LabelTone,
    /// A dot before the label ([`Button::dot`]); crate-internal.
    dot: bool,
    /// The accessible name, when it isn't the visible text: an icon-only
    /// button's, required by [`Button::icon_only`].
    name: Option<SharedString>,
    /// The dropdown this button triggers ([`Button::dropdown`]).
    dropdown: Option<DropdownTrigger>,
    /// Whether it is the nearest collapsible's trigger
    /// ([`Button::collapsible_trigger`]).
    collapsible_trigger: bool,
    /// The most lines the label wraps on ([`Button::wrap`]).
    wrap: Option<usize>,
    /// Where it says whether the wrapped label was cut ([`Button::cut`]).
    cut: Option<Cut>,
    style: StyleRefinement,
}

/// The colour of a button's label (not its lead), for the prompt input's
/// footer items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LabelTone {
    /// The variant's.
    #[default]
    Variant,
    /// The destructive colour (a value's tone, `FooterTone::Destructive`).
    Destructive,
    /// The lead's muted colour (a status that isn't on, `FooterMark`).
    Muted,
}

/// Whether a wrapped label was cut at its last lines when it was last laid
/// out (G43): what the font and the width it was drawn in made of it, not an
/// estimate from its length. A clone is the same one. The owner keeps it
/// between frames and reads it when it draws, so what it says is of the
/// frame before.
#[derive(Clone, Debug, Default)]
pub struct Cut(Rc<Cell<bool>>);

impl Cut {
    /// Whether the label's end is not drawn.
    pub fn get(&self) -> bool {
        self.0.get()
    }
}

/// Whether text needing `needed` lines is cut at `most`.
fn is_cut(needed: usize, most: usize) -> bool {
    needed > most
}

/// How many lines `text` takes in `width` in the text style `window` draws
/// with now.
fn lines_in(text: &SharedString, width: Pixels, window: &Window) -> usize {
    let style = window.text_style();
    let size = style.font_size.to_pixels(window.rem_size());
    let run = style.to_run(text.len());
    let shaped = window.text_system().shape_text(text.clone(), size, &[run], Some(width), None);
    shaped.map(|lines| lines.iter().map(|line| line.wrap_boundaries().len() + 1).sum()).unwrap_or(0)
}

impl Button {
    /// A button with a text label. `id` is the element id gpui tracks
    /// clicks by, unique among the buttons of one parent.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: Some(label.into()),
            icon: None,
            lead: None,
            trailing_icon: None,
            icon_size: None,
            icon_min_stroke: None,
            icon_turn: 0.,
            variant: ButtonVariant::default(),
            size: ButtonSize::default(),
            disabled: false,
            focus: None,
            on_click: None,
            tooltip: None,
            label_tone: LabelTone::default(),
            dot: false,
            name: None,
            dropdown: None,
            collapsible_trigger: false,
            wrap: None,
            cut: None,
            style: StyleRefinement::default(),
        }
    }

    /// A button showing only `icon`, in the square `ButtonSize::Icon`,
    /// named `name` for assistive technology (nothing visible names it;
    /// pass its tooltip's text).
    pub fn icon_only(id: impl Into<ElementId>, icon: Icon, name: impl Into<SharedString>) -> Self {
        Self { label: None, icon: Some(icon), size: ButtonSize::Icon, name: Some(name.into()), ..Self::new(id, "") }
    }

    /// The accessible name instead of the visible text.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Makes the button a [`DropdownMenu`]'s trigger for assistive
    /// technology: it reads expanded while the menu is open, and answers
    /// expand, collapse and (without an `on_click`) click by opening or
    /// closing the menu, as its keys do. The dropdown takes the pointer and
    /// the keys itself.
    ///
    /// [`DropdownMenu`]: crate::components::DropdownMenu
    pub fn dropdown(mut self, trigger: &DropdownTrigger) -> Self {
        self.dropdown = Some(trigger.clone());
        self
    }

    /// Makes the button the nearest [`Collapsible`]'s trigger (the reference's
    /// `CollapsibleTrigger asChild` around a `Button`): activating it asks
    /// the collapsible's owner for the other state after the button's own
    /// `on_click`, it reads expanded or collapsed, answers expand and
    /// collapse, and is inert while the collapsible is disabled.
    ///
    /// [`Collapsible`]: crate::components::Collapsible
    pub fn collapsible_trigger(mut self) -> Self {
        self.collapsible_trigger = true;
        self
    }

    /// Lets the label wrap on up to `lines` lines, the last cut with an
    /// ellipsis, instead of staying on one line (G43): the button is as wide
    /// as its text up to its row's width, as tall as its lines, and its
    /// text starts at the left. A label that fits on one line looks as it
    /// does without this.
    pub fn wrap(mut self, lines: usize) -> Self {
        self.wrap = Some(lines.max(1));
        self
    }

    /// Has `cut` say whether the wrapped label's end isn't drawn (G43): with
    /// the label shaped again at the width it was laid out in, in the font
    /// it is drawn in, and set when a frame is drawn, with the owner's view
    /// drawn again when that changes.
    pub fn cut(mut self, cut: &Cut) -> Self {
        self.cut = Some(cut.clone());
        self
    }

    /// A leading icon before the label.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Muted words before the label: a Model Selector's option name before
    /// its value (`Effort` in `Effort Medium`; OpenSpec change
    /// `agents-ui-reference-gaps`).
    pub fn lead(mut self, lead: impl Into<SharedString>) -> Self {
        self.lead = Some(lead.into());
        self
    }

    /// An icon after the label, such as a menu trigger's `chevron-down`.
    pub fn trailing_icon(mut self, icon: Icon) -> Self {
        self.trailing_icon = Some(icon);
        self
    }

    /// The icon drawn `size` square instead of the button size's (a 16px
    /// icon in an `IconXs` button, say).
    pub fn icon_size(mut self, size: Rems) -> Self {
        self.icon_size = Some(size);
        self
    }

    /// The icon's strokes at least `width` pixels wide
    /// ([`IconElement::min_stroke`](crate::icon::IconElement::min_stroke)).
    pub fn icon_min_stroke(mut self, width: Pixels) -> Self {
        self.icon_min_stroke = Some(width);
        self
    }

    /// The icon turned clockwise by `turns` (1 is a whole turn), for a
    /// spinner animated with gpui's `with_animation`
    /// ([`IconElement::turn`](crate::icon::IconElement::turn)).
    pub fn icon_turn(mut self, turns: f32) -> Self {
        self.icon_turn = turns;
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    /// A disabled button is drawn muted, runs nothing and takes no focus.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The handle the button is focused through. Without one it can't take
    /// focus, so enter and space can't reach it and a press moves focus
    /// nowhere.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// Runs on a primary click, and on the enter or space key-down while
    /// focused (as a `ClickEvent::Keyboard`).
    pub fn on_click(mut self, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(on_click));
        self
    }

    /// The label (not the lead) in `tone`.
    pub(crate) fn label_tone(mut self, tone: LabelTone) -> Self {
        self.label_tone = tone;
        self
    }

    /// A dot before the label: shadcn's `AvatarBadge` at its small size, a
    /// `size-2` round in the primary colour (G48; the prompt input's status
    /// item).
    pub(crate) fn dot(mut self, dot: bool) -> Self {
        self.dot = dot;
        self
    }
}

/// The tooltip shows only while the button is enabled.
impl TooltipFor for Button {
    fn tooltip_with(mut self, build: impl Fn(&mut Window, &mut App) -> Tooltip + 'static) -> Self {
        self.tooltip = Some(Box::new(build));
        self
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Button {
    /// How wide a button reading `label` with a trailing icon is, in
    /// `variant` and `size`: the label in the chrome's medium weight, the
    /// sides' padding, the gap and the icon, and the border's two pixels
    /// when the variant has one. For an owner fitting buttons in one row
    /// (OpenSpec change `agents-breadcrumb-menus`, decision 3). Measured
    /// with the text system: for `prepaint`, never `render`.
    pub fn trailing_icon_width(
        label: impl Into<SharedString>,
        variant: ButtonVariant,
        size: ButtonSize,
        window: &mut Window,
        cx: &App,
    ) -> Pixels {
        let style = button_style(variant, size, &cx.ui_theme());
        let label: SharedString = label.into();
        let rem = window.rem_size();
        let run = gpui::TextRun {
            len: label.len(),
            font: gpui::Font { weight: FontWeight::MEDIUM, ..gpui::font(cx.ui_font()) },
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text = window.text_system().shape_line(label, style.text_size.to_pixels(rem), &[run], None).width;
        let border = if style.border.is_some() { gpui::px(2.) } else { gpui::px(0.) };
        text + style.padding_x_with_icon.to_pixels(rem) * 2. + style.gap.to_pixels(rem) + style.icon_size.to_pixels(rem) + border
    }
}

/// A button's node: shadcn's (Radix's) `button`, named by the owner's name,
/// else by its visible text (the lead and the label).
pub fn button_semantics(name: Option<&SharedString>, lead: Option<&SharedString>, label: Option<&SharedString>) -> Semantics {
    let visible = match (lead, label) {
        (Some(lead), Some(label)) if !label.is_empty() => Some(SharedString::from(format!("{lead} {label}"))),
        (Some(lead), _) => Some(lead.clone()),
        (None, Some(label)) if !label.is_empty() => Some(label.clone()),
        (None, _) => None,
    };
    Semantics::new(Role::Button).maybe_name(name.cloned().or(visible))
}

impl Button {
    /// This button's node, but for what it opens.
    pub(crate) fn semantics(&self) -> Semantics {
        button_semantics(self.name.as_ref(), self.lead.as_ref(), self.label.as_ref())
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut semantics = Button::semantics(&self);
        if let Some(trigger) = &self.dropdown {
            semantics = semantics.expanded(trigger.open);
        }
        let collapsible = self.collapsible_trigger.then(CollapsibleContext::current).flatten();
        if let Some(collapsible) = &collapsible {
            semantics = semantics.expanded(collapsible.open());
        }
        let disabled = self.disabled || collapsible.as_ref().is_some_and(|context| context.disabled());
        let style = button_style(self.variant, self.size, &cx.ui_theme());
        let flip = collapsible.as_ref().and_then(|context| context.request(None));
        let (focus, on_click) = interaction(disabled, self.focus, with_flip(self.on_click, flip));
        let dropdown = self.dropdown.filter(|_| !disabled);
        let clicks_dropdown = on_click.is_none();
        let focused = focus.as_ref().is_some_and(|handle| handle.is_focused(window));
        let ring_shown = shows_ring(focused, modality(window, cx), false);
        // shadcn's `has-[>svg]:px-*`: tighter padding beside an icon.
        let padding_x =
            if self.icon.is_some() || self.trailing_icon.is_some() { style.padding_x_with_icon } else { style.padding_x };
        let wrap = self.wrap;
        let mut button = div()
            .id(self.id)
            .semantics(&semantics)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(style.gap)
            .h(style.height)
            .when_some(style.width, |d, width| d.w(width))
            .px(padding_x)
            .rounded(style.radius)
            .text_size(style.text_size)
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            // G43: a label that wraps. As tall as its lines and no shorter
            // than the size's height, never wider than the row, its text at
            // the left.
            .when(wrap.is_some(), |d| {
                d.whitespace_normal().h_auto().min_h(style.height).max_w_full().min_w_0().justify_start().text_left()
            })
            .text_color(style.foreground)
            .when_some(style.background, |d, background| d.bg(background))
            .when_some(style.border, |d, border| d.border_1().border_color(border))
            // `focus-visible:border-ring` recolours the border a variant
            // has; the ring goes outside it.
            .when(ring_shown, |d| d.when_some(style.focus_border, |d, border| d.border_color(border)))
            .when(disabled, |d| inert_press(d.opacity(DISABLED_OPACITY)))
            .when(!disabled, |d| {
                d.cursor_pointer().hover(move |mut s| {
                    s = s.text_color(style.hover_foreground);
                    if let Some(background) = style.hover_background {
                        s = s.bg(background);
                    }
                    if style.hover_underline {
                        s = s.text_decoration_1();
                    }
                    s
                })
            })
            // A press focuses the button as a pointer does (no ring); enter
            // and space reach it through the tracked handle.
            .when_some(focus, |d, handle| {
                d.track_focus(&handle)
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| focus_from_pointer(&handle, window, cx))
            })
            .when_some(on_click, |d, on_click| activates(d, &ACTIVATION_KEYS, on_click))
            .when_some(dropdown, |d, trigger| {
                let mut d = d;
                for action in [Assistive::Expand, Assistive::Collapse] {
                    let trigger = trigger.clone();
                    d = d.on_assistive(action, move |window, cx| {
                        if let Some(open) = expand_request(trigger.open, action) {
                            trigger.request(open, window, cx);
                        }
                    });
                }
                // A click toggles it, as enter does.
                d.when(clicks_dropdown, |d| {
                    d.on_assistive(Assistive::Click, move |window, cx| trigger.request(!trigger.open, window, cx))
                })
            })
            .children(self.icon.map(|icon| {
                let icon = icon.size(self.icon_size.unwrap_or(style.icon_size)).turn(self.icon_turn);
                // A muted label's icon is muted with it.
                let icon = match self.label_tone {
                    LabelTone::Muted => icon.color(cx.ui_theme().muted_foreground),
                    LabelTone::Variant | LabelTone::Destructive => icon,
                };
                match self.icon_min_stroke {
                    Some(width) => icon.min_stroke(width),
                    None => icon,
                }
            }))
            .children(self.lead.map(|lead| {
                let selector = lead.clone();
                div()
                    .debug_selector(move || format!("button-lead {selector}"))
                    .text_color(cx.ui_theme().muted_foreground)
                    .child(lead)
            }))
            .when(self.dot, |d| {
                d.child(
                    div()
                        .debug_selector(|| "button-dot".into())
                        .flex_none()
                        .size(rems(0.5))
                        .rounded_full()
                        .bg(cx.ui_theme().primary),
                )
            })
            .children(self.label.map(|label| match self.label_tone {
                LabelTone::Destructive => div()
                    .debug_selector(|| "button-label-destructive".into())
                    .text_color(cx.ui_theme().destructive)
                    .child(label)
                    .into_any_element(),
                LabelTone::Muted => div()
                    .debug_selector(|| "button-label-muted".into())
                    .text_color(cx.ui_theme().muted_foreground)
                    .child(label)
                    .into_any_element(),
                LabelTone::Variant => match wrap {
                    Some(lines) => {
                        let measure = self.cut.map(|cut| {
                            let text = label.clone();
                            canvas(
                                move |bounds, window, cx| {
                                    let now = is_cut(lines_in(&text, bounds.size.width, window), lines);
                                    if cut.0.replace(now) != now {
                                        let view = window.current_view();
                                        cx.defer(move |cx| cx.notify(view));
                                    }
                                },
                                |_, (), _, _| {},
                            )
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                        });
                        div()
                            .relative()
                            .min_w_0()
                            .py(gpui::px(3.))
                            .line_clamp(lines)
                            .text_ellipsis()
                            .child(label)
                            .children(measure)
                            .into_any_element()
                    }
                    None => label.into_any_element(),
                },
            }))
            .children(self.trailing_icon.map(|icon| icon.size(style.icon_size)));
        if let Some(collapsible) = collapsible.filter(|_| !disabled) {
            button = answers_expand(button, &collapsible);
        }
        button = attach(button, self.tooltip.filter(|_| !disabled), cx.scoped_theme());
        // The owner's layout refinements win over the component's. The ring
        // follows the corners they leave.
        button.style().refine(&self.style);
        button.focus_ring(ring_shown, style.ring, window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disabled button resolves to no click handler and no tracked focus,
    /// so a press on it runs nothing and moves focus nowhere.
    #[test]
    fn a_disabled_button_has_no_click_handler_and_tracks_no_focus() {
        assert_eq!(interaction(true, Some("handle"), Some("on_click")), (None, None));
        // Enabled, it keeps both.
        assert_eq!(interaction(false, Some("handle"), Some("on_click")), (Some("handle"), Some("on_click")));
        // Without a handle it still clicks, with the pointer only.
        assert_eq!(interaction(false, None::<&str>, Some("on_click")), (None, Some("on_click")));
        // Without a handler it still takes focus.
        assert_eq!(interaction(false, Some("handle"), None::<&str>), (Some("handle"), None));
    }

    #[test]
    fn icon_only_buttons_are_the_icon_size() {
        let button = Button::icon_only("close", Icon::X, "Close");
        assert_eq!(button.size, ButtonSize::Icon);
        assert_eq!(button.name.as_deref(), Some("Close"));
        assert_eq!(button.icon, Some(Icon::X));
        assert_eq!(button.label, None);
        assert_eq!((button.icon_size, button.icon_min_stroke), (None, None));
        let button = button.icon_size(gpui::rems(1.)).icon_min_stroke(gpui::px(2.));
        assert_eq!((button.icon_size, button.icon_min_stroke), (Some(gpui::rems(1.)), Some(gpui::px(2.))));
        // A labelled button keeps the default size with an icon added.
        let button = Button::new("save", "Save").icon(Icon::Check);
        assert_eq!(button.size, ButtonSize::Default);
        assert_eq!(button.label.as_ref().map(|label| label.as_ref()), Some("Save"));
    }

    /// A button is named by the owner's name, else by its visible text.
    #[test]
    fn a_button_is_named_by_its_name_or_its_text() {
        let s = |v: &str| SharedString::from(v.to_string());
        let named = button_semantics(Some(&s("Close")), None, None);
        assert_eq!((named.role, named.name.as_deref()), (Role::Button, Some("Close")));
        assert_eq!(button_semantics(None, None, Some(&s("Save"))).name.as_deref(), Some("Save"));
        assert_eq!(button_semantics(None, Some(&s("Effort")), Some(&s("Medium"))).name.as_deref(), Some("Effort Medium"));
        assert_eq!(button_semantics(Some(&s("Copy")), None, Some(&s("x"))).name.as_deref(), Some("Copy"));
        assert_eq!(button_semantics(None, None, Some(&s(""))).name, None);
    }
}
