//! The Message Scroller page.

use crate::*;
use crate::check::*;

impl Gallery {
    /// The conversation's scroller in a bordered frame, with its scroll bar.
    pub(crate) fn message_list(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        div()
            .h(px(260.))
            .flex()
            .flex_col()
            .rounded(t.radius_lg())
            .border_1()
            .border_color(t.border)
            .overflow_hidden()
            .child(self.conversation.clone())
    }

    pub(crate) fn message_scroller_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Message Scroller", cx))
            .child(div().w(px(480.)).child(self.message_list(cx)))
    }
}

/// The spec's "Scrolled away": paged up, an item added at the end
/// leaves the list's position alone; the end follows again after.
pub(crate) async fn scroller_keeps_the_view_while_away(c: &mut Checker) -> Check {
    c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)))?;
    c.tick().await;
    let top = |c: &mut Checker| {
        c.with(|gallery, _, cx| {
            let s = gallery.conversation.read(cx);
            let top = s.scroll_top();
            (s.follow(), top.item_ix, top.offset_in_item)
        })
    };
    let before = top(c)?;
    ensure!(before.0 == Follow::Away, "a page up left the scroller following its end");
    c.with(|gallery, _, cx| {
        let count = {
            let mut items = gallery.conversation_items.borrow_mut();
            items.push(crate::DemoItem::Message(
                brindle_ui::MessageFrom::Assistant,
                brindle_ui::BubblePart::Whole,
                "A late answer.".into(),
            ));
            items.len()
        };
        gallery.conversation.update(cx, |s, cx| s.splice(count - 1..count - 1, 1, cx));
    })?;
    c.tick().await;
    let after = top(c)?;
    ensure!(after == before, "an item added while away moved the list from {before:?} to {after:?}");
    c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_to_end(cx)))?;
    c.tick().await;
    let end = top(c)?;
    ensure!(end.0 == Follow::AtEnd, "scrolling to the end didn't follow it ({end:?})");
    Ok(())
}

/// The spec's "The item at the top grows": scrolled away with an item's
/// middle at the view's top, that item replaced by a longer one keeps
/// the view where it was (the same item, the same offset into it).
pub(crate) async fn scroller_top_item_grows(c: &mut Checker) -> Check {
    let top = |c: &mut Checker| {
        c.with(|gallery, _, cx| {
            let s = gallery.conversation.read(cx);
            let top = s.scroll_top();
            (s.follow(), top.item_ix, top.offset_in_item)
        })
    };
    let mut before = top(c)?;
    for _ in 0..20 {
        if before.0 == Follow::Away && before.2 > px(0.) && before.1 > 0 {
            break;
        }
        c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)))?;
        c.tick().await;
        before = top(c)?;
    }
    ensure!(before.0 == Follow::Away && before.2 > px(0.) && before.1 > 0, "no item's middle at the top: {before:?}");
    c.with(|gallery, _, cx| {
        // The list's item 0 is the top row: the owner's index is one less.
        let ix = before.1 - 1;
        gallery.conversation_items.borrow_mut()[ix] = crate::DemoItem::Message(
            brindle_ui::MessageFrom::Assistant,
            brindle_ui::BubblePart::Whole,
            "A message that grew while it was read, ".repeat(40).into(),
        );
        gallery.conversation.update(cx, |s, cx| s.splice(ix..ix + 1, 1, cx));
    })?;
    c.tick().await;
    c.tick().await;
    let after = top(c)?;
    ensure!(after == before, "the item at the top grew and the view moved from {before:?} to {after:?}");
    c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_to_end(cx)))?;
    c.tick().await;
    Ok(())
}

/// Paging up from the end reaches the top row ("Earlier messages"),
/// which says so; scrolling to the end takes it out of view again.
pub(crate) async fn scroller_pages_up_to_the_top_row(c: &mut Checker) -> Check {
    let in_view = |c: &mut Checker| c.with(|gallery, _, cx| gallery.conversation.read(cx).top_row_in_view());
    ensure!(!in_view(c)?, "the top row is in view at the conversation's end");
    for _ in 0..20 {
        if in_view(c)? {
            break;
        }
        c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)))?;
        c.tick().await;
    }
    ensure!(in_view(c)?, "paging up never brought the top row into view");
    c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_to_end(cx)))?;
    c.tick().await;
    c.tick().await;
    ensure!(!in_view(c)?, "the top row stayed in view at the end");
    Ok(())
}
