//! The Message page.

use crate::*;
use crate::check::*;

impl Gallery {
    pub(crate) fn message_section(&self, cx: &mut Context<Self>) -> Div {
        let records = &self.records;
        // Parts of different lengths in one assistant message, and the
        // person's bubble after them.
        let parts = div()
            .w(px(LAYOUT_ROW))
            .flex()
            .flex_col()
            .child(
                Message::new("layout-short", MessageFrom::Assistant)
                    .part(BubblePart::First)
                    .child(recorded(div().child("Short."), "parts:short", records)),
            )
            .child(
                Message::new("layout-long", MessageFrom::Assistant).part(BubblePart::Last).child(recorded(
                    div().child(
                        "A paragraph longer than the row is wide, which wraps inside the bubble rather than \
                         widening it, so both parts keep the row's width and their edges line up.",
                    ),
                    "parts:long",
                    records,
                )),
            )
            .child(Message::new("layout-user", MessageFrom::User).child(recorded(div().child("ok"), "parts:user", records)));
        // Each side in each part of a message, an assistant's with its
        // Copy action.
        let mut matrix = div().w(px(LAYOUT_ROW)).flex().flex_col().gap_3();
        for (from, name) in [(MessageFrom::User, "user"), (MessageFrom::Assistant, "assistant")] {
            let mut column = div().flex().flex_col().child(heading(name, cx));
            for (part, part_name) in [
                (BubblePart::Whole, "whole"),
                (BubblePart::First, "first"),
                (BubblePart::Middle, "middle"),
                (BubblePart::Last, "last"),
            ] {
                let id = SharedString::from(format!("matrix-{name}-{part_name}"));
                let message = Message::text(id, from, format!("A {part_name} part, by the {name}.")).part(part);
                let message = match (from, part) {
                    (MessageFrom::Assistant, BubblePart::Whole | BubblePart::Last) => message.action(
                        Button::icon_only(SharedString::from(format!("matrix-copy-{part_name}")), Icon::Copy, "Copy")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::IconXs)
                            .tooltip_for("Copy", None),
                    ),
                    (MessageFrom::Assistant, BubblePart::First | BubblePart::Middle) | (MessageFrom::User, _) => message,
                };
                column = column.child(message);
            }
            matrix = matrix.child(column);
        }
        // A placed attachment inside a message's text (G37): the compact
        // chip in the line, which stays one line high beside plain text.
        // The room is twice the row, so no font's text with a chip passes the
        // bubble's 80%: a row that wraps here wrapped though it fitted.
        let chips = div()
            .w(px(LAYOUT_ROW * 2.))
            .flex()
            .flex_col()
            .child(
                Message::new("chips-plain", MessageFrom::User)
                    .child(recorded(div().child("look at the paste and fix it"), "chips:plain", records)),
            )
            .child(
                Message::new("chips-with", MessageFrom::User).child(recorded(
                    ChipText::new(
                        "chips-text",
                        0,
                        format!("look at {} and fix it", brindle_ui::TOKEN_CHAR),
                        vec!["pasted text \u{b7} 21 KiB".into()],
                    ),
                    "chips:with",
                    records,
                )),
            );
        // Sentences whose letter pairs a font kerns: shaped whole they are
        // narrower than the sum of their letters, and still one line.
        let mut chips = chips;
        for (ix, sentence) in KERNED.iter().enumerate() {
            chips = chips.child(Message::new(SharedString::from(format!("chips-kern-{ix}")), MessageFrom::User).child(recorded(
                ChipText::new(
                    SharedString::from(format!("chips-kern-text-{ix}")),
                    0,
                    sentence.replace('#', &brindle_ui::TOKEN_CHAR.to_string()),
                    vec!["a.rs".into()],
                ),
                &format!("chips:kern-{ix}"),
                records,
            )));
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Message", cx))
            .child(parts)
            .child(matrix)
            .child(heading("Message with a chip in its text", cx))
            .child(chips)
    }
}

/// The spec's "Parts of different lengths", "The other side fills the
/// row" and "The person's bubble fits its text", with the platform's
/// fonts: an agent's two parts (`Short.` and a paragraph wider than the
/// row) have the row's width and the same edges; the person's `ok` is
/// narrower than half the row, at its end.
pub(crate) async fn message_parts_line_up(c: &mut Checker) -> Check {
    let short = c.recorded("parts:short")?;
    let long = c.recorded("parts:long")?;
    let user = c.recorded("parts:user")?;
    // An agent's ghost bubble has no border and no padding: its text
    // is as wide as the row.
    let inside = px(crate::LAYOUT_ROW);
    ensure!((short.size.width - inside).abs() <= HALF, "the short part is {short:?}, not the row's width");
    ensure!(
        (short.left() - long.left()).abs() <= HALF && (short.right() - long.right()).abs() <= HALF,
        "the parts' edges don't line up: {short:?} over {long:?}"
    );
    ensure!(long.size.height > short.size.height, "the long part ({long:?}) didn't wrap");
    ensure!(user.size.width < px(crate::LAYOUT_ROW / 2.), "the person's ok is {user:?}, wider than half the row");
    // The person's muted bubble pads its text px-3, at the row's end.
    ensure!(
        (user.right() - (short.right() - px(12.))).abs() <= HALF,
        "the person's ok ({user:?}) isn't at the row's end ({short:?}) inside its bubble's px-3"
    );
    Ok(())
}

/// Sentences with a chip (`#`) that a kerning font makes narrower shaped than
/// by their letters' sum.
const KERNED: [&str; 4] =
    ["Take a look at # and tell me why", "Look at #, then Verify. Today", "Try # again, Yes?", "why does Type # fail, Tom?"];

/// The spec's "A placed attachment in a message's text" (G37): the chip is
/// drawn inside the text's line, which is no taller than a plain line of
/// text, and the text with it is wider by the chip's width.
pub(crate) async fn message_chip_sits_in_the_line(c: &mut Checker) -> Check {
    let plain = c.recorded("chips:plain")?;
    let with = c.recorded("chips:with")?;
    ensure!(
        (with.size.height - plain.size.height).abs() <= HALF,
        "the line with a chip is {with:?}, taller than the plain line {plain:?}"
    );
    ensure!(with.size.width > px(100.), "the line with a chip is only {with:?} wide");
    for (ix, sentence) in KERNED.iter().enumerate() {
        let kerned = c.recorded(&format!("chips:kern-{ix}"))?;
        ensure!(
            (kerned.size.height - plain.size.height).abs() <= HALF,
            "{:?} is {kerned:?} high, not a plain line's {plain:?}: it wrapped though the room was spare",
            sentence
        );
    }
    Ok(())
}
