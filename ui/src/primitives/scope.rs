//! A value a part of a view makes readable to the parts inside it, as
//! React's context does.
//!
//! [`Scope`] holds a value of type `T` and makes it what
//! [`Scope::current`] returns while its child is laid out, prepainted and
//! painted, restoring the outer value of that type after each phase, so a
//! scope inside another wins inside it. gpui renders a `RenderOnce` child
//! inside its parent's `request_layout`, so a part's `render` runs inside
//! the scope it is drawn in, and copies what it needs from [`Scope::current`]
//! into its handlers then. The sidebar's and the collapsible's parts read
//! theirs this way (`ThemeScope` does it for the tokens, through a `Cell` in
//! a global).
//!
//! The value is kept per thread and per type, so scopes of different types
//! don't see each other. A `deferred` child is prepainted and painted after
//! the scope has ended, so a scope goes inside a deferred element, never
//! round it.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, Window,
};

thread_local! {
    /// The innermost scope's value of each type being drawn.
    static SLOTS: RefCell<HashMap<TypeId, Box<dyn Any>>> = RefCell::new(HashMap::new());
}

/// Draws `child` with `value` readable through [`Scope::current`]. Build it
/// with [`Scope::new`].
pub(crate) struct Scope<T: Clone + 'static> {
    value: T,
    child: AnyElement,
}

impl<T: Clone + 'static> Scope<T> {
    pub(crate) fn new(value: T, child: impl IntoElement) -> Self {
        Self { value, child: child.into_any_element() }
    }

    /// The innermost scope's value of this type while one is being drawn.
    pub(crate) fn current() -> Option<T> {
        SLOTS.with(|slots| slots.borrow().get(&TypeId::of::<T>()).and_then(|value| value.downcast_ref::<T>()).cloned())
    }

    /// Runs `phase` with `value` current, restoring the outer one.
    fn within<R>(value: &T, phase: impl FnOnce() -> R) -> R {
        let outer = SLOTS.with(|slots| slots.borrow_mut().insert(TypeId::of::<T>(), Box::new(value.clone())));
        let result = phase();
        SLOTS.with(|slots| {
            let mut slots = slots.borrow_mut();
            match outer {
                Some(outer) => slots.insert(TypeId::of::<T>(), outer),
                None => slots.remove(&TypeId::of::<T>()),
            }
        });
        result
    }
}

impl<T: Clone + 'static> Element for Scope<T> {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = &mut self.child;
        (Self::within(&self.value, || child.request_layout(window, cx)), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        Self::within(&self.value, || child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        Self::within(&self.value, || child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{Context, ParentElement, Render, Styled, div, px};

    use super::*;
    use crate::test_support;

    /// What a probe read, in the order the probes ran.
    type Readings = Rc<RefCell<Vec<(&'static str, Option<u32>)>>>;

    /// An element that reads the current `u32` when it is laid out.
    struct Probe {
        name: &'static str,
        readings: Readings,
    }

    impl Element for Probe {
        type RequestLayoutState = ();
        type PrepaintState = ();

        fn id(&self) -> Option<ElementId> {
            None
        }

        fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
            None
        }

        fn request_layout(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            window: &mut Window,
            cx: &mut App,
        ) -> (LayoutId, ()) {
            self.readings.borrow_mut().push((self.name, Scope::<u32>::current()));
            let style = gpui::Style { size: gpui::size(px(10.).into(), px(10.).into()), ..Default::default() };
            (window.request_layout(style, None, cx), ())
        }

        fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut Window, _: &mut App) {}

        fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), _: &mut Window, _: &mut App) {}
    }

    struct Nested(Readings);

    impl Render for Nested {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let probe = |name| Probe { name, readings: self.0.clone() };
            div()
                .flex()
                .child(probe("before"))
                .child(Scope::new(
                    1u32,
                    div()
                        .flex()
                        .child(probe("outer"))
                        .child(Scope::new(2u32, probe("inner")))
                        .child(Scope::new("another type", probe("other type")))
                        .child(probe("outer after")),
                ))
                .child(probe("after"))
        }
    }

    /// The innermost scope's value is the current one, the outer value
    /// returns after an inner scope, a scope of another type doesn't hide
    /// it, and nothing is left once the frame is drawn.
    #[test]
    fn the_innermost_scope_wins_and_the_outer_value_returns() {
        let mut app = test_support::app();
        let readings = Readings::default();
        let shared = readings.clone();
        let (_, cx) = app.add_window_view(move |_, _| Nested(shared));
        cx.run_until_parked();
        let read = |name: &str| readings.borrow().iter().find(|(n, _)| *n == name).map(|(_, value)| *value);
        assert_eq!(read("before"), Some(None));
        assert_eq!(read("outer"), Some(Some(1)));
        assert_eq!(read("inner"), Some(Some(2)));
        assert_eq!(read("other type"), Some(Some(1)));
        assert_eq!(read("outer after"), Some(Some(1)));
        assert_eq!(read("after"), Some(None));
        assert_eq!(Scope::<u32>::current(), None);
    }
}
