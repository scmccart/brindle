//! The Hover Card page.

use crate::*;
use crate::check::*;

impl Gallery {
    /// The pointer came over the trigger or the card (`over`) or left both:
    /// the card follows [`HoverCardState`], and a timer moves it on at its
    /// next change, as the prompt input's Context card does.
    pub(crate) fn hover_card_over(&mut self, over: bool, cx: &mut Context<Self>) {
        let state = self.hover.hover(over, Instant::now());
        self.set_hover(state, cx);
    }

    fn set_hover(&mut self, state: HoverCardState, cx: &mut Context<Self>) {
        if self.hover != state {
            self.hover = state;
            cx.notify();
        }
        self.hover_timer = state.next_change().map(|at| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(at.saturating_duration_since(Instant::now())).await;
                let _ = this.update(cx, |this, cx| {
                    let state = this.hover.at(Instant::now());
                    this.set_hover(state, cx);
                });
            })
        });
    }

    /// What the card says.
    fn hover_card_content(&self, cx: &App) -> Div {
        let t = cx.ui_theme();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("@brindle"))
            .child(div().text_size(px(13.)).text_color(t.muted_foreground).child("A terminal on GPUI, with tabs and profiles."))
    }

    pub(crate) fn hover_card_section(&self, cx: &mut Context<Self>) -> Div {
        let hovered = cx.weak_entity();
        let live = HoverCard::new("demo-hover-card", recorded(Button::new("hover-trigger", "@brindle").variant(ButtonVariant::Link), "hover-trigger", &self.records))
            .on_hover(move |over, _, cx| {
                hovered.update(cx, |gallery, cx| gallery.hover_card_over(over, cx)).ok();
            });
        let live = if self.hover.open { live.open(self.hover_card_content(cx)) } else { live };
        // The card is drawn above its trigger, its end aligned with the
        // trigger's: room above the triggers for it.
        let shown = HoverCard::new(
            "demo-hover-card-open",
            recorded(Button::new("hover-open-trigger", "@brindle").variant(ButtonVariant::Link), "hover-open-trigger", &self.records),
        )
        .open(self.hover_card_content(cx));
        // Two buttons for the open card to be drawn over, one under it and
        // one above it: a card takes the pointer from what it covers.
        let beneath = |name: &'static str, top: f32, text: &'static str| {
            recorded(Button::new(name, text).variant(ButtonVariant::Outline).size(ButtonSize::Sm).on_click(self.count(name)), name, &self.records)
                .absolute()
                .top(px(top))
                .right_0()
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Hover Card", cx))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_6()
                    .pt(px(170.))
                    .pl(px(200.))
                    .child(div().flex().flex_col().gap_1().child(heading("Resting on it", cx)).child(live))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(heading("Open", cx))
                            .child(shown)
                            .child(beneath("hover-card-under", -64., "Under"))
                            .child(beneath("hover-card-above", -150., "Above")),
                    ),
            )
    }
}

/// Resting the pointer on the trigger opens the card once the open delay
/// has passed, and leaving it closes the card after the close delay.
pub(crate) async fn hover_card_opens_and_closes(c: &mut Checker) -> Check {
    let at = center(c.reveal("hover-trigger").await?);
    ensure!(!c.with(|gallery, _, _| gallery.hover.open)?, "the card is open before the pointer came");
    c.hover(at).await?;
    ensure!(!c.with(|gallery, _, _| gallery.hover.open)?, "the card opened with no delay");
    // The delay is the card's own timer, started by the move above: wait the
    // delay, then frames until the card reports it is open. A card that
    // isn't open one more delay later is not going to be.
    c.cx.background_executor().timer(brindle_ui::HOVER_OPEN_DELAY).await;
    let opened = c.until(brindle_ui::HOVER_OPEN_DELAY, |gallery| gallery.hover.open).await?;
    ensure!(opened, "resting on the trigger past the open delay didn't open the card");
    pointer_away(c).await?;
    c.cx.background_executor().timer(brindle_ui::HOVER_CLOSE_DELAY).await;
    let closed = c.until(brindle_ui::HOVER_CLOSE_DELAY, |gallery| !gallery.hover.open).await?;
    ensure!(closed, "leaving the trigger didn't close the card after the close delay");
    Ok(())
}

/// An open card takes the pointer from what it is drawn over: a press on a
/// button under it runs nothing, and one on a button above it still does.
pub(crate) async fn hover_card_takes_the_pointer(c: &mut Checker) -> Check {
    let (under, above) = (center(c.reveal("hover-card-under").await?), center(c.reveal("hover-card-above").await?));
    let card = c.reveal("hover-open-trigger").await?;
    // The card is about 96px tall, 4px above the trigger: one button's
    // centre is within it, the other's above it.
    ensure!(under.y > card.top() - px(96.) && under.y < card.top() - px(8.), "the button isn't under the card: {under:?} {card:?}");
    ensure!(above.y < card.top() - px(110.), "the other button isn't above the card: {above:?} {card:?}");
    c.press(above).await?;
    ensure!(c.clicks("hover-card-above")? == 1, "a press on the button beside the card didn't run it");
    c.press(under).await?;
    let ran = c.clicks("hover-card-under")?;
    ensure!(ran == 0, "a press on the button under the open card ran it {ran} times");
    Ok(())
}
