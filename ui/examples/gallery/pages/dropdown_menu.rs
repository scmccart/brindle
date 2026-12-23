//! The Dropdown Menu page.

use crate::*;
use crate::check::*;

/// The dropdown's entries: a profile menu, with descriptions under some
/// labels and `zsh` disabled.
pub(crate) fn dropdown_entries() -> Vec<MenuEntry> {
    vec![
        MenuItem::new("bash").description("the default shell").shortcut("ctrl-alt-1").into(),
        MenuItem::new("fish").shortcut("ctrl-alt-2").into(),
        MenuItem::new("toolbox").description("toolbox container · dev").shortcut("ctrl-alt-3").into(),
        MenuItem::new("zsh").description("not installed").disabled(true).into(),
        MenuEntry::Separator,
        MenuItem::new("Settings…").into(),
    ]
}

/// A menu taller than the window: forty profiles, the first nine with keys.
pub(crate) fn long_entries() -> Vec<MenuEntry> {
    (1..=40)
        .map(|n| {
            let item = MenuItem::new(format!("Profile {n}"));
            if n <= 9 { item.shortcut(format!("ctrl-alt-{n}")) } else { item }.into()
        })
        .collect()
}

impl Gallery {
    pub(crate) fn dropdown_menu_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Dropdown Menu", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(recorded(self.dropdown.clone(), "dropdown", &self.records))
                    .child(recorded(self.long_dropdown.clone(), "long-dropdown", &self.records)),
            )
    }
}

/// The trigger bounds a dropdown places its menu against.
pub(crate) fn dropdown_trigger(c: &mut Checker, which: Which) -> Result<Bounds<Pixels>, Failure> {
    c.with(move |gallery, _, cx| match which {
        Which::Long => gallery.long_dropdown.read(cx).trigger_bounds(),
        Which::Crumb => gallery.crumb_menu.read(cx).trigger_bounds(),
        Which::Context | Which::Dropdown => gallery.dropdown.read(cx).trigger_bounds(),
    })?
    .ok_or_else(|| Failure::Fail(format!("the {which:?} dropdown's trigger painted no bounds")))
}

/// Radix's trigger keys: enter, space and down open the menu below the
/// trigger, start-aligned and 4px away, highlighting nothing; Escape
/// gives focus back to the trigger. Up, left, right, home, end and
/// ctrl-n don't open it.
pub(crate) async fn dropdown_keys(c: &mut Checker) -> Check {
    // Room below the trigger for the whole menu: the sections above it
    // put it low enough in the window that the menu would flip above.
    let low = dropdown_trigger(c, Which::Dropdown)?;
    c.with(move |gallery, window, _| {
        let offset = gallery.scroll.offset();
        gallery.scroll.set_offset(point(offset.x, offset.y - (low.top() - px(120.))));
        window.refresh();
    })?;
    c.tick().await;
    c.tick().await;
    let trigger = dropdown_trigger(c, Which::Dropdown)?;
    let handle = c.handle("dropdown-trigger")?;
    for key in ["enter", "space", "down"] {
        c.focus("dropdown-trigger").await?;
        c.key(key).await?;
        ensure!(c.layers()? == 1 && open_menu(c, Which::Dropdown)?.is_some(), "{key} on the trigger didn't open the menu");
        c.tick().await;
        let highlight = menu_highlight(c, Which::Dropdown)?;
        ensure!(highlight.is_none(), "{key}: the menu opened highlighting {highlight:?}");
        let bounds = menu_bounds(c, Which::Dropdown)?;
        ensure!(
            close_to(bounds.left(), trigger.left()) && close_to(bounds.top(), trigger.bottom() + px(4.)),
            "{key}: the menu {bounds:?} isn't 4px below the trigger {trigger:?}, aligned to its start"
        );
        ensure!(c.modality()? == Modality::Keyboard, "{key} didn't count as keyboard input");
        c.key("escape").await?;
        ensure!(c.layers()? == 0, "escape after {key} didn't close the menu");
        ensure!(c.focused(&handle)?, "escape after {key} didn't give focus back to the trigger");
    }
    for key in ["up", "left", "right", "home", "end", "ctrl-n"] {
        c.focus("dropdown-trigger").await?;
        c.key(key).await?;
        ensure!(c.layers()? == 0, "{key} on the trigger opened the menu");
        ensure!(c.focused(&handle)?, "{key} moved focus off the trigger");
    }
    Ok(())
}

/// The spec's scenario: the toolbox item shows its description on a
/// second line, and `t` highlights it (bash's description starts with
/// `t`, its label doesn't). Typing passes the disabled zsh, and a letter
/// only a description starts with matches nothing.
pub(crate) async fn dropdown_description(c: &mut Checker) -> Check {
    c.focus("dropdown-trigger").await?;
    c.key("down").await?;
    c.key("t").await?;
    let highlight = menu_highlight(c, Which::Dropdown)?;
    ensure!(highlight == Some(2), "t highlighted {highlight:?}, not toolbox");
    let (bash, fish, toolbox) =
        (entry_bounds(c, Which::Dropdown, 0)?, entry_bounds(c, Which::Dropdown, 1)?, entry_bounds(c, Which::Dropdown, 2)?);
    ensure!(
        toolbox.size.height > fish.size.height + px(8.),
        "the toolbox row ({:?} tall) holds no second line beside fish's ({:?})",
        toolbox.size.height,
        fish.size.height
    );
    ensure!(close_to(bash.size.height, toolbox.size.height), "the described rows differ in height");
    c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
    c.key("s").await?;
    let highlight = menu_highlight(c, Which::Dropdown)?;
    ensure!(highlight == Some(5), "s highlighted {highlight:?}, not Settings… past the disabled zsh");
    c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
    // "not installed", zsh's description: no label starts with n.
    c.key("n").await?;
    let highlight = menu_highlight(c, Which::Dropdown)?;
    ensure!(highlight == Some(5), "n, which only a description starts with, moved the highlight to {highlight:?}");
    Ok(())
}

/// The spec's scenario: a menu with more items than fit is as tall as
/// the window allows below its trigger, and scrolls so the highlight
/// stays in view.
pub(crate) async fn dropdown_long_menu(c: &mut Checker) -> Check {
    c.reveal("long-dropdown").await?;
    let trigger = dropdown_trigger(c, Which::Long)?;
    let viewport = c.viewport()?;
    c.focus("long-dropdown-trigger").await?;
    c.key("down").await?;
    c.tick().await;
    let bounds = menu_bounds(c, Which::Long)?;
    let limit = MenuAnchor::below(trigger).max_height(viewport);
    ensure!(
        (bounds.size.height - limit).abs() <= px(1.),
        "the menu is {:?} tall, not the {limit:?} the window allows",
        bounds.size.height
    );
    ensure!(inside(bounds, viewport, px(8.)), "the menu {bounds:?} leaves the window {viewport:?}");
    c.key("down").await?;
    ensure!(menu_highlight(c, Which::Long)? == Some(0), "down didn't highlight the first profile");
    let last = entry_bounds(c, Which::Long, 39)?;
    ensure!(!in_view(last, bounds), "the last profile {last:?} is in view at the start: nothing to scroll");
    for (key, ix) in [("end", 39), ("home", 0), ("pagedown", 39), ("up", 38)] {
        c.key(key).await?;
        c.tick().await;
        let highlight = menu_highlight(c, Which::Long)?;
        ensure!(highlight == Some(ix), "{key} highlighted {highlight:?}, not {ix}");
        let row = entry_bounds(c, Which::Long, ix)?;
        ensure!(in_view(row, bounds), "after {key} the highlighted row {row:?} is outside the menu's view {bounds:?}");
    }
    Ok(())
}

/// The spec's scenario: a press on the trigger opens the menu (its
/// release, where it began, leaves it open), and a second press closes
/// it without reopening it on the release.
pub(crate) async fn dropdown_trigger_toggles(c: &mut Checker) -> Check {
    c.reveal("dropdown").await?;
    let at = center(dropdown_trigger(c, Which::Dropdown)?);
    let before = menu_log(c)?;
    c.press(at).await?;
    ensure!(c.layers()? == 1 && open_menu(c, Which::Dropdown)?.is_some(), "the first press didn't leave the menu open");
    let highlight = menu_highlight(c, Which::Dropdown)?;
    ensure!(highlight.is_none(), "the press opened the menu highlighting {highlight:?}");
    c.press(at).await?;
    ensure!(c.layers()? == 0, "the second press didn't close the menu");
    c.tick().await;
    ensure!(c.layers()? == 0, "the menu reopened after the second press");
    ensure!(c.focused_name("dropdown-trigger")?, "focus isn't on the trigger after the menu closed");
    ensure!(menu_log(c)? == before, "the presses selected {:?}", &menu_log(c)?[before.len()..]);
    Ok(())
}

/// The spec's scenario: press the trigger, move onto the third item and
/// release. The row is found first with the menu opened by key.
pub(crate) async fn dropdown_drag_selects(c: &mut Checker) -> Check {
    c.reveal("dropdown").await?;
    let trigger = dropdown_trigger(c, Which::Dropdown)?;
    c.focus("dropdown-trigger").await?;
    c.key("down").await?;
    let row = center(entry_bounds(c, Which::Dropdown, 2)?);
    c.key("escape").await?;
    ensure!(c.layers()? == 0, "escape didn't close the menu opened to find the row");
    let before = menu_log(c)?.len();
    c.drag(center(trigger), row).await?;
    ensure!(c.layers()? == 0, "the release on toolbox didn't close the menu");
    let log = menu_log(c)?;
    ensure!(log[before..] == ["dropdown:toolbox"], "the owner heard {:?}", &log[before..]);
    ensure!(c.focused_name("dropdown-trigger")?, "focus didn't return to the trigger");
    Ok(())
}

/// Enter opens the menu and enter selects; the key-up that follows,
/// with focus back on the trigger, doesn't open it again.
pub(crate) async fn dropdown_enter_keyup(c: &mut Checker) -> Check {
    let before = menu_log(c)?.len();
    c.focus("dropdown-trigger").await?;
    c.key("enter").await?;
    ensure!(c.layers()? == 1, "enter didn't open the menu");
    c.key("down").await?;
    c.key("enter").await?;
    ensure!(c.layers()? == 0, "enter didn't select and close");
    let log = menu_log(c)?;
    ensure!(log[before..] == ["dropdown:bash"], "the owner heard {:?}", &log[before..]);
    ensure!(c.focused_name("dropdown-trigger")?, "focus didn't return to the trigger");
    c.key_up("enter").await?;
    ensure!(c.layers()? == 0, "the enter key-up reopened the menu");
    Ok(())
}
