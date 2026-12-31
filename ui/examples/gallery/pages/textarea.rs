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
            .child(row("Tokens (G37)", div().child(Textarea::new(&self.area_tokens))))
            .child(row("Code font (G49)", div().child(Textarea::new(&self.area_code).code_font(self.code_font.clone()))))
    }
}

/// The demo's first token, a pasted text's.
pub(crate) const DEMO_TOKEN: &str = "pasted text · 412 lines";

/// The Tokens row's text: two pasted texts written around, the second token
/// too wide for what is left of its row.
pub(crate) fn put_demo_tokens(area: &mut TextArea, cx: &mut Context<TextArea>) {
    area.set_text("look at ", cx);
    area.insert_token(InlineToken { id: 1, label: DEMO_TOKEN.into() }, cx);
    area.insert(" and compare it with ", cx);
    area.insert_token(InlineToken { id: 2, label: "pasted text 2 · 1,024 lines".into() }, cx);
    area.insert(", then fix it", cx);
}

/// The `text-input` spec's "Moving past a token" and "Backspace over a
/// token", by their keys through the app's keymap: left passes a token in
/// one step, and backspace after it takes it out whole, the text around it
/// staying and the owner told its id.
pub(crate) async fn textarea_backspace_over_a_token(c: &mut Checker) -> Check {
    let handle = c.with(|gallery, _, cx| gallery.area_tokens.focus_handle(cx))?;
    c.focus_handle(&handle).await?;
    let state = |c: &mut Checker| {
        c.with(|gallery, _, cx| {
            let area = gallery.area_tokens.read(cx);
            let ids: Vec<u64> = area.tokens().map(|(_, token)| token.id).collect();
            (area.text().to_string(), area.cursor(), ids, gallery.removed_tokens.clone())
        })
    };
    let after = "look at ".len() + brindle_ui::TOKEN_CHAR.len_utf8();
    c.with(move |gallery, _, cx| gallery.area_tokens.update(cx, |area, cx| area.select(after..after, cx)))?;
    c.key("left").await?;
    let (_, cursor, ids, _) = state(c)?;
    ensure!(cursor == "look at ".len() && ids == [1, 2], "left from after the token went to {cursor}, with tokens {ids:?}");
    c.key("right").await?;
    c.key("backspace").await?;
    let (text, cursor, ids, removed) = state(c)?;
    ensure!(text.starts_with("look at  and compare it with "), "backspace over the token left {text:?}");
    ensure!(cursor == "look at ".len(), "backspace over the token left the cursor at {cursor}");
    ensure!(ids == [2] && removed == [1], "the area holds tokens {ids:?} and said {removed:?} went, not [2] and [1]");
    // Back as it was.
    c.with(|gallery, _, cx| {
        gallery.area_tokens.update(cx, put_demo_tokens);
    })?;
    c.tick().await;
    c.with(|gallery, _, _| gallery.removed_tokens.clear())?;
    Ok(())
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
