//! The Popover page.

use crate::*;
use crate::check::*;

// ---- the corner popovers --------------------------------------------------------

/// A corner popover's content: a note and a Close button. It records its
/// panel's painted bounds for the placement checks.
pub struct NotePopover {
    focus: FocusHandle,
    pub close: FocusHandle,
    corner: usize,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl EventEmitter<DismissEvent> for NotePopover {}

impl Focusable for NotePopover {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FocusStops for NotePopover {
    fn stops(&self, _: &App) -> Vec<FocusHandle> {
        vec![self.close.clone()]
    }
}

impl NotePopover {
    pub(crate) fn new(corner: usize, bounds: Rc<Cell<Option<Bounds<Pixels>>>>, cx: &mut Context<Self>) -> Self {
        bounds.set(None);
        Self { focus: cx.focus_handle(), close: cx.focus_handle(), corner, bounds }
    }
}

impl Drop for NotePopover {
    fn drop(&mut self) {
        self.bounds.set(None);
    }
}

impl Render for NotePopover {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bounds = self.bounds.clone();
        div()
            .track_focus(&self.focus)
            .on_children_prepainted(move |painted, _, _| {
                if let Some(first) = painted.first() {
                    bounds.set(Some(*first));
                }
            })
            .child(
                PopoverContent::new("note-popover", "Note")
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().font_weight(gpui::FontWeight::MEDIUM).child(format!("Popover {}", self.corner)))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(cx.ui_theme().muted_foreground)
                            .child("Anchored below its trigger, centred; it flips and stays inside the window."),
                    )
                    .child(
                        Button::new("close", "Close")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .focus(&self.close)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                    ),
            )
    }
}

impl Gallery {
    /// The four corner popovers, in the corners of the page, so each opens
    /// near two edges of the window's content, and a plain button for the
    /// outside press.
    pub(crate) fn popover_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .top_2()
                    .left(px(200.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(heading("Popover", cx))
                    .child(self.behind_button("A plain button")),
            )
            .children(self.corner_triggers())
    }

    /// The four corner popovers, absolute in the corners of the box that
    /// holds them, so each opens near two edges.
    pub(crate) fn corner_triggers(&self) -> Vec<Div> {
        (0..4)
            .map(|corner| {
                let name = format!("corner-{corner}");
                let bounds = self.corners[corner].clone();
                let handle = self.handle(&name);
                let popover = Popover::new(
                    ("corner", corner),
                    move |trigger| {
                        Button::new(("corner-trigger", corner), format!("Popover {corner}"))
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Sm)
                            .focus(&handle)
                            .on_click(trigger.on_click())
                    },
                    move |_, cx| cx.new(|cx| NotePopover::new(corner, bounds.clone(), cx)),
                );
                div()
                    .absolute()
                    .when(corner < 2, |d| d.top_2())
                    .when(corner >= 2, |d| d.bottom_2())
                    .when(corner % 2 == 0, |d| d.left_2())
                    .when(corner % 2 == 1, |d| d.right_2())
                    .child(recorded(popover, &name, &self.records))
            })
            .collect()
    }
}

/// Each corner's popover fits the window and flips below or above its
/// trigger. The gallery's sidebar is collapsed to icons first, so the left
/// triggers sit near the window's left edge, where the clamp matters: a
/// panel centred on its trigger would leave the window there.
pub(crate) async fn popover_corner(c: &mut Checker, corner: usize) -> Check {
    let name = format!("corner-{corner}");
    c.with(|gallery, _, cx| {
        gallery.nav.open = false;
        cx.notify();
    })?;
    c.tick().await;
    c.focus(&name).await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.layers()? == 1, "enter on the trigger didn't open the popover ({} layers)", c.layers()?);
    let panel = c.with(move |gallery, _, _| gallery.corners[corner].get())?;
    let Some(panel) = panel else { fail!("the popover's panel recorded no bounds") };
    let trigger = c.recorded(&name)?;
    let viewport = c.viewport()?;
    let margin = px(8.);
    ensure!(
        panel.left() >= margin
            && panel.top() >= margin
            && panel.right() <= viewport.width - margin
            && panel.bottom() <= viewport.height - margin,
        "the panel {panel:?} leaves the window less its margin ({viewport:?})"
    );
    // Centred on its trigger the panel would cross the side edge: only the
    // clamp keeps it in.
    let centred = trigger.center().x - panel.size.width / 2.;
    if corner.is_multiple_of(2) {
        ensure!(centred < margin, "the left trigger {trigger:?} is too far in for the clamp to matter (panel {panel:?})");
    } else {
        ensure!(
            centred + panel.size.width > viewport.width - margin,
            "the right trigger {trigger:?} is too far in for the clamp to matter (panel {panel:?})"
        );
    }
    if corner < 2 {
        ensure!(panel.top() >= trigger.bottom(), "a top-edge popover {panel:?} isn't below its trigger {trigger:?}");
    } else {
        ensure!(panel.bottom() <= trigger.top(), "a bottom-edge popover {panel:?} didn't flip above its trigger {trigger:?}");
    }
    ensure!(c.modality()? == Modality::Keyboard, "opening by key didn't keep the keyboard modality");
    c.key("escape").await?;
    ensure!(c.layers()? == 0, "escape didn't close the popover");
    ensure!(c.focused_name(&name)?, "focus didn't return to the trigger");
    Ok(())
}

pub(crate) async fn popover_outside_press(c: &mut Checker) -> Check {
    c.focus("corner-0").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.layers()? == 1, "the popover didn't open");
    let before = c.clicks("behind")?;
    let at = center(c.recorded("behind")?);
    c.press(at).await?;
    ensure!(c.layers()? == 0, "an outside press didn't close the popover");
    ensure!(c.clicks("behind")? == before + 1, "the pressed control didn't run its click");
    ensure!(c.focused_name("corner-0")?, "focus didn't return to the trigger (design.md: the restore is unconditional)");
    Ok(())
}

pub(crate) async fn popover_trigger_toggles(c: &mut Checker) -> Check {
    let at = center(c.recorded("corner-1")?);
    c.press(at).await?;
    ensure!(c.layers()? == 1, "a press on the trigger didn't open the popover");
    c.press(at).await?;
    ensure!(c.layers()? == 0, "a press on the trigger didn't close the open popover (or reopened it on release)");
    c.tick().await;
    ensure!(c.layers()? == 0, "the popover reopened after the release");
    c.press(at).await?;
    ensure!(c.layers()? == 1, "a third press didn't open it again");
    Ok(())
}

pub(crate) async fn popover_close_button(c: &mut Checker) -> Check {
    c.focus("corner-2").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.layers()? == 1, "the popover didn't open");
    // The content's first stop, its Close button, has focus.
    let trigger = c.handle("corner-2")?;
    ensure!(!c.focused(&trigger)?, "focus stayed on the trigger instead of moving into the popover");
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.layers()? == 0, "enter on the content's Close didn't close the popover, or the key-up reopened it");
    ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
    Ok(())
}
