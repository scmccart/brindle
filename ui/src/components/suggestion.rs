//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/suggestion
//!
//! `Suggestions`: AI Elements' Suggestion, a row of prompts the person can
//! send without typing, put above the prompt input. Each is a
//! `Button variant=outline size=sm` (`shrink-0`) whose label is the
//! prompt on one line (a run of line breaks reads as one space, as gpui
//! breaks a line at every `\n`). The row is `flex gap-2` and scrolls
//! sideways when its buttons don't fit (`overflow-x-auto`). Each button is
//! a keyboard stop through the focus handle the owner passes (enter,
//! space or a primary press activates it) and asks the owner with its
//! suggestion's key (`on_suggest`), so a press names the prompt the person
//! saw even when the row is rebuilt.
//!
//! The reference's `scroll-fade-x` (the row's ends fading out) is left
//! out: the crate has no scroll fade (`ui/README.md`, constraints).

use std::rc::Rc;

use gpui::{
    App, ElementId, FocusHandle, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, div,
};

use crate::components::tabs::one_line;
use crate::components::{Button, ItemKey};
use crate::style::{ButtonSize, ButtonVariant};

/// One suggestion: the owner's key for it, its label and the handle that
/// makes it a keyboard stop.
pub struct Suggestion {
    pub key: ItemKey,
    pub label: SharedString,
    pub focus: Option<FocusHandle>,
}

impl Suggestion {
    /// A suggestion keyed by its label.
    pub fn new(label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self { key: ItemKey::new(label.clone()), label, focus: None }
    }

    pub fn key(mut self, key: impl Into<ItemKey>) -> Self {
        self.key = key.into();
        self
    }

    /// The handle that makes the button a keyboard stop.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }
}

type OnSuggest = Rc<dyn Fn(&ItemKey, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Suggestions {
    id: ElementId,
    items: Vec<Suggestion>,
    on_suggest: Option<OnSuggest>,
}

impl Suggestions {
    /// `id` is the row's, which keeps its sideways scroll.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), items: Vec::new(), on_suggest: None }
    }

    /// A button after those given before.
    pub fn suggestion(mut self, suggestion: Suggestion) -> Self {
        self.items.push(suggestion);
        self
    }

    /// Called with the pressed suggestion's key.
    pub fn on_suggest(mut self, on_suggest: impl Fn(&ItemKey, &mut Window, &mut App) + 'static) -> Self {
        self.on_suggest = Some(Rc::new(on_suggest));
        self
    }
}

impl RenderOnce for Suggestions {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let on_suggest = self.on_suggest;
        let buttons = self.items.into_iter().enumerate().map(|(ix, item)| {
            let id = ElementId::NamedInteger("suggestion".into(), ix as u64);
            let mut button =
                Button::new(id, one_line(item.label)).variant(ButtonVariant::Outline).size(ButtonSize::Sm);
            if let Some(handle) = item.focus.as_ref() {
                button = button.focus(handle);
            }
            if let Some(on_suggest) = on_suggest.clone() {
                let key = item.key;
                button = button.on_click(move |_, window, cx| on_suggest(&key, window, cx));
            }
            div().debug_selector(move || format!("suggestion-{ix}")).flex_none().child(button)
        });
        // flex gap-2 overflow-x-auto, its scroll bar hidden (scrollbar-none).
        div()
            .id(self.id)
            .debug_selector(|| "suggestions".into())
            .flex()
            .gap_2()
            .w_full()
            .min_w_0()
            .overflow_x_scroll()
            .children(buttons)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{Context, Render, px};

    use super::*;
    use crate::test_support;

    struct Host {
        handle: FocusHandle,
        asked: Rc<RefCell<Vec<ItemKey>>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let asked = self.asked.clone();
            div().w(px(240.)).child(
                Suggestions::new("suggestions")
                    .suggestion(Suggestion::new("Run the tests\n\nthen commit").key("next").focus(&self.handle))
                    .on_suggest(move |key, _, _| asked.borrow_mut().push(key.clone())),
            )
        }
    }

    /// The spec's "Suggestion": a press and enter on the focused button
    /// each ask the owner with the suggestion's key, and the label is one
    /// line tall.
    #[test]
    fn a_press_and_enter_ask_the_owner_with_the_suggestion() {
        let mut app = test_support::app();
        let asked = Rc::new(RefCell::new(Vec::new()));
        let asked2 = asked.clone();
        let (host, cx) = app.add_window_view(move |_, cx| Host { handle: cx.focus_handle(), asked: asked2 });
        cx.run_until_parked();
        let row = cx.debug_bounds("suggestions").expect("the row");
        let button = cx.debug_bounds("suggestion-0").expect("the button");
        assert!(button.size.height <= row.size.height && button.size.height < px(40.), "one line: {button:?}");
        cx.simulate_click(button.center(), gpui::Modifiers::none());
        assert_eq!(*asked.borrow(), [ItemKey::from("next")]);
        let handle = host.read_with(cx, |host, _| host.handle.clone());
        cx.update(|window, cx| handle.focus(window, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        assert_eq!(*asked.borrow(), [ItemKey::from("next"), ItemKey::from("next")]);
    }
}
