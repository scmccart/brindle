//! Hit targets: the bounds a window's named elements were painted at in its
//! last frame, so a test hook can press an element by name through the
//! window's own input dispatch.
//!
//! The registry is a crate global keyed by window, like the focus-visible
//! modalities, and exists only once the app calls [`enable_hit_targets`]:
//! without it a named element costs one `has_global` check when it paints.
//! Names are plain strings the owner gives ([`HitTargetExt::hit_target`],
//! and the components' own namers for the parts an owner can't reach); the
//! crate knows no vocabulary of its own but `backdrop`, which a modal
//! overlay records over the window.
//!
//! An element is recorded when it paints, so one that is laid out but not
//! drawn (an `invisible` group's hover actions) isn't, and its bounds are
//! clipped to the content mask it paints in: an element scrolled out of
//! view is recorded `hidden`. A [`HitScope`] prefixes the names recorded
//! inside it with `PREFIX/` (an agent zone's names with its zone). The
//! owner clears a window's records ([`clear_hit_targets`]) when its root
//! renders, so they describe the last drawn frame. That relies on every
//! view repainting each frame: a `cached` view would keep its children
//! from painting, and their records would be gone after its first frame.
//!
//! This is test instrumentation, like gpui's `debug_selector`: it draws
//! nothing and changes no layout (`ui/README.md`, "Test instrumentation").

use std::collections::HashMap;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels,
    SharedString, Window, WindowId,
};

/// One named element of a window's last frame.
#[derive(Clone, Debug, PartialEq)]
pub struct HitRecord {
    /// Its name, prefixed by the scopes it painted in (`2/stop`).
    pub name: SharedString,
    /// Its bounds clipped to the content mask it painted in, in logical
    /// window pixels; its whole bounds when nothing of it is visible.
    pub bounds: Bounds<Pixels>,
    /// Its clip leaves nothing of it visible.
    pub hidden: bool,
}

/// The crate global: each window's records, and the scope prefixes of the
/// element being painted.
#[derive(Default)]
struct HitTargets {
    windows: HashMap<WindowId, Vec<HitRecord>>,
    scopes: Vec<SharedString>,
}

impl gpui::Global for HitTargets {}

/// Starts recording named elements, in every window, from the next frame.
pub fn enable_hit_targets(cx: &mut App) {
    cx.default_global::<HitTargets>();
}

/// Whether named elements are being recorded.
pub fn hit_targets_enabled(cx: &App) -> bool {
    cx.has_global::<HitTargets>()
}

/// Forgets `window`'s records: its root calls this as it renders, before
/// the frame's elements record themselves.
pub fn clear_hit_targets(window: &Window, cx: &mut App) {
    if cx.has_global::<HitTargets>() {
        let id = window.window_handle().window_id();
        cx.global_mut::<HitTargets>().windows.remove(&id);
    }
}

/// `window`'s records from its last frame, in the order they painted.
pub fn hit_targets(window: &Window, cx: &App) -> Vec<HitRecord> {
    cx.try_global::<HitTargets>()
        .and_then(|targets| targets.windows.get(&window.window_handle().window_id()).cloned())
        .unwrap_or_default()
}

/// Records `bounds` under `name` (within the scopes being painted), clipped
/// to the content mask being painted in. For a region that isn't its own
/// element, such as a range of a text; elements take
/// [`HitTargetExt::hit_target`]. Call it while painting.
pub fn record_hit_target(name: &str, bounds: Bounds<Pixels>, window: &Window, cx: &mut App) {
    if !cx.has_global::<HitTargets>() {
        return;
    }
    let mask = window.content_mask().bounds;
    let clipped = bounds.intersect(&mask);
    let hidden = clipped.size.width <= Pixels::ZERO || clipped.size.height <= Pixels::ZERO;
    let id = window.window_handle().window_id();
    let targets = cx.global_mut::<HitTargets>();
    let name = scoped(&targets.scopes, name);
    targets.windows.entry(id).or_default().push(HitRecord { name, bounds: if hidden { bounds } else { clipped }, hidden });
}

/// `name` inside `scopes`, outermost first: `A/B/name`.
fn scoped(scopes: &[SharedString], name: &str) -> SharedString {
    if scopes.is_empty() {
        return SharedString::from(name.to_string());
    }
    let mut out = String::new();
    for scope in scopes {
        out.push_str(scope);
        out.push('/');
    }
    out.push_str(name);
    out.into()
}

/// An element recorded under a name as it paints: its child, laid out,
/// prepainted and painted as if alone (it adds no layout node, so it
/// changes nothing of the layout around it).
pub struct HitTarget {
    name: SharedString,
    child: AnyElement,
}

/// Records `child`'s painted bounds under `name`.
pub fn hit_target(name: impl Into<SharedString>, child: impl IntoElement) -> HitTarget {
    HitTarget { name: name.into(), child: child.into_any_element() }
}

/// `.hit_target(name)` on any element: the element, recorded under `name`
/// as it paints. Call it last, after the element's own builders.
pub trait HitTargetExt: IntoElement {
    fn hit_target(self, name: impl Into<SharedString>) -> HitTarget {
        hit_target(name, self)
    }

    /// As [`Self::hit_target`] when `name` is given; the element alone,
    /// with nothing recorded, when it isn't.
    fn maybe_hit_target(self, name: Option<SharedString>) -> AnyElement {
        match name {
            Some(name) => hit_target(name, self).into_any_element(),
            None => self.into_any_element(),
        }
    }
}

impl<E: IntoElement> HitTargetExt for E {}

impl Element for HitTarget {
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
        (self.child.request_layout(window, cx), ())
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
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        record_hit_target(&self.name, bounds, window, cx);
        self.child.paint(window, cx);
    }
}

/// An element whose named descendants are recorded as `PREFIX/NAME`.
pub struct HitScope {
    prefix: SharedString,
    child: AnyElement,
}

/// Records the names painted inside `child` with `prefix/` before them.
pub fn hit_scope(prefix: impl Into<SharedString>, child: impl IntoElement) -> HitScope {
    HitScope { prefix: prefix.into(), child: child.into_any_element() }
}

impl Element for HitScope {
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
        (self.child.request_layout(window, cx), ())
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
        self.child.prepaint(window, cx);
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
        let enabled = cx.has_global::<HitTargets>();
        if enabled {
            cx.global_mut::<HitTargets>().scopes.push(self.prefix.clone());
        }
        self.child.paint(window, cx);
        if enabled {
            cx.global_mut::<HitTargets>().scopes.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, div, prelude::*, px};

    use super::*;
    use crate::Button;
    use crate::test_support;

    #[test]
    fn scopes_prefix_names() {
        assert_eq!(scoped(&[], "stop").as_ref(), "stop");
        assert_eq!(scoped(&["2".into()], "stop").as_ref(), "2/stop");
        assert_eq!(scoped(&["a".into(), "b".into()], "x:1").as_ref(), "a/b/x:1");
    }

    /// A window with a named button, a list 20px high whose second row is
    /// out of view, a scoped stop, and a row of three buttons, named or not.
    struct Host {
        named: bool,
        extra: bool,
    }

    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            clear_hit_targets(window, cx);
            let named = self.named;
            let row_button = move |ix: usize| {
                let button = Button::new(("row", ix), format!("Button {ix}"));
                let name = named.then(|| SharedString::from(format!("row:{ix}")));
                div().debug_selector(move || format!("row-{ix}")).child(button.maybe_hit_target(name))
            };
            div()
                .w(px(400.))
                .flex()
                .flex_col()
                .child(div().h(px(10.)))
                .child(div().debug_selector(|| "save".into()).child(Button::new("save", "Save").hit_target("save")))
                .child(
                    div()
                        .h(px(20.))
                        .overflow_hidden()
                        .child(div().h(px(20.)).child("shown").hit_target("shown"))
                        .child(div().h(px(20.)).child("scrolled").hit_target("scrolled")),
                )
                .child(hit_scope("2", div().h(px(5.)).w(px(5.)).hit_target("stop")))
                .child(div().flex().gap(px(4.)).children((0..3).map(row_button)))
                .when(self.extra, |d| d.child(div().h(px(5.)).hit_target("extra")))
        }
    }

    fn records(cx: &mut gpui::VisualTestContext) -> Vec<HitRecord> {
        cx.update(|window, cx| hit_targets(window, cx))
    }

    fn named(records: &[HitRecord], name: &str) -> Option<HitRecord> {
        records.iter().find(|r| r.name.as_ref() == name).cloned()
    }

    #[test]
    fn a_target_records_its_painted_bounds_and_its_clip() {
        let mut app = test_support::app();
        app.update(enable_hit_targets);
        let (_, cx) = app.add_window_view(|_, _| Host { named: true, extra: false });
        cx.run_until_parked();
        let painted = cx.debug_bounds("save").expect("drawn");
        let records = records(cx);
        assert_eq!(named(&records, "save"), Some(HitRecord { name: "save".into(), bounds: painted, hidden: false }));
        let shown = named(&records, "shown").expect("recorded");
        assert!(!shown.hidden && shown.bounds.size.height == px(20.), "{shown:?}");
        let scrolled = named(&records, "scrolled").expect("recorded");
        assert!(scrolled.hidden, "{scrolled:?}");
        assert_eq!(scrolled.bounds.origin.y, shown.bounds.origin.y + px(20.));
        assert!(named(&records, "2/stop").is_some(), "{records:?}");
        assert!(named(&records, "stop").is_none(), "{records:?}");
        assert_eq!(records.len(), 7, "{records:?}");
        // Another frame records them again, rather than twice.
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert_eq!(self::records(cx).len(), 7);
    }

    #[test]
    fn naming_changes_no_painted_bounds() {
        let bounds = |named: bool| {
            let mut app = test_support::app();
            app.update(enable_hit_targets);
            let (_, cx) = app.add_window_view(|_, _| Host { named, extra: false });
            cx.run_until_parked();
            let rows: Vec<_> = (0..3).map(|ix| cx.debug_bounds(Box::leak(format!("row-{ix}").into_boxed_str()))).collect();
            (rows, records(cx))
        };
        let (unnamed, unnamed_records) = bounds(false);
        let (named_rows, named_records) = bounds(true);
        assert_eq!(unnamed, named_rows);
        assert!(unnamed.iter().all(Option::is_some));
        assert!(unnamed_records.iter().all(|r| !r.name.starts_with("row:")), "{unnamed_records:?}");
        for (ix, row) in named_rows.iter().enumerate() {
            let record = named(&named_records, &format!("row:{ix}")).expect("recorded");
            assert_eq!(Some(record.bounds), *row);
        }
    }

    #[test]
    fn a_name_not_drawn_in_the_next_frame_is_gone() {
        let mut app = test_support::app();
        app.update(enable_hit_targets);
        let (host, cx) = app.add_window_view(|_, _| Host { named: false, extra: true });
        cx.run_until_parked();
        assert!(named(&records(cx), "extra").is_some());
        cx.update(|_, cx| host.update(cx, |host, cx| {
            host.extra = false;
            cx.notify();
        }));
        cx.run_until_parked();
        let records = records(cx);
        assert!(named(&records, "extra").is_none(), "{records:?}");
        assert!(named(&records, "save").is_some(), "{records:?}");
    }

    #[test]
    fn nothing_is_recorded_while_the_registry_is_off() {
        let mut app = test_support::app();
        let (_, cx) = app.add_window_view(|_, _| Host { named: true, extra: true });
        cx.run_until_parked();
        assert!(cx.update(|_, cx| !hit_targets_enabled(cx)));
        assert!(records(cx).is_empty());
    }
}
