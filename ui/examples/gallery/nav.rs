//! The gallery's navigation: a Sidebar of the pages in collapsible groups,
//! the page in the inset under a header with the trigger and a breadcrumb.

use brindle_ui::{SidebarPresentation, presentation, window_width};
use gpui::{KeyBinding, actions, point};

use crate::*;

actions!(gallery, [ToggleSidebar]);

/// Opens a page, as a press on a sidebar item asks and as the checks do.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = gallery, no_json)]
pub(crate) struct OpenPage(pub(crate) Page);

/// The gallery's own keys: Toggle Sidebar, as the app binds it.
pub(crate) fn bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("ctrl-shift-b", ToggleSidebar, None)]
}

/// The names of the focus handles the navigation owns.
pub(crate) fn handle_names() -> Vec<String> {
    let mut names = vec!["nav-trigger".to_string()];
    names.extend(Group::ALL.iter().map(|group| group_handle(*group)));
    names.extend(Page::ALL.iter().map(|page| page_handle(*page)));
    names
}

pub(crate) fn group_handle(group: Group) -> String {
    format!("nav-group-{}", group.title().to_lowercase().replace(' ', "-"))
}

pub(crate) fn page_handle(page: Page) -> String {
    format!("nav-{}", page.slug())
}

/// The name a page's breadcrumb is recorded under: the page's slug in it, so
/// a check finds the breadcrumb of the page it opened and no other.
pub(crate) fn crumb_name(page: Page) -> String {
    format!("nav-crumb:{}", page.slug())
}

/// The names of the navigation's Tab stops that `presentation` draws, in
/// reading order: each group's label (drawn expanded only) and its items
/// while the group is open, then the dark toggle in the footer and the
/// inset's trigger. A closed sheet draws no sidebar, so the trigger is the
/// only one; an open sheet is modal, so the trigger behind it is no stop.
pub(crate) fn nav_stop_names(presentation: SidebarPresentation, closed_groups: &HashSet<Group>) -> Vec<String> {
    if !presentation.menu_reachable() {
        return vec!["nav-trigger".to_string()];
    }
    let labels = !presentation.icon_collapsed();
    let mut stops = Vec::new();
    for (group, pages) in catalogue() {
        if labels {
            stops.push(group_handle(group));
        }
        if !closed_groups.contains(&group) {
            stops.extend(pages.into_iter().map(page_handle));
        }
    }
    stops.push("theme".to_string());
    if !presentation.traps_focus() {
        stops.push("nav-trigger".to_string());
    }
    stops
}

impl Gallery {
    /// Shows `page`, from its top. What the last page recorded is cleared,
    /// so a control the new page doesn't draw has no bounds to find.
    pub(crate) fn open_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.records.borrow_mut().clear();
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    /// Toggle Sidebar: the sheet in a narrow window, else the expanded state.
    pub(crate) fn toggle_nav(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.nav = self.nav.toggled(window_width(window.viewport_size().width));
        cx.notify();
    }

    /// What the sidebar draws now: expanded, collapsed to icons, or in a
    /// narrow window the sheet, open or closed.
    pub(crate) fn nav_presentation(&self) -> SidebarPresentation {
        presentation(self.nav, SidebarCollapsible::Icon, window_width(self.viewport_width))
    }

    /// The Tab stops of the navigation that are drawn, in reading order.
    pub(crate) fn nav_stops(&self) -> Vec<FocusHandle> {
        nav_stop_names(self.nav_presentation(), &self.closed_groups).iter().map(|name| self.handle(name)).collect()
    }

    /// One group: a collapsible label over its pages' buttons.
    fn nav_group(&self, ix: usize, group: Group, pages: Vec<Page>, cx: &mut Context<Self>) -> Collapsible {
        let open = !self.closed_groups.contains(&group);
        let this = cx.entity();
        let menu = SidebarMenu::new(("nav-menu", ix)).items(pages.into_iter().map(|page| {
            let button = SidebarMenuButton::new(SharedString::from(format!("{}-button", page.slug())), page.title())
                .icon(group.icon())
                .active(page == self.page)
                .tooltip(page.title())
                .focus(&self.handle(&page_handle(page)))
                .hit_name(format!("nav-item-{}", page.slug()))
                .on_click(move |_, window, cx| window.dispatch_action(Box::new(OpenPage(page)), cx));
            SidebarMenuItem::new(page.slug()).button(button)
        }));
        Collapsible::new(("nav-group", ix), open)
            .on_open_change(move |open: &bool, _: &mut Window, cx: &mut App| {
                let open = *open;
                this.update(cx, |this, cx| {
                    if open {
                        this.closed_groups.remove(&group);
                    } else {
                        this.closed_groups.insert(group);
                    }
                    cx.notify();
                });
            })
            .child(
                SidebarGroup::new()
                    .child(
                        SidebarGroupLabel::new(group.title())
                            .collapsible_trigger()
                            .focus(&self.handle(&group_handle(group))),
                    )
                    .child(CollapsibleContent::new().child(SidebarGroupContent::new().child(menu))),
            )
    }

    /// The dark toggle, in the sidebar's footer: a switch with its label,
    /// whose press runs the switch; collapsed to icons, the switch alone.
    fn dark_toggle(&self, collapsed: bool, cx: &mut Context<Self>) -> Div {
        let switch = recorded(
            Switch::new("theme", "Dark", self.dark)
                .focus(&self.handle("theme"))
                .on_click(cx.listener(|this, dark: &bool, _, cx| this.set_dark(*dark, cx))),
            "theme",
            &self.records,
        );
        if collapsed {
            return div().flex().justify_center().child(switch);
        }
        div().flex().items_center().gap_2().px_2().child(switch).child(Label::new("theme-label", "Dark").on_click(cx.listener(
            |this, _, window, cx| {
                window.focus(&this.handle("theme"), cx);
                this.set_dark(!this.dark, cx);
            },
        )))
    }

    /// The sidebar's title: the gallery's icon, and its name while the
    /// sidebar is wide enough to show it.
    fn nav_title(&self, collapsed: bool) -> Div {
        let title = div().flex().items_center().gap_2().h(px(32.)).px_2().child(Icon::AppWindow.size(gpui::rems(1.)));
        if collapsed {
            title
        } else {
            title.font_weight(gpui::FontWeight::SEMIBOLD).child("brindle-ui gallery")
        }
    }

    /// Where the reference documents the page's component, or that it has no
    /// counterpart there.
    fn reference_line(&self, cx: &mut Context<Self>) -> Div {
        let text = self.page.docs_url().unwrap_or_else(|| "No counterpart in the reference (see ui/README.md)".to_string());
        div().text_size(px(12.)).text_color(cx.ui_theme().muted_foreground).child(text)
    }

    /// The whole window: the sidebar of pages beside the page.
    pub(crate) fn nav_layout(&self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let this = cx.entity();
        let groups = catalogue()
            .into_iter()
            .enumerate()
            .map(|(ix, (group, pages))| self.nav_group(ix, group, pages, cx))
            .collect::<Vec<_>>();
        let group = self.page.group();
        let first = catalogue().into_iter().find(|(g, _)| *g == group).and_then(|(_, pages)| pages.first().copied());
        let crumb = {
            let this = this.clone();
            Breadcrumb::new(
                "gallery-crumb",
                [
                    BreadcrumbItem::link(self.page.crumb()[0], move |_, cx| {
                        if let Some(first) = first {
                            this.update(cx, |this, cx| this.open_page(first, cx));
                        }
                    }),
                    BreadcrumbItem::page(self.page.crumb()[1]),
                ],
            )
        };
        let changed = this;
        let collapsed = self.nav_presentation().icon_collapsed();
        SidebarProvider::new("gallery-nav", self.nav)
            .on_change(move |state, _, cx| {
                let state = *state;
                changed.update(cx, |this, cx| {
                    this.nav = state;
                    cx.notify();
                });
            })
            .child(
                Sidebar::new()
                    .collapsible(SidebarCollapsible::Icon)
                    .child(SidebarHeader::new().child(self.nav_title(collapsed)))
                    .child(SidebarContent::new().children(groups))
                    .child(SidebarFooter::new().child(self.dark_toggle(collapsed, cx)))
                    .child(SidebarRail::new()),
            )
            .child(
                SidebarInset::new()
                    .name(self.page.title())
                    .child(
                        SidebarInsetHeader::new()
                            .trigger_focus(&self.handle("nav-trigger"))
                            .child(recorded(crumb, &crumb_name(self.page), &self.records)),
                    )
                    .child(
                        SidebarInsetContent::new().child(
                            div()
                                .id("gallery-content")
                                .flex()
                                .flex_col()
                                .gap_6()
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .child(recorded(self.page_body(window.viewport_size().height, cx), "page-body", &self.records))
                                .child(self.reference_line(cx))
                                .child(self.status(cx)),
                        ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use brindle_ui::{Tokens, UiTheme};
    use gpui::{Entity, TestAppContext, VisualTestContext, px};

    use super::*;

    fn open(app: &mut TestAppContext) -> (Entity<Gallery>, &mut VisualTestContext) {
        app.update(|cx| {
            brindle_ui::init(cx);
            cx.bind_keys(brindle_ui::default_bindings());
            cx.bind_keys(bindings());
            UiTheme::set(Tokens::neutral_light(), cx);
        });
        let (gallery, cx) = app.add_window_view(|window, cx| Gallery::new(Page::Alert, window, cx));
        cx.run_until_parked();
        (gallery, cx)
    }

    fn focus(gallery: &Entity<Gallery>, cx: &mut VisualTestContext, name: &str) {
        let handle = gallery.read_with(cx, |gallery, _| gallery.handle(name));
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.run_until_parked();
    }

    fn stops(open: bool, open_mobile: bool, width: brindle_ui::WindowWidth, closed: &[Group]) -> Vec<String> {
        let state = brindle_ui::SidebarState { open, open_mobile };
        let closed: HashSet<Group> = closed.iter().copied().collect();
        nav_stop_names(presentation(state, SidebarCollapsible::Icon, width), &closed)
    }

    /// Below 768px with the sheet closed no sidebar is drawn, so Tab finds
    /// the trigger alone; open, the sheet is modal and leaves the trigger out.
    #[test]
    fn a_narrow_window_has_the_trigger_alone_until_its_sheet_opens() {
        use brindle_ui::WindowWidth::Narrow;
        assert_eq!(stops(true, false, Narrow, &[]), ["nav-trigger"]);
        let open = stops(true, true, Narrow, &[]);
        assert_eq!(open.first().map(String::as_str), Some("nav-group-components"));
        assert_eq!(open.last().map(String::as_str), Some("theme"));
        assert!(!open.contains(&"nav-trigger".to_string()), "the trigger behind the sheet is a stop");
    }

    /// Wide, the labels are stops while expanded and not collapsed to icons;
    /// a closed group's items are stops in neither.
    #[test]
    fn the_wide_sidebar_has_label_stops_only_while_expanded() {
        use brindle_ui::WindowWidth::Wide;
        let expanded = stops(true, false, Wide, &[Group::AiElements]);
        assert!(expanded.contains(&"nav-group-ai-elements".to_string()));
        assert!(!expanded.contains(&page_handle(Page::Plan)), "a closed group's item is a stop");
        assert_eq!(expanded.last().map(String::as_str), Some("nav-trigger"));
        let icons = stops(false, false, Wide, &[]);
        assert!(!icons.contains(&"nav-group-components".to_string()), "a label is a stop collapsed to icons");
        assert!(icons.contains(&page_handle(Page::Alert)));
    }

    #[test]
    fn the_crumb_is_the_group_then_the_page() {
        assert_eq!(Page::Kbd.crumb(), ["Components", "Kbd"]);
        assert_eq!(Page::Plan.crumb(), ["AI Elements", "Plan"]);
        assert_eq!(Page::ThemeScope.crumb(), ["Brindle", "Theme Scope"]);
    }

    /// Choosing an item, as a press on it does, shows its page under a
    /// breadcrumb of its group and title; the sidebar stays beside it.
    #[test]
    fn choosing_an_item_shows_its_page_and_breadcrumb() {
        let mut app = TestAppContext::single();
        let (gallery, cx) = open(&mut app);
        assert_eq!(gallery.read_with(cx, |gallery, _| gallery.page), Page::Alert);
        cx.dispatch_action(OpenPage(Page::Kbd));
        cx.run_until_parked();
        assert_eq!(gallery.read_with(cx, |gallery, _| gallery.page), Page::Kbd);
        assert!(cx.debug_bounds("breadcrumb").is_some(), "the breadcrumb isn't drawn");
        assert_eq!(cx.debug_bounds("ui-sidebar").expect("the sidebar is drawn").size.width, px(256.));
        assert!(cx.debug_bounds("ui-sidebar-inset").is_some(), "the inset isn't drawn");
    }

    /// Enter on a focused item takes the whole path: the button's click
    /// dispatches the action the root handles.
    #[test]
    fn enter_on_a_focused_item_opens_its_page() {
        let mut app = TestAppContext::single();
        let (gallery, cx) = open(&mut app);
        focus(&gallery, cx, &page_handle(Page::Tooltip));
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(gallery.read_with(cx, |gallery, _| gallery.page), Page::Tooltip);
    }

    /// A group's label collapses it: its items are no longer drawn or Tab
    /// stops, and the other groups stay open.
    #[test]
    fn a_group_collapses_by_its_label() {
        let mut app = TestAppContext::single();
        let (gallery, cx) = open(&mut app);
        let stops = |gallery: &Entity<Gallery>, cx: &mut VisualTestContext| {
            gallery.read_with(cx, |gallery, _| {
                let stops = gallery.nav_stops();
                let has = |page: Page| stops.contains(&gallery.handle(&page_handle(page)));
                (has(Page::Alert), has(Page::Plan))
            })
        };
        assert_eq!(stops(&gallery, cx), (true, true));
        focus(&gallery, cx, &group_handle(Group::Components));
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(stops(&gallery, cx), (false, true), "the Components group didn't close alone");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(stops(&gallery, cx), (true, true), "the label didn't open the group again");
    }

    /// The Sidebar page's interactive sidebar draws its search input, and a
    /// menu with a badge, an action and a skeleton.
    #[test]
    fn the_sidebar_page_draws_the_input_and_the_menu_parts() {
        let mut app = TestAppContext::single();
        let (_, cx) = open(&mut app);
        cx.dispatch_action(OpenPage(Page::Sidebar));
        cx.run_until_parked();
        for part in ["ui-sidebar-input", "ui-sidebar-menu-badge", "ui-sidebar-menu-action", "ui-sidebar-menu-skeleton"] {
            assert!(cx.debug_bounds(part).is_some(), "{part} isn't drawn on the Sidebar page");
        }
    }

    /// Ctrl-shift-b collapses the sidebar to icons and back.
    #[test]
    fn ctrl_shift_b_collapses_to_icons_and_back() {
        let mut app = TestAppContext::single();
        let (_, cx) = open(&mut app);
        cx.simulate_keystrokes("ctrl-shift-b");
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("ui-sidebar").expect("drawn").size.width, px(48.));
        cx.simulate_keystrokes("ctrl-shift-b");
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("ui-sidebar").expect("drawn").size.width, px(256.));
    }
}
