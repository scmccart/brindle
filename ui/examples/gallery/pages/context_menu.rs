//! The Context Menu page.

use crate::*;
use crate::check::*;

/// The context menu's entries: a tab's menu, as Brindle's (Move Tab Left
/// disabled, for the first tab). Enabled items are 0, 2 and 4.
pub(crate) fn context_entries() -> Vec<MenuEntry> {
    vec![
        MenuItem::new("Rename Tab").shortcut("ctrl-shift-r").into(),
        MenuItem::new("Move Tab Left").disabled(true).into(),
        MenuItem::new("Move Tab Right").into(),
        MenuEntry::Separator,
        MenuItem::new("Close Tab").shortcut("ctrl-shift-w").into(),
    ]
}

impl Gallery {
    pub(crate) fn context_menu_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let target = div()
            .id("context-target")
            .flex()
            .items_center()
            .justify_center()
            .w(px(240.))
            .h(px(64.))
            .rounded(t.radius_md())
            .border_1()
            .border_dashed()
            .border_color(t.border)
            .text_color(t.muted_foreground)
            .child("Right-click here")
            .on_context_menu(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                this.context_menu.update(cx, |menu, cx| {
                    menu.set_tokens(None);
                    menu.open_on_press(event, context_entries(), window, cx)
                });
            }));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Context Menu", cx))
            .child(recorded(target, "context-target", &self.records))
            // The control that has focus when the menu opens, to which it
            // returns; its activations are counted, so an Enter that
            // reaches it shows.
            .child(div().flex().child(
                Button::new("context-opener", "Has focus")
                    .variant(ButtonVariant::Outline)
                    .focus(&self.handle("context-opener"))
                    .on_click(self.count("context-opener")),
            ))
    }
}

/// Opens the context menu at `at` from code, and lets it paint.
async fn open_context_at(c: &mut Checker, at: Point<Pixels>) -> Check {
    c.with(move |gallery, window, cx| gallery.open_context_menu(at, window, cx))?;
    c.tick().await;
    c.tick().await;
    ensure!(c.layers()? == 1, "the context menu isn't the one layer ({} open)", c.layers()?);
    Ok(())
}

/// The spec's scenario, with the press stood in for by code: the corner
/// lands on (200, 40), the menu has focus and highlights nothing, and
/// the first down highlights the first enabled item.
pub(crate) async fn context_menu_corner(c: &mut Checker) -> Check {
    let at = point(px(200.), px(40.));
    open_context_at(c, at).await?;
    let bounds = menu_bounds(c, Which::Context)?;
    ensure!(
        close_to(bounds.left(), at.x) && close_to(bounds.top(), at.y),
        "the menu's corner is at {:?}, not {at:?}",
        bounds.origin
    );
    let highlight = menu_highlight(c, Which::Context)?;
    ensure!(highlight.is_none(), "the menu opened highlighting {highlight:?}");
    let menu = the_menu(c, Which::Context)?;
    let own = c.read(&menu, |menu, cx| menu.focus_handle(cx))?;
    ensure!(c.focused(&own)?, "the open menu doesn't have focus");
    c.key("down").await?;
    let highlight = menu_highlight(c, Which::Context)?;
    ensure!(highlight == Some(0), "the first down highlighted {highlight:?}, not Rename Tab");
    Ok(())
}

/// Near the right edge the menu opens to the left of the pointer; near
/// the bottom it is shifted up; it stays inside the window less its
/// margin either way.
pub(crate) async fn context_menu_edges(c: &mut Checker) -> Check {
    let viewport = c.viewport()?;
    let margin = px(8.);
    let right = point(viewport.width - px(20.), px(100.));
    let bottom = point(px(100.), viewport.height - px(20.));
    let corner = point(viewport.width - px(20.), viewport.height - px(20.));
    for at in [right, bottom, corner] {
        open_context_at(c, at).await?;
        let bounds = menu_bounds(c, Which::Context)?;
        ensure!(inside(bounds, viewport, margin), "the menu opened at {at:?} leaves the window: {bounds:?} in {viewport:?}");
        if at.x == right.x {
            ensure!(
                close_to(bounds.right(), at.x),
                "near the right edge the menu {bounds:?} isn't just to the left of the pointer at {at:?}"
            );
        } else {
            ensure!(close_to(bounds.left(), at.x), "the menu {bounds:?} isn't at the pointer's x ({at:?})");
        }
        if at.y == right.y {
            ensure!(close_to(bounds.top(), at.y), "the menu {bounds:?} isn't at the pointer's y ({at:?})");
        } else {
            ensure!(bounds.top() < at.y, "near the bottom the menu {bounds:?} wasn't shifted up from {at:?}");
        }
        c.key("escape").await?;
        ensure!(c.layers()? == 0, "escape didn't close the menu opened at {at:?}");
    }
    Ok(())
}

/// Up and down skip the disabled item and the separator and stop at
/// the ends; home, end, PageUp and PageDown go to the first and last;
/// typing goes by the labels and passes the disabled item. Nothing is
/// selected and the menu stays open.
pub(crate) async fn context_menu_keys(c: &mut Checker) -> Check {
    let before = menu_log(c)?;
    open_context_at(c, point(px(200.), px(40.))).await?;
    // Rename Tab 0, Move Tab Left 1 (disabled), Move Tab Right 2,
    // separator 3, Close Tab 4.
    let keys = [
        ("down", 0),
        ("down", 2),
        ("down", 4),
        ("down", 4),
        ("up", 2),
        ("up", 0),
        ("up", 0),
        ("end", 4),
        ("home", 0),
        ("pagedown", 4),
        ("pageup", 0),
        ("ctrl-n", 2),
        ("ctrl-p", 0),
    ];
    for (key, expected) in keys {
        c.key(key).await?;
        let highlight = menu_highlight(c, Which::Context)?;
        ensure!(highlight == Some(expected), "{key} highlighted {highlight:?}, expected {expected}");
    }
    for (key, expected) in [("m", 2), ("c", 4), ("r", 0)] {
        c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
        c.key(key).await?;
        let highlight = menu_highlight(c, Which::Context)?;
        ensure!(highlight == Some(expected), "typing {key} highlighted {highlight:?}, expected {expected}");
    }
    ensure!(c.layers()? == 1, "a key closed the menu");
    ensure!(menu_log(c)? == before, "a key selected {:?}", &menu_log(c)?[before.len()..]);
    Ok(())
}

/// The spec's scenario: down twice and enter select the second enabled
/// item, tell the owner and close the menu; focus goes back to the
/// button that had it, which the enter doesn't reach.
pub(crate) async fn context_menu_enter_selects(c: &mut Checker) -> Check {
    c.focus("context-opener").await?;
    let asked = c.clicks("context-opener")?;
    let before = menu_log(c)?.len();
    open_context_at(c, point(px(200.), px(40.))).await?;
    c.key("down").await?;
    c.key("down").await?;
    c.key("enter").await?;
    ensure!(c.layers()? == 0 && open_menu(c, Which::Context)?.is_none(), "enter didn't close the menu");
    let log = menu_log(c)?;
    ensure!(log[before..] == ["context:Move Tab Right"], "the owner heard {:?}", &log[before..]);
    ensure!(c.focused_name("context-opener")?, "focus didn't return to the button that had it");
    ensure!(c.clicks("context-opener")? == asked, "the enter reached the button and activated it");
    Ok(())
}

/// Space selects the highlighted item, except while a typeahead search
/// is under way, when it is part of the search (Radix's rule).
pub(crate) async fn context_menu_space_selects(c: &mut Checker) -> Check {
    let before = menu_log(c)?.len();
    open_context_at(c, point(px(200.), px(40.))).await?;
    c.key("m").await?;
    ensure!(menu_highlight(c, Which::Context)? == Some(2), "m didn't highlight Move Tab Right");
    c.key("space").await?;
    ensure!(c.layers()? == 1, "a space during the search closed the menu");
    ensure!(menu_log(c)?.len() == before, "a space during the search selected");
    ensure!(menu_highlight(c, Which::Context)? == Some(2), "a space during the search moved the highlight");
    c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
    c.key("space").await?;
    ensure!(c.layers()? == 0, "space didn't select and close the menu");
    let log = menu_log(c)?;
    ensure!(log[before..] == ["context:Move Tab Right"], "the owner heard {:?}", &log[before..]);
    Ok(())
}

/// The spec's scenario: Escape closes the menu and focus is where it
/// was before; nothing is selected.
pub(crate) async fn context_menu_escape(c: &mut Checker) -> Check {
    c.focus("context-opener").await?;
    let before = menu_log(c)?;
    open_context_at(c, point(px(200.), px(40.))).await?;
    c.key("down").await?;
    c.key("escape").await?;
    ensure!(c.layers()? == 0 && open_menu(c, Which::Context)?.is_none(), "escape didn't close the menu");
    ensure!(c.focused_name("context-opener")?, "focus isn't back on the button that had it");
    ensure!(menu_log(c)? == before, "escape selected {:?}", &menu_log(c)?[before.len()..]);
    Ok(())
}

/// The spec's scenarios: a secondary press on the target opens the menu
/// with its corner at the pointer, and its release 8px away, over the
/// first item, selects nothing and leaves the menu open.
pub(crate) async fn context_menu_press_and_near_release(c: &mut Checker) -> Check {
    let at = center(c.reveal("context-target").await?);
    let before = menu_log(c)?;
    c.button_down(MouseButton::Right, at).await?;
    c.tick().await;
    let bounds = menu_bounds(c, Which::Context)?;
    ensure!(
        close_to(bounds.left(), at.x) && close_to(bounds.top(), at.y),
        "the menu's corner is at {:?}, not the pointer's {at:?}",
        bounds.origin
    );
    let release = point(at.x + px(8.), at.y + px(8.));
    c.button_up(MouseButton::Right, release).await?;
    ensure!(open_menu(c, Which::Context)?.is_some(), "the release within 10px closed the menu");
    ensure!(menu_log(c)? == before, "the release within 10px selected {:?}", &menu_log(c)?[before.len()..]);
    Ok(())
}

/// The spec's scenario: secondary press, a move of more than 10px onto
/// an enabled item, and the release there select it.
pub(crate) async fn context_menu_one_gesture(c: &mut Checker) -> Check {
    let at = center(c.reveal("context-target").await?);
    let before = menu_log(c)?.len();
    c.button_down(MouseButton::Right, at).await?;
    c.tick().await;
    let row = center(entry_bounds(c, Which::Context, 2)?);
    ensure!(row.y - at.y > px(10.), "Move Tab Right at {row:?} is within 10px of the press at {at:?}");
    c.button_move(MouseButton::Right, row).await?;
    let highlight = menu_highlight(c, Which::Context)?;
    ensure!(highlight == Some(2), "moving onto Move Tab Right with the button held highlighted {highlight:?}");
    c.button_up(MouseButton::Right, row).await?;
    ensure!(c.layers()? == 0, "the release on Move Tab Right didn't close the menu");
    let log = menu_log(c)?;
    ensure!(log[before..] == ["context:Move Tab Right"], "the owner heard {:?}", &log[before..]);
    Ok(())
}

/// Moving over an enabled item highlights it, over the disabled one
/// clears the highlight, and a primary click selects.
pub(crate) async fn context_menu_hover_and_click(c: &mut Checker) -> Check {
    open_context_at(c, point(px(200.), px(40.))).await?;
    let before = menu_log(c)?.len();
    let rows = [
        center(entry_bounds(c, Which::Context, 0)?),
        center(entry_bounds(c, Which::Context, 1)?),
        center(entry_bounds(c, Which::Context, 2)?),
    ];
    for (row, expected) in [(rows[0], Some(0)), (rows[1], None), (rows[2], Some(2))] {
        c.hover(row).await?;
        c.tick().await;
        let highlight = menu_highlight(c, Which::Context)?;
        ensure!(highlight == expected, "the pointer at {row:?} highlighted {highlight:?}, expected {expected:?}");
    }
    c.press(rows[2]).await?;
    ensure!(c.layers()? == 0, "the click on Move Tab Right didn't close the menu");
    let log = menu_log(c)?;
    ensure!(log[before..] == ["context:Move Tab Right"], "the owner heard {:?}", &log[before..]);
    Ok(())
}

/// The spec's scenario: a click on the disabled item (or the
/// separator) selects nothing and the menu stays open.
pub(crate) async fn context_menu_disabled_click(c: &mut Checker) -> Check {
    open_context_at(c, point(px(200.), px(40.))).await?;
    let before = menu_log(c)?;
    for (ix, what) in [(1, "the disabled Move Tab Left"), (3, "the separator")] {
        let at = center(entry_bounds(c, Which::Context, ix)?);
        c.press(at).await?;
        ensure!(open_menu(c, Which::Context)?.is_some(), "a click on {what} closed the menu");
        ensure!(menu_log(c)? == before, "a click on {what} selected {:?}", &menu_log(c)?[before.len()..]);
    }
    Ok(())
}

/// The spec's scenario: a press outside closes the menu and the button
/// pressed isn't activated; focus goes back. A secondary press outside,
/// on the menu's own target, closes it and opens nothing. The menu opens
/// clear of the target and the button, so both presses are outside it.
pub(crate) async fn context_menu_outside_press(c: &mut Checker) -> Check {
    let target = center(c.reveal("context-target").await?);
    let behind = center(c.reveal("behind").await?);
    let at = point(px(700.), px(450.));
    c.focus("context-opener").await?;
    open_context_at(c, at).await?;
    let menu = menu_bounds(c, Which::Context)?;
    ensure!(!menu.contains(&target) && !menu.contains(&behind), "the menu {menu:?} covers the target or the button");
    let clicks = c.clicks("behind")?;
    c.press(behind).await?;
    ensure!(c.layers()? == 0, "the outside press didn't close the menu");
    ensure!(c.clicks("behind")? == clicks, "the outside press clicked the button beneath");
    ensure!(c.focused_name("context-opener")?, "focus didn't return to the button that had it");
    open_context_at(c, at).await?;
    c.button_down(MouseButton::Right, target).await?;
    c.button_up(MouseButton::Right, target).await?;
    ensure!(c.layers()? == 0, "the secondary press outside left {} layers open (it reached the target)", c.layers()?);
    ensure!(c.focused_name("context-opener")?, "focus didn't return after the secondary press");
    Ok(())
}
