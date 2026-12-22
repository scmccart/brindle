//! Follows: https://ui.shadcn.com/docs/components/sidebar
//!
//! The sidebar's groups and menus (OpenSpec change `ui-sidebar`): the group
//! and its label, action and content, the menu, its items and buttons, their
//! actions, badges and skeletons, and the sub-menu. The sidebar itself, its
//! state and presentation are in [`sidebar`](super::sidebar).

use gpui::{ElementId, SharedString};

/// A menu button's variants (`variant`): default and outline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarMenuButtonVariant {
    #[default]
    Default,
    Outline,
}

/// A menu button's sizes (`size`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarMenuButtonSize {
    #[default]
    Default,
    Sm,
    Lg,
}

/// A sub-menu button's sizes (`size`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarMenuSubButtonSize {
    Sm,
    #[default]
    Md,
}

/// The width of a menu skeleton's bar, as a share of the row (0.5 to 0.9),
/// from its id: a fixed hash, so the same skeleton keeps its width however
/// often it is drawn. The reference draws a random width once per mount; a
/// `RenderOnce` builder has no mount, so a random width would change on
/// every frame (`ui-sidebar` decision 10).
pub fn skeleton_width(id: &ElementId) -> f32 {
    // FNV-1a over the id's text, which is stable across runs.
    let text = SharedString::from(format!("{id:?}"));
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    // 50% to 90% in whole percents, as `Math.floor(Math.random() * 40) + 50`.
    0.5 + ((hash >> 16) % 41) as f32 / 100.
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A skeleton's bar is between 50% and 90% of its row, and the same
    /// for the same id.
    #[test]
    fn a_skeleton_width_is_between_half_and_nine_tenths_and_stable() {
        let mut distinct = std::collections::BTreeSet::new();
        for n in 0..200 {
            let id = ElementId::from(SharedString::from(format!("skeleton-{n}")));
            let width = skeleton_width(&id);
            assert!((0.5..=0.9).contains(&width), "{id:?}: {width}");
            assert_eq!(width, skeleton_width(&id), "{id:?}");
            distinct.insert((width * 100.).round() as u32);
        }
        assert!(distinct.len() > 10, "widths vary with the id: {distinct:?}");
        assert_eq!(skeleton_width(&"a".into()), skeleton_width(&"a".into()));
    }
}
