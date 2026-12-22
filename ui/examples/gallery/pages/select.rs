//! The Select page.

use crate::*;
use crate::check::*;

/// The shells the gallery's select offers: `zsh` is disabled.
pub(crate) fn shells() -> Vec<SelectOption> {
    vec!["bash".into(), "fish".into(), "foot".into(), SelectOption::new("zsh").disabled(true), "nu".into()]
}

impl Gallery {
    pub(crate) fn selects_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Select", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().w(px(220.)).child(recorded(self.shell.clone(), "shell", &self.records)))
                    .child(div().w(px(220.)).child(self.editor.clone()))
                    .child(div().w(px(160.)).child(self.off.clone())),
            )
    }
}

/// Space on a select's trigger and in its menu goes through the
/// select's own key handling, which must count as keyboard input too.
pub(crate) async fn select_space_keyboard_modality(c: &mut Checker) -> Check {
    let at = center(c.recorded("behind")?);
    c.press(at).await?;
    let shell = shell_focused(c).await?;
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(is_open(c, &shell)?, "space didn't open the menu");
    ensure!(c.modality()? == Modality::Keyboard, "space on the trigger didn't count as keyboard input");
    c.press(at).await?;
    ensure!(!is_open(c, &shell)?, "the outside press didn't close the menu");
    let trigger = trigger_handle(c, &shell)?;
    ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
    ensure!(c.modality()? == Modality::Pointer, "the outside press didn't set the pointer modality");
    c.key("down").await?;
    c.press(at).await?;
    // Opened by key, closed by the pointer; now a pick by space.
    c.key("space").await?;
    c.key_up("space").await?;
    c.key("down").await?;
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(!is_open(c, &shell)?, "space in the menu didn't pick");
    ensure!(selected(c, &shell)? == Some(1), "space didn't pick fish");
    ensure!(c.modality()? == Modality::Keyboard, "a pick by space didn't count as keyboard input");
    Ok(())
}

/// Focuses the gallery's shell select, with `bash` selected.
async fn shell_focused(c: &mut Checker) -> Result<Entity<Select>, Failure> {
    let shell = c.with(|gallery, _, cx| {
        gallery.shell.update(cx, |select, cx| select.set_selected(Some(0), cx));
        gallery.shell.clone()
    })?;
    let handle = trigger_handle(c, &shell)?;
    c.focus_handle(&handle).await?;
    Ok(shell)
}

fn trigger_handle(c: &mut Checker, select: &Entity<Select>) -> Result<FocusHandle, Failure> {
    c.read(select, |select, cx| select.focus_handle(cx))
}

fn selected(c: &mut Checker, select: &Entity<Select>) -> Result<Option<usize>, Failure> {
    let select = select.clone();
    c.with(move |_, _, cx| select.read(cx).selected())
}

fn changes(c: &mut Checker) -> Result<Vec<usize>, Failure> {
    c.with(|gallery, _, _| gallery.shell_changes.clone())
}

pub(crate) async fn select_opens_on_down(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    c.key("down").await?;
    ensure!(is_open(c, &shell)?, "down didn't open the menu");
    ensure!(c.layers()? == 1, "the menu isn't a layer");
    ensure!(highlighted(c, &shell)? == Some(0), "the selection (bash) isn't highlighted");
    Ok(())
}

/// The closed trigger's key table, as in Radix: enter, space, up and
/// down open the menu on the selected option; left, right, home and end
/// do nothing (no menu, no change, focus stays on the trigger). The
/// selection is fish, so "on the selected option" isn't the first one.
pub(crate) async fn select_closed_trigger_keys(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    c.with(|gallery, _, cx| gallery.shell.update(cx, |select, cx| select.set_selected(Some(1), cx)))?;
    let trigger = trigger_handle(c, &shell)?;
    let before = changes(c)?;
    for (key, opens) in [
        ("enter", true),
        ("space", true),
        ("up", true),
        ("down", true),
        ("left", false),
        ("right", false),
        ("home", false),
        ("end", false),
    ] {
        c.focus_handle(&trigger).await?;
        c.key(key).await?;
        let open = is_open(c, &shell)?;
        ensure!(open == opens, "{key}: the menu is {}", if open { "open" } else { "closed" });
        if opens {
            let highlight = highlighted(c, &shell)?;
            ensure!(highlight == Some(1), "{key}: the menu highlights {highlight:?}, not the selection (fish)");
            c.key("escape").await?;
            ensure!(!is_open(c, &shell)?, "escape after {key} didn't close the menu");
        } else {
            ensure!(c.focused(&trigger)?, "{key} moved focus off the trigger");
        }
        ensure!(selected(c, &shell)? == Some(1), "{key} changed the selection");
        ensure!(changes(c)? == before, "{key}: the owner heard {:?}", &changes(c)?[before.len()..]);
    }
    Ok(())
}

/// Radix's pointer: the trigger opens on the press, and a release that
/// didn't move (over the trigger) leaves the menu open on the selection.
/// A second press, on the trigger the menu's layer now covers, is an
/// outside press: it closes the menu and doesn't reopen it.
pub(crate) async fn select_press_opens_and_release_on_trigger_stays(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?;
    let at = center(c.recorded("shell")?);
    c.press(at).await?;
    ensure!(is_open(c, &shell)?, "a press and release on the trigger didn't leave the menu open");
    ensure!(highlighted(c, &shell)? == Some(0), "the menu doesn't highlight the selection (bash)");
    c.press(at).await?;
    ensure!(!is_open(c, &shell)?, "a press on the trigger of an open menu didn't close it");
    ensure!(c.layers()? == 0, "{} layers open after the second press", c.layers()?);
    ensure!(selected(c, &shell)? == Some(0) && changes(c)? == before, "the presses changed the selection");
    let trigger = trigger_handle(c, &shell)?;
    ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
    Ok(())
}

/// One gesture: press on the trigger, drag onto foot, release. The
/// row is found first with the menu opened by key, since a search by
/// hovering would need the button up.
pub(crate) async fn select_press_drag_release_picks(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?.len();
    let trigger = c.recorded("shell")?;
    c.key("down").await?;
    let row = c.option_row(&shell, trigger, 2).await?;
    c.key("escape").await?;
    ensure!(!is_open(c, &shell)?, "escape didn't close the menu opened to find the row");
    c.drag(center(trigger), row).await?;
    ensure!(!is_open(c, &shell)?, "the release over foot didn't close the menu");
    ensure!(selected(c, &shell)? == Some(2), "the gesture didn't pick foot");
    let changes = changes(c)?;
    ensure!(changes[before..] == [2], "the owner heard {:?}", &changes[before..]);
    let handle = trigger_handle(c, &shell)?;
    ensure!(c.focused(&handle)?, "focus didn't return to the trigger");
    Ok(())
}

/// The gesture dragged off the menu onto a button and released there:
/// the menu closes without a change, and the button isn't clicked. As
/// in Radix, the same goes for a release over the trigger itself once
/// the pointer moved more than 10px.
pub(crate) async fn select_drag_off_and_release_closes(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?;
    let clicks = c.clicks("behind")?;
    let bounds = c.recorded("shell")?;
    let behind = center(c.recorded("behind")?);
    c.drag(center(bounds), behind).await?;
    ensure!(!is_open(c, &shell)?, "the release away from the menu didn't close it");
    ensure!(selected(c, &shell)? == Some(0) && changes(c)? == before, "the release changed the selection");
    ensure!(c.clicks("behind")? == clicks, "the release clicked the button under it");
    // Along the trigger, well past 10px, and released on it.
    let y = bounds.center().y;
    let (from, to) = (point(bounds.left() + px(8.), y), point(bounds.right() - px(8.), y));
    ensure!(to.x - from.x > px(20.), "the trigger is too narrow to drag along");
    c.drag(from, to).await?;
    ensure!(!is_open(c, &shell)?, "a dragged release over the trigger didn't close the menu");
    ensure!(selected(c, &shell)? == Some(0) && changes(c)? == before, "the release changed the selection");
    Ok(())
}

/// While the menu is open its layer blocks the pointer outside it: a
/// press on a button only closes the menu (Radix's
/// `disableOutsidePointerEvents`).
pub(crate) async fn select_outside_press_reaches_nothing(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    c.key("down").await?;
    ensure!(is_open(c, &shell)?, "down didn't open the menu");
    let before = c.clicks("behind")?;
    let at = center(c.recorded("behind")?);
    c.press(at).await?;
    ensure!(!is_open(c, &shell)?, "the outside press didn't close the menu");
    ensure!(c.clicks("behind")? == before, "the outside press clicked the button beneath");
    let trigger = trigger_handle(c, &shell)?;
    ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
    ensure!(!c.focused_name("behind")?, "the button beneath took focus");
    Ok(())
}

pub(crate) async fn select_nav_skips_disabled(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    c.key("down").await?;
    // bash, fish, foot, zsh (disabled), nu
    for (key, expected) in [("down", 1), ("down", 2), ("down", 4), ("down", 4), ("home", 0), ("end", 4), ("up", 2)] {
        c.key(key).await?;
        let highlight = highlighted(c, &shell)?;
        ensure!(highlight == Some(expected), "{key} highlighted {highlight:?}, expected {expected}");
    }
    Ok(())
}

pub(crate) async fn select_enter_picks(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?.len();
    c.key("down").await?;
    c.key("down").await?;
    ensure!(highlighted(c, &shell)? == Some(1), "down didn't highlight fish");
    c.key("enter").await?;
    ensure!(!is_open(c, &shell)?, "enter didn't close the menu");
    ensure!(selected(c, &shell)? == Some(1), "fish isn't selected");
    let changes = changes(c)?;
    ensure!(changes.len() == before + 1 && changes.last() == Some(&1), "the owner heard {:?}", &changes[before..]);
    let trigger = trigger_handle(c, &shell)?;
    ensure!(c.focused(&trigger)?, "the trigger isn't focused after the pick");
    Ok(())
}

pub(crate) async fn select_enter_keyup(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    c.key("down").await?;
    c.key("enter").await?;
    ensure!(!is_open(c, &shell)?, "enter didn't close the menu");
    if !c.key_up("enter").await? {
        return Err(Failure::Skip(NO_KEY_UP.to_string()));
    }
    ensure!(!is_open(c, &shell)?, "the enter key-up reopened the menu through a keyboard click");
    ensure!(c.layers()? == 0, "a layer is open after the key-up");
    Ok(())
}

pub(crate) async fn select_rechoose_same(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?;
    c.key("down").await?;
    let trigger = c.recorded("shell")?;
    let at = c.option_row(&shell, trigger, 0).await?;
    c.press(at).await?;
    ensure!(!is_open(c, &shell)?, "clicking the selected option didn't close the menu");
    ensure!(selected(c, &shell)? == Some(0), "the selection changed");
    ensure!(changes(c)? == before, "the owner was told of a change");
    Ok(())
}

pub(crate) async fn select_escape(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?;
    c.key("down").await?;
    c.key("down").await?;
    c.key("escape").await?;
    ensure!(!is_open(c, &shell)?, "escape didn't close the menu");
    ensure!(selected(c, &shell)? == Some(0), "escape changed the selection");
    ensure!(changes(c)? == before, "the owner was told of a change");
    let trigger = trigger_handle(c, &shell)?;
    ensure!(c.focused(&trigger)?, "the trigger isn't focused after escape");
    Ok(())
}

pub(crate) async fn select_typeahead_open(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    c.key("down").await?;
    c.key("f").await?;
    ensure!(highlighted(c, &shell)? == Some(1), "f didn't highlight fish");
    c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
    c.key("f").await?;
    ensure!(highlighted(c, &shell)? == Some(2), "f again, later, didn't cycle to foot");
    c.key("escape").await?;
    Ok(())
}

pub(crate) async fn select_typeahead_closed(c: &mut Checker) -> Check {
    let shell = shell_focused(c).await?;
    let before = changes(c)?.len();
    c.key("f").await?;
    ensure!(!is_open(c, &shell)?, "typing opened the menu");
    ensure!(selected(c, &shell)? == Some(1), "f didn't select fish");
    c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
    c.key("f").await?;
    ensure!(selected(c, &shell)? == Some(2), "f again, later, didn't select foot");
    let changes = changes(c)?;
    ensure!(changes[before..] == [1, 2], "the owner heard {:?}", &changes[before..]);
    Ok(())
}

pub(crate) async fn select_in_dialog_escape(c: &mut Checker) -> Check {
    let dialog = open_dialog(c, false).await?;
    let shell = c.read(&dialog, |dialog, _| dialog.shell.clone())?;
    c.key("tab").await?;
    let trigger = trigger_handle(c, &shell)?;
    ensure!(c.focused(&trigger)?, "tab didn't reach the dialog's select");
    c.key("down").await?;
    ensure!(is_open(c, &shell)?, "down didn't open the menu in the dialog");
    ensure!(c.layers()? == 2, "the menu isn't a second layer ({} open)", c.layers()?);
    c.key("escape").await?;
    ensure!(!is_open(c, &shell)?, "escape didn't close the menu");
    ensure!(c.with(|gallery, _, _| gallery.dialog.is_open())?, "escape closed the dialog too");
    ensure!(c.layers()? == 1, "the dialog isn't the one layer left");
    ensure!(c.focused(&trigger)?, "focus didn't return to the select's trigger");
    c.key("escape").await?;
    ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "a second escape didn't close the dialog");
    Ok(())
}

pub(crate) async fn select_in_dialog_backdrop(c: &mut Checker) -> Check {
    let dialog = open_dialog(c, false).await?;
    let shell = c.read(&dialog, |dialog, _| dialog.shell.clone())?;
    c.key("tab").await?;
    c.key("down").await?;
    ensure!(c.layers()? == 2, "the menu didn't open over the dialog");
    let viewport = c.viewport()?;
    c.press(backdrop_point(viewport)).await?;
    ensure!(!is_open(c, &shell)?, "the backdrop press didn't close the menu");
    ensure!(c.with(|gallery, _, _| gallery.dialog.is_open())?, "the backdrop press closed the dialog too");
    ensure!(c.layers()? == 1, "{} layers open, expected the dialog alone", c.layers()?);
    Ok(())
}

pub(crate) async fn select_in_dialog_option_press(c: &mut Checker) -> Check {
    let dialog = open_dialog(c, false).await?;
    let (shell, bounds) = c.read(&dialog, |dialog, _| (dialog.shell.clone(), dialog.shell_bounds.get()))?;
    let Some(trigger_bounds) = bounds else { fail!("the dialog's select recorded no painted bounds") };
    c.key("tab").await?;
    c.key("down").await?;
    let trigger = trigger_handle(c, &shell)?;
    let at = c.option_row(&shell, trigger_bounds, 2).await?;
    c.press(at).await?;
    ensure!(!is_open(c, &shell)?, "the press didn't close the menu");
    ensure!(selected(c, &shell)? == Some(2), "foot wasn't chosen");
    ensure!(c.with(|gallery, _, _| gallery.dialog.is_open())?, "the dialog closed");
    ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
    Ok(())
}
