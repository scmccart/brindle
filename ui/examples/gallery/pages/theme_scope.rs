//! The Theme Scope page.

use crate::*;
use crate::check::*;

/// The phases a [`ScopeProbe`] runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Layout,
    Prepaint,
    Paint,
}

/// What the theme scope section's probes read in the last frame, by probe
/// name: the active set's background in each phase, in order.
pub(crate) type ScopeReadings = Rc<RefCell<HashMap<&'static str, Vec<(Phase, Hsla)>>>>;

/// The theme scope section's panel: a few components, a ringed card (its
/// ring the owner's when given) and a probe. A component, so it reads the
/// active set when it renders, inside a scope round it.
#[derive(IntoElement)]
pub(crate) struct ScopePanel {
    name: &'static str,
    ring: Option<Hsla>,
    readings: ScopeReadings,
    /// The gallery's context menu, opened by a secondary press on the
    /// panel in the set the panel is drawn in.
    menu: Entity<ContextMenu>,
}

impl RenderOnce for ScopePanel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { name, ring, readings, menu } = self;
        let t = cx.ui_theme();
        let scope = cx.scoped_theme();
        let id = |part: &str| SharedString::from(format!("scope-{name}-{part}"));
        div()
            .id(id("panel"))
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(t.background)
            .text_color(t.foreground)
            .on_context_menu(move |event, window, cx| {
                menu.update(cx, |menu, cx| {
                    menu.set_tokens(scope);
                    menu.open_on_press(event, context_entries(), window, cx);
                });
            })
            .child(div().text_size(px(12.)).text_color(t.muted_foreground).child("Right-click for a menu in this set"))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(Button::new(id("default"), "Default").tooltip_for("A tooltip in this set", None))
                    .child(Button::new(id("outline"), "Outline").variant(ButtonVariant::Outline)),
            )
            .child(
                Card::new(id("card"))
                    .w(px(CARD_DEMO_WIDTH))
                    .h(px(64.))
                    .ring(true)
                    .colors(CardColors { ring, ..CardColors::default() })
                    .header(
                        CardHeader::new(id("card-header"))
                            .title("Card, ring on")
                            .badge(Badge::new("badge", t.muted_foreground).tooltip("The badge's tooltip")),
                    )
                    .child(div().px_2().py_1().text_size(px(12.)).child("bg-card")),
            )
            .child(ScopeProbe { name, readings })
    }
}

/// An empty element that records the active token set's background in each
/// of its phases (a layout starts the probe's record over).
pub(crate) struct ScopeProbe {
    name: &'static str,
    readings: ScopeReadings,
}

impl ScopeProbe {
    fn record(&self, phase: Phase, cx: &App) {
        let bg = cx.ui_theme().background;
        let mut readings = self.readings.borrow_mut();
        let record = readings.entry(self.name).or_default();
        if phase == Phase::Layout {
            record.clear();
        }
        record.push((phase, bg));
    }
}

impl gpui::Element for ScopeProbe {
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
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, ()) {
        self.record(Phase::Layout, cx);
        (window.request_layout(gpui::Style::default(), None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        cx: &mut App,
    ) {
        self.record(Phase::Prepaint, cx);
    }

    fn paint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        cx: &mut App,
    ) {
        self.record(Phase::Paint, cx);
    }
}

impl Gallery {
    /// A theme scope: the same panel drawn in the window's set and inside a
    /// `ThemeScope` of the other neutral set (dark on a light window, light
    /// on a dark one), each with a probe of the active set's three phases.
    /// The scoped card keeps the window's ring, as an agent zone's does.
    pub(crate) fn theme_scope_section(&self, cx: &mut Context<Self>) -> Div {
        let window = cx.ui_theme();
        let scoped = if self.dark { Tokens::neutral_light() } else { Tokens::neutral_dark() };
        let readings = &self.scope_readings;
        let panel = |name: &'static str, ring: Option<Hsla>| ScopePanel {
            name,
            ring,
            readings: readings.clone(),
            menu: self.context_menu.clone(),
        };
        let row = |name: &'static str| div().flex().items_start().gap_4().child(label(name, cx));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Theme scope", cx))
            .child(row("Window's set").child(panel("unscoped", None)))
            .child(row("Scoped").child(ThemeScope::new(scoped, panel("scoped", Some(brindle_ui::focus_ring(&window))))))
            .child(row("After the scope").child(ScopeProbe { name: "after", readings: readings.clone() }))
    }
}

/// The theme scope section's probes: inside the scope every phase reads
/// the scope's set, beside and after it the window's, and no scope is
/// left set once the frame is drawn.
pub(crate) async fn theme_scope_phases(c: &mut Checker) -> Check {
    c.tick().await;
    let (window, left, readings) =
        c.with(|gallery, _, cx| (cx.window_theme(), cx.scoped_theme(), gallery.scope_readings.borrow().clone()))?;
    ensure!(left.is_none(), "a scope's set was left active after the frame: {left:?}");
    let scoped = if window.dark { Tokens::neutral_light() } else { Tokens::neutral_dark() };
    for (name, bg) in [("unscoped", window.background), ("scoped", scoped.background), ("after", window.background)] {
        let expected = vec![(Phase::Layout, bg), (Phase::Prepaint, bg), (Phase::Paint, bg)];
        let read = readings.get(name).cloned().unwrap_or_default();
        ensure!(read == expected, "the {name} probe read {read:?}, not {expected:?}");
    }
    Ok(())
}

/// The spec's "Menu with a token set": the context menu opened with the
/// other neutral set is drawn on that set's popover surface, and opened
/// without one on the window's.
pub(crate) async fn theme_scope_menu(c: &mut Checker) -> Check {
    let check = theme_scope_menu_open(c).await;
    // Closed whatever the outcome (a skipped pixel read leaves it open).
    c.with(|gallery, window, cx| gallery.close_all(window, cx))?;
    c.tick().await;
    check
}

pub(crate) async fn theme_scope_menu_open(c: &mut Checker) -> Check {
    let window = c.with(|_, _, cx| cx.window_theme())?;
    let scoped = if window.dark { Tokens::neutral_light() } else { Tokens::neutral_dark() };
    let at = point(px(200.), px(40.));
    for (tokens, surface) in [(Some(scoped), scoped.popover), (None, window.popover)] {
        c.with(move |gallery, window, cx| gallery.open_context_menu_in(at, tokens, window, cx))?;
        c.tick().await;
        c.tick().await;
        let set = c.with(|gallery, _, cx| gallery.context_menu.read(cx).token_set().copied())?;
        ensure!(set == tokens, "the context menu holds {set:?}, not {tokens:?}");
        let bounds = menu_bounds(c, Which::Context)?;
        // Inside the border, in the padding beside the first item.
        let sample = point(bounds.left() + px(2.5), bounds.top() + px(8.));
        let shown = c.pixel(sample).await?;
        let expected = over(surface, surface);
        ensure!(near(shown, expected), "the menu's surface at {sample:?} is {shown:?}, not {expected:?}");
        c.with(|gallery, window, cx| gallery.close_all(window, cx))?;
        c.tick().await;
    }
    Ok(())
}
