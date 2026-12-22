//! Follows: https://ui.shadcn.com/docs/components/skeleton
//!
//! `Skeleton`: shadcn's skeleton (`bg-muted rounded-md animate-pulse`), a
//! muted rounded block that stands for content on its way.
//!
//! Like [`Spinner`](super::Spinner), it pulses at the step its owner gives
//! ([`Skeleton::pulse`], [`SKELETON_STEPS`] to a pulse) and asks for no
//! animation frames: gpui's repeating animation redraws the whole window on
//! every display frame. Without a step it is steady at full strength. It
//! takes no focus, handles no pointer events and has no accessibility node.
//! Size it through `Styled`.

use gpui::{App, Hsla, InteractiveElement, IntoElement, Refineable, RenderOnce, StyleRefinement, Styled, Window, div};

use crate::theme::{ActiveTheme, Tokens};

/// A skeleton's pulse steps: one cycle of `animate-pulse`.
pub const SKELETON_STEPS: u32 = 16;

/// The weakest a skeleton pulses to, `animate-pulse`'s `opacity: .5`.
pub const SKELETON_FLOOR: f32 = 0.5;

/// A skeleton's strength at `step` of [`SKELETON_STEPS`]: full at step 0,
/// down to [`SKELETON_FLOOR`] half way through and back, after Tailwind's
/// `pulse` keyframes (`50% { opacity: .5 }`, with an ease-in-out).
pub fn skeleton_strength(step: u32) -> f32 {
    let turn = (step % SKELETON_STEPS) as f32 / SKELETON_STEPS as f32;
    SKELETON_FLOOR + (1. - SKELETON_FLOOR) * (0.5 + 0.5 * (turn * std::f32::consts::TAU).cos())
}

/// A skeleton's resolved look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkeletonStyle {
    /// `bg-muted`.
    pub background: Hsla,
    /// How strongly it is drawn, 1 at full.
    pub strength: f32,
    /// `rounded-md`.
    pub radius: gpui::Rems,
}

/// A skeleton at `step` of its pulse (`None`: steady) in the colours of `t`.
pub fn skeleton_style(step: Option<u32>, t: &Tokens) -> SkeletonStyle {
    SkeletonStyle { background: t.muted, strength: step.map_or(1., skeleton_strength), radius: t.radius_md() }
}

/// A skeleton. Size it through `Styled` (`h-4 w-[250px]`).
#[derive(IntoElement)]
pub struct Skeleton {
    step: Option<u32>,
    style: StyleRefinement,
}

impl Default for Skeleton {
    fn default() -> Self {
        Self::new()
    }
}

impl Skeleton {
    pub fn new() -> Self {
        Self { step: None, style: StyleRefinement::default() }
    }

    /// The step of the pulse to draw, counted from 0; [`SKELETON_STEPS`]
    /// make one.
    pub fn pulse(mut self, step: u32) -> Self {
        self.step = Some(step);
        self
    }
}

impl Styled for Skeleton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Skeleton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = skeleton_style(self.step, &cx.ui_theme());
        let mut block = div()
            .debug_selector(|| "ui-skeleton".into())
            .flex_none()
            .bg(style.background)
            .rounded(style.radius)
            .opacity(style.strength);
        block.style().refine(&self.style);
        block
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, ParentElement, Render, px};

    use super::*;
    use crate::test_support;

    /// Full strength at the start of a pulse, the floor half way, and
    /// back; the steps in between are in order.
    #[test]
    fn the_pulse_goes_down_to_half_and_back() {
        assert_eq!(skeleton_strength(0), 1.);
        assert!((skeleton_strength(SKELETON_STEPS / 2) - SKELETON_FLOOR).abs() < 1e-6);
        assert_eq!(skeleton_strength(SKELETON_STEPS), skeleton_strength(0));
        let falling: Vec<f32> = (0..=SKELETON_STEPS / 2).map(skeleton_strength).collect();
        assert!(falling.windows(2).all(|pair| pair[0] > pair[1]), "{falling:?}");
        for step in 0..SKELETON_STEPS {
            assert!((SKELETON_FLOOR..=1.).contains(&skeleton_strength(step)), "{step}");
            assert!((skeleton_strength(step) - skeleton_strength(SKELETON_STEPS - step)).abs() < 1e-6, "{step}: symmetric");
        }
    }

    /// The look on `muted`, rounded, per step; steady without one.
    #[test]
    fn a_skeleton_is_a_muted_block_at_the_owners_step() {
        for t in [Tokens::neutral_light(), Tokens::neutral_dark()] {
            let steady = skeleton_style(None, &t);
            assert_eq!((steady.background, steady.strength, steady.radius), (t.muted, 1., t.radius_md()));
            let low = skeleton_style(Some(SKELETON_STEPS / 2), &t);
            assert_eq!(low.background, t.muted);
            assert!(low.strength < steady.strength);
            assert_ne!(skeleton_style(Some(0), &t).strength, low.strength);
        }
    }

    struct Host {
        step: u32,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().child(Skeleton::new().pulse(self.step).w(px(100.)).h(px(16.)))
        }
    }

    /// The spec's "A pulsing skeleton", and that it is a plain block: sized
    /// by its owner, no node, no hit target of its own.
    #[test]
    fn a_skeleton_is_drawn_sized_by_its_owner() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host { step: 0 });
        cx.run_until_parked();
        let bounds = cx.debug_bounds("ui-skeleton").expect("drawn");
        assert_eq!((bounds.size.width, bounds.size.height), (px(100.), px(16.)));
    }
}
