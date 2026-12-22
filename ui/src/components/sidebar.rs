//! Follows: https://ui.shadcn.com/docs/components/sidebar
//!
//! `Sidebar`: shadcn's sidebar (OpenSpec change `ui-sidebar`): the
//! provider, the sidebar and its header, footer, content, separator and
//! input, the trigger and rail that toggle it, and the inset beside it.
//! The groups and menus inside are in [`sidebar_menu`](super::sidebar_menu).
//!
//! The owner holds the state ([`SidebarState`]: expanded or collapsed, and
//! separately whether the narrow-window sheet is open) and hands it to the
//! [`SidebarProvider`] with an `on_change` handler, which each way to toggle
//! the sidebar calls with the new state. What a sidebar draws is one value,
//! [`presentation`], a pure function of the state, the sidebar's
//! [`SidebarCollapsible`] mode and the window's [`WindowWidth`]. The
//! provider makes the state readable to the parts drawn inside it
//! ([`Scope`](crate::primitives::scope::Scope), as React's context); a part
//! drawn outside any provider draws as expanded in a wide window, and its
//! trigger asks nothing.
//!
//! The component binds no key, writes nothing to disk (the reference's
//! `sidebar_state` cookie) and keeps nothing between frames: its owner
//! toggles it from a command of its own with
//! [`SidebarState::toggled`] (`ui-sidebar` decisions 4 and 9).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement, IntoElement, ParentElement, Pixels, Refineable, RenderOnce,
    Rems, SharedString, StyleRefinement, Styled, Window, div, px, rems,
};

use crate::primitives::scope::Scope;

/// The window width below which a sidebar that can collapse is a sheet
/// (`use-mobile.ts`'s `MOBILE_BREAKPOINT`), in logical pixels: it doesn't
/// move with the text size, as the reference's doesn't.
pub const NARROW_BELOW: Pixels = px(768.);

/// Whether the window is narrow (below [`NARROW_BELOW`]) or wide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowWidth {
    Narrow,
    Wide,
}

/// The window's [`WindowWidth`], from `Window::viewport_size`'s width.
pub fn window_width(width: Pixels) -> WindowWidth {
    if width < NARROW_BELOW { WindowWidth::Narrow } else { WindowWidth::Wide }
}

/// The side of its provider's area a sidebar is on (`side`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarSide {
    #[default]
    Left,
    Right,
}

/// A sidebar's variants (`variant`): the plain panel with a border line,
/// a floating rounded panel, or one beside an inset panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarVariant {
    #[default]
    Sidebar,
    Floating,
    Inset,
}

/// A sidebar's collapsible mode (`collapsible`): off-canvas, to icons, or
/// not at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarCollapsible {
    #[default]
    Offcanvas,
    Icon,
    None,
}

/// How a collapsed sidebar collapses: the collapsible modes that can.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collapse {
    Offcanvas,
    Icon,
}

/// The owner's two facts about a sidebar (the reference's `open` and
/// `openMobile`): independent, so two fields and not an enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SidebarState {
    /// Expanded, in a wide window (`defaultOpen = true`).
    pub open: bool,
    /// The sheet is open, in a narrow window.
    pub open_mobile: bool,
}

impl Default for SidebarState {
    /// Expanded, with the sheet closed.
    fn default() -> Self {
        Self { open: true, open_mobile: false }
    }
}

impl SidebarState {
    /// What toggling the sidebar leaves: the sheet's state flipped in a
    /// narrow window, else the expanded state (the reference's
    /// `toggleSidebar`).
    pub fn toggled(self, width: WindowWidth) -> Self {
        match width {
            WindowWidth::Narrow => Self { open_mobile: !self.open_mobile, ..self },
            WindowWidth::Wide => Self { open: !self.open, ..self },
        }
    }
}

/// What a sidebar draws: a value no state combination can make
/// contradictory (a sheet collapsed to icons, a non-collapsible sidebar
/// that collapses).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarPresentation {
    /// Collapsible none: always drawn expanded, at every width.
    Fixed,
    /// A window that is narrow and a sidebar that can collapse: the
    /// narrow-window sheet.
    Sheet { open: bool },
    Expanded,
    Collapsed(Collapse),
}

/// What a sidebar of `collapsible` mode draws given `state` in a `width`
/// window (the reference's `isMobile`, `state` and `collapsible` together).
pub fn presentation(state: SidebarState, collapsible: SidebarCollapsible, width: WindowWidth) -> SidebarPresentation {
    let collapse = match collapsible {
        SidebarCollapsible::None => return SidebarPresentation::Fixed,
        SidebarCollapsible::Offcanvas => Collapse::Offcanvas,
        SidebarCollapsible::Icon => Collapse::Icon,
    };
    match width {
        WindowWidth::Narrow => SidebarPresentation::Sheet { open: state.open_mobile },
        WindowWidth::Wide if state.open => SidebarPresentation::Expanded,
        WindowWidth::Wide => SidebarPresentation::Collapsed(collapse),
    }
}

impl SidebarPresentation {
    /// Whether the sidebar's menu is drawn, so its controls are Tab stops
    /// of its owner's list: fixed, expanded, collapsed to icons, or the
    /// open sheet. Not off-canvas collapsed, nor a closed sheet.
    pub fn menu_reachable(self) -> bool {
        match self {
            SidebarPresentation::Fixed
            | SidebarPresentation::Expanded
            | SidebarPresentation::Collapsed(Collapse::Icon)
            | SidebarPresentation::Sheet { open: true } => true,
            SidebarPresentation::Collapsed(Collapse::Offcanvas) | SidebarPresentation::Sheet { open: false } => false,
        }
    }

    /// Whether Tab stays among the sidebar's own stops: the open sheet is
    /// modal.
    pub fn traps_focus(self) -> bool {
        self == SidebarPresentation::Sheet { open: true }
    }

    /// Whether the sidebar is collapsed to icons: what hides its labels,
    /// actions, badges and sub-menus.
    pub fn icon_collapsed(self) -> bool {
        self == SidebarPresentation::Collapsed(Collapse::Icon)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODES: [SidebarCollapsible; 3] = [SidebarCollapsible::Offcanvas, SidebarCollapsible::Icon, SidebarCollapsible::None];
    const WIDTHS: [WindowWidth; 2] = [WindowWidth::Narrow, WindowWidth::Wide];

    fn state(open: bool, open_mobile: bool) -> SidebarState {
        SidebarState { open, open_mobile }
    }

    #[test]
    fn a_sidebar_starts_expanded_with_its_sheet_closed() {
        assert_eq!(SidebarState::default(), state(true, false));
    }

    /// The reference's `useIsMobile`: narrow below 768px, wide from it.
    #[test]
    fn narrow_is_below_768_pixels() {
        assert_eq!(window_width(px(767.)), WindowWidth::Narrow);
        assert_eq!(window_width(px(767.9)), WindowWidth::Narrow);
        assert_eq!(window_width(px(768.)), WindowWidth::Wide);
        assert_eq!(window_width(px(1200.)), WindowWidth::Wide);
        assert_eq!(window_width(px(0.)), WindowWidth::Narrow);
    }

    /// Every collapsible mode, width and state.
    #[test]
    fn the_presentation_follows_the_mode_the_width_and_the_state() {
        for open in [true, false] {
            for open_mobile in [true, false] {
                let s = state(open, open_mobile);
                for width in WIDTHS {
                    // None is drawn expanded at every width and state.
                    assert_eq!(presentation(s, SidebarCollapsible::None, width), SidebarPresentation::Fixed);
                }
                // Narrow: the sheet, by the sheet's own state.
                for mode in [SidebarCollapsible::Offcanvas, SidebarCollapsible::Icon] {
                    assert_eq!(presentation(s, mode, WindowWidth::Narrow), SidebarPresentation::Sheet { open: open_mobile });
                }
                // Wide: expanded or collapsed as the mode collapses.
                let wide = |mode| presentation(s, mode, WindowWidth::Wide);
                if open {
                    assert_eq!(wide(SidebarCollapsible::Offcanvas), SidebarPresentation::Expanded);
                    assert_eq!(wide(SidebarCollapsible::Icon), SidebarPresentation::Expanded);
                } else {
                    assert_eq!(wide(SidebarCollapsible::Offcanvas), SidebarPresentation::Collapsed(Collapse::Offcanvas));
                    assert_eq!(wide(SidebarCollapsible::Icon), SidebarPresentation::Collapsed(Collapse::Icon));
                }
            }
        }
        assert_eq!(SidebarCollapsible::default(), SidebarCollapsible::Offcanvas);
    }

    /// A trigger in a narrow window flips the sheet and leaves the expanded
    /// state; in a wide one the reverse; twice is no change.
    #[test]
    fn toggling_changes_the_sheet_when_narrow_and_the_expanded_state_when_wide() {
        let start = SidebarState::default();
        assert_eq!(start.toggled(WindowWidth::Wide), state(false, false));
        assert_eq!(start.toggled(WindowWidth::Narrow), state(true, true));
        for width in WIDTHS {
            assert_eq!(start.toggled(width).toggled(width), start);
        }
        assert_eq!(state(false, true).toggled(WindowWidth::Wide), state(true, true));
        assert_eq!(state(false, true).toggled(WindowWidth::Narrow), state(false, false));
    }

    /// The menu is reachable (and, for the open sheet, traps Tab) as an
    /// owner's stop list needs.
    #[test]
    fn the_menu_is_reachable_unless_it_is_not_drawn() {
        let cases = [
            (SidebarPresentation::Fixed, true, false),
            (SidebarPresentation::Expanded, true, false),
            (SidebarPresentation::Collapsed(Collapse::Icon), true, false),
            (SidebarPresentation::Collapsed(Collapse::Offcanvas), false, false),
            (SidebarPresentation::Sheet { open: true }, true, true),
            (SidebarPresentation::Sheet { open: false }, false, false),
        ];
        for (presentation, reachable, traps) in cases {
            assert_eq!(presentation.menu_reachable(), reachable, "{presentation:?}");
            assert_eq!(presentation.traps_focus(), traps, "{presentation:?}");
        }
        assert!(SidebarPresentation::Collapsed(Collapse::Icon).icon_collapsed());
        assert!(!SidebarPresentation::Collapsed(Collapse::Offcanvas).icon_collapsed());
        assert!(!SidebarPresentation::Expanded.icon_collapsed());
        // Every mode and width gives a presentation with a defined reachability.
        for mode in MODES {
            for width in WIDTHS {
                let _ = presentation(SidebarState::default(), mode, width).menu_reachable();
            }
        }
    }
}
