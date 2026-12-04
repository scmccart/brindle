//! The layer stack: which open overlay acts on an Escape or an outside press.
//!
//! [`LayerStack`] is pure and per window: every open overlay pushes a layer
//! when it opens and removes it when it closes, and only the top layer acts.
//! Dismissals are deferred to the end of the event, so every layer decides
//! against the stack as it was when the event started: a press outside both
//! a popover and the dialog under it closes the popover alone, and the
//! dialog, which wasn't top when it looked, stays.
//!
//! The registry at the bottom keeps one stack per [`WindowId`] in a crate
//! global, and it is the only thing that touches the global. The crate's
//! overlays go through it, and so can an app's own overlay code, so that
//! both agree on which layer is top.

use std::collections::HashMap;

use gpui::{App, Global, WeakFocusHandle, Window, WindowId};

/// One open overlay in its window's stack. Ids are never reused within a
/// window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerId(u64);

/// A layer and whether it is modal: a modal layer covers the window with a
/// backdrop, a non-modal one blocks the pointer only within its own bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerEntry {
    pub id: LayerId,
    pub modal: bool,
}

/// The open overlays of one window, bottom first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayerStack {
    layers: Vec<LayerEntry>,
    next_id: u64,
}

impl LayerStack {
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens a layer on top of the stack.
    pub fn push(&mut self, modal: bool) -> LayerId {
        let id = LayerId(self.next_id);
        self.next_id += 1;
        self.layers.push(LayerEntry { id, modal });
        id
    }

    /// Closes a layer, wherever it is in the stack. Returns whether it was
    /// there.
    pub fn remove(&mut self, id: LayerId) -> bool {
        let before = self.layers.len();
        self.layers.retain(|layer| layer.id != id);
        self.layers.len() < before
    }

    /// Whether `id` is the layer that acts on Escape and outside presses.
    pub fn is_top(&self, id: LayerId) -> bool {
        self.top() == Some(id)
    }

    pub fn top(&self) -> Option<LayerId> {
        self.layers.last().map(|layer| layer.id)
    }

    /// The layer's position from the bottom, which is its paint priority:
    /// deeper layers paint above.
    pub fn depth(&self, id: LayerId) -> Option<usize> {
        self.layers.iter().position(|layer| layer.id == id)
    }

    /// Whether a non-modal layer is open below `id`. A layer above one
    /// can't be deferred: the one below is drawn deferred, and gpui refuses
    /// a `defer_draw` while it draws the deferred elements.
    pub fn non_modal_below(&self, id: LayerId) -> bool {
        self.depth(id)
            .is_some_and(|depth| self.layers[..depth].iter().any(|layer| !layer.modal))
    }

    pub fn contains(&self, id: LayerId) -> bool {
        self.depth(id).is_some()
    }

    pub fn get(&self, id: LayerId) -> Option<LayerEntry> {
        self.layers.iter().find(|layer| layer.id == id).copied()
    }

    pub fn len(&self) -> usize {
        self.layers.len()
    }

    /// Whether no layer is open: the registry then drops the window's stack.
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    /// The layers, bottom first.
    pub fn layers(&self) -> &[LayerEntry] {
        &self.layers
    }

    /// Closes every layer `live` says is gone (its overlay was dropped
    /// without closing), keeping the others in order. Returns the closed
    /// ones, bottom first, for the caller to forget too.
    pub fn prune(&mut self, live: impl Fn(LayerId) -> bool) -> Vec<LayerId> {
        let dead: Vec<LayerId> = self
            .layers
            .iter()
            .map(|layer| layer.id)
            .filter(|&id| !live(id))
            .collect();
        self.layers.retain(|layer| !dead.contains(&layer.id));
        dead
    }
}

// ---- per-window registry ----------------------------------------------------

/// A window's stack, with each layer's view focus handle: a layer whose
/// handle no longer upgrades belongs to an overlay that was dropped without
/// closing (its owner went away), and is pruned on the next change or query.
#[derive(Default)]
struct WindowLayers {
    stack: LayerStack,
    handles: HashMap<LayerId, WeakFocusHandle>,
}

impl WindowLayers {
    /// Closes the layers whose view's handle no longer upgrades
    /// ([`LayerStack::prune`]) and forgets their handles.
    fn prune(&mut self) {
        let handles = &self.handles;
        let dead = self.stack.prune(|id| {
            handles
                .get(&id)
                .is_some_and(|handle| handle.upgrade().is_some())
        });
        for id in dead {
            self.handles.remove(&id);
        }
    }
}

/// The crate global: one stack per window.
#[derive(Default)]
struct Layers {
    windows: HashMap<WindowId, WindowLayers>,
}

impl Global for Layers {}

/// Opens a layer in `window` for the view whose focus handle is `handle`,
/// which also tells the registry when the layer's overlay is gone.
pub fn push(window: &Window, modal: bool, handle: WeakFocusHandle, cx: &mut App) -> LayerId {
    let layers = cx
        .default_global::<Layers>()
        .windows
        .entry(window.window_handle().window_id())
        .or_default();
    layers.prune();
    let id = layers.stack.push(modal);
    layers.handles.insert(id, handle);
    id
}

/// Closes a layer. Nothing happens when it is already gone.
pub fn remove(window: &Window, id: LayerId, cx: &mut App) {
    let window_id = window.window_handle().window_id();
    let Some(layers) = cx.default_global::<Layers>().windows.get_mut(&window_id) else {
        return;
    };
    layers.stack.remove(id);
    layers.handles.remove(&id);
    layers.prune();
    if layers.stack.is_empty() {
        cx.global_mut::<Layers>().windows.remove(&window_id);
    }
}

/// Whether `id` is the top layer of `window`, so it acts on an Escape or an
/// outside press. Called from event handlers, where the stack is the one the
/// event started with, since dismissals apply only after the event.
pub fn is_top(window: &Window, id: LayerId, cx: &mut App) -> bool {
    let window_id = window.window_handle().window_id();
    let Some(layers) = cx.default_global::<Layers>().windows.get_mut(&window_id) else {
        return false;
    };
    layers.prune();
    layers.stack.is_top(id)
}

/// The stack of `window`, or `None` when it has no open layers. Read-only
/// (it prunes nothing), so it can be called while rendering.
pub fn stack<'a>(window: &Window, cx: &'a App) -> Option<&'a LayerStack> {
    let layers = cx
        .try_global::<Layers>()?
        .windows
        .get(&window.window_handle().window_id())?;
    Some(&layers.stack)
}

/// The paint priority of `id` in `window`, or `None` when it isn't open.
/// Read-only, so it can be called while rendering.
pub fn depth(window: &Window, id: LayerId, cx: &App) -> Option<usize> {
    stack(window, cx)?.depth(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_top_layer_acts() {
        let mut stack = LayerStack::new();
        assert!(stack.is_empty());
        assert_eq!(stack.top(), None);
        let dialog = stack.push(true);
        assert!(stack.is_top(dialog));
        let popover = stack.push(false);
        assert!(stack.is_top(popover));
        assert!(!stack.is_top(dialog));
        assert_eq!(stack.depth(dialog), Some(0));
        assert_eq!(stack.depth(popover), Some(1));
        assert_eq!(
            stack.get(dialog),
            Some(LayerEntry {
                id: dialog,
                modal: true
            })
        );
        assert_eq!(
            stack.get(popover),
            Some(LayerEntry {
                id: popover,
                modal: false
            })
        );
        // Closing the top layer hands the top back.
        assert!(stack.remove(popover));
        assert!(stack.is_top(dialog));
        assert!(!stack.is_top(popover));
        assert!(!stack.contains(popover));
        assert_eq!(stack.depth(popover), None);
        // Removing twice is harmless.
        assert!(!stack.remove(popover));
        assert_eq!(stack.len(), 1);
    }

    #[test]
    fn removing_a_middle_layer_keeps_the_order() {
        let mut stack = LayerStack::new();
        let a = stack.push(true);
        let b = stack.push(false);
        let c = stack.push(false);
        assert!(stack.remove(b));
        assert_eq!(
            stack.layers().iter().map(|l| l.id).collect::<Vec<_>>(),
            [a, c]
        );
        assert!(stack.is_top(c));
        assert_eq!(stack.depth(c), Some(1));
        // Ids are never reused.
        let d = stack.push(false);
        assert_ne!(d, b);
        assert_eq!(stack.depth(d), Some(2));
    }

    #[test]
    fn non_modal_below_looks_at_the_layers_under_a_layer_only() {
        let mut stack = LayerStack::new();
        let dialog = stack.push(true);
        let popover = stack.push(false);
        let menu = stack.push(false);
        // Nothing is below the bottom layer, and only a modal is below the popover.
        assert!(!stack.non_modal_below(dialog));
        assert!(!stack.non_modal_below(popover));
        // The popover is below the menu.
        assert!(stack.non_modal_below(menu));
        // A modal above a non-modal has one below it.
        let second_dialog = stack.push(true);
        assert!(stack.non_modal_below(second_dialog));
        // Closing the popover frees the menu.
        stack.remove(popover);
        assert!(!stack.non_modal_below(menu));
        // An unknown layer has nothing below it.
        assert!(!stack.non_modal_below(popover));
    }

    /// b41 #2: pruning closes the layers that aren't live, wherever they
    /// are, keeps the rest in order and says which it closed; a stack left
    /// with no layer is empty, which is when the registry drops it.
    #[test]
    fn pruning_closes_the_layers_that_are_gone() {
        struct Case {
            layers: usize,
            dead: &'static [usize],
            kept: &'static [usize],
            empty: bool,
        }
        let cases = [
            Case {
                layers: 0,
                dead: &[],
                kept: &[],
                empty: true,
            },
            Case {
                layers: 3,
                dead: &[],
                kept: &[0, 1, 2],
                empty: false,
            },
            Case {
                layers: 3,
                dead: &[1],
                kept: &[0, 2],
                empty: false,
            },
            Case {
                layers: 3,
                dead: &[0, 2],
                kept: &[1],
                empty: false,
            },
            Case {
                layers: 1,
                dead: &[0],
                kept: &[],
                empty: true,
            },
            Case {
                layers: 3,
                dead: &[2, 1, 0],
                kept: &[],
                empty: true,
            },
        ];
        for case in cases {
            let mut stack = LayerStack::new();
            let ids: Vec<LayerId> = (0..case.layers).map(|n| stack.push(n % 2 == 0)).collect();
            let dead: Vec<LayerId> = case.dead.iter().map(|&n| ids[n]).collect();
            let closed = stack.prune(|id| !dead.contains(&id));
            // Bottom first, whatever order the dead were named in.
            let mut expected = case.dead.to_vec();
            expected.sort_unstable();
            assert_eq!(closed, expected.iter().map(|&n| ids[n]).collect::<Vec<_>>());
            let kept: Vec<LayerId> = stack.layers().iter().map(|layer| layer.id).collect();
            assert_eq!(kept, case.kept.iter().map(|&n| ids[n]).collect::<Vec<_>>());
            assert_eq!(stack.is_empty(), case.empty);
            assert_eq!(stack.len(), case.kept.len());
            // Pruning again closes nothing.
            assert!(stack.prune(|id| !dead.contains(&id)).is_empty());
        }
    }

    /// A press outside both a popover and the dialog it was opened from
    /// reaches both layers' outside-press handlers in one event. Each decides
    /// against the stack as it was when the event started, and the
    /// dismissals apply afterwards, so only the popover closes. Deciding and
    /// removing one layer at a time would close the dialog too.
    #[test]
    fn decisions_against_a_snapshot_dont_cascade() {
        let mut stack = LayerStack::new();
        let dialog = stack.push(true);
        let popover = stack.push(false);
        let handlers = [popover, dialog];

        let snapshot = stack.clone();
        let dismiss: Vec<LayerId> = handlers
            .into_iter()
            .filter(|id| snapshot.is_top(*id))
            .collect();
        for id in &dismiss {
            stack.remove(*id);
        }
        assert_eq!(dismiss, [popover]);
        assert!(stack.contains(dialog));
        assert!(stack.is_top(dialog));

        // The cascade that deferring avoids.
        let mut eager = LayerStack::new();
        let dialog = eager.push(true);
        let popover = eager.push(false);
        for id in [popover, dialog] {
            if eager.is_top(id) {
                eager.remove(id);
            }
        }
        assert!(eager.is_empty());
    }
}
