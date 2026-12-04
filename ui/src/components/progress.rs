//! Follows: https://ui.shadcn.com/docs/components/progress
//!
//! `Progress`: shadcn's progress bar, a `h-1.5` `rounded-full` track on
//! `muted` whose indicator, in `primary`, fills the owner's share of it
//! from the start. The share is clamped to the track ([`progress_share`]):
//! below 0 (or not a number) is empty, above 1 full.

use gpui::{App, InteractiveElement, IntoElement, ParentElement, RenderOnce, Styled, Window, div, relative, rems};

use crate::theme::ActiveTheme;

/// `share` clamped to the track: 0 for a negative share or one that is not
/// a number, 1 for one above 1.
pub fn progress_share(share: f32) -> f32 {
    if share.is_nan() { 0. } else { share.clamp(0., 1.) }
}

/// A progress bar.
#[derive(IntoElement)]
pub struct Progress {
    share: f32,
}

impl Progress {
    /// A bar filled to `share` of its track (0 to 1).
    pub fn new(share: f32) -> Self {
        Self { share: progress_share(share) }
    }
}

impl RenderOnce for Progress {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        div()
            .debug_selector(|| "ui-progress".into())
            .w_full()
            .h(rems(0.375))
            .rounded_full()
            .overflow_hidden()
            .bg(t.muted)
            .child(
                div()
                    .debug_selector(|| "ui-progress-indicator".into())
                    .h_full()
                    .w(relative(self.share))
                    .bg(t.primary),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, px};

    use super::*;
    use crate::test_support;

    /// Task 2.1: a share below 0 and above 1 stays on the track.
    #[test]
    fn a_share_is_clamped_to_the_track() {
        assert_eq!(progress_share(-0.5), 0.);
        assert_eq!(progress_share(0.25), 0.25);
        assert_eq!(progress_share(1.5), 1.);
        assert_eq!(progress_share(f32::NAN), 0.);
    }

    struct Host;

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(200.)).child(Progress::new(0.25))
        }
    }

    /// The spec's "Progress bars": the indicator fills its share from the
    /// track's start.
    #[test]
    fn the_indicator_fills_its_share_from_the_start() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host);
        cx.run_until_parked();
        let (track, bar) = (cx.debug_bounds("ui-progress").expect("drawn"), cx.debug_bounds("ui-progress-indicator").expect("drawn"));
        assert_eq!((bar.left(), bar.size.width, track.size.height), (track.left(), px(50.), px(6.)));
    }
}
