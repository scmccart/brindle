//! Gap: G44 of `agents-sent-files`, approved by the user in the mockup of
//! 2026-12-22. Its counterpart is shadcn's Attachment
//! (https://ui.shadcn.com/docs/components/attachment), which shows a file as
//! a box of media, a title and a description and has no picture of its own
//! size.
//!
//! `Thumbnail`: a bordered tile 132 px wide, as `Attachment`'s box is, with
//! the picture on top and the file's name under it, cut with an ellipsis. The
//! picture has the proportions the file's header gave, so the tile's height
//! is known before the picture has arrived and the conversation doesn't move
//! when it does ([`thumbnail_picture_height`]). A [`ThumbnailState`] says what
//! the picture shows: a [`Skeleton`] while it waits or loads, the picture
//! once the owner decoded it, or the `image` icon when it can't be drawn.
//!
//! A press on the tile asks the owner ([`Thumbnail::on_press`]), as
//! `Attachment`'s does. It takes no focus and has no stop of its own: the
//! owner says how the keyboard reaches it. Its node is a button named by the
//! file's name and, until the picture shows, its state ([`thumbnail_name`]),
//! so a person using assistive technology hears both. What the tile has no
//! room for, the whole name and where the file is, is its tooltip and its
//! node's description ([`Thumbnail::tip`]).

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, ImageSource, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, div, prelude::FluentBuilder, px, rems,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::components::{Skeleton, Tooltip, TooltipFor as _, one_line};
use crate::icon::{Icon, IconElement};
use crate::theme::ActiveTheme;

/// A tile's width.
pub const TILE_WIDTH: Pixels = px(132.);

/// The tallest a tile's picture is: a square, so a tall picture is fitted
/// whole inside it.
pub const TILE_PICTURE_MOST: Pixels = TILE_WIDTH;

/// The least tall a tile's picture is, so a very wide picture still has a
/// place a pointer can press.
pub const TILE_PICTURE_LEAST: Pixels = px(24.);

/// What the picture of a tile is.
#[derive(Clone)]
pub enum ThumbnailState {
    /// Not asked for yet: out of view, or behind others.
    Waiting,
    /// On its way, or being decoded.
    Loading,
    /// The decoded picture.
    Shown(ImageSource),
    /// It can't be drawn, or the server no longer keeps it.
    Failed,
}

/// The height of the picture area for a picture of `width` by `height`
/// pixels in a tile [`TILE_WIDTH`] wide: its proportions kept, between
/// [`TILE_PICTURE_LEAST`] and [`TILE_PICTURE_MOST`]. A picture with no
/// width (which can't be made) gets a square.
pub fn thumbnail_picture_height(width: u32, height: u32) -> Pixels {
    if width == 0 {
        return TILE_PICTURE_MOST;
    }
    let scaled = TILE_WIDTH.as_f32() * height as f32 / width as f32;
    px(scaled.round().clamp(TILE_PICTURE_LEAST.as_f32(), TILE_PICTURE_MOST.as_f32()))
}

/// What a tile in `state` is called to assistive technology: the file's name
/// and, until its picture shows, how far it is.
pub fn thumbnail_name(title: &str, state: &ThumbnailState) -> SharedString {
    match state {
        ThumbnailState::Waiting | ThumbnailState::Loading => format!("{title}, loading").into(),
        ThumbnailState::Shown(_) => title.to_string().into(),
        ThumbnailState::Failed => format!("{title}, can't be drawn").into(),
    }
}

/// A tile's node: a button named by [`thumbnail_name`].
pub fn thumbnail_semantics(name: SharedString, tip: Option<SharedString>) -> Semantics {
    Semantics::new(Role::Button).name(name).maybe_description(tip)
}

type OnPress = Box<dyn Fn(&mut Window, &mut App) + 'static>;

/// A thumbnail tile.
#[derive(IntoElement)]
pub struct Thumbnail {
    id: ElementId,
    title: SharedString,
    picture: (u32, u32),
    state: ThumbnailState,
    tip: Option<SharedString>,
    on_press: Option<OnPress>,
}

impl Thumbnail {
    /// A tile for the file `title`, whose picture is `width` by `height`
    /// pixels, showing `state`.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, picture: (u32, u32), state: ThumbnailState) -> Self {
        Self { id: id.into(), title: title.into(), picture, state, tip: None, on_press: None }
    }

    /// The tile's tooltip, whole however long it is: what its name, which is
    /// cut, leaves out.
    pub fn tip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tip = Some(tip.into());
        self
    }

    /// A press on the tile asks the owner.
    pub fn on_press(mut self, on_press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Box::new(on_press));
        self
    }
}

impl RenderOnce for Thumbnail {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        let muted = t.muted_foreground;
        let semantics = thumbnail_semantics(thumbnail_name(&self.title, &self.state), self.tip.clone());
        let height = thumbnail_picture_height(self.picture.0, self.picture.1);
        let picture = match self.state {
            ThumbnailState::Shown(image) => gpui::img(image)
                .debug_selector(|| "thumbnail-picture".into())
                .size_full()
                .object_fit(gpui::ObjectFit::Contain)
                .into_any_element(),
            ThumbnailState::Waiting | ThumbnailState::Loading => {
                Skeleton::new().size_full().into_any_element()
            }
            ThumbnailState::Failed => IconElement::new(Icon::Image).size(rems(1.25)).color(muted).into_any_element(),
        };
        let on_press = self.on_press;
        div()
            .id(self.id)
            .semantics(&semantics)
            .debug_selector(|| "thumbnail".into())
            .flex()
            .flex_col()
            .flex_none()
            .w(TILE_WIDTH)
            .overflow_hidden()
            .rounded(t.radius_md())
            .border_1()
            .border_color(t.border)
            .text_size(rems(0.75))
            .when_some(self.tip, |d, tip| d.tooltip_with(move |_, _| Tooltip::new(tip.clone()).wide()))
            .when_some(on_press, |d, on_press| {
                d.cursor_pointer().on_click(move |event, window, cx| {
                    if event.standard_click() {
                        on_press(window, cx);
                    }
                })
            })
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(
                div()
                    .debug_selector(|| "thumbnail-area".into())
                    .flex()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .h(height)
                    .flex_none()
                    .overflow_hidden()
                    .bg(t.muted)
                    .child(picture),
            )
            .child(
                div()
                    .debug_selector(|| "thumbnail-title".into())
                    .min_w_0()
                    .truncate()
                    .px(rems(0.4375))
                    .py(rems(0.1875))
                    .text_color(t.foreground)
                    .child(one_line(self.title)),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::Arc;

    use gpui::{Context, ImageFormat, Modifiers, Render, TestAppContext, VisualTestContext};

    use super::*;
    use crate::test_support;

    /// A picture the tile can draw.
    fn picture() -> ImageSource {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="9"><rect width="16" height="9" fill="#468"/></svg>"##;
        ImageSource::Image(Arc::new(gpui::Image::from_bytes(ImageFormat::Svg, svg.to_vec())))
    }

    struct Tile {
        title: &'static str,
        picture: (u32, u32),
        state: ThumbnailState,
        pressed: Rc<Cell<u32>>,
    }

    impl Render for Tile {
        fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
            let pressed = self.pressed.clone();
            div().w(px(400.)).child(
                Thumbnail::new("tile", self.title, self.picture, self.state.clone())
                    .tip(format!("{}\n/p/{}", self.title, self.title))
                    .on_press(move |_, _| pressed.set(pressed.get() + 1)),
            )
        }
    }

    fn tile<'a>(
        app: &'a mut TestAppContext,
        title: &'static str,
        picture: (u32, u32),
        state: ThumbnailState,
    ) -> (&'a mut VisualTestContext, Rc<Cell<u32>>) {
        let pressed = Rc::new(Cell::new(0));
        let shared = pressed.clone();
        let (_, cx) = app.add_window_view(move |_, _| Tile { title, picture, state, pressed: shared });
        cx.run_until_parked();
        (cx, pressed)
    }

    /// A picture keeps its proportions in the tile's width, inside a square,
    /// and never has no height.
    #[test]
    fn the_picture_area_keeps_the_proportions_within_a_square() {
        let height = |width, height| thumbnail_picture_height(width, height).as_f32();
        assert_eq!(height(640, 480), 99.);
        assert_eq!(height(1600, 900), 74.);
        assert_eq!(height(100, 100), 132.);
        assert_eq!(height(300, 900), 132., "a tall picture is fitted whole inside the square");
        assert_eq!(height(50_000, 1), 24., "a very wide one still has a place to press");
        assert_eq!(height(0, 10), 132.);
    }

    /// The accessible name says the file and, until the picture shows, how
    /// far it is.
    #[test]
    fn the_name_says_the_file_and_its_state() {
        assert_eq!(thumbnail_name("a.png", &ThumbnailState::Waiting), "a.png, loading");
        assert_eq!(thumbnail_name("a.png", &ThumbnailState::Loading), "a.png, loading");
        assert_eq!(thumbnail_name("a.png", &ThumbnailState::Shown(picture())), "a.png");
        assert_eq!(thumbnail_name("a.png", &ThumbnailState::Failed), "a.png, can't be drawn");
    }

    /// The spec's "Thumbnails of sent images": the tile has the size it will
    /// have, whatever its picture is doing, so nothing around it moves.
    #[test]
    fn a_tile_has_one_size_whatever_its_state() {
        let mut sizes = Vec::new();
        for state in [ThumbnailState::Waiting, ThumbnailState::Loading, ThumbnailState::Shown(picture()), ThumbnailState::Failed] {
            let mut app = test_support::app();
            let (cx, _) = tile(&mut app, "chart.png", (640, 480), state);
            let tile = cx.debug_bounds("thumbnail").expect("drawn");
            let area = cx.debug_bounds("thumbnail-area").expect("drawn");
            assert_eq!(area.size.width, TILE_WIDTH - px(2.), "inside its border");
            sizes.push(tile.size);
        }
        assert!(sizes.windows(2).all(|pair| pair[0] == pair[1]), "{sizes:?}");
        assert_eq!(sizes[0].width, TILE_WIDTH);
    }

    #[test]
    fn a_tile_shows_the_picture_or_a_stand_in() {
        let mut app = test_support::app();
        let (cx, _) = tile(&mut app, "a.png", (640, 480), ThumbnailState::Shown(picture()));
        assert!(cx.debug_bounds("thumbnail-picture").is_some());
        let mut app = test_support::app();
        let (cx, _) = tile(&mut app, "a.png", (640, 480), ThumbnailState::Loading);
        assert!(cx.debug_bounds("ui-skeleton").is_some(), "a skeleton while it loads");
        assert!(cx.debug_bounds("thumbnail-picture").is_none());
        let mut app = test_support::app();
        let (cx, _) = tile(&mut app, "a.png", (640, 480), ThumbnailState::Failed);
        assert!(cx.debug_bounds("thumbnail-picture").is_none() && cx.debug_bounds("ui-skeleton").is_none());
        assert!(cx.debug_bounds("thumbnail-title").is_some(), "the name stays");
    }

    /// A press anywhere on the tile asks the owner once.
    #[test]
    fn a_press_asks_the_owner() {
        let mut app = test_support::app();
        let (cx, pressed) = tile(&mut app, "a.png", (640, 480), ThumbnailState::Loading);
        let at = cx.debug_bounds("thumbnail").expect("drawn").center();
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(pressed.get(), 1);
    }

    /// The name the tile cuts and where the file is are its tooltip, whole.
    #[test]
    fn a_tiles_tooltip_says_what_the_tile_cuts() {
        let mut app = test_support::app();
        let (cx, _) = tile(&mut app, "a-name-longer-than-the-tile-is-wide.png", (640, 480), ThumbnailState::Loading);
        let at = cx.debug_bounds("thumbnail").expect("drawn").center();
        cx.simulate_mouse_move(at, None, Modifiers::none());
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        let shown = cx.debug_bounds("tooltip").expect("the tooltip");
        assert!(shown.size.width > TILE_WIDTH, "{shown:?}");
        let semantics = thumbnail_semantics("a.png".into(), Some("a.png\n/p/a.png".into()));
        assert_eq!(semantics, Semantics::new(Role::Button).name("a.png").description("a.png\n/p/a.png"));
    }

    /// A name holding line breaks is one line high and cut inside the tile.
    #[test]
    fn a_name_of_several_lines_is_one_line_cut_inside_the_tile() {
        let mut app = test_support::app();
        let (cx, _) = tile(&mut app, "a.png", (10, 10), ThumbnailState::Failed);
        let one = cx.debug_bounds("thumbnail-title").expect("drawn");
        let mut app = test_support::app();
        let (cx, _) = tile(&mut app, "a\nvery long name\nin three lines that goes on and on.png", (10, 10), ThumbnailState::Failed);
        let (title, tile) = (cx.debug_bounds("thumbnail-title").expect("drawn"), cx.debug_bounds("thumbnail").expect("drawn"));
        assert_eq!(title.size.height, one.size.height, "{title:?}");
        assert!(title.right() <= tile.right(), "{title:?} in {tile:?}");
    }
}
