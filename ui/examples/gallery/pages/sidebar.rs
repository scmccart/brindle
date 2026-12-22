//! The Sidebar page.

use crate::*;
use crate::check::*;

/// The small sidebars beside the interactive one: each variant on each
/// side, then the collapsible modes collapsed. The name is the frame's label
/// and its provider's id.
const SAMPLES: [(&str, SidebarSide, SidebarVariant, SidebarCollapsible, bool); 9] = [
    ("Sidebar, left", SidebarSide::Left, SidebarVariant::Sidebar, SidebarCollapsible::Offcanvas, true),
    ("Sidebar, right", SidebarSide::Right, SidebarVariant::Sidebar, SidebarCollapsible::Offcanvas, true),
    ("Floating, left", SidebarSide::Left, SidebarVariant::Floating, SidebarCollapsible::Offcanvas, true),
    ("Floating, right", SidebarSide::Right, SidebarVariant::Floating, SidebarCollapsible::Offcanvas, true),
    ("Inset, left", SidebarSide::Left, SidebarVariant::Inset, SidebarCollapsible::Offcanvas, true),
    ("Inset, right", SidebarSide::Right, SidebarVariant::Inset, SidebarCollapsible::Offcanvas, true),
    ("Icon, collapsed", SidebarSide::Left, SidebarVariant::Sidebar, SidebarCollapsible::Icon, false),
    ("Offcanvas, collapsed", SidebarSide::Left, SidebarVariant::Sidebar, SidebarCollapsible::Offcanvas, false),
    ("None, collapsed", SidebarSide::Left, SidebarVariant::Sidebar, SidebarCollapsible::None, false),
];

/// The name a sample's header is recorded under.
fn sample_header(name: &str) -> String {
    format!("sidebar-sample:{name}")
}

/// A small sidebar for the sidebar section: a header, one labelled group of
/// two items (the first active) and a footer, in the variant, on the side
/// and collapsible mode given, as open as `open` says. Its header is
/// recorded, for the check that the frames draw.
pub(crate) fn sidebar_sample(
    name: &'static str,
    side: SidebarSide,
    variant: SidebarVariant,
    collapsible: SidebarCollapsible,
    open: bool,
    records: &Records,
) -> SidebarProvider {
    SidebarProvider::new(name, SidebarState { open, open_mobile: false })
        .child(
            Sidebar::new()
                .side(side)
                .variant(variant)
                .collapsible(collapsible)
                .child(SidebarHeader::new().child(recorded(
                    div().px_2().font_weight(gpui::FontWeight::MEDIUM).child("Acme"),
                    &sample_header(name),
                    records,
                )))
                .child(
                    SidebarContent::new().child(
                        SidebarGroup::new().child(SidebarGroupLabel::new("Workspace")).child(
                            SidebarGroupContent::new().child(
                                SidebarMenu::new(name)
                                    .item(SidebarMenuItem::new("one").button(
                                        SidebarMenuButton::new("one-button", "Sessions").icon(Icon::Terminal).active(true),
                                    ))
                                    .item(SidebarMenuItem::new("two").button(
                                        SidebarMenuButton::new("two-button", "Tabs").icon(Icon::FileText),
                                    )),
                            ),
                        ),
                    ),
                )
                .child(SidebarFooter::new().child(div().px_2().text_size(px(12.)).child("Footer")))
                .child(SidebarRail::new()),
        )
        .child(SidebarInset::new().child(SidebarInsetContent::new().child(div().child("Page"))))
}

impl Gallery {
    /// Puts the sidebar demos back as they started (the checks' reset).
    pub fn reset_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar = SidebarState::default();
        self.sidebar_group_open = false;
        self.sidebar_sub_open = false;
        self.collapsible_open = false;
        cx.notify();
    }

    /// The Sidebar (`ui-sidebar`): an interactive one (toggled by its
    /// trigger and rail, collapsing to icons, with a labelled group and its
    /// action, items with an action, a badge and a sub-menu, a collapsible
    /// group, a collapsible sub-menu and skeletons, and the inset's header
    /// and content), the variants and modes beside it, and a Collapsible on
    /// its own after it.
    pub(crate) fn sidebar_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let gallery = cx.weak_entity();
        let frame = |height: f32| {
            div().relative().w(px(520.)).h(px(height)).flex_none().border_1().border_color(t.border).rounded_md().overflow_hidden()
        };
        let set = |gallery: &gpui::WeakEntity<Gallery>, f: fn(&mut Gallery, bool)| {
            let gallery = gallery.clone();
            move |open: &bool, _: &mut Window, cx: &mut App| {
                let open = *open;
                gallery
                    .update(cx, |gallery, cx| {
                        f(gallery, open);
                        cx.notify();
                    })
                    .ok();
            }
        };
        let on_change = {
            let gallery = gallery.clone();
            move |next: &SidebarState, _: &mut Window, cx: &mut App| {
                let next = *next;
                gallery
                    .update(cx, |gallery, cx| {
                        gallery.sidebar = next;
                        cx.notify();
                    })
                    .ok();
            }
        };
        let sub = Collapsible::new("sidebar-sub", self.sidebar_sub_open)
            .on_open_change(set(&gallery, |gallery, open| gallery.sidebar_sub_open = open))
            .child(
                SidebarMenuButton::new("settings", "Settings")
                    .icon(Icon::AppWindow)
                    .collapsible_trigger()
                    .tooltip("Settings")
                    .focus(&self.handle("sidebar-item-sub")),
            )
            .child(
                CollapsibleContent::new().child(
                    SidebarMenuSub::new("settings-sub")
                        .item(
                            SidebarMenuSubItem::new("general").child(
                                SidebarMenuSubButton::new("general-button", "General")
                                    .active(true)
                                    .focus(&self.handle("sidebar-sub-a"))
                                    .on_click(self.count("sidebar-sub-a")),
                            ),
                        )
                        .item(
                            SidebarMenuSubItem::new("appearance").child(
                                SidebarMenuSubButton::new("appearance-button", "Appearance")
                                    .size(brindle_ui::SidebarMenuSubButtonSize::Sm)
                                    .focus(&self.handle("sidebar-sub-b"))
                                    .on_click(self.count("sidebar-sub-b")),
                            ),
                        ),
                ),
            );
        let workspace = SidebarGroup::new()
            .child(SidebarGroupLabel::new("Workspace"))
            .child(SidebarGroupAction::new("workspace-add", Icon::Plus, "Add workspace").focus(&self.handle("sidebar-group-action")))
            .child(
                SidebarGroupContent::new().child(
                    SidebarMenu::new("workspace-menu")
                        .item(
                            SidebarMenuItem::new("sessions")
                                .focus_within(&self.handle("sidebar-item-a"))
                                .button(
                                    SidebarMenuButton::new("sessions-button", "Sessions")
                                        .icon(Icon::Terminal)
                                        .active(true)
                                        .tooltip("Sessions")
                                        .hit_name("sidebar-demo-sessions")
                                        .focus(&self.handle("sidebar-item-a"))
                                        .on_click(self.count("sidebar-item-a")),
                                )
                                .action(
                                    SidebarMenuAction::new("sessions-close", Icon::X, "Close sessions")
                                        .show_on_hover(true)
                                        .focus(&self.handle("sidebar-item-a-action"))
                                        .on_click(self.count("sidebar-item-a-action")),
                                ),
                        )
                        .item(
                            SidebarMenuItem::new("tabs")
                                .button(
                                    SidebarMenuButton::new("tabs-button", "Tabs")
                                        .icon(Icon::FileText)
                                        .tooltip("Tabs")
                                        .focus(&self.handle("sidebar-item-b"))
                                        .on_click(self.count("sidebar-item-b")),
                                )
                                .badge(SidebarMenuBadge::new("3")),
                        )
                        .item(SidebarMenuItem::new("settings-item").child(sub))
                        .item(SidebarMenuItem::new("loading").child(SidebarMenuSkeleton::new("loading-skeleton").show_icon(true))),
                ),
            );
        let projects = Collapsible::new("sidebar-projects", self.sidebar_group_open)
            .on_open_change(set(&gallery, |gallery, open| gallery.sidebar_group_open = open))
            .child(
                SidebarGroup::new()
                    .child(SidebarGroupLabel::new("Projects").collapsible_trigger().focus(&self.handle("sidebar-group-label")))
                    .child(
                        CollapsibleContent::new().child(
                            SidebarGroupContent::new().child(
                                SidebarMenu::new("projects-menu")
                                    .item(
                                        SidebarMenuItem::new("brindle").button(
                                            SidebarMenuButton::new("brindle-button", "Brindle")
                                                .variant(SidebarMenuButtonVariant::Outline)
                                                .size(SidebarMenuButtonSize::Sm)
                                                .focus(&self.handle("sidebar-project"))
                                                .on_click(self.count("sidebar-project")),
                                        ),
                                    )
                                    .item(
                                        SidebarMenuItem::new("docs").button(
                                            SidebarMenuButton::new("docs-button", "Docs").size(SidebarMenuButtonSize::Lg).disabled(true),
                                        ),
                                    ),
                            ),
                        ),
                    ),
            );
        let interactive = div().debug_selector(|| "sidebar-demo".into()).size_full().child(
            SidebarProvider::new("sidebar-demo", self.sidebar)
                .on_change(on_change)
                .child(
                    Sidebar::new()
                        .collapsible(SidebarCollapsible::Icon)
                        .child(SidebarHeader::new().child(SidebarInput::new(&self.search)))
                        .child(SidebarContent::new().child(workspace).child(projects))
                        .child(SidebarSeparator::new())
                        .child(SidebarFooter::new().child(div().px_2().text_size(px(12.)).child("Footer")))
                        .child(SidebarRail::new()),
                )
                .child(
                    SidebarInset::new()
                        .child(
                            SidebarInsetHeader::new()
                                .trigger_focus(&self.handle("sidebar-trigger"))
                                .child(Breadcrumb::new("sidebar-crumb", [BreadcrumbItem::page("Sessions")])),
                        )
                        .child(SidebarInsetContent::new().child(Skeleton::new().h(px(48.)).w_full()).child(
                            Skeleton::new().h(px(48.)).w(px(240.)),
                        )),
                ),
        );
        let mut samples = div().flex().flex_wrap().gap_3();
        for (name, side, variant, collapsible, open) in SAMPLES {
            samples = samples.child(
                div().flex().flex_col().gap_1().child(label(name, cx)).child(recorded(
                    frame(180.).child(sidebar_sample(name, side, variant, collapsible, open, &self.records)),
                    &format!("sidebar-frame:{name}"),
                    &self.records,
                )),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Sidebar", cx))
            .child(recorded(frame(300.).child(interactive), "sidebar-frame", &self.records))
            .child(samples)
    }
}

/// Every variant on each side draws its sidebar in its frame, on the side
/// asked for: the header is inside the frame, in its left half for a left
/// sidebar and its right half for a right one.
pub(crate) async fn sidebar_variants_and_sides_draw(c: &mut Checker) -> Check {
    for (name, side, _, _, open) in SAMPLES {
        if !open {
            continue;
        }
        let frame = c.reveal(&format!("sidebar-frame:{name}")).await?;
        let header = c.recorded(&sample_header(name))?;
        ensure!(
            header.size.width > px(0.) && header.size.height > px(0.),
            "the {name} sidebar drew no header ({header:?})"
        );
        ensure!(
            header.left() >= frame.left() && header.right() <= frame.right() && header.top() >= frame.top(),
            "the {name} sidebar's header {header:?} is outside its frame {frame:?}"
        );
        let on_left = header.center().x < frame.center().x;
        ensure!(on_left == (side == SidebarSide::Left), "the {name} sidebar is on the wrong side of its frame ({header:?} in {frame:?})");
    }
    Ok(())
}

/// The trigger asks the owner for the toggled state on space and on
/// enter, and the owner's state is what the sidebar draws.
pub(crate) async fn sidebar_trigger_toggles(c: &mut Checker) -> Check {
    ensure!(c.with(|gallery, _, _| gallery.sidebar.open)?, "the sidebar doesn't start open");
    c.reveal("sidebar-frame").await?;
    c.focus("sidebar-trigger").await?;
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(!c.with(|gallery, _, _| gallery.sidebar.open)?, "space on the trigger didn't ask to collapse the sidebar");
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.with(|gallery, _, _| gallery.sidebar.open)?, "enter on the trigger didn't ask to open it again");
    Ok(())
}

/// Tab walks the menu's buttons and the action beside the first, and
/// activates none; the arrow keys do nothing on a button.
pub(crate) async fn sidebar_tab_walks_the_menu(c: &mut Checker) -> Check {
    c.reveal("sidebar-frame").await?;
    c.focus("sidebar-item-a").await?;
    for next in ["sidebar-item-a-action", "sidebar-item-b", "sidebar-item-sub"] {
        c.key("tab").await?;
        ensure!(c.focused_name(next)?, "Tab didn't reach {next}");
    }
    c.key("down").await?;
    ensure!(c.focused_name("sidebar-item-sub")?, "down moved focus off a menu button");
    for name in ["sidebar-item-a", "sidebar-item-a-action", "sidebar-item-b"] {
        ensure!(c.clicks(name)? == 0, "tabbing activated {name}");
    }
    c.key("shift-tab").await?;
    ensure!(c.focused_name("sidebar-item-b")?, "shift-Tab didn't go back to the second item");
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.clicks("sidebar-item-b")? == 1, "enter on a menu button didn't activate it once");
    Ok(())
}

/// Enter and space on the group's label and on the settings menu
/// button ask their collapsibles to open and close, and the stops
/// follow what the owner shows.
pub(crate) async fn sidebar_collapsibles_open_by_keyboard(c: &mut Checker) -> Check {
    c.reveal("sidebar-frame").await?;
    c.focus("sidebar-group-label").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.with(|gallery, _, _| gallery.sidebar_group_open)?, "enter on the group label didn't open its group");
    c.key("tab").await?;
    ensure!(c.focused_name("sidebar-project")?, "Tab didn't reach the opened group's first item");
    c.focus("sidebar-group-label").await?;
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(!c.with(|gallery, _, _| gallery.sidebar_group_open)?, "space on the group label didn't close its group");
    c.focus("sidebar-item-sub").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.with(|gallery, _, _| gallery.sidebar_sub_open)?, "enter on the menu button didn't open its sub-menu");
    c.key("tab").await?;
    ensure!(c.focused_name("sidebar-sub-a")?, "Tab didn't reach the opened sub-menu's first link");
    c.focus("sidebar-item-sub").await?;
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(!c.with(|gallery, _, _| gallery.sidebar_sub_open)?, "space on the menu button didn't close its sub-menu");
    Ok(())
}

/// Resting on the expanded sidebar's rail shows the `Toggle Sidebar`
/// tooltip (drawn, so read from the window's pixels), and a press under
/// it hides it and still asks to collapse the sidebar.
pub(crate) async fn sidebar_rail_tooltip(c: &mut Checker) -> Check {
    c.with(|gallery, _, cx| {
        gallery.sidebar.open = true;
        cx.notify();
    })?;
    c.tick().await;
    let frame = c.reveal("sidebar-frame").await?;
    // The frame's border, then the sidebar's 16rem: the rail is centred on that edge.
    let at = point(frame.left() + px(1. + 256.), frame.center().y);
    let tooltip = tooltip_colour(c)?;
    let sample = tooltip_point(at);
    let before = c.pixel(sample).await?;
    ensure!(!near(before, tooltip), "the tooltip's colour shows at {sample:?} before any hover");
    rest(c, at).await?;
    let shown = c.pixel(sample).await?;
    ensure!(near(shown, tooltip), "resting on the rail showed {shown:?} at {sample:?}, not the tooltip {tooltip:?}");
    c.press(at).await?;
    let collapsed = c.with(|gallery, _, _| !gallery.sidebar.open)?;
    let after = c.pixel(sample).await?;
    c.with(|gallery, _, cx| {
        gallery.sidebar.open = true;
        cx.notify();
    })?;
    ensure!(collapsed, "the press under the tooltip didn't ask to collapse the sidebar");
    ensure!(!near(after, tooltip), "the tooltip stayed up after a press ({after:?})");
    Ok(())
}

/// Collapsed to icons, resting on a menu button shows its tooltip
/// (drawn, so read from the window's pixels).
pub(crate) async fn sidebar_icon_tooltip(c: &mut Checker) -> Check {
    c.reveal("sidebar-frame").await?;
    c.with(|gallery, _, cx| {
        gallery.sidebar.open = false;
        cx.notify();
    })?;
    c.tick().await;
    c.reveal("sidebar-frame").await?;
    // The middle of the Sessions button, wherever the header above it
    // leaves it (the label and the action are hidden collapsed).
    let at = center(c.hit_target("sidebar-demo-sessions")?);
    let tooltip = tooltip_colour(c)?;
    let sample = tooltip_point(at);
    let before = c.pixel(sample).await?;
    ensure!(!near(before, tooltip), "the tooltip's colour shows at {sample:?} before any hover");
    rest(c, at).await?;
    let shown = c.pixel(sample).await?;
    ensure!(near(shown, tooltip), "resting on the icon button showed {shown:?}, not the tooltip {tooltip:?}");
    Ok(())
}
