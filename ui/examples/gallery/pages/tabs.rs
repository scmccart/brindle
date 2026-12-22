//! The Tabs page.

use crate::*;
use crate::check::*;

/// A tab in one of the gallery's tab lists.
#[derive(Clone, Debug)]
pub struct DemoTab {
    /// Its trigger's element id, kept when it moves.
    pub id: usize,
    pub label: SharedString,
    disabled: bool,
    /// The surface and text colours it is drawn in, active or not, as a
    /// terminal's background and foreground.
    colors: Option<(u32, u32)>,
    /// A leading icon, as a remote tab's marker.
    icon: bool,
    /// A status dot in this colour, and a bell dot.
    status: Option<u32>,
    bell: bool,
    /// A progress bar along its bottom edge: the share filled and its colour.
    bar: Option<(f32, u32)>,
    /// A warning-icon badge after its label: the user it names in its
    /// tooltip, and its colour.
    badge: Option<(&'static str, u32)>,
}

impl DemoTab {
    pub(crate) fn new(id: usize, label: impl Into<SharedString>) -> Self {
        Self {
            id,
            label: label.into(),
            disabled: false,
            colors: None,
            icon: false,
            status: None,
            bell: false,
            bar: None,
            badge: None,
        }
    }
}

/// One of the gallery's tab lists: its tabs and the active one.
#[derive(Clone, Debug)]
pub struct TabsDemo {
    pub tabs: Vec<DemoTab>,
    pub active: usize,
}

/// The tab lists as they start, by name:
/// - `default` (pill): Account, Password (active), Billing (disabled),
///   Settings;
/// - `plain`: Overview, Analytics (active), Reports, Notifications;
/// - `strip`: a tab strip whose tabs close, move and show a tooltip: bash
///   (active, the spec's `#c0caf5` on `#1a1b26`), a long nvim title
///   (Solarized light colours, inactive but on its own surface), ssh (a
///   leading icon, the tokens' colours) and a build with a status dot and
///   a bell before its label, a progress bar 40% along its bottom edge and
///   a yellow warning-icon badge ("Running as root");
/// - `crowded`: six sessions in a list too narrow for them;
/// - `long`: the strip's long nvim title alone in a list of its own, which
///   is as wide as the trigger's maximum and the list's padding.
pub(crate) fn initial_tabs() -> HashMap<&'static str, TabsDemo> {
    let labelled = |labels: &[&'static str]| -> Vec<DemoTab> {
        labels.iter().enumerate().map(|(id, label)| DemoTab::new(id, *label)).collect()
    };
    let mut pill = labelled(&["Account", "Password", "Billing", "Settings"]);
    pill[2].disabled = true;
    let plain = labelled(&["Overview", "Analytics", "Reports", "Notifications"]);
    let strip = vec![
        DemoTab { colors: Some((0x1a1b26, 0xc0caf5)), ..DemoTab::new(0, "bash") },
        DemoTab { colors: Some((0xfdf6e3, 0x657b83)), ..DemoTab::new(1, "nvim ~/src/brindle/ui/src/components/tabs.rs") },
        DemoTab { icon: true, ..DemoTab::new(2, "ssh: work") },
        DemoTab {
            status: Some(0xe0af68),
            bell: true,
            bar: Some((0.4, 0xe0af68)),
            badge: Some(("root", 0xe0af68)),
            ..DemoTab::new(3, "cargo build")
        },
    ];
    let crowded = (0..6).map(|n| DemoTab::new(n, format!("Session {}", n + 1))).collect();
    let long = vec![DemoTab::new(0, "nvim ~/src/brindle/ui/src/components/tabs.rs")];
    HashMap::from([
        ("default", TabsDemo { tabs: pill, active: 1 }),
        ("plain", TabsDemo { tabs: plain, active: 1 }),
        ("strip", TabsDemo { tabs: strip, active: 0 }),
        ("crowded", TabsDemo { tabs: crowded, active: 0 }),
        ("long", TabsDemo { tabs: long, active: 0 }),
    ])
}

/// The strip and crowded lists' trigger limits: 5rem to 15rem.
pub(crate) fn demo_tab_width() -> TabWidth {
    TabWidth::new(rems(5.), rems(15.))
}

impl Gallery {
    /// The tab list called `name`, as it is now.
    pub fn tabs_demo(&self, name: &str) -> &TabsDemo {
        self.tabs.get(name).unwrap_or_else(|| panic!("no tab list named {name:?}"))
    }

    /// Makes the trigger at `ix` of `name` the active one, as the checks'
    /// preconditions do.
    pub fn set_tab_active(&mut self, name: &str, ix: usize, cx: &mut Context<Self>) {
        if let Some(demo) = self.tabs.get_mut(name) {
            demo.active = ix;
        }
        cx.notify();
    }

    /// Puts every tab list back as it started (the checks' reset).
    pub fn reset_tabs(&mut self, cx: &mut Context<Self>) {
        self.tabs = initial_tabs();
        cx.notify();
    }

    fn activate_tab(&mut self, name: &str, request: &TabActivate, cx: &mut Context<Self>) {
        let by = match request.by {
            Modality::Pointer => "pointer",
            Modality::Keyboard => "keyboard",
        };
        self.tab_log.push(format!("{name}:activate:{}:{by}", request.index));
        self.set_tab_active(name, request.index, cx);
    }

    /// Closes the tab at `ix`; the active tab stays, or its right-hand
    /// neighbour takes over (the left one at the end).
    fn close_tab(&mut self, name: &str, ix: usize, cx: &mut Context<Self>) {
        self.tab_log.push(format!("{name}:close:{ix}"));
        if let Some(demo) = self.tabs.get_mut(name)
            && ix < demo.tabs.len()
        {
            demo.tabs.remove(ix);
            if ix < demo.active || demo.active >= demo.tabs.len() {
                demo.active = demo.active.saturating_sub(1);
            }
        }
        cx.notify();
    }

    /// Moves the tab at `from` to `to`'s place; the active tab stays active.
    fn move_tab(&mut self, name: &str, request: &TabMove, cx: &mut Context<Self>) {
        let to = request.to;
        // The dragged tab is named by its trigger's id; the log keeps its
        // index now.
        let from = self.tabs.get(name).and_then(|demo| {
            demo.tabs.iter().position(|tab| ElementId::from(("tab", tab.id)) == request.from)
        });
        let Some(from) = from else {
            self.tab_log.push(format!("{name}:move:?->{to}"));
            cx.notify();
            return;
        };
        self.tab_log.push(format!("{name}:move:{from}->{to}"));
        if let Some(demo) = self.tabs.get_mut(name) {
            let active = demo.tabs.get(demo.active).map(|tab| tab.id);
            let tab = demo.tabs.remove(from);
            demo.tabs.insert(to.min(demo.tabs.len()), tab);
            demo.active = demo.tabs.iter().position(|tab| Some(tab.id) == active).unwrap_or(0);
        }
        cx.notify();
    }

    /// The tab list called `name`. The strip and crowded lists' tabs close
    /// (with a tooltip on the button), move, show their title as a tooltip
    /// and keep between 5 and 15rem. Each trigger's bounds are recorded as
    /// `tab:NAME:IX`.
    fn tab_list(&self, name: &'static str, cx: &mut Context<Self>) -> TabList {
        let demo = self.tabs_demo(name);
        let closable = matches!(name, "strip" | "crowded" | "long");
        let primary = cx.ui_theme().primary;
        let triggers: Vec<TabTrigger> = demo
            .tabs
            .iter()
            .map(|tab| {
                let mut trigger = TabTrigger::new(("tab", tab.id), tab.label.clone()).disabled(tab.disabled);
                if closable {
                    trigger = trigger
                        .closable(true)
                        .tooltip_for(tab.label.clone(), None)
                        .close_tooltip(|_, _| Tooltip::new("Close tab").shortcut("ctrl-shift-w"));
                }
                if let Some((surface, text)) = tab.colors {
                    trigger = trigger.surface(rgb(surface)).text_color(rgb(text));
                }
                if tab.icon {
                    trigger = trigger.leading(Icon::AppWindow.size(rems(0.875)));
                }
                // The dots lead the label, as on a window's tab strip.
                if let Some(status) = tab.status {
                    trigger = trigger.leading(dot(rgb(status).into()));
                }
                if tab.bell {
                    trigger = trigger.leading(dot(primary));
                }
                if let Some((fraction, color)) = tab.bar {
                    trigger = trigger.edge_bar(EdgeBar::new(fraction, rgb(color)));
                }
                if let Some((user, color)) = tab.badge {
                    let badge = Badge::icon(Icon::TriangleAlert, rgb(color)).tooltip(format!("Running as {user}"));
                    trigger = trigger.badge(badge);
                }
                trigger
            })
            .collect();
        let (records, prefix) = (self.records.clone(), format!("tab:{name}:"));
        let list = TabList::new(SharedString::from(format!("tabs-{name}")))
            .active(demo.active)
            .children(triggers)
            .on_activate(cx.listener(move |this, request: &TabActivate, _, cx| this.activate_tab(name, request, cx)))
            .on_trigger_bounds(move |bounds, _, _| {
                let mut records = records.borrow_mut();
                records.retain(|key, _| !key.starts_with(&prefix));
                for (ix, bounds) in bounds.iter().enumerate() {
                    records.insert(format!("{prefix}{ix}"), *bounds);
                }
            });
        if !closable {
            return list;
        }
        list.trigger_width(demo_tab_width())
            .on_close(cx.listener(move |this, ix: &usize, _, cx| this.close_tab(name, *ix, cx)))
            .on_move(cx.listener(move |this, request: &TabMove, _, cx| this.move_tab(name, request, cx)))
            .on_context_menu(cx.listener(move |this, request: &TabContextMenu, window, cx| {
                this.tab_menu(name, request, window, cx)
            }))
    }

    /// A secondary press on a tab of `name`: the tab menu opens at the
    /// pointer, in the shared context menu (the gallery's demo menu is a tab
    /// menu already). The tab isn't activated, as a strip may choose to.
    fn tab_menu(&mut self, name: &str, request: &TabContextMenu, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_log.push(format!("{name}:menu:{}", request.index));
        self.context_menu.update(cx, |menu, cx| {
            menu.set_tokens(None);
            match &request.via {
                TabMenuVia::Press(event) => menu.open_on_press(event, context_entries(), window, cx),
                TabMenuVia::Assistive(face) => menu.open(face.bottom_left(), context_entries(), window, cx),
            }
        });
        cx.notify();
    }

    /// The tab lists, all shadcn's pill: one with a disabled trigger, a
    /// plain one, the strip above content in the active tab's colours, and
    /// a crowded one whose triggers shrink to their minimum.
    pub(crate) fn tabs_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let demo = self.tabs_demo("strip");
        let current = demo.tabs.get(demo.active);
        let (surface, text): (Hsla, Hsla) = current
            .and_then(|tab| tab.colors)
            .map_or((t.background, t.foreground), |(surface, text)| (rgb(surface).into(), rgb(text).into()));
        let content = current.map_or_else(|| "No tabs left".to_string(), |tab| format!("The content of {}", tab.label));
        let pill = self.tab_list("default", cx).focus(&self.handle("tabs-default"));
        let plain = self.tab_list("plain", cx).focus(&self.handle("tabs-plain"));
        let strip = self.tab_list("strip", cx).focus(&self.handle("tabs-strip"));
        let crowded = self.tab_list("crowded", cx);
        let long = self.tab_list("long", cx);
        let row = |name: &'static str| div().flex().items_center().gap_3().child(label(name, cx));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Tabs", cx))
            .child(row("Default").child(recorded(pill, "tabs:default", &self.records)))
            .child(row("Plain").child(recorded(plain, "tabs:plain", &self.records)))
            .child(
                // The label above, not beside: the strip's triggers need
                // the room the narrower page leaves.
                div().flex().flex_col().gap_1().child(label("Strip", cx)).child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .rounded(t.radius_md())
                        .border_1()
                        .border_color(t.border)
                        .overflow_hidden()
                        .child(strip)
                        .child(div().h(px(56.)).px_3().py_2().bg(surface).text_color(text).child(content)),
                ),
            )
            .child(
                row("Crowded").child(
                    div()
                        .w(px(320.))
                        .rounded(t.radius_md())
                        .border_1()
                        .border_color(t.border)
                        .overflow_hidden()
                        .child(crowded),
                ),
            )
            .child(row("Long").child(recorded(long, "tabs:long", &self.records)))
    }
}

fn tabs_of(c: &mut Checker, name: &'static str) -> Result<crate::TabsDemo, Failure> {
    c.with(move |gallery, _, _| gallery.tabs_demo(name).clone())
}

fn tab_active(c: &mut Checker, name: &'static str) -> Result<usize, Failure> {
    Ok(tabs_of(c, name)?.active)
}

fn tab_labels(c: &mut Checker, name: &'static str) -> Result<Vec<String>, Failure> {
    Ok(tabs_of(c, name)?.tabs.iter().map(|tab| tab.label.to_string()).collect())
}

fn tab_log(c: &mut Checker) -> Result<Vec<String>, Failure> {
    c.with(|gallery, _, _| gallery.tab_log.clone())
}

/// The check's precondition: trigger `ix` of `name` is the active one.
async fn set_tab_active(c: &mut Checker, name: &'static str, ix: usize) -> Check {
    c.with(move |gallery, _, cx| gallery.set_tab_active(name, ix, cx))?;
    c.tick().await;
    Ok(())
}

/// Where trigger `ix` of `name` is laid out, scrolled into view.
async fn trigger(c: &mut Checker, name: &str, ix: usize) -> Result<Bounds<Pixels>, Failure> {
    c.reveal(&format!("tab:{name}:{ix}")).await
}

/// The spec's scenario: focus on the second of four triggers, right
/// makes the third active, and focus stays on the list, which is focus
/// on the active trigger. The key counts as keyboard input, so the ring
/// shows.
pub(crate) async fn tabs_arrow_activates(c: &mut Checker) -> Check {
    set_tab_active(c, "plain", 1).await?;
    c.focus("tabs-plain").await?;
    c.with(|_, window, cx| set_modality(window, Modality::Pointer, cx))?;
    let before = tab_log(c)?.len();
    c.key("right").await?;
    let active = tab_active(c, "plain")?;
    ensure!(active == 2, "right on the second of four made trigger {active} active, not the third");
    ensure!(c.focused_name("tabs-plain")?, "focus left the list");
    ensure!(c.modality()? == Modality::Keyboard, "right didn't count as keyboard input (no ring would show)");
    let log = tab_log(c)?;
    ensure!(log[before..] == ["plain:activate:2:keyboard"], "the owner heard {:?}", &log[before..]);
    Ok(())
}

/// The spec's scenario: right on the last trigger comes round to the
/// first, and left goes back round to the last.
pub(crate) async fn tabs_wrap(c: &mut Checker) -> Check {
    set_tab_active(c, "plain", 3).await?;
    c.focus("tabs-plain").await?;
    c.key("right").await?;
    let active = tab_active(c, "plain")?;
    ensure!(active == 0, "right on the last trigger made {active} active, not the first");
    ensure!(c.focused_name("tabs-plain")?, "focus left the list");
    c.key("left").await?;
    let active = tab_active(c, "plain")?;
    ensure!(active == 3, "left on the first trigger made {active} active, not the last");
    Ok(())
}

/// The spec's scenario: the next trigger (Billing) is disabled, so
/// right makes the one after it active; left skips it on the way back.
pub(crate) async fn tabs_disabled_skipped(c: &mut Checker) -> Check {
    set_tab_active(c, "default", 1).await?;
    c.focus("tabs-default").await?;
    let before = tab_log(c)?.len();
    c.key("right").await?;
    let active = tab_active(c, "default")?;
    ensure!(active == 3, "right past the disabled Billing made {active} active, not Settings");
    c.key("left").await?;
    let active = tab_active(c, "default")?;
    ensure!(active == 1, "left past the disabled Billing made {active} active, not Password");
    let log = tab_log(c)?;
    ensure!(
        log[before..] == ["default:activate:3:keyboard", "default:activate:1:keyboard"],
        "the owner heard {:?}",
        &log[before..]
    );
    Ok(())
}

/// Home and PageUp go to the first trigger, end and PageDown to the
/// last (Radix's roving focus); up, down, modified arrows, enter, space
/// and escape change nothing and leave focus on the list.
pub(crate) async fn tabs_home_end(c: &mut Checker) -> Check {
    set_tab_active(c, "plain", 1).await?;
    c.focus("tabs-plain").await?;
    for (key, expected) in [("end", 3), ("home", 0), ("pagedown", 3), ("pageup", 0)] {
        c.key(key).await?;
        let active = tab_active(c, "plain")?;
        ensure!(active == expected, "{key} made {active} active, not {expected}");
    }
    let before = tab_log(c)?.len();
    for key in ["up", "down", "shift-right", "ctrl-right", "alt-left", "shift-end", "enter", "space", "escape"] {
        c.key(key).await?;
        let active = tab_active(c, "plain")?;
        ensure!(active == 0, "{key} made {active} active");
        ensure!(c.focused_name("tabs-plain")?, "{key} moved focus off the list");
    }
    let log = tab_log(c)?;
    ensure!(log.len() == before, "the other keys asked for {:?}", &log[before..]);
    Ok(())
}

/// Each list is one keyboard stop: Tab goes from list to list (not from
/// trigger to trigger) and on past the last; shift-Tab comes back.
pub(crate) async fn tabs_one_stop(c: &mut Checker) -> Check {
    // From the sidebar's last stop, the page's lists follow.
    c.focus("nav-trigger").await?;
    for name in ["tabs-default", "tabs-plain", "tabs-strip", "behind"] {
        c.key("tab").await?;
        ensure!(c.focused_name(name)?, "Tab didn't move on to {name}");
    }
    // Past the page's last stop (the plain button after the lists) Tab wraps
    // to the sidebar's first.
    c.key("tab").await?;
    ensure!(c.focused_name("nav-group-components")?, "Tab didn't move on past the last stop to the sidebar");
    c.key("shift-tab").await?;
    ensure!(c.focused_name("behind")?, "shift-Tab didn't come back to the plain button");
    c.key("shift-tab").await?;
    ensure!(c.focused_name("tabs-strip")?, "shift-Tab didn't come back to the strip list");
    Ok(())
}

/// The build tab's badge keeps its trigger as tall as the others, and
/// within the maximum width.
pub(crate) async fn tabs_badge(c: &mut Checker) -> Check {
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    let max = crate::demo_tab_width().max().0 * rem;
    let (bash, build) = (trigger(c, "strip", 0).await?, trigger(c, "strip", 3).await?);
    let (plain, badged) = (f32::from(bash.size.height), f32::from(build.size.height));
    let close = |a: f32, b: f32| (a - b).abs() < 0.5;
    let within = |a: f32, limit: f32| a < limit + 0.5;
    ensure!(close(plain, badged), "the badged trigger is {badged}px tall, the others {plain}px");
    let width = f32::from(build.size.width);
    ensure!(within(width, max), "the badged trigger is {width}px wide, past the {max}px maximum");
    Ok(())
}

/// The long nvim title is cut at the 15rem maximum, the ssh tab keeps
/// its own width between the limits, and the crowded list's triggers
/// shrink to the 5rem minimum.
pub(crate) async fn tabs_widths(c: &mut Checker) -> Check {
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    let limits = crate::demo_tab_width();
    let (min, max) = (limits.min().0 * rem, limits.max().0 * rem);
    let close = |a: f32, b: f32| (a - b).abs() < 0.5;
    let long = f32::from(trigger(c, "strip", 1).await?.size.width);
    ensure!(close(long, max), "the long title's trigger is {long}px wide, not the {max}px maximum");
    let ssh = f32::from(trigger(c, "strip", 2).await?.size.width);
    ensure!(ssh > min + 0.5 && ssh < max - 0.5, "the ssh trigger is {ssh}px wide, not its own width within {min}..{max}");
    for ix in 0..6 {
        let width = f32::from(trigger(c, "crowded", ix).await?.size.width);
        ensure!(close(width, min), "crowded trigger {ix} is {width}px wide, not the {min}px minimum");
    }
    Ok(())
}

/// Tabbed to, the list rings its active trigger, and nothing else; the
/// ring goes when Tab moves on. Round the triggers is the pill's muted
/// padding.
pub(crate) async fn tabs_ring(c: &mut Checker) -> Check {
    set_tab_active(c, "plain", 1).await?;
    c.focus("tabs-default").await?;
    c.key("tab").await?;
    ensure!(c.focused_name("tabs-plain")?, "Tab didn't reach the plain list");
    let (background, ring) = c.with(|_, _, cx| {
        // The muted token is opaque.
        let t = &cx.ui_theme();
        (over(t.muted, t.background), over(brindle_ui::focus_ring(t), t.muted))
    })?;
    let (active, other) = (trigger(c, "plain", 1).await?, trigger(c, "plain", 0).await?);
    let above = |bounds: Bounds<Pixels>| point(bounds.center().x, bounds.top() - px(1.5));
    let shown = c.pixels(&[above(active), above(other)]).await?;
    ensure!(near(shown[0], ring), "above the active trigger shows {:?}, not the ring {ring:?}", shown[0]);
    ensure!(near(shown[1], background), "an inactive trigger shows a ring ({:?})", shown[1]);
    c.key("tab").await?;
    let after = c.pixel(above(active)).await?;
    ensure!(near(after, background), "the ring stayed after Tab moved on ({after:?})");
    Ok(())
}

/// The spec's scenarios: a trigger given owner colours is drawn on its
/// surface in its text colour whether active or not (bash `#c0caf5` on
/// `#1a1b26`), with no line along its top; a trigger without colours of
/// its own is active on the pill's raised background and inactive on
/// the muted list; the first, no longer active, keeps its surface and
/// its text colour (at 60%).
pub(crate) async fn tabs_owner_colours(c: &mut Checker) -> Check {
    pointer_away(c).await?;
    set_tab_active(c, "strip", 0).await?;
    let (raised, muted, primary) = c.with(|_, _, cx| {
        let t = &cx.ui_theme();
        let tab = brindle_ui::tab_style(true, Default::default(), t);
        let raised = tab.background.map_or(over(t.muted, t.background), |b| over(b, t.muted));
        (raised, over(t.muted, t.background), over(t.primary, t.background))
    })?;
    let (bash_surface, bash_text, nvim_surface) = ([0x1a, 0x1b, 0x26], [0xc0, 0xca, 0xf5], [0xfd, 0xf6, 0xe3]);
    // How light a pixel is, and the lightest a label's glyphs get: the
    // text colour where they cover a pixel, 60% of it over the surface
    // while inactive. Edges blend towards the surface, so the label is
    // judged by its lightest pixel.
    let light = |p: [u8; 3]| p.iter().map(|&c| c as u32).sum::<u32>();
    let dim = (light(bash_text) as f32 * 0.6 + light(bash_surface) as f32 * 0.4) as u32;
    let lightest = |row: &[[u8; 3]]| row.iter().copied().map(light).max().unwrap_or(0);
    let inside = |bounds: Bounds<Pixels>| point(bounds.left() + px(6.), bounds.bottom() - px(4.));
    let top = |bounds: Bounds<Pixels>| point(bounds.center().x, bounds.top() + px(1.5));
    // The label's pixels: a row through the text's middle, from the left
    // padding to the trigger's middle.
    let label_row = |bounds: Bounds<Pixels>| -> Vec<Point<Pixels>> {
        let (left, right) = (f32::from(bounds.left()) + 8., f32::from(bounds.center().x));
        (0..((right - left) as usize)).map(|dx| point(px(left + dx as f32), bounds.center().y)).collect()
    };
    let (bash, nvim) = (trigger(c, "strip", 0).await?, trigger(c, "strip", 1).await?);
    let shown = c.pixels(&[inside(bash), top(bash), inside(nvim), top(nvim)]).await?;
    ensure!(near(shown[0], bash_surface), "the active trigger's surface is {:?}, not #1a1b26", shown[0]);
    ensure!(near(shown[1], bash_surface), "the active trigger's top edge is {:?}, not its surface (a line?)", shown[1]);
    ensure!(near(shown[2], nvim_surface), "an inactive trigger with a surface is drawn on {:?}, not #fdf6e3", shown[2]);
    ensure!(!near(shown[3], primary) && near(shown[3], nvim_surface), "an inactive trigger's top edge is {:?}", shown[3]);
    let text = lightest(&c.pixels(&label_row(bash)).await?);
    ensure!(text > dim + 24, "the active bash label is at most {text} light, not #c0caf5 at full opacity (60% is {dim})");
    // The close button's X crosses at its centre, in the text colour:
    // judged by the lightest pixel of the 3x3 round the centre, since
    // where the centre falls on the pixel grid depends on the display
    // scale and the strokes' edges blend towards the surface (Windows
    // measured a 75% blend on the one pixel this used to read).
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    let centre = close_button(bash, rem);
    let around: Vec<Point<Pixels>> =
        (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| point(centre.x + px(dx as f32), centre.y + px(dy as f32)))).collect();
    let x = lightest(&c.pixels(&around).await?);
    ensure!(
        x > dim + 24,
        "the active bash close button's X is at most {x} light, not #c0caf5 at full opacity (60% is {dim})"
    );
    set_tab_active(c, "strip", 2).await?;
    let (bash, ssh) = (trigger(c, "strip", 0).await?, trigger(c, "strip", 2).await?);
    let shown = c.pixels(&[inside(ssh), top(ssh), inside(bash), top(bash)]).await?;
    ensure!(near(shown[0], raised), "a trigger without colours is active on {:?}, not the raised pill {raised:?}", shown[0]);
    ensure!(near(shown[1], raised), "its top edge is {:?}, not the raised pill (a line?)", shown[1]);
    ensure!(near(shown[2], bash_surface), "the inactive bash trigger lost its surface ({:?})", shown[2]);
    ensure!(near(shown[3], bash_surface), "the inactive bash trigger's top edge is {:?}", shown[3]);
    let text = lightest(&c.pixels(&label_row(bash)).await?);
    ensure!(
        text <= dim + 12 && text > light(bash_surface) + 120,
        "the inactive bash label is at most {text} light, not #c0caf5 at 60% ({dim})"
    );
    let below = c.pixel(point(bash.center().x, bash.bottom() + px(1.5))).await?;
    ensure!(near(below, muted), "the list round the triggers is {below:?}, not the muted pill {muted:?}");
    Ok(())
}

/// A primary press activates the trigger (and tells the owner it was the
/// pointer) without moving focus: not to the list, not to the gallery
/// around it. A press in the list's padding does nothing.
pub(crate) async fn tabs_press_activates(c: &mut Checker) -> Check {
    set_tab_active(c, "plain", 1).await?;
    let at = center(trigger(c, "plain", 3).await?);
    c.focus("behind").await?;
    let before = tab_log(c)?.len();
    c.press(at).await?;
    let active = tab_active(c, "plain")?;
    ensure!(active == 3, "a press on Notifications made {active} active");
    let log = tab_log(c)?;
    ensure!(log[before..] == ["plain:activate:3:pointer"], "the owner heard {:?}", &log[before..]);
    ensure!(c.focused_name("behind")?, "the press moved focus off the plain button");
    ensure!(!c.focused_name("tabs-plain")?, "the press focused the list");
    ensure!(c.modality()? == Modality::Pointer, "the press didn't set the pointer modality");
    let list = c.recorded("tabs:plain")?;
    c.press(point(list.left() + px(1.5), list.center().y)).await?;
    ensure!(tab_active(c, "plain")? == 3, "a press in the list's padding changed the active trigger");
    ensure!(tab_log(c)?.len() == before + 1, "a press in the list's padding asked for something");
    ensure!(c.focused_name("behind")?, "a press in the list's padding moved focus");
    Ok(())
}

pub(crate) async fn tabs_disabled_press(c: &mut Checker) -> Check {
    set_tab_active(c, "default", 1).await?;
    let at = center(trigger(c, "default", 2).await?);
    c.focus("behind").await?;
    let before = tab_log(c)?.len();
    c.press(at).await?;
    ensure!(tab_active(c, "default")? == 1, "a press on the disabled Billing activated it");
    ensure!(tab_log(c)?.len() == before, "a press on a disabled trigger asked for something");
    ensure!(c.focused_name("behind")?, "a press on a disabled trigger moved focus");
    Ok(())
}

/// The centre of the close button of trigger `bounds`: an `IconXs`
/// button (1.5rem) against the trigger's 0.25rem right padding.
fn close_button(bounds: Bounds<Pixels>, rem: f32) -> Point<Pixels> {
    point(bounds.right() - px(rem), bounds.center().y)
}

/// The spec's scenario: a press on an inactive trigger's close button
/// (shown under the pointer) asks to close it and doesn't activate it;
/// the active trigger's button closes it too.
pub(crate) async fn tabs_close_button(c: &mut Checker) -> Check {
    set_tab_active(c, "strip", 0).await?;
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    let labels = tab_labels(c, "strip")?;
    let at = close_button(trigger(c, "strip", 1).await?, rem);
    c.hover(at).await?;
    c.tick().await;
    let before = tab_log(c)?.len();
    c.press(at).await?;
    let log = tab_log(c)?;
    ensure!(log[before..] == ["strip:close:1"], "the close button's press made the owner hear {:?}", &log[before..]);
    let mut expected = labels.clone();
    expected.remove(1);
    ensure!(tab_labels(c, "strip")? == expected, "the tabs are {:?} after closing the second", tab_labels(c, "strip")?);
    ensure!(tab_active(c, "strip")? == 0, "closing the second tab changed the active one");
    let at = close_button(trigger(c, "strip", 0).await?, rem);
    c.press(at).await?;
    let log = tab_log(c)?;
    ensure!(log[before + 1..] == ["strip:close:0"], "the active trigger's close button made the owner hear {:?}", &log[before + 1..]);
    Ok(())
}

/// The spec's scenario: a middle press on a closable trigger asks to
/// close it; on a trigger that doesn't close it does nothing, and
/// neither moves focus.
pub(crate) async fn tabs_middle_click(c: &mut Checker) -> Check {
    set_tab_active(c, "strip", 0).await?;
    let labels = tab_labels(c, "strip")?;
    let at = center(trigger(c, "strip", 2).await?);
    c.focus("behind").await?;
    let before = tab_log(c)?.len();
    c.button_down(MouseButton::Middle, at).await?;
    c.button_up(MouseButton::Middle, at).await?;
    let log = tab_log(c)?;
    ensure!(log[before..] == ["strip:close:2"], "the middle press made the owner hear {:?}", &log[before..]);
    let mut expected = labels.clone();
    expected.remove(2);
    ensure!(tab_labels(c, "strip")? == expected, "the tabs are {:?} after the middle press", tab_labels(c, "strip")?);
    ensure!(c.focused_name("behind")?, "the middle press moved focus");
    let at = center(trigger(c, "plain", 0).await?);
    c.button_down(MouseButton::Middle, at).await?;
    c.button_up(MouseButton::Middle, at).await?;
    ensure!(tab_log(c)?.len() == before + 1, "a middle press on a trigger that doesn't close asked for something");
    ensure!(tabs_of(c, "plain")?.tabs.len() == 4, "a middle press closed a trigger that doesn't close");
    ensure!(c.focused_name("behind")?, "the middle press on the plain list moved focus");
    Ok(())
}

/// A secondary press on a trigger of a list with `on_context_menu` asks
/// its owner for that trigger's menu, which the gallery opens at the
/// pointer: nothing is activated or closed, the release within 10px
/// leaves the menu open, and escape gives focus back. On a list without
/// the handler the press asks for nothing.
pub(crate) async fn tabs_context_menu(c: &mut Checker) -> Check {
    set_tab_active(c, "strip", 0).await?;
    let at = center(trigger(c, "strip", 2).await?);
    c.focus("behind").await?;
    let before = tab_log(c)?.len();
    c.button_down(MouseButton::Right, at).await?;
    c.tick().await;
    let log = tab_log(c)?;
    ensure!(log[before..] == ["strip:menu:2"], "the secondary press made the owner hear {:?}", &log[before..]);
    ensure!(open_menu(c, Which::Context)?.is_some(), "the secondary press opened no menu");
    let bounds = menu_bounds(c, Which::Context)?;
    ensure!(
        close_to(bounds.left(), at.x) && close_to(bounds.top(), at.y),
        "the menu's corner is at {:?}, not the pointer's {at:?}",
        bounds.origin
    );
    c.button_up(MouseButton::Right, at).await?;
    ensure!(open_menu(c, Which::Context)?.is_some(), "the release of the opening press closed the menu");
    ensure!(tab_active(c, "strip")? == 0, "the secondary press activated a trigger");
    c.key("escape").await?;
    ensure!(open_menu(c, Which::Context)?.is_none(), "escape left the menu open");
    ensure!(c.focused_name("behind")?, "escape didn't give focus back to the plain button");
    let at = center(trigger(c, "plain", 0).await?);
    c.button_down(MouseButton::Right, at).await?;
    c.button_up(MouseButton::Right, at).await?;
    ensure!(tab_log(c)?.len() == before + 1, "a secondary press on a list without a menu asked for something");
    ensure!(open_menu(c, Which::Context)?.is_none(), "a secondary press on a list without a menu opened one");
    Ok(())
}

/// The spec's scenario: the first trigger dragged onto the third asks
/// to move it to the third place, and while it is over the third a
/// primary bar on that trigger's right marks where it will land.
pub(crate) async fn tabs_drag(c: &mut Checker) -> Check {
    set_tab_active(c, "strip", 0).await?;
    let labels = tab_labels(c, "strip")?;
    let from = center(trigger(c, "strip", 0).await?);
    // Near the third trigger's left edge, so the preview, which keeps the
    // pointer where it pressed the first trigger, is clear of the bar on
    // its right.
    let target = trigger(c, "strip", 2).await?;
    let to = point(target.left() + px(12.), target.center().y);
    let primary = c.with(|_, _, cx| over(cx.ui_theme().primary, cx.ui_theme().primary))?;
    let before = tab_log(c)?.len();
    c.button_down(MouseButton::Left, from).await?;
    c.button_move(MouseButton::Left, point(from.x + px(8.), from.y)).await?;
    c.button_move(MouseButton::Left, to).await?;
    let dragging = c.with(|_, _, cx| cx.has_active_drag())?;
    // As the target is drawn now, with the bar.
    let target = c.recorded("tab:strip:2")?;
    let bar = c.pixel(point(target.right() - px(1.), target.center().y)).await;
    c.button_up(MouseButton::Left, to).await?;
    ensure!(dragging, "pressing the first trigger and moving onto the third started no drag");
    let bar = bar?;
    ensure!(near(bar, primary), "the third trigger's right edge shows {bar:?} while dragged over, not the primary bar");
    let log = tab_log(c)?;
    ensure!(
        log[before..] == ["strip:activate:0:pointer", "strip:move:0->2"],
        "the owner heard {:?}",
        &log[before..]
    );
    let expected = vec![labels[1].clone(), labels[2].clone(), labels[0].clone(), labels[3].clone()];
    ensure!(tab_labels(c, "strip")? == expected, "the tabs are {:?} after the drop", tab_labels(c, "strip")?);
    ensure!(tab_active(c, "strip")? == 2, "the moved tab didn't stay active");
    Ok(())
}

/// A trigger's tooltip shows after the pointer rests on it.
pub(crate) async fn tabs_tooltip(c: &mut Checker) -> Check {
    set_tab_active(c, "strip", 0).await?;
    let at = center(trigger(c, "strip", 1).await?);
    let tooltip = tooltip_colour(c)?;
    let sample = tooltip_point(at);
    rest(c, at).await?;
    let shown = c.pixel(sample).await?;
    ensure!(near(shown, tooltip), "resting on a trigger showed {shown:?} at {sample:?}, not the tooltip {tooltip:?}");
    Ok(())
}

/// The spec's "Label longer than the maximum", in real fonts: the long
/// nvim title's trigger, alone in its list, holds the list at exactly
/// the 15rem maximum and the list's padding on each side.
pub(crate) async fn tab_trigger_long_label_at_maximum_width(c: &mut Checker) -> Check {
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    let padding = brindle_ui::style::TAB_LIST_PADDING * 2.;
    let expected = px(crate::demo_tab_width().max().0 * rem) + padding;
    let list = c.recorded("tabs:long")?;
    ensure!(
        (list.size.width - expected).abs() <= HALF,
        "the long title's list is {list:?}, not the {expected:?} of the maximum and the padding"
    );
    Ok(())
}
