//! Gap: G45 of `agents-sent-files`, approved by the user in the mockup of
//! 2026-12-22. Its counterpart is shadcn's Dialog
//! (https://ui.shadcn.com/docs/components/dialog), which is a panel in the
//! middle of the window, with Carousel's previous and next buttons
//! (https://ui.shadcn.com/docs/components/carousel). This one fills its
//! owner's area, as `Sheet` does, and not the window.
//!
//! `ImageView`: the picture a person pressed, over the zone: a header with
//! the file's name and its place among the images (`2 of 3`), a `Show in
//! Folder` outline button and a close button, and under it the stage, the
//! picture between the previous and next buttons. The picture is scaled to
//! fit and never enlarged past its own size. While it loads the stage shows
//! how much has arrived in a [`Progress`] bar; a picture that can't be shown
//! says why in place, and `Show in Folder` stays.
//!
//! The previous and next buttons are Carousel's (`ArrowLeft` and
//! `ArrowRight` in a round outline icon button), with no sliding: gpui
//! can't transform a `div`. At either end of the images the button for
//! going further is disabled, and its keys do nothing. The view's key
//! context, [`IMAGE_VIEW_CONTEXT`], binds escape to [`Dismiss`], and the
//! left and right arrows and `<` and `>` to [`ImagePrevious`] and
//! [`ImageNext`] (`default_bindings`).
//!
//! As a `Sheet` is, it is drawn in its owner's tree: the owner gives it the
//! panel's focus handle and the buttons', keeps Tab among them while it is
//! open, moves focus in on opening, and gives it back on closing. A press on
//! the bare stage or the margin around it closes it (Radix's dialog closes
//! on a press outside its content); a press on a control or the picture does
//! not. It changes nothing itself.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement, IntoElement, MouseButton, ParentElement, ImageSource, RenderOnce,
    SharedString, Styled, StyledImage, Window, div, prelude::FluentBuilder, rems,
};

use crate::a11y::Semantic as _;
use crate::actions::{Dismiss, ImageNext, ImagePrevious};
use crate::components::dialog::dialog_semantics;
use crate::components::{Button, Progress, Tooltip, TooltipFor as _, one_line};
use crate::icon::{Icon, IconElement};
use crate::primitives::focus_visible::focus_from_pointer;
use crate::primitives::hit_targets::HitTargetExt;
use crate::style::{ButtonSize, ButtonVariant};
use crate::theme::ActiveTheme;

/// The view's key context.
pub const IMAGE_VIEW_CONTEXT: &str = "UiImageView";

/// The close button's name.
pub const CLOSE_IMAGE_VIEW: &str = "Close";

/// The previous button's name.
pub const PREVIOUS_IMAGE: &str = "Previous image";

/// The next button's name.
pub const NEXT_IMAGE: &str = "Next image";

/// The folder button's label.
pub const SHOW_IN_FOLDER: &str = "Show in Folder";

/// What the stage shows.
#[derive(Clone)]
pub enum ImageViewState {
    /// `share` of it (0 to 1, [`loaded_share`]) has come, which `words` say
    /// as the owner writes sizes (none before the first answer).
    Loading { share: f32, words: SharedString },
    /// All of it came, and it is being decoded.
    Decoding,
    Shown(ImageSource),
    /// Why it can't be shown, in words.
    Failed(SharedString),
}

/// The share of a load that has come, 0 to 1; none while the total isn't
/// known.
pub fn loaded_share(got: u64, total: Option<u64>) -> f32 {
    match total {
        Some(total) if total > 0 => (got as f64 / total as f64).clamp(0., 1.) as f32,
        Some(_) | None => 0.,
    }
}

/// `2 of 3`, the image's place.
pub fn place_words(at: usize, of: usize) -> String {
    format!("{at} of {of}")
}

/// The focus handles of the view's parts, which are the owner's.
#[derive(Clone)]
pub struct ImageViewFocus {
    pub panel: FocusHandle,
    pub previous: FocusHandle,
    pub next: FocusHandle,
    pub show: FocusHandle,
    pub close: FocusHandle,
}

type Ask = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// The image view.
#[derive(IntoElement)]
pub struct ImageView {
    id: ElementId,
    name: SharedString,
    tip: Option<SharedString>,
    place: Option<(usize, usize)>,
    state: ImageViewState,
    note: Option<(SharedString, bool)>,
    can_previous: bool,
    can_next: bool,
    focus: Option<ImageViewFocus>,
    on_previous: Option<Ask>,
    on_next: Option<Ask>,
    on_show: Option<Ask>,
    on_close: Option<Ask>,
    targets: Option<[SharedString; 4]>,
}

impl ImageView {
    /// A view of the image `name`, showing `state`.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, state: ImageViewState) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            tip: None,
            place: None,
            state,
            note: None,
            can_previous: false,
            can_next: false,
            focus: None,
            on_previous: None,
            on_next: None,
            on_show: None,
            on_close: None,
            targets: None,
        }
    }

    /// The tooltip of the name, which a narrow view cuts, as its thumbnail's.
    pub fn tip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tip = Some(tip.into());
        self
    }

    /// The image is the `at`th of `of`.
    pub fn place(mut self, at: usize, of: usize) -> Self {
        self.place = Some((at, of));
        self
    }

    /// A line under the header: how showing the file in its folder goes, or
    /// why it didn't (`failed`, in the destructive colour).
    pub fn note(mut self, note: impl Into<SharedString>, failed: bool) -> Self {
        self.note = Some((note.into(), failed));
        self
    }

    /// Whether there is an image before this one, and one after it.
    pub fn ends(mut self, can_previous: bool, can_next: bool) -> Self {
        self.can_previous = can_previous;
        self.can_next = can_next;
        self
    }

    pub fn focus(mut self, focus: ImageViewFocus) -> Self {
        self.focus = Some(focus);
        self
    }

    pub fn on_previous(mut self, ask: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_previous = Some(Rc::new(ask));
        self
    }

    pub fn on_next(mut self, ask: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_next = Some(Rc::new(ask));
        self
    }

    /// `Show in Folder` pressed.
    pub fn on_show(mut self, ask: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_show = Some(Rc::new(ask));
        self
    }

    /// Escape, the close button, or a press outside the picture.
    pub fn on_close(mut self, ask: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(ask));
        self
    }

    /// Records the previous, next, `Show in Folder` and close buttons as hit
    /// targets under these names (`primitives::hit_targets`, test
    /// instrumentation: nothing drawn changes).
    pub fn hit_targets(mut self, names: [SharedString; 4]) -> Self {
        self.targets = Some(names);
        self
    }
}

/// Runs `ask`, when there is one.
fn run(ask: &Option<Ask>, window: &mut Window, cx: &mut App) {
    if let Some(ask) = ask {
        ask(window, cx);
    }
}

impl RenderOnce for ImageView {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let place = self.place.map(|(at, of)| SharedString::from(place_words(at, of)));
        let semantics = dialog_semantics(&self.name, place.as_ref());
        let [previous_target, next_target, show_target, close_target] =
            self.targets.clone().map_or([None, None, None, None], |names| names.map(Some));
        let focus = self.focus.clone();
        let handle = |pick: fn(&ImageViewFocus) -> &FocusHandle| focus.as_ref().map(|focus| pick(focus).clone());

        let (previous, next) = (self.on_previous.clone(), self.on_next.clone());
        let (previous_key, next_key) = (self.on_previous.clone(), self.on_next.clone());
        let (can_previous, can_next) = (self.can_previous, self.can_next);
        let step = |id: &'static str, icon: Icon, name: &'static str, enabled: bool, ask: Option<Ask>, focus: Option<FocusHandle>| {
            Button::icon_only(id, icon, name)
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::IconSm)
                .rounded_full()
                .disabled(!enabled)
                .when_some(focus, |button, handle| button.focus(&handle))
                .on_click(move |_, window, cx| run(&ask, window, cx))
        };
        let previous_button = step("image-view-previous", Icon::ArrowLeft, PREVIOUS_IMAGE, can_previous, previous, handle(|f| &f.previous));
        let next_button = step("image-view-next", Icon::ArrowRight, NEXT_IMAGE, can_next, next, handle(|f| &f.next));

        let (show_ask, close_ask) = (self.on_show.clone(), self.on_close.clone());
        let (escape, outside) = (self.on_close.clone(), self.on_close.clone());
        let show_button = Button::new("image-view-show", SHOW_IN_FOLDER)
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm)
            .when_some(handle(|f| &f.show), |button, handle| button.focus(&handle))
            .on_click(move |_, window, cx| run(&show_ask, window, cx));
        let close_button = Button::icon_only("image-view-close", Icon::X, CLOSE_IMAGE_VIEW)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconSm)
            .when_some(handle(|f| &f.close), |button, handle| button.focus(&handle))
            .on_click(move |_, window, cx| run(&close_ask, window, cx));

        let shown = matches!(self.state, ImageViewState::Shown(_));
        let stage: AnyElement = match self.state {
            ImageViewState::Shown(image) => gpui::img(image)
                .debug_selector(|| "image-view-picture".into())
                .size_full()
                .object_fit(gpui::ObjectFit::ScaleDown)
                .into_any_element(),
            ImageViewState::Loading { share, words } => div()
                .debug_selector(|| "image-view-loading".into())
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .w(rems(16.))
                .max_w_full()
                .child(Progress::new("image-view-progress", format!("Loading {}", self.name), share))
                .when(!words.is_empty(), |d| d.child(div().text_color(t.muted_foreground).child(words)))
                .into_any_element(),
            ImageViewState::Decoding => div()
                .debug_selector(|| "image-view-loading".into())
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .w(rems(16.))
                .max_w_full()
                .child(Progress::new("image-view-progress", format!("Drawing {}", self.name), 1.))
                .into_any_element(),
            ImageViewState::Failed(why) => div()
                .debug_selector(|| "image-view-failed".into())
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .text_color(t.muted_foreground)
                .child(IconElement::new(Icon::Image).size(rems(2.)))
                .child(div().child(why))
                .into_any_element(),
        };

        let panel_focus = self.focus.as_ref().map(|focus| focus.panel.clone());
        let pressed = panel_focus.clone();
        // A press on a control or the picture stays there.
        let keep = |d: gpui::Div| d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        div()
            .id(self.id)
            .semantics(&semantics)
            .debug_selector(|| "image-view".into())
            .key_context(IMAGE_VIEW_CONTEXT)
            .when_some(panel_focus, |d, handle| d.track_focus(&handle))
            .on_action(move |_: &Dismiss, window, cx| run(&escape, window, cx))
            .on_action(move |_: &ImagePrevious, window, cx| {
                if can_previous {
                    run(&previous_key, window, cx);
                }
            })
            .on_action(move |_: &ImageNext, window, cx| {
                if can_next {
                    run(&next_key, window, cx);
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if let Some(panel) = &pressed
                    && !window.default_prevented()
                {
                    focus_from_pointer(panel, window, cx);
                }
                run(&outside, window, cx);
            })
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(t.background)
            .text_color(t.foreground)
            .text_size(rems(0.875))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("image-view-title")
                                    .debug_selector(|| "image-view-title".into())
                                    .min_w_0()
                                    .truncate()
                                    .when_some(self.tip, |d, tip| d.tooltip_with(move |_, _| Tooltip::new(tip.clone()).wide()))
                                    .child(one_line(self.name.clone())),
                            )
                            .children(place.clone().map(|place| {
                                div().debug_selector(|| "image-view-place".into()).flex_none().text_color(t.muted_foreground).child(place)
                            })),
                    )
                    .child(
                        keep(div())
                            .debug_selector(|| "image-view-show".into())
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(show_button)
                            .maybe_hit_target(show_target),
                    )
                    .child(keep(div()).debug_selector(|| "image-view-close".into()).child(close_button).maybe_hit_target(close_target)),
            )
            .children(self.note.map(|(note, failed)| {
                div()
                    .debug_selector(|| "image-view-note".into())
                    .text_color(if failed { t.destructive } else { t.muted_foreground })
                    .child(note)
            }))
            .child(
                div()
                    .debug_selector(|| "image-view-stage".into())
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        keep(div())
                            .debug_selector(|| "image-view-previous".into())
                            .flex_none()
                            .child(previous_button)
                            .maybe_hit_target(previous_target),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .child(keep(div()).max_w_full().max_h_full().flex().justify_center().when(shown, |d| d.size_full()).child(stage)),
                    )
                    .child(
                        keep(div()).debug_selector(|| "image-view-next".into()).flex_none().child(next_button).maybe_hit_target(next_target),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{Context, ImageFormat, Modifiers, Render, TestAppContext, VisualTestContext, point, px};

    use super::*;
    use crate::test_support;

    fn picture() -> ImageSource {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="9"><rect width="16" height="9" fill="#468"/></svg>"##;
        ImageSource::Image(Arc::new(gpui::Image::from_bytes(ImageFormat::Svg, svg.to_vec())))
    }

    /// What the owner was asked, in order.
    #[derive(Default, Clone)]
    struct Asked(std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>);

    impl Asked {
        fn say(&self, what: &'static str) {
            self.0.borrow_mut().push(what);
        }
        fn all(&self) -> Vec<&'static str> {
            self.0.borrow().clone()
        }
    }

    struct Host {
        state: ImageViewState,
        ends: (bool, bool),
        focus: ImageViewFocus,
        asked: Asked,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
            let asked = self.asked.clone();
            let (previous, next, show, close) = (asked.clone(), asked.clone(), asked.clone(), asked);
            div().relative().w(px(800.)).h(px(500.)).child(
                ImageView::new("view", "chart.png", self.state.clone())
                    .place(2, 3)
                    .ends(self.ends.0, self.ends.1)
                    .focus(self.focus.clone())
                    .on_previous(move |_, _| previous.say("previous"))
                    .on_next(move |_, _| next.say("next"))
                    .on_show(move |_, _| show.say("show"))
                    .on_close(move |_, _| close.say("close")),
            )
        }
    }

    fn view(app: &mut TestAppContext, state: ImageViewState, ends: (bool, bool)) -> (&mut VisualTestContext, Asked) {
        let asked = Asked::default();
        let shared = asked.clone();
        let (host, cx) = app.add_window_view(move |_, cx| Host {
            state,
            ends,
            focus: ImageViewFocus {
                panel: cx.focus_handle(),
                previous: cx.focus_handle(),
                next: cx.focus_handle(),
                show: cx.focus_handle(),
                close: cx.focus_handle(),
            },
            asked: shared,
        });
        let panel = cx.update(|_, cx| host.read(cx).focus.panel.clone());
        cx.update(|window, cx| window.focus(&panel, cx));
        cx.run_until_parked();
        (cx, asked)
    }

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} drawn")).center();
        cx.simulate_click(at, Modifiers::none());
    }

    #[test]
    fn the_share_loaded_is_clamped_and_the_place_is_in_words() {
        assert_eq!(loaded_share(50, Some(200)), 0.25);
        assert_eq!(loaded_share(500, Some(200)), 1.);
        assert_eq!(loaded_share(5, None), 0.);
        assert_eq!(loaded_share(5, Some(0)), 0.);
        assert_eq!(place_words(2, 3), "2 of 3");
    }

    /// The spec's "Opened": the image fills the zone, with its name and
    /// `2 of 3`, the picture between the buttons.
    #[test]
    fn it_fills_its_area_with_the_name_the_place_and_the_picture_between_the_buttons() {
        let mut app = test_support::app();
        let (cx, _) = view(&mut app, ImageViewState::Shown(picture()), (true, true));
        let whole = cx.debug_bounds("image-view").expect("drawn");
        assert_eq!((whole.size.width, whole.size.height), (px(800.), px(500.)));
        assert!(cx.debug_bounds("image-view-title").is_some() && cx.debug_bounds("image-view-place").is_some());
        let (stage, picture) = (cx.debug_bounds("image-view-stage").expect("drawn"), cx.debug_bounds("image-view-picture").expect("drawn"));
        assert!(stage.contains(&picture.origin), "{picture:?} in {stage:?}");
        // The buttons are either side of it.
        let previous = cx.debug_bounds("image-view-previous").expect("drawn");
        let next = cx.debug_bounds("image-view-next").expect("drawn");
        assert!(previous.right() <= picture.left() && picture.right() <= next.left(), "{previous:?} {picture:?} {next:?}");
    }

    /// The spec's "At the end": at either end the button for going further
    /// is disabled and asks nothing, and neither do its keys.
    #[test]
    fn at_the_ends_going_further_asks_nothing() {
        let mut app = test_support::app();
        let (cx, asked) = view(&mut app, ImageViewState::Shown(picture()), (false, true));
        click(cx, "image-view-previous");
        cx.simulate_keystrokes("left");
        cx.simulate_keystrokes("<");
        assert_eq!(asked.all(), Vec::<&str>::new(), "nothing before the first");
        click(cx, "image-view-next");
        cx.simulate_keystrokes("right");
        cx.simulate_keystrokes(">");
        assert_eq!(asked.all(), ["next", "next", "next"], "the button, the arrow and `>`");
        let mut app = test_support::app();
        let (cx, asked) = view(&mut app, ImageViewState::Shown(picture()), (true, false));
        click(cx, "image-view-next");
        cx.simulate_keystrokes("right");
        cx.simulate_keystrokes(">");
        cx.simulate_keystrokes("left");
        cx.simulate_keystrokes("<");
        click(cx, "image-view-previous");
        assert_eq!(asked.all(), ["previous", "previous", "previous"]);
    }

    /// Escape, the close button, and a press outside the picture close it;
    /// a press on the picture or on `Show in Folder` doesn't.
    #[test]
    fn escape_the_close_button_and_a_press_outside_close_it() {
        let mut app = test_support::app();
        let (cx, asked) = view(&mut app, ImageViewState::Shown(picture()), (true, true));
        cx.simulate_keystrokes("escape");
        assert_eq!(asked.all(), ["close"]);
        click(cx, "image-view-picture");
        assert_eq!(asked.all(), ["close"], "a press on the picture");
        click(cx, "image-view-show");
        assert_eq!(asked.all(), ["close", "show"]);
        cx.simulate_click(point(px(3.), px(3.)), Modifiers::none());
        assert_eq!(asked.all(), ["close", "show", "close"], "a press in the margin");
        click(cx, "image-view-close");
        assert_eq!(asked.all(), ["close", "show", "close", "close"]);
    }

    /// While it loads the view shows how much has arrived; a picture that
    /// can't be shown says why, and `Show in Folder` stays.
    #[test]
    fn loading_shows_progress_and_a_failure_keeps_show_in_folder() {
        let mut app = test_support::app();
        let loading = ImageViewState::Loading { share: 0.5, words: "1 KiB of 2 KiB".into() };
        let (cx, _) = view(&mut app, loading, (true, true));
        assert!(cx.debug_bounds("image-view-loading").is_some() && cx.debug_bounds("ui-progress").is_some());
        assert!(cx.debug_bounds("image-view-picture").is_none());
        let mut app = test_support::app();
        let (cx, asked) = view(&mut app, ImageViewState::Failed("no longer kept".into()), (true, true));
        assert!(cx.debug_bounds("image-view-failed").is_some());
        click(cx, "image-view-show");
        assert_eq!(asked.all(), ["show"]);
    }

}
