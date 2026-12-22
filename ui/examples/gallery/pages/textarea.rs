//! The Textarea page.

use crate::*;
use crate::check::*;

impl Gallery {
    pub(crate) fn textarea_section(&self, cx: &mut Context<Self>) -> Div {
        let row = |name: &'static str, area: Div| {
            div().flex().items_start().gap_3().child(label(name, cx)).child(div().w(px(360.)).child(area))
        };
        let default = recorded(Textarea::new(&self.area), "textarea", &self.records);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Textarea", cx))
            .child(row("Default", default))
            .child(row("Invalid", div().child(Textarea::new(&self.area_invalid).invalid(true))))
            .child(row("Read only", div().child(Textarea::new(&self.area_read_only))))
    }
}

/// The text, cursor and line count of the Textarea page's area.
fn area_state(c: &mut Checker) -> Result<(String, usize), Failure> {
    c.with(|gallery, _, cx| {
        let area = gallery.area.read(cx);
        (area.text().to_string(), area.cursor())
    })
}

/// The `text-input` scenarios keys drive in a text area, through the
/// app's keymap: shift-enter breaks the line, and up and down keep the
/// column.
pub(crate) async fn textarea_line_keys(c: &mut Checker) -> Check {
    let handle = c.with(|gallery, _, cx| gallery.area.focus_handle(cx))?;
    c.focus_handle(&handle).await?;
    for ch in "abc".chars() {
        c.key(&ch.to_string()).await?;
    }
    c.key("shift-enter").await?;
    c.key("d").await?;
    let (text, cursor) = area_state(c)?;
    ensure!(text == "abc\nd" && cursor == 5, "shift-enter and d gave {text:?} at {cursor}");
    c.key("up").await?;
    let (_, cursor) = area_state(c)?;
    ensure!(cursor == 1, "up from the second line's column 1 went to {cursor}, not 1");
    c.key("end").await?;
    c.key("down").await?;
    let (_, cursor) = area_state(c)?;
    ensure!(cursor == 5, "down from the end of `abc` went to {cursor}, not the end of `d` (5)");
    Ok(())
}

/// A press in the frame below a short text focuses the area, with the
/// cursor at the end of its text.
pub(crate) async fn textarea_frame_press_focuses(c: &mut Checker) -> Check {
    c.with(|gallery, _, cx| gallery.area.update(cx, |area, cx| area.set_text("one line", cx)))?;
    c.tick().await;
    let frame = c.reveal("textarea").await?;
    let at = point(frame.center().x, frame.bottom() - px(4.));
    c.press(at).await?;
    let handle = c.with(|gallery, _, cx| gallery.area.focus_handle(cx))?;
    ensure!(c.focused(&handle)?, "a press in the frame's padding didn't focus the area ({at:?} in {frame:?})");
    let (text, cursor) = area_state(c)?;
    ensure!(cursor == text.len(), "the cursor is at {cursor}, not the end of {text:?}");
    Ok(())
}
