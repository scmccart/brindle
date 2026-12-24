//! The tree facts that belong to `brindle-ui`'s components, pinned over a
//! small view composing them (design decision 9: `brindle-ui` has no JSON
//! parser of its own, `ports R3`).
//!
//! gpui 0.3.0 can't send an assistive action to a test window
//! (`Window::handle_a11y_action` is crate-private), so an action is checked
//! by what the node offers: a component's own listener adds `Expand`,
//! `Collapse` and `ShowContextMenu`, and a disabled control's missing
//! listener leaves `Click` off. What the listener runs is the keyboard
//! path, which the components' own tests drive.

use std::cell::RefCell;
use std::rc::Rc;

use brindle_ui::a11y::Role;
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window, div,
};

use super::{A11yTree, activate};

type Build = Box<dyn Fn(&Handles, &mut Window, &mut App) -> AnyElement>;

/// Focus handles a view's controls can take, made once.
pub struct Handles {
    pub a: FocusHandle,
    pub b: FocusHandle,
    pub c: FocusHandle,
}

/// A view drawing what `build` returns, with the state the test sets in
/// `state`.
pub struct Host {
    pub handles: Handles,
    build: Build,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child((self.build)(&self.handles, window, cx))
    }
}

/// A window drawing `build`, its tree active.
pub fn open(
    build: impl Fn(&Handles, &mut Window, &mut App) -> AnyElement + 'static,
) -> (Entity<Host>, &'static mut VisualTestContext) {
    let (host, cx) = open_inactive(build);
    activate(cx);
    (host, cx)
}

/// A window drawing `build`, its tree not yet active (no assistive
/// technology has asked for it).
pub fn open_inactive(
    build: impl Fn(&Handles, &mut Window, &mut App) -> AnyElement + 'static,
) -> (Entity<Host>, &'static mut VisualTestContext) {
    let app: TestAppContext = crate::agent::test_support::app();
    let app = Box::leak(Box::new(app));
    let (host, cx) = app.add_window_view(|_, cx| Host {
        handles: Handles { a: cx.focus_handle(), b: cx.focus_handle(), c: cx.focus_handle() },
        build: Box::new(build),
    });
    let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
    cx.run_until_parked();
    (host, cx)
}

/// Shared state a test changes between frames.
pub fn shared<T>(value: T) -> Rc<RefCell<T>> {
    Rc::new(RefCell::new(value))
}

/// Redraws `host` and reads the tree.
pub fn redraw(host: &Entity<Host>, cx: &mut VisualTestContext) -> A11yTree {
    cx.update(|_, cx| host.update(cx, |_, cx| cx.notify()));
    A11yTree::read(cx)
}

mod controls {
    use super::*;
    use brindle_ui::{Button, Icon, Toggle};

    /// A button labelled `Save` is a button node named `Save` that offers
    /// a click; an icon-only one is named by its owner's name; a disabled
    /// one offers no click, so an assistive click on it runs nothing.
    #[test]
    fn buttons_are_named_and_offer_a_click_while_enabled() {
        let (_, cx) = open(|_, _, _| {
            div()
                .child(Button::new("save", "Save").on_click(|_, _, _| {}))
                .child(Button::icon_only("close", Icon::X, "Close").on_click(|_, _, _| {}))
                .child(Button::new("off", "Off").disabled(true).on_click(|_, _, _| {}))
                .into_any_element()
        });
        let tree = A11yTree::read(cx);
        assert!(tree.find(Role::Button, "Save").offers("Click"));
        assert!(tree.find(Role::Button, "Close").offers("Click"));
        assert!(!tree.find(Role::Button, "Off").offers("Click"));
    }

    /// A pressed toggle reads pressed; an unpressed one doesn't.
    #[test]
    fn a_pressed_toggle_reads_pressed() {
        let (_, cx) = open(|_, _, _| {
            div()
                .child(Toggle::icon_only("bold", Icon::Check, "Bold").pressed(true).on_click(|_, _, _| {}))
                .child(Toggle::new("case", "Aa").name("Match case").on_click(|_, _, _| {}))
                .into_any_element()
        });
        let tree = A11yTree::read(cx);
        assert_eq!(tree.find(Role::Button, "Bold").checked(), Some(true));
        assert_eq!(tree.find(Role::Button, "Match case").checked(), Some(false));
    }
}

mod checkable {
    use super::*;
    use brindle_ui::{Checkbox, RadioGroup, RadioItem, Switch};
    use gpui::SharedString;

    /// A switch turned on reads checked on the next frame.
    #[test]
    fn a_switch_turned_on_reads_checked() {
        let on = shared(false);
        let state = on.clone();
        let (host, cx) = open(move |_, _, _| {
            let (state, checked) = (state.clone(), *state.borrow());
            Switch::new("run", "Run commands", checked)
                .on_click(move |value: &bool, _, _| *state.borrow_mut() = *value)
                .into_any_element()
        });
        assert_eq!(A11yTree::read(cx).find(Role::Switch, "Run commands").checked(), Some(false));
        *on.borrow_mut() = true;
        assert_eq!(redraw(&host, cx).find(Role::Switch, "Run commands").checked(), Some(true));
    }

    /// Focus moving from a switch to a checkbox (as Tab moves it: the
    /// owner's `FocusStops` focus the next handle) makes the tree's focused
    /// node the checkbox's.
    #[test]
    fn focus_on_a_checkbox_focuses_its_node() {
        let (host, cx) = open(|handles, _, _| {
            div()
                .child(Switch::new("first", "First", false).focus(&handles.a).on_click(|_, _, _| {}))
                .child(Checkbox::new("second", "Second", true).focus(&handles.b).on_click(|_, _, _| {}))
                .into_any_element()
        });
        for pick in [|h: &Handles| h.a.clone(), |h: &Handles| h.b.clone()] {
            cx.update(|window, cx| {
                let handle = pick(&host.read(cx).handles);
                window.focus(&handle, cx);
            });
        }
        let tree = A11yTree::read(cx);
        let focused = tree.focused().expect("a focused node");
        assert!(focused.is(Role::CheckBox), "focused {focused:?}");
        assert_eq!((focused.name(), focused.checked()), ("Second", Some(true)));
    }

    /// A radio group is a named group of radios, the chosen one checked,
    /// each at its place, the focused one the group's active descendant.
    #[test]
    fn radio_rows_read_their_place_and_choice() {
        let item = |key: &str| RadioItem { key: key.to_string().into(), label: key.to_string().into(), description: None, disabled: false };
        let (host, cx) = open(move |handles, _, _| {
            RadioGroup::new("group", "Login method", &handles.c, vec![item("google"), item("key"), item("device")])
                .chosen(Some(SharedString::from("key")))
                .on_choose(|_, _, _| {})
                .into_any_element()
        });
        cx.update(|window, cx| {
            let handle = host.read(cx).handles.c.clone();
            window.focus(&handle, cx);
        });
        let tree = A11yTree::read(cx);
        let group = tree.find(Role::RadioGroup, "Login method");
        assert_eq!(tree.focused().map(|node| node.key.clone()), Some(group.key.clone()));
        let key = tree.find(Role::RadioButton, "key");
        assert_eq!((key.checked(), key.set()), (Some(true), Some((2, 3))));
        assert_eq!(tree.find(Role::RadioButton, "google").checked(), Some(false));
        assert_eq!(tree.active_descendant().map(|node| node.name().to_string()), Some("key".into()));
    }
}

mod overlays {
    use super::*;
    use brindle_ui::{Button, Dialog, PopoverContent};

    /// A dialog titled `Close tab?` is a dialog node of that name holding
    /// its buttons, its close `X` named; a popover's panel is a dialog too.
    #[test]
    fn a_dialog_is_named_and_holds_its_buttons() {
        let (_, cx) = open(|_, _, _| {
            div()
                .child(
                    Dialog::new("close-confirm", "Close tab?")
                        .title("Close tab?")
                        .on_close(|_, _, _| {})
                        .footer(Button::new("cancel", "Cancel").on_click(|_, _, _| {}))
                        .footer(Button::new("close", "Close tab").on_click(|_, _, _| {})),
                )
                .child(PopoverContent::new("note", "Note").child("text"))
                .into_any_element()
        });
        let tree = A11yTree::read(cx);
        let dialog = tree.find(Role::Dialog, "Close tab?");
        let buttons: Vec<&str> =
            tree.descendants_of(dialog).into_iter().filter(|node| node.is(Role::Button)).map(|node| node.name()).collect();
        assert_eq!(buttons, ["Cancel", "Close tab", "Close"]);
        tree.find(Role::Dialog, "Note");
    }
}

mod sidebars {
    use super::*;
    use brindle_ui::{
        Collapsible, CollapsibleContent, CollapsibleTrigger, Icon, Sidebar, SidebarContent, SidebarGroup, SidebarGroupContent,
        SidebarGroupLabel, SidebarInset, SidebarMenu, SidebarMenuButton, SidebarMenuItem, SidebarMenuSub, SidebarMenuSubButton,
        SidebarMenuSubItem, SidebarProvider, SidebarState, SidebarTrigger,
    };

    /// A sidebar's menu is a list of list items at their places, each
    /// holding a button named by its label, the active one selected; a
    /// sub-menu is a list of links, the active one selected; the trigger is
    /// a button named `Toggle Sidebar`; the inset is the main region.
    #[test]
    fn a_sidebar_reads_as_lists_of_buttons_with_a_main_region() {
        let (_, cx) = open(|handles, _, _| {
            div()
                .size_full()
                .child(
                    SidebarProvider::new("sidebar", SidebarState::default())
                        .on_change(|_, _, _| {})
                        .child(
                            Sidebar::new().child(
                                SidebarContent::new().child(
                                    SidebarGroup::new().child(SidebarGroupLabel::new("Workspace")).child(
                                        SidebarGroupContent::new().child(
                                            SidebarMenu::new("menu")
                                                .item(
                                                    SidebarMenuItem::new("one")
                                                        .button(
                                                            SidebarMenuButton::new("one-button", "Sessions")
                                                                .icon(Icon::Check)
                                                                .active(true)
                                                                .focus(&handles.a)
                                                                .on_click(|_, _, _| {}),
                                                        )
                                                        .child(
                                                            SidebarMenuSub::new("sub")
                                                                .item(SidebarMenuSubItem::new("a").child(
                                                                    SidebarMenuSubButton::new("a-button", "Recent").active(true),
                                                                ))
                                                                .item(SidebarMenuSubItem::new("b").child(
                                                                    SidebarMenuSubButton::new("b-button", "Pinned"),
                                                                )),
                                                        ),
                                                )
                                                .item(SidebarMenuItem::new("two").button(
                                                    SidebarMenuButton::new("two-button", "Tabs").focus(&handles.b),
                                                )),
                                        ),
                                    ),
                                ),
                            ),
                        )
                        .child(SidebarInset::new().child(SidebarTrigger::new("trigger"))),
                )
                .into_any_element()
        });
        let tree = A11yTree::read(cx);
        let sessions = tree.find(Role::Button, "Sessions");
        assert_eq!(sessions.selected, Some(true), "the active button reads selected");
        assert_eq!(tree.find(Role::Button, "Tabs").selected, None);
        let items = tree.with_role(Role::ListItem);
        let places: Vec<Option<(u64, u64)>> = items.iter().map(|item| item.set()).collect();
        assert!(places.contains(&Some((1, 2))) && places.contains(&Some((2, 2))), "{places:?}");
        assert_eq!(tree.find(Role::Link, "Recent").selected, Some(true));
        assert_eq!(tree.find(Role::Link, "Pinned").selected, None);
        assert!(tree.find(Role::Button, "Toggle Sidebar").offers("Click"));
        assert_eq!(tree.with_role(Role::Main).len(), 1);
        assert_eq!(tree.with_role(Role::List).len(), 2, "the menu and the sub-menu");
    }

    /// In a narrow window the open sidebar is a dialog named `Sidebar`
    /// holding its menu's buttons, and the page's main region stays.
    #[test]
    fn a_narrow_windows_sheet_reads_as_a_dialog_named_sidebar() {
        let (_, cx) = open(|_, _, _| {
            SidebarProvider::new("sidebar", SidebarState { open: true, open_mobile: true })
                .on_change(|_, _, _| {})
                .child(Sidebar::new().child(SidebarContent::new().child(
                    SidebarMenu::new("menu").item(SidebarMenuItem::new("one").button(SidebarMenuButton::new("one-button", "Sessions"))),
                )))
                .child(SidebarInset::new().child("Page"))
                .into_any_element()
        });
        cx.simulate_resize(gpui::size(gpui::px(500.), gpui::px(400.)));
        cx.run_until_parked();
        let tree = A11yTree::read(cx);
        let dialog = tree.find(Role::Dialog, "Sidebar");
        let inside: Vec<&str> = tree.descendants_of(dialog).into_iter().filter(|n| n.is(Role::Button)).map(|n| n.name()).collect();
        assert_eq!(inside, ["Sessions"], "the menu is in the sheet");
        assert_eq!(tree.with_role(Role::Main).len(), 1);
    }

    /// A button collapsed to icons shows no label but keeps it as its name.
    #[test]
    fn a_button_collapsed_to_icons_keeps_its_name() {
        use brindle_ui::SidebarCollapsible;
        let (_, cx) = open(|handles, _, _| {
            SidebarProvider::new("sidebar", SidebarState { open: false, open_mobile: false })
                .on_change(|_, _, _| {})
                .child(Sidebar::new().collapsible(SidebarCollapsible::Icon).child(SidebarContent::new().child(
                    SidebarMenu::new("menu").item(SidebarMenuItem::new("one").button(
                        SidebarMenuButton::new("one-button", "Sessions").icon(Icon::Check).focus(&handles.a).on_click(|_, _, _| {}),
                    )),
                )))
                .child(SidebarInset::new().child("Page"))
                .into_any_element()
        });
        let tree = A11yTree::read(cx);
        let sessions = tree.find(Role::Button, "Sessions");
        assert!(sessions.offers("Click"));
    }

    /// A collapsible's trigger is a button reading expanded or collapsed and
    /// offering expand and collapse.
    #[test]
    fn a_collapsible_trigger_reads_its_state() {
        let state = shared(false);
        let open_state = state.clone();
        let (host, cx) = open(move |_, _, _| {
            let open = *open_state.borrow();
            Collapsible::new("files", open)
                .on_open_change(|_, _, _| {})
                .child(CollapsibleTrigger::new("trigger", "Files").child("Files"))
                .child(CollapsibleContent::new().child("Cargo.toml"))
                .into_any_element()
        });
        let tree = A11yTree::read(cx);
        let trigger = tree.find(Role::Button, "Files");
        assert_eq!(trigger.expanded, Some(false));
        assert!(trigger.offers("Expand") && trigger.offers("Collapse") && trigger.offers("Click"));
        *state.borrow_mut() = true;
        assert_eq!(redraw(&host, cx).find(Role::Button, "Files").expanded, Some(true));
    }
}

mod menus {
    use super::*;
    use brindle_ui::{Button, DropdownMenu, DropdownTrigger, MenuEntry, MenuItem};
    use gpui::AppContext as _;

    fn entries() -> Vec<MenuEntry> {
        vec![
            MenuItem::new("bash").into(),
            MenuItem::new("fish").checked(true).into(),
            MenuEntry::Separator,
            MenuItem::new("Settings…").into(),
        ]
    }

    /// An open dropdown: its trigger reads expanded and offers expand and
    /// collapse; the menu holds menu items, the checked one checkable and
    /// checked; down moves the active descendant; the separator is no
    /// node; an item keeps its node as the rows are rebuilt, its element id
    /// its key's. (An open menu's entries can't change; each opening is a
    /// new menu view, whose nodes are new, as a new popup's are.)
    #[test]
    fn an_open_menu_reads_its_items_and_highlight() {
        let dropdown = shared(None::<gpui::Entity<DropdownMenu>>);
        let slot = dropdown.clone();
        let (_, cx) = open(move |_, _, cx| {
            let menu = slot
                .borrow_mut()
                .get_or_insert_with(|| {
                    cx.new(|_| {
                        DropdownMenu::new(
                            |trigger: &DropdownTrigger, _: &mut Window, _: &mut App| {
                                Button::new("profiles", "Profiles").dropdown(trigger)
                            },
                            entries(),
                        )
                    })
                })
                .clone();
            div().child(menu).into_any_element()
        });
        let menu = dropdown.borrow().clone().expect("drawn");
        let tree = A11yTree::read(cx);
        let trigger = tree.find(Role::Button, "Profiles");
        assert_eq!(trigger.expanded, Some(false));
        assert!(trigger.offers("Expand") && trigger.offers("Collapse"));

        cx.update(|window, cx| menu.update(cx, |menu, cx| menu.open(window, cx)));
        let tree = A11yTree::read(cx);
        assert_eq!(tree.find(Role::Button, "Profiles").expanded, Some(true));
        let list = tree.with_role(Role::Menu);
        assert_eq!(list.len(), 1);
        // Every node under the menu: the separator between the groups adds
        // none (task 2.12).
        let items: Vec<String> = tree.descendants_of(list[0]).iter().map(|node| format!("{} {}", node.role, node.name())).collect();
        assert_eq!(items, ["MenuItem bash", "MenuItemCheckBox fish", "MenuItem Settings…"]);
        assert_eq!(tree.find(Role::MenuItemCheckBox, "fish").checked(), Some(true));
        assert_eq!(tree.find(Role::MenuItem, "Settings…").set(), Some((3, 3)));
        let fish_id = tree.find(Role::MenuItemCheckBox, "fish").id.clone();

        cx.simulate_keystrokes("down");
        let tree = A11yTree::read(cx);
        assert_eq!(tree.active_descendant().map(|node| node.name().to_string()), Some("bash".into()));
        cx.simulate_keystrokes("down");
        let tree = A11yTree::read(cx);
        assert_eq!(tree.active_descendant().map(|node| node.name().to_string()), Some("fish".into()));
        // The rows were rebuilt with the highlight; each kept its node.
        let fish = tree.find(Role::MenuItemCheckBox, "fish");
        assert_eq!(fish.id, fish_id);
        // Its element id is its key's, not its place's.
        assert_eq!(fish.element_id.as_deref(), Some("Name(\"ui-menu-item-fish\")"));
    }

    /// A breadcrumb's menu item (G41): in the trail's navigation its button
    /// reads expanded or not, named with its badge's word (G26) when the
    /// owner names it so; enter opens its menu and escape closes it, focus
    /// back on the button; an indented item is as any other to assistive
    /// technology.
    #[test]
    fn a_breadcrumb_menu_item_is_a_button_that_opens_its_menu() {
        use brindle_ui::{Breadcrumb, BreadcrumbItem};
        let slot = shared(None::<(gpui::Entity<DropdownMenu>, gpui::FocusHandle)>);
        let held = slot.clone();
        let (_, cx) = open(move |_, _, cx| {
            let (menu, handle) = held
                .borrow_mut()
                .get_or_insert_with(|| {
                    let handle = cx.focus_handle();
                    let button = handle.clone();
                    let menu = cx.new(|_| {
                        DropdownMenu::new(
                            move |trigger: &DropdownTrigger, _: &mut Window, _: &mut App| {
                                Button::new("conversation", "Explore")
                                    .dropdown(trigger)
                                    .name("Explore, waiting for approval in another conversation")
                                    .focus(&button)
                            },
                            vec![MenuEntry::from(MenuItem::new("Main")), MenuEntry::from(MenuItem::new("Explore").indent(1))],
                        )
                    });
                    (menu, handle)
                })
                .clone();
            let _ = handle;
            Breadcrumb::new("trail", [BreadcrumbItem::link("~/src", |_, _| {}), BreadcrumbItem::Menu(menu)]).into_any_element()
        });
        let (menu, handle) = slot.borrow().clone().expect("drawn");
        let tree = A11yTree::read(cx);
        let nav = tree.find(Role::Navigation, "breadcrumb");
        let inside: Vec<String> = tree.descendants_of(nav).iter().map(|node| format!("{} {}", node.role, node.name())).collect();
        assert!(inside.contains(&"Button Explore, waiting for approval in another conversation".to_string()), "{inside:?}");
        assert_eq!(tree.find(Role::Button, "Explore, waiting for approval in another conversation").expanded, Some(false));

        cx.update(|window, cx| window.focus(&handle, cx));
        cx.simulate_keystrokes("enter");
        assert!(cx.update(|_, cx| menu.read(cx).is_open()), "enter opens the menu");
        let tree = A11yTree::read(cx);
        let items: Vec<String> =
            tree.descendants_of(tree.with_role(Role::Menu)[0]).iter().map(|node| format!("{} {}", node.role, node.name())).collect();
        assert_eq!(items, ["MenuItem Main", "MenuItem Explore"]);
        cx.simulate_keystrokes("escape");
        assert!(!cx.update(|_, cx| menu.read(cx).is_open()), "escape closes it");
        assert!(cx.update(|window, _| handle.is_focused(window)), "focus is back on the button");
    }
}

mod selects {
    use super::*;
    use brindle_ui::Select;
    use gpui::AppContext as _;

    /// A select's trigger is a named combobox showing its choice, offering
    /// expand and collapse; open, its list holds the options at their
    /// places, the highlight selected and the active descendant, and an
    /// option keeps its node as the highlight moves and the list redraws.
    #[test]
    fn a_select_is_a_combobox_over_a_listbox() {
        let slot = shared(None::<gpui::Entity<Select>>);
        let held = slot.clone();
        let (_, cx) = open(move |_, _, cx| {
            let select = held
                .borrow_mut()
                .get_or_insert_with(|| cx.new(|cx| Select::new(["bash", "fish", "zsh"], Some(1), cx).with_name("Shell")))
                .clone();
            div().w(gpui::px(200.)).child(select).into_any_element()
        });
        let select = slot.borrow().clone().expect("drawn");
        let tree = A11yTree::read(cx);
        let trigger = tree.find(Role::ComboBox, "Shell");
        assert_eq!((trigger.value.as_deref(), trigger.expanded), (Some("fish"), Some(false)));
        assert!(trigger.offers("Expand") && trigger.offers("Collapse"));

        cx.update(|window, cx| select.update(cx, |select, cx| select.open(window, cx)));
        let tree = A11yTree::read(cx);
        assert_eq!(tree.find(Role::ComboBox, "Shell").expanded, Some(true));
        let list = tree.find(Role::ListBox, "Shell");
        let options: Vec<String> = tree.descendants_of(list).iter().map(|node| node.name().to_string()).collect();
        assert_eq!(options, ["bash", "fish", "zsh"]);
        // Opened on the selection, as enter opens it.
        let fish = tree.find(Role::ListBoxOption, "fish");
        assert_eq!((fish.selected, fish.set()), (Some(true), Some((2, 3))));
        assert_eq!(tree.active_descendant().map(|node| node.name().to_string()), Some("fish".into()));
        let (fish_id, zsh_id) = (fish.id.clone(), tree.find(Role::ListBoxOption, "zsh").id.clone());

        cx.simulate_keystrokes("down");
        let tree = A11yTree::read(cx);
        assert_eq!(tree.active_descendant().map(|node| node.name().to_string()), Some("zsh".into()));
        assert_eq!(tree.find(Role::ListBoxOption, "fish").id, fish_id);
        assert_eq!(tree.find(Role::ListBoxOption, "zsh").id, zsh_id);
        assert_eq!(tree.find(Role::ListBoxOption, "zsh").element_id.as_deref(), Some("Name(\"ui-option-zsh\")"));
    }
}

mod commands {
    use super::*;
    use brindle_ui::{Command, CommandGroup};
    use gpui::{AppContext as _, Focusable as _};

    /// The filter is a named combobox, focused, around a listbox of the
    /// matches; filtering ten items to three keeps `Settings`'s node, at
    /// its place of the three; down moves the active descendant while
    /// focus stays on the filter.
    #[test]
    fn a_command_keeps_its_options_across_a_filter() {
        let slot = shared(None::<gpui::Entity<Command>>);
        let held = slot.clone();
        let (_, cx) = open(move |_, _, cx| {
            let command = held
                .borrow_mut()
                .get_or_insert_with(|| {
                    cx.new(|cx| {
                        let items = [
                            "New Tab", "Close Zone", "Split Right", "Split Down", "Settings", "Set Theme", "Reset Zoom",
                            "Find", "Quit", "Sessions",
                        ];
                        Command::new(vec![CommandGroup::unnamed(items)], cx).with_name("Commands", cx)
                    })
                })
                .clone();
            div().w(gpui::px(300.)).child(command).into_any_element()
        });
        let command = slot.borrow().clone().expect("drawn");
        cx.update(|window, cx| window.focus(&command.read(cx).focus_handle(cx), cx));
        let tree = A11yTree::read(cx);
        let filter = tree.find(Role::ComboBox, "Commands");
        assert_eq!(filter.expanded, Some(true));
        assert_eq!(tree.focused().map(|node| node.id.clone()), Some(filter.id.clone()));
        assert_eq!(tree.active_descendant().map(|node| node.name().to_string()), Some("New Tab".into()));
        let list = tree.find(Role::ListBox, "Commands");
        assert_eq!(tree.parent_of(list).map(|node| node.id.clone()), Some(filter.id.clone()));
        // The list draws the rows in view; each knows its place of all ten.
        assert!(tree.descendants_of(list).len() >= 5);
        assert_eq!(tree.find(Role::ListBoxOption, "Settings").set(), Some((5, 10)));
        let settings = tree.find(Role::ListBoxOption, "Settings").id.clone();

        cx.update(|_, cx| command.update(cx, |command, cx| command.set_query("set", cx)));
        let tree = A11yTree::read(cx);
        let names: Vec<String> = tree
            .descendants_of(tree.find(Role::ListBox, "Commands"))
            .iter()
            .map(|node| node.name().to_string())
            .collect();
        assert_eq!(names.len(), 3, "{names:?}");
        let node = tree.find(Role::ListBoxOption, "Settings");
        assert_eq!(node.id, settings);
        assert_eq!(node.set().map(|(_, size)| size), Some(3));
        assert_eq!(tree.find(Role::ComboBox, "Commands").value.as_deref(), Some("set"));

        let first = tree.active_descendant().map(|node| node.name().to_string());
        cx.simulate_keystrokes("down");
        let tree = A11yTree::read(cx);
        let second = tree.active_descendant().map(|node| node.name().to_string());
        assert_ne!(first, second);
        assert!(cx.update(|window, cx| command.read(cx).focus_handle(cx).is_focused(window)));
    }
}

mod inputs {
    use super::*;
    use brindle_ui::{TextArea, TextInput};
    use gpui::{AppContext as _, Focusable as _};

    /// An empty input reads its name and placeholder with an empty value;
    /// typed text is its value; a text area is a multi-line input.
    #[test]
    fn an_input_reads_its_name_placeholder_and_text() {
        let slot = shared(None::<(gpui::Entity<TextInput>, gpui::Entity<TextArea>)>);
        let held = slot.clone();
        let (_, cx) = open(move |_, _, cx| {
            let (input, area) = held
                .borrow_mut()
                .get_or_insert_with(|| {
                    (
                        cx.new(|cx| TextInput::new("", cx).with_placeholder("Find").with_name("Find")),
                        cx.new(|cx| TextArea::new("one\ntwo", cx).with_name("Prompt")),
                    )
                })
                .clone();
            div().w(gpui::px(200.)).child(input).child(area).into_any_element()
        });
        let (input, _) = slot.borrow().clone().expect("drawn");
        let tree = A11yTree::read(cx);
        let find = tree.find(Role::TextInput, "Find");
        assert_eq!((find.value.as_deref(), find.placeholder.as_deref()), (Some(""), Some("Find")));
        assert_eq!(tree.find(Role::MultilineTextInput, "Prompt").value.as_deref(), Some("one\ntwo"));

        cx.update(|window, cx| window.focus(&input.read(cx).focus_handle(cx), cx));
        cx.simulate_input("cat");
        let tree = A11yTree::read(cx);
        let find = tree.find(Role::TextInput, "Find");
        assert_eq!(find.value.as_deref(), Some("cat"));
        assert_eq!(tree.focused().map(|node| node.id.clone()), Some(find.id.clone()));
    }

    /// A text area holding an inline token reads its label in the value, and
    /// the token is a group named by it inside the input (OpenSpec change
    /// `agents-prompt-paste-attachment`).
    #[test]
    fn a_text_areas_token_is_read_by_its_label() {
        let slot = shared(None::<gpui::Entity<TextArea>>);
        let held = slot.clone();
        let (_, cx) = open(move |_, _, cx| {
            let area = held
                .borrow_mut()
                .get_or_insert_with(|| cx.new(|cx| TextArea::new("look at ", cx).with_name("Prompt")))
                .clone();
            div().w(gpui::px(400.)).child(area).into_any_element()
        });
        let area = slot.borrow().clone().expect("drawn");
        let token = brindle_ui::InlineToken { id: 1, label: "pasted text · 300 lines".into() };
        cx.update(|_, cx| area.update(cx, |area, cx| area.insert_token(token, cx)));
        cx.run_until_parked();
        let tree = A11yTree::read(cx);
        let input = tree.find(Role::MultilineTextInput, "Prompt");
        assert_eq!(input.value.as_deref(), Some("look at pasted text · 300 lines"));
        let inside: Vec<&str> = tree.descendants_of(input).into_iter().filter(|node| node.is(Role::Group)).map(|node| node.name()).collect();
        assert_eq!(inside, ["pasted text · 300 lines"]);
    }

    /// A prompt input with ghost text reads its prediction as a suggestion
    /// with its key in the placeholder's place, with an empty value; with
    /// text in it, the value is the text alone.
    #[test]
    fn a_prompt_input_with_ghost_text_speaks_the_suggestion_and_its_key() {
        let slot = shared(None::<gpui::Entity<brindle_ui::PromptInput>>);
        let held = slot.clone();
        let (_, cx) = open(move |_, _, cx| {
            let prompt = held
                .borrow_mut()
                .get_or_insert_with(|| {
                    cx.new(|cx| {
                        let mut prompt = brindle_ui::PromptInput::new(cx);
                        prompt.set_name("Prompt", cx);
                        prompt.set_placeholder("Send a message", cx);
                        prompt.set_ghost(Some("Run the tests".into()), cx);
                        prompt
                    })
                })
                .clone();
            div().w(gpui::px(400.)).child(prompt).into_any_element()
        });
        let prompt = slot.borrow().clone().expect("drawn");
        let tree = A11yTree::read(cx);
        let node = tree.find(Role::MultilineTextInput, "Prompt");
        assert_eq!(node.value.as_deref(), Some(""), "the suggestion is not the value");
        assert_eq!(node.placeholder.as_deref(), Some("Suggestion: Run the tests. Press Tab to use it"));
        cx.update(|_, cx| prompt.update(cx, |prompt, cx| prompt.set_ghost(None, cx)));
        cx.run_until_parked();
        let tree = A11yTree::read(cx);
        assert_eq!(tree.find(Role::MultilineTextInput, "Prompt").placeholder.as_deref(), Some("Send a message"));
    }
}

mod status {
    use super::*;
    use brindle_ui::{Alert, Breadcrumb, BreadcrumbItem, Button, Progress, Spinner, TooltipFor as _};
    use gpui::{InteractiveElement as _, Modifiers, point, px};
    use std::time::Duration;

    /// A bar at 0.4 reads 40 of 0 to 100; a spinner with an id is a
    /// `Loading` status; an alert is named by its title; a breadcrumb is a
    /// navigation of links; a shown tooltip is a tooltip node with its
    /// text.
    #[test]
    fn status_parts_read_their_values() {
        let (_, cx) = open(|_, _, _| {
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(div().w(px(200.)).child(Progress::new("upload", "Upload", 0.4)))
                .child(Spinner::new().id("busy"))
                .child(Alert::new("heads-up", "Heads up").description("Careful."))
                .child(Breadcrumb::new(
                    "trail",
                    [BreadcrumbItem::link("~/src", |_, _| {}), BreadcrumbItem::page("api")],
                ))
                .child(div().debug_selector(|| "tipped".into()).child(Button::new("go", "Go").tooltip_for("Run it", None)))
                .into_any_element()
        });
        let tree = A11yTree::read(cx);
        let bar = tree.find(Role::ProgressIndicator, "Upload");
        assert_eq!(
            (bar.numeric_value, bar.min_numeric_value, bar.max_numeric_value),
            (Some(40.), Some(0.), Some(100.))
        );
        tree.find(Role::Status, "Loading");
        tree.find(Role::Alert, "Heads up");
        let trail = tree.find(Role::Navigation, "breadcrumb");
        let links: Vec<String> = tree.descendants_of(trail).iter().map(|node| format!("{} {}", node.role, node.name())).collect();
        assert_eq!(links, ["Link ~/src"]);
        assert!(tree.try_find(Role::Tooltip, "Run it").is_none());

        let at = cx.debug_bounds("tipped").expect("drawn").center();
        cx.simulate_mouse_move(point(px(1.), px(500.)), None, Modifiers::none());
        cx.run_until_parked();
        cx.simulate_mouse_move(at, None, Modifiers::none());
        cx.executor().advance_clock(Duration::from_millis(800));
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        let tree = A11yTree::read(cx);
        tree.find(Role::Tooltip, "Run it");
    }
}

mod table {
    use super::*;
    use brindle_ui::table::{Table, TableBody, TableCaption, TableCell, TableFooter, TableHead, TableHeader, TableRow};
    use brindle_ui::{Badge, ColumnAlign};

    /// `agents-usage-ledger` 6.1 (G30): a table is a named `Table` node
    /// with its rows and columns counted and its caption as its
    /// description; each row a `Row` at its index (the header's first, the
    /// footer's last), each head cell a `ColumnHeader` and each other cell
    /// a `Cell`, named by its text or its own name, at its row and column;
    /// a short row's missing cells have no node; the badge none.
    #[test]
    fn a_table_reads_as_rows_of_headed_cells() {
        let (_, cx) = open(|_, _, _| {
            Table::new("usage", "Usage")
                .header(TableHeader::new().row(
                    TableRow::new("head").cell(TableHead::new("Profile")).cell(TableHead::new("Output").align(ColumnAlign::End)),
                ))
                .body(TableBody::new().rows([
                    TableRow::new("claude").cell(TableCell::new("Claude")).cell(TableCell::new("1,000")),
                    TableRow::new("work").cell(
                        TableCell::new("Work").name("Work, no current profile").child(Badge::outline("No current profile")),
                    ),
                ]))
                .footer(TableFooter::new().row(TableRow::new("sum").cell(TableCell::new("Sum")).cell(TableCell::new("1,000"))))
                .caption(TableCaption::new("Days are UTC days."))
                .into_any_element()
        });
        let tree = A11yTree::read(cx);
        let table = tree.find(Role::Table, "Usage");
        assert_eq!(table.description.as_deref(), Some("Days are UTC days."));
        assert_eq!((table.row_count, table.column_count), (Some(4), Some(2)));
        let rows = tree.children_of(table);
        assert_eq!(rows.iter().map(|row| (row.role.as_str(), row.row_index)).collect::<Vec<_>>(), [
            ("Row", Some(0)),
            ("Row", Some(1)),
            ("Row", Some(2)),
            ("Row", Some(3)),
        ]);
        let cells = |row: &super::super::Node| -> Vec<String> {
            tree.children_of(row)
                .iter()
                .map(|cell| format!("{} {} {:?},{:?}", cell.role, cell.name(), cell.row_index, cell.column_index))
                .collect()
        };
        assert_eq!(cells(rows[0]), ["ColumnHeader Profile Some(0),Some(0)", "ColumnHeader Output Some(0),Some(1)"]);
        assert_eq!(cells(rows[1]), ["Cell Claude Some(1),Some(0)", "Cell 1,000 Some(1),Some(1)"]);
        assert_eq!(cells(rows[2]), ["Cell Work, no current profile Some(2),Some(0)"]);
        assert_eq!(cells(rows[3]), ["Cell Sum Some(3),Some(0)", "Cell 1,000 Some(3),Some(1)"]);
    }
}

mod conversation {
    use super::*;
    use brindle_ui::{Message, MessageFrom, MessageScroller};
    use gpui::{AppContext as _, SharedString, px};
    use std::cell::Cell;

    /// A log of two messages, each an article named by its author holding
    /// its text, in order; the owner builds no text while the tree is
    /// inactive.
    #[test]
    fn a_conversation_is_a_log_of_named_messages() {
        let built = Rc::new(Cell::new(0usize));
        let slot = shared(None::<Entity<MessageScroller>>);
        let (held, counted) = (slot.clone(), built.clone());
        let (_, cx) = open_inactive(move |_, _, cx| {
            let counted = counted.clone();
            let scroller = held
                .borrow_mut()
                .get_or_insert_with(|| {
                    cx.new(|cx| {
                        let messages: [(MessageFrom, &str, &str); 2] = [
                            (MessageFrom::User, "You", "Fix the build"),
                            (MessageFrom::Assistant, "Codex", "Done: the build passes."),
                        ];
                        let mut scroller = MessageScroller::new(
                            2,
                            move |ix, window, _| {
                                let (from, author, text) = messages[ix];
                                // As the agent zone does: the text only for
                                // an active tree.
                                let spoken = window.is_a11y_active().then(|| {
                                    counted.set(counted.get() + 1);
                                    SharedString::from(text)
                                });
                                Message::text(("message", ix), from, text).author(author).spoken(spoken).into_any_element()
                            },
                            cx,
                        );
                        scroller.set_name("Conversation");
                        scroller
                    })
                })
                .clone();
            div().w(px(400.)).h(px(300.)).child(scroller).into_any_element()
        });
        assert_eq!(built.get(), 0, "no text built for an inactive tree");

        activate(cx);
        let tree = A11yTree::read(cx);
        assert!(built.get() > 0);
        let log = tree.find(Role::Log, "Conversation");
        let messages: Vec<String> = tree
            .descendants_of(log)
            .iter()
            .filter(|node| node.is(Role::Article))
            .map(|node| {
                let text: Vec<String> =
                    tree.children_of(node).iter().filter_map(|child| child.value.clone()).collect();
                format!("{}: {}", node.name(), text.join(""))
            })
            .collect();
        assert_eq!(messages, ["You: Fix the build", "Codex: Done: the build passes."]);
    }
}

mod tabs {
    use super::*;
    use brindle_ui::{TabList, TabTrigger};

    /// The second of three triggers active reads position 2 of 3,
    /// selected, the others not; the list is named and horizontal; a
    /// closable trigger's close button is named for it; with a menu
    /// handler a trigger offers its context menu.
    #[test]
    fn the_active_trigger_is_selected_at_its_place() {
        let (_, cx) = open(|handles, _, _| {
            TabList::new("tabs")
                .name("Tabs")
                .focus(&handles.a)
                .active(1)
                .children(["bash", "build", "logs"].map(|label| TabTrigger::new(label, label).closable(true)))
                .on_activate(|_, _, _| {})
                .on_close(|_, _, _| {})
                .on_context_menu(|_, _, _| {})
                .into_any_element()
        });
        let tree = A11yTree::read(cx);
        let list = tree.find(Role::TabList, "Tabs");
        assert_eq!(list.orientation.as_deref(), Some("Horizontal"));
        let build = tree.find(Role::Tab, "build");
        assert_eq!((build.selected, build.set()), (Some(true), Some((2, 3))));
        let bash = tree.find(Role::Tab, "bash");
        assert_eq!((bash.selected, bash.set()), (Some(false), Some((1, 3))));
        assert!(build.offers("ShowContextMenu") && build.offers("Click"));
        assert_eq!(tree.parent_of(build).map(|node| node.key.clone()), Some(list.key.clone()));
        // The active trigger's close button shows, named for its tab.
        tree.find(Role::Button, "Close build");
    }

    /// G32: a trigger's description is its node's, read after its name, and
    /// a trigger with none has none.
    #[test]
    fn a_triggers_description_is_its_nodes() {
        let (_, cx) = open(|handles, _, _| {
            TabList::new("tabs")
                .name("Questions")
                .focus(&handles.a)
                .active(0)
                .children([
                    TabTrigger::new("name", "Name").description("answered"),
                    TabTrigger::new("editor", "Editor").description("needs an answer"),
                    TabTrigger::new("review", "Review"),
                ])
                .on_activate(|_, _, _| {})
                .into_any_element()
        });
        let tree = A11yTree::read(cx);
        assert_eq!(tree.find(Role::Tab, "Name").description.as_deref(), Some("answered"));
        assert_eq!(tree.find(Role::Tab, "Editor").description.as_deref(), Some("needs an answer"));
        assert_eq!(tree.find(Role::Tab, "Review").description, None);
    }

    /// Focus on the list reports the active trigger as its active
    /// descendant, where the list's focus rests.
    #[test]
    fn focus_on_the_list_rests_on_the_active_trigger() {
        let (host, cx) = open(|handles, _, _| {
            TabList::new("tabs")
                .name("Tabs")
                .focus(&handles.a)
                .active(2)
                .children(["bash", "build", "logs"].map(|label| TabTrigger::new(label, label)))
                .into_any_element()
        });
        cx.update(|window, cx| {
            let handle = host.read(cx).handles.a.clone();
            window.focus(&handle, cx);
        });
        let tree = A11yTree::read(cx);
        assert_eq!(tree.focused().map(|node| node.name().to_string()), Some("Tabs".into()));
        assert_eq!(tree.active_descendant().map(|node| node.name().to_string()), Some("logs".into()));
    }
}

mod items {
    use super::*;
    use brindle_ui::{Item, ItemButton, ItemGroup, ItemOption, ItemSize};

    /// G32: a list group is a list of list items, each holding one button
    /// named by the owner (`Name: Ada`), at its place of the count, and a
    /// focused row is the focused node.
    #[test]
    fn a_list_of_button_items_reads_as_a_list_of_buttons() {
        let (host, cx) = open(|handles, _, _| {
            let rows = [("Name", "Ada", &handles.a), ("Shell", "No answer", &handles.b)];
            ItemGroup::new("rows")
                .size(ItemSize::Sm)
                .list()
                .children(rows.map(|(title, answer, handle)| {
                    Item::new()
                        .title(title)
                        .description(answer)
                        .button(ItemButton::new(title, format!("{title}: {answer}"), handle, |_, _, _| {}))
                }))
                .into_any_element()
        });
        let tree = A11yTree::read(cx);
        let list = tree.all().into_iter().find(|node| node.is(Role::List)).expect("a list");
        let rows = tree.children_of(list);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.is(Role::ListItem)), "{}", tree.outline());
        assert_eq!(rows[1].set(), Some((2, 2)));
        let shell = tree.find(Role::Button, "Shell: No answer");
        assert_eq!(tree.parent_of(shell).map(|node| node.key.clone()), Some(rows[1].key.clone()));
        assert!(shell.offers("Click"), "an item button offers a click");
        cx.update(|window, cx| {
            let handle = host.read(cx).handles.a.clone();
            window.focus(&handle, cx);
        });
        let tree = A11yTree::read(cx);
        assert_eq!(tree.focused().map(|node| node.name().to_string()), Some("Name: Ada".into()));
    }

    /// G34 still reads as it did beside G32's arms: a listbox of options.
    #[test]
    fn a_listbox_of_option_items_still_reads_as_one() {
        let (_host, cx) = open(|_, _, _| {
            ItemGroup::new("remotes")
                .listbox("Remotes")
                .children([Item::new().title("A8").option(ItemOption::new("o", true, 0, 1))])
                .into_any_element()
        });
        let tree = A11yTree::read(cx);
        tree.find(Role::ListBox, "Remotes");
        assert_eq!(tree.find(Role::ListBoxOption, "A8").selected, Some(true));
    }
}
