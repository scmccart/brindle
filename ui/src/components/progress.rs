//! Follows: https://ui.shadcn.com/docs/components/progress
//!
//! `Progress`: shadcn's progress bar, a `h-1.5` `rounded-full` track on
//! `muted` whose indicator, in `primary`, fills the owner's share of it
//! from the start. The share is clamped to the track ([`progress_share`]):
//! below 0 (or not a number) is empty, above 1 full.

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div,
    relative, rems,
};

use crate::a11y::{Range, Role, Semantic as _, Semantics};
use crate::theme::ActiveTheme;

/// `share` clamped to the track: 0 for a negative share or one that is not
/// a number, 1 for one above 1.
pub fn progress_share(share: f32) -> f32 {
    if share.is_nan() { 0. } else { share.clamp(0., 1.) }
}

/// The bar's node: Radix's `progressbar`, named by the owner, its value the
/// share in percent of 0 to 100.
pub fn progress_semantics(name: &SharedString, share: f32) -> Semantics {
    let percent = f64::from((progress_share(share) * 100.).round());
    Semantics::new(Role::ProgressIndicator).name(name.clone()).range(Range::new(percent, 0., 100.))
}

/// A progress bar.
#[derive(IntoElement)]
pub struct Progress {
    id: ElementId,
    name: SharedString,
    share: f32,
}

impl Progress {
    /// A bar filled to `share` of its track (0 to 1), which assistive
    /// technology calls `name` (what it measures).
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, share: f32) -> Self {
        Self { id: id.into(), name: name.into(), share: progress_share(share) }
    }
}

impl RenderOnce for Progress {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.ui_theme();
        div()
            .id(self.id)
            .semantics(&progress_semantics(&self.name, self.share))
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

    /// A bar reads its share in percent, of 0 to 100, clamped as drawn.
    #[test]
    fn a_bar_reads_its_share_in_percent() {
        let s = progress_semantics(&"Context".into(), 0.4);
        assert_eq!((s.role, s.name.as_deref()), (Role::ProgressIndicator, Some("Context")));
        assert_eq!(s.value, Some(crate::a11y::Value::Range(Range::new(40., 0., 100.))));
        assert_eq!(progress_semantics(&"x".into(), 1.5).value, Some(crate::a11y::Value::Range(Range::new(100., 0., 100.))));
    }

    struct Host;

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(200.)).child(Progress::new("bar", "Upload", 0.25))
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
