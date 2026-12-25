//! Follows: https://ui.shadcn.com/docs/components/dropdown-menu
//!
//! `DropdownMenu`: shadcn's DropdownMenu, a [`Menu`] opened below a trigger.
//!
//! The owner keeps the entity, renders it where the trigger goes and
//! subscribes to [`MenuEvent`]. It builds the trigger itself on each frame
//! from a closure the owner gives it, told whether the menu is open: a
//! `Button` with no `on_click` (the dropdown takes the press and the keys),
//! with a focus handle for the keys to reach it, or without one, so a
//! press moves focus nowhere.
//!
//! As Radix's DropdownMenuTrigger: a primary press on the trigger opens the
//! menu at once (on the press, not the click that follows), and enter,
//! space or down on the key-down while the trigger has focus open it
//! ([`trigger_key_opens`]). A second press on the trigger closes it: the
//! open menu blocks the pointer outside it, the trigger included, so that
//! press is an outside press, which only closes the menu.
//!
//! The menu goes below the trigger, start-aligned and 4px away, flipping
//! above it when there is more room there and shifted along to stay in the
//! window ([`MenuAnchor::below`]); its height is capped at the room it has,
//! and it scrolls. The primary press that opened it is the start of a
//! gesture: its release within 10px does nothing, and further away it
//! chooses the item it lands on, so press, drag and release is one choice.
//! On closing, focus goes back to what had it when the menu opened (the
//! trigger, when it has a focus handle and was pressed or keyed).

use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Entity, EventEmitter, InteractiveElement, IntoElement, KeyDownEvent, Modifiers,
    MouseButton, MouseDownEvent, ParentElement, Pixels, Render, SharedString, Styled, Subscription, Window, div,
};

use crate::components::menu::{
    Menu, MenuAnchor, MenuEntry, MenuEvent, MenuPress, MenuTargets, forward_selection, menu_overlay, render_menu,
};
use crate::components::popover::follows_trigger;
use crate::components::{ACTIVATION_KEYS, key_activation};
use crate::primitives::focus_visible::{Modality, set_modality};
use crate::primitives::overlay::Overlay;
use crate::primitives::placement::anchor_trigger;

/// Whether the key-down of `key` (with `modifiers`, `is_held` for a
/// repeat) on a focused, closed trigger opens its menu: enter, space or
/// down, bare and first pressed, as Radix's trigger (`Enter`/` ` toggle,
/// `ArrowDown` opens).
pub fn trigger_key_opens(key: &str, modifiers: Modifiers, is_held: bool) -> bool {
    key_activation(key, modifiers, is_held, &ACTIVATION_KEYS).is_some()
        || (key == "down" && !modifiers.modified() && !is_held)
}

/// What the trigger builder is told: whether the menu is open, and how to
/// open or close it, for a trigger that answers assistive technology's
/// expand and collapse requests ([`Button::dropdown`]).
///
/// [`Button::dropdown`]: crate::components::Button::dropdown
#[derive(Clone)]
pub struct DropdownTrigger {
    pub open: bool,
    request: OpenRequest,
}

/// Opens (`true`) or closes the menu.
type OpenRequest = Rc<dyn Fn(bool, &mut Window, &mut App) + 'static>;

impl DropdownTrigger {
    /// Opens the menu (`true`) or closes it (`false`).
    pub fn request(&self, open: bool, window: &mut Window, cx: &mut App) {
        (self.request)(open, window, cx);
    }

    /// A trigger state for a builder called outside a dropdown (a test, a
    /// gallery row): its requests do nothing.
    pub fn inert(open: bool) -> Self {
        Self { open, request: Rc::new(|_, _, _| {}) }
    }
}

type TriggerBuilder = Box<dyn Fn(&DropdownTrigger, &mut Window, &mut App) -> AnyElement + 'static>;

/// A dropdown menu and its trigger.
pub struct DropdownMenu {
    trigger: TriggerBuilder,
    entries: Vec<MenuEntry>,
    overlay: Overlay<Menu>,
    /// The trigger's bounds, in window coordinates, from the last frame.
    bounds: Option<Bounds<Pixels>>,
    disabled: bool,
    targets: Option<MenuTargets>,
    _selection: Option<Subscription>,
}

impl EventEmitter<MenuEvent> for DropdownMenu {}

impl DropdownMenu {
    /// A dropdown of `entries` whose trigger `trigger` builds, given
    /// whether the menu is open and how to open it ([`DropdownTrigger`]).
    pub fn new<E: IntoElement>(
        trigger: impl Fn(&DropdownTrigger, &mut Window, &mut App) -> E + 'static,
        entries: impl IntoIterator<Item = impl Into<MenuEntry>>,
    ) -> Self {
        Self {
            trigger: Box::new(move |open, window, cx| trigger(open, window, cx).into_any_element()),
            entries: entries.into_iter().map(Into::into).collect(),
            overlay: menu_overlay(),
            bounds: None,
            disabled: false,
            targets: None,
            _selection: None,
        }
    }

    /// Names the items of each menu it opens as hit targets, by their
    /// index among the entries, separators counted, as the open menu's
    /// [`Menu::highlighted`] counts ([`Menu::set_hit_targets`]).
    pub fn set_hit_targets(&mut self, name: impl Fn(usize) -> SharedString + 'static) {
        self.targets = Some(Rc::new(name));
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// A disabled dropdown opens nothing, from a press, a key or
    /// [`DropdownMenu::open`]; an open menu closes. The owner draws the
    /// trigger disabled too (a disabled `Button`).
    pub fn set_disabled(&mut self, disabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        if disabled {
            self.close(window, cx);
        }
        self.disabled = disabled;
        cx.notify();
    }

    pub fn entries(&self) -> &[MenuEntry] {
        &self.entries
    }

    /// Replaces the entries for the next opening; an open menu keeps its
    /// own.
    pub fn set_entries(&mut self, entries: impl IntoIterator<Item = impl Into<MenuEntry>>) {
        self.entries = entries.into_iter().map(Into::into).collect();
    }

    pub fn is_open(&self) -> bool {
        self.overlay.is_open()
    }

    /// The open menu, to read its entries and highlight.
    pub fn menu(&self) -> Option<&Entity<Menu>> {
        self.overlay.view()
    }

    /// Where the trigger was drawn in the last frame, in window
    /// coordinates.
    pub fn trigger_bounds(&self) -> Option<Bounds<Pixels>> {
        self.bounds
    }

    /// Opens the menu below the trigger, highlighting nothing, and focuses
    /// it. Nothing happens when it is open already or disabled. For a key
    /// or a call from code: no pointer gesture is under way.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_from(None, window, cx);
    }

    fn open_from(&mut self, press: Option<MenuPress>, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled || self.overlay.is_open() {
            return;
        }
        let anchor = MenuAnchor::below(self.bounds.unwrap_or_default());
        let entries = self.entries.clone();
        let targets = self.targets.clone();
        let menu = cx.new(|cx| {
            let mut menu = Menu::new(entries, anchor, press, cx);
            menu.set_hit_targets_shared(targets);
            menu
        });
        self._selection = Some(forward_selection(&menu, |this: &mut Self| &mut this.overlay, window, cx));
        self.overlay.open(menu, |this: &mut Self| &mut this.overlay, window, cx);
    }

    /// Closes the menu without a choice; focus goes back.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_open() {
            self.overlay.close(window, cx);
            cx.notify();
        }
    }

    /// A primary press on the trigger opens the menu. It goes no further,
    /// so an ancestor that tracks focus doesn't take focus from the menu
    /// (or, from a trigger with no focus handle, from what had it). While
    /// the menu is open the trigger is beneath its pointer block and sees
    /// no press. A disabled dropdown leaves the press to the (disabled)
    /// trigger.
    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        set_modality(window, Modality::Pointer, cx);
        window.prevent_default();
        cx.stop_propagation();
        self.open_from(Some(MenuPress { button: event.button, position: event.position }), window, cx);
    }

    /// Enter, space or down from the focused trigger. The open menu has
    /// focus, and its keys don't come here (it isn't inside the trigger).
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if self.disabled
            || self.overlay.is_open()
            || !trigger_key_opens(&keystroke.key, keystroke.modifiers, event.is_held)
        {
            return;
        }
        // A stopped key isn't seen by the observer that records keyboard
        // input, so it is recorded here.
        set_modality(window, Modality::Keyboard, cx);
        cx.stop_propagation();
        self.open(window, cx);
    }
}

impl Render for DropdownMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dropdown = cx.entity().downgrade();
        let state = DropdownTrigger {
            open: self.overlay.is_open(),
            request: Rc::new(move |open, window, cx| {
                dropdown
                    .update(cx, |dropdown, cx| {
                        set_modality(window, Modality::Keyboard, cx);
                        match open {
                            true => dropdown.open(window, cx),
                            false => dropdown.close(window, cx),
                        }
                    })
                    .ok();
            }),
        };
        let trigger = (self.trigger)(&state, window, cx);
        // The trigger's bounds each frame, for placing the menu. Recorded
        // without a notify, since this runs while the frame is drawn; a
        // trigger that moved under an open menu moves the menu and asks for
        // one more frame.
        let this = cx.entity();
        let record = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let follow = this.update(cx, |dropdown, cx| {
                let follow = follows_trigger(dropdown.bounds, bounds, dropdown.overlay.is_open());
                dropdown.bounds = Some(bounds);
                if follow && let Some(menu) = dropdown.overlay.view() {
                    menu.update(cx, |menu, _| menu.anchor = MenuAnchor::below(bounds));
                }
                follow
            });
            if follow {
                window.request_animation_frame();
            }
        };
        let trigger = div()
            .flex()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_key_down(cx.listener(Self::key_down))
            .child(trigger);
        // The menu is the trigger's sibling, so its keys and presses don't
        // pass through the trigger's handlers.
        anchor_trigger(trigger, record).flex().children(render_menu(&self.overlay, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::ItemKey;
    use crate::components::menu::MenuItem;
    use crate::primitives::hit_targets::{HitRecord, enable_hit_targets, hit_targets};

    /// A window holding a dropdown, its owner clearing the records.
    struct Host {
        dropdown: Entity<DropdownMenu>,
    }

    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            crate::primitives::hit_targets::clear_hit_targets(window, cx);
            div().size_full().child(self.dropdown.clone())
        }
    }

    /// Opens a dropdown of two items, a separator and a third item, its
    /// items named by `named`, and returns the records and the dropdown.
    fn open_named(named: bool, cx: &mut gpui::TestAppContext) -> (Vec<HitRecord>, Entity<DropdownMenu>, &mut gpui::VisualTestContext) {
        cx.update(enable_hit_targets);
        let dropdown = cx.new(|_| {
            let entries: Vec<MenuEntry> = vec![
                MenuItem::new("bash").into(),
                MenuItem::new("fish").into(),
                MenuEntry::Separator,
                MenuItem::new("Settings…").into(),
            ];
            let mut dropdown = DropdownMenu::new(|_: &DropdownTrigger, _: &mut Window, _: &mut App| div().w(gpui::px(40.)).h(gpui::px(20.)).child("⌄"), entries);
            if named {
                dropdown.set_hit_targets(|ix| format!("menu-item:{ix}").into());
            }
            dropdown
        });
        let held = dropdown.clone();
        let (_, cx) = cx.add_window_view(move |_, _| Host { dropdown: held });
        cx.run_until_parked();
        cx.update(|window, cx| dropdown.update(cx, |dropdown, cx| dropdown.open(window, cx)));
        cx.run_until_parked();
        (cx.update(|window, cx| hit_targets(window, cx)), dropdown, cx)
    }

    /// Each item of the open menu is recorded under the owner's name for
    /// its index, separators counted as the highlight counts them, and a
    /// pointer over a record highlights that index.
    #[test]
    fn the_open_menus_items_are_named_by_their_highlight_index() {
        let mut app = crate::test_support::app();
        let (records, dropdown, cx) = open_named(true, &mut app);
        let names: Vec<&str> = records.iter().map(|r| r.name.as_ref()).collect();
        assert_eq!(names, ["menu-item:0", "menu-item:1", "menu-item:3"]);
        let settings = records[2].bounds.center();
        cx.simulate_mouse_move(settings, None, Modifiers::none());
        cx.run_until_parked();
        let highlighted = cx.update(|_, cx| dropdown.read(cx).menu().and_then(|menu| menu.read(cx).highlighted()));
        assert_eq!(highlighted, Some(3));
    }

    #[test]
    fn an_unnamed_menu_records_nothing() {
        let mut app = crate::test_support::app();
        let (records, dropdown, cx) = open_named(false, &mut app);
        assert!(cx.update(|_, cx| dropdown.read(cx).is_open()));
        assert!(records.is_empty(), "{records:?}");
    }

    /// G47: choosing a keep-open item, by key or by click, tells the owner
    /// and leaves the menu open with focus in it; once the owner replaces
    /// the entries the item, now another one, stays highlighted by its key.
    /// A plain item still closes the menu.
    #[test]
    fn a_keep_open_item_tells_the_owner_and_leaves_the_menu_open() {
        let mut app = crate::test_support::app();
        let heard: Rc<std::cell::RefCell<Vec<String>>> = Rc::default();
        let dropdown = app.new(|_| {
            let entries: Vec<MenuEntry> = vec![
                MenuItem::new("bash").into(),
                MenuEntry::Separator,
                MenuItem::new("Show 2 finished").key("show").keeps_open(true).into(),
            ];
            DropdownMenu::new(|_: &DropdownTrigger, _: &mut Window, _: &mut App| div().w(gpui::px(40.)).h(gpui::px(20.)).child("⌄"), entries)
        });
        let held = dropdown.clone();
        let (_, cx) = app.add_window_view(move |_, _| Host { dropdown: held });
        let log = heard.clone();
        let _sub = cx.update(|_, cx| {
            cx.subscribe(&dropdown, move |_, event: &MenuEvent, _| {
                let MenuEvent::Selected(key) = event;
                log.borrow_mut().push(key.as_str().to_string());
            })
        });
        cx.run_until_parked();
        let open = |cx: &mut gpui::VisualTestContext| {
            cx.update(|window, cx| dropdown.update(cx, |dropdown, cx| dropdown.open(window, cx)));
            cx.run_until_parked();
        };
        let is_open = |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| dropdown.read(cx).is_open());
        open(cx);
        cx.simulate_keystrokes("up enter");
        cx.run_until_parked();
        assert_eq!(*heard.borrow(), ["show"], "the owner is told");
        assert!(is_open(cx), "the menu stays open");
        // The owner swaps the entries and names the item to highlight.
        let menu = cx.update(|_, cx| dropdown.read(cx).menu().cloned()).expect("an open menu");
        let replaced: Vec<MenuEntry> = vec![
            MenuItem::new("bash").into(),
            MenuItem::new("fish").into(),
            MenuItem::new("zsh").into(),
            MenuEntry::Separator,
            MenuItem::new("Hide finished").key("hide").keeps_open(true).into(),
        ];
        cx.update(|_, cx| menu.update(cx, |menu, cx| menu.replace_entries(replaced, Some(&ItemKey::new("hide")), cx)));
        cx.run_until_parked();
        let highlighted = cx.update(|_, cx| menu.read(cx).highlighted());
        assert_eq!(highlighted, Some(4), "the item is highlighted by its key, not its old index");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(*heard.borrow(), ["show", "hide"], "enter again chooses it again");
        assert!(is_open(cx));
        // The pointer: a click on a keep-open item tells the owner and leaves it open.
        let row = cx.update(|_, cx| menu.read(cx).entry_bounds(4)).expect("the row was painted");
        cx.simulate_click(row.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(*heard.borrow(), ["show", "hide", "hide"]);
        assert!(is_open(cx), "a click keeps it open too");
        assert!(cx.update(|window, cx| gpui::Focusable::focus_handle(menu.read(cx), cx).is_focused(window)), "focus stays in the menu");
        // A plain item closes it.
        let first = cx.update(|_, cx| menu.read(cx).entry_bounds(0)).expect("the first row was painted");
        cx.simulate_click(first.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(*heard.borrow(), ["show", "hide", "hide", "bash"]);
        assert!(!is_open(cx), "a plain item closes the menu");
    }

    /// What a key on a focused, closed trigger does, the way gpui gets
    /// there: the crate's bindings in `contexts` must not take it (a key
    /// bound there never reaches the trigger's `on_key_down`), and then
    /// [`trigger_key_opens`] decides.
    fn opens(contexts: &[&str], key: &str, modifiers: Modifiers) -> bool {
        use crate::actions::default_bindings;
        use gpui::{KeyContext, Keymap, Keystroke};
        let keymap = Keymap::new(default_bindings());
        let contexts: Vec<KeyContext> = contexts.iter().map(|c| KeyContext::parse(c).unwrap()).collect();
        let press = Keystroke { modifiers, key: key.into(), key_char: None };
        let (bindings, pending) = keymap.bindings_for_input(&[press], &contexts);
        assert!(!pending, "{key} starts a longer binding");
        if let Some(binding) = bindings.first() {
            panic!("{key} is bound to {} around the trigger", binding.action().name());
        }
        trigger_key_opens(key, modifiers, false)
    }

    /// Radix's trigger keys: enter, space and down open; up, the other
    /// arrows, home, end and letters don't. On its own, in a focus scope
    /// and inside a dialog's layer, whose bindings take none of them.
    #[test]
    fn trigger_keys_match_radix() {
        let none = Modifiers::default();
        let table = [
            ("enter", true),
            ("space", true),
            ("down", true),
            ("up", false),
            ("left", false),
            ("right", false),
            ("home", false),
            ("end", false),
            ("a", false),
        ];
        for contexts in [&[][..], &["UiFocusScope"], &["UiLayer", "UiFocusScope"]] {
            for (key, expected) in table {
                assert_eq!(opens(contexts, key, none), expected, "{key} in {contexts:?}");
            }
            // ctrl-n and ctrl-p are a list's, not a trigger's.
            assert!(!opens(contexts, "n", Modifiers::control()), "ctrl-n in {contexts:?}");
            assert!(!opens(contexts, "p", Modifiers::control()), "ctrl-p in {contexts:?}");
            assert!(!opens(contexts, "down", Modifiers::shift()), "shift-down in {contexts:?}");
        }
        // A held key opens nothing (the menu opened on its first press).
        assert!(!trigger_key_opens("down", none, true));
        assert!(!trigger_key_opens("enter", none, true));
    }
}
