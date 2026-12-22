//! The Input page.

use crate::*;
use crate::check::*;

impl Gallery {
    pub(crate) fn input_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Input", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(label("Name", cx))
                    .child(div().w(px(260.)).child(recorded(Input::new(&self.name), "name-input", &self.records))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(label("Invalid", cx))
                    .child(div().w(px(260.)).child(Input::new(&self.email).invalid(true))),
            )
            .child(
                // shadcn's `type="password"`: its text shows as dots.
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(label("Password", cx))
                    .child(div().w(px(260.)).child(Input::new(&self.password))),
            )
    }
}

pub(crate) async fn input_frame_press(c: &mut Checker) -> Check {
    let frame = c.reveal("name-input").await?;
    let input_focused =
        |c: &mut Checker| c.with(|gallery, window, cx| gallery.name.read(cx).focus_handle(cx).is_focused(window));
    // On the text input itself first.
    c.press(frame.center()).await?;
    if !input_focused(c)? {
        let focused = c.with(|_, window, cx| window.focused(cx).map(|handle| format!("{handle:?}")))?;
        fail!("a press on the text input at {:?} in {frame:?} didn't focus it (focused: {focused:?})", frame.center());
    }
    c.with(|_, window, cx| window.blur(cx))?;
    c.tick().await;
    // Then in the frame's right padding, past the text input.
    let at = point(frame.right() - px(6.), frame.center().y);
    c.press(at).await?;
    if !input_focused(c)? {
        let focused = c.with(|_, window, cx| window.focused(cx).map(|handle| format!("{handle:?}")))?;
        fail!("a press in the frame's padding at {at:?} in {frame:?} didn't focus the text input (focused: {focused:?})");
    }
    c.key("a").await?;
    let text = c.with(|gallery, _, cx| gallery.name.read(cx).text().to_string())?;
    ensure!(text == "a", "typing after the press gave {text:?}");
    c.with(|gallery, _, cx| gallery.name.update(cx, |input, cx| input.set_text("", cx)))?;
    Ok(())
}
