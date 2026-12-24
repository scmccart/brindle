//! The Image View page.

use brindle_ui::{ImageView, ImageViewState, loaded_share};

use super::thumbnail::art;
use crate::check::*;
use crate::*;

/// The picture is drawn over the view's own background, inside the stage.
pub(crate) async fn image_view_draws_its_picture(c: &mut Checker) -> Check {
    let view = c.reveal("view-middle").await?;
    let background = c.with(|_, _, cx| over(cx.ui_theme().background, cx.ui_theme().background))?;
    let margin = c.pixel(point(view.left() + px(6.), view.bottom() - px(6.))).await?;
    ensure!(near(margin, background), "the view's corner isn't its background: {margin:?}");
    // The picture is decoded by gpui's image loader and painted once ready.
    let centre = view.center();
    let mut drawn = false;
    for _ in 0..600 {
        c.tick().await;
        drawn = !near(c.pixel(centre).await?, background);
        if drawn {
            break;
        }
    }
    ensure!(drawn, "no picture was drawn at {centre:?} in the image view");
    Ok(())
}

impl Gallery {
    pub(crate) fn image_view_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        // Each view fills a zone-sized box of its own, as it fills an agent
        // zone.
        let zone = |name: &'static str, view: ImageView| {
            recorded(
                div()
                    .relative()
                    .w(px(420.))
                    .h(px(260.))
                    .flex_none()
                    .overflow_hidden()
                    .border_1()
                    .border_color(t.border)
                    .child("A zone under its image view")
                    .child(view),
                name,
                &self.records,
            )
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Image View", cx))
            .child(heading("In the middle of three, and at the last", cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .child(zone(
                        "view-middle",
                        ImageView::new("view-middle-view", "settings-page.png", ImageViewState::Shown(art(150, 160, 90)))
                            .place(2, 3)
                            .ends(true, true),
                    ))
                    .child(zone(
                        "view-last",
                        ImageView::new("view-last-view", "empty-state.png", ImageViewState::Shown(art(30, 160, 90)))
                            .place(3, 3)
                            .ends(true, false)
                            .note("downloading… 1 KiB of 4 KiB", false),
                    )),
            )
            .child(heading("Loading, and one that is no longer kept", cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .child(zone(
                        "view-loading",
                        ImageView::new(
                            "view-loading-view",
                            "home-page.png",
                            ImageViewState::Loading { share: loaded_share(300, Some(1200)), words: "300 bytes of 1.2 KiB".into() },
                        )
                        .place(1, 3)
                        .ends(false, true),
                    ))
                    .child(zone(
                        "view-failed",
                        ImageView::new("view-failed-view", "old.png", ImageViewState::Failed("No longer kept".into()))
                            .place(1, 1)
                            .note("couldn't show it in its folder: the file is gone", true),
                    )),
            )
    }
}
