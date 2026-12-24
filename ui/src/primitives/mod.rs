//! The overlay primitives: layering, dismissal, focus containment and
//! return, placement, list navigation, focus-visible tracking and the
//! hit-target registry. The decisions are pure functions; the GPUI glue
//! around them is thin.

pub mod chat;
pub mod chip_text;
pub(crate) mod columns;
pub mod focus_scope;
pub mod focus_visible;
pub mod hit_targets;
pub mod layer;
pub mod nav;
pub mod overlay;
pub mod placement;
pub(crate) mod scope;
pub mod selectable;
pub mod text_selection;
pub mod theme_scope;

pub use chat::{ChatInset, ChatSurface, PartSpace, RemScope, chat_inset, drop_frame};
pub use chip_text::ChipText;
pub use focus_scope::{FocusScope, FocusStops, TabDirection, cycle};
pub use focus_visible::{Modality, focus_from_pointer, modality, set_modality, shows_ring};
pub use hit_targets::{
    HitRecord, HitScope, HitTarget, HitTargetExt, clear_hit_targets, enable_hit_targets, hit_scope, hit_target, hit_targets,
    hit_targets_enabled, record_hit_target,
};
pub use layer::{LayerEntry, LayerId, LayerStack};
pub use nav::{ListNav, TYPEAHEAD_TIMEOUT, Typeahead, typeahead_find, typeahead_find_labelled};
pub use overlay::{
    BACKDROP_TARGET, DismissTarget, ENTER_DURATION, Overlay, OverlayKind, deferred_priority, dismiss_on_request, dismiss_target,
    enter_animation_id, initial_focus, restore_focus, wrap_in_deferred,
};
pub use selectable::{SELECTION_OPACITY, SelectableText, SelectionFrame, TextPress};
pub use text_selection::{Granularity, Hit};
pub use theme_scope::ThemeScope;
pub use placement::{
    Align, Anchored, EDGE_MARGIN, Placement, SIDE_OFFSET, Side, anchor_trigger, available_height, place, place_within,
};
