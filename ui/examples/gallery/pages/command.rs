//! The Command page.

use crate::*;
use crate::check::*;

/// The command list the gallery shows, inline and in its hosts. Items are
/// numbered across the groups: New Tab 0, Close Tab 1, Split Right 2, Split
/// Down 3, Attach 4 (disabled), Reload Config 5. A separator sits between
/// each two groups, as shadcn's demo puts `<CommandSeparator />` there.
pub(crate) fn command_groups() -> Vec<CommandGroup> {
    vec![
        CommandGroup::new(
            "Tabs",
            [CommandItem::new("New Tab").shortcut("ctrl-shift-t"), CommandItem::new("Close Tab").shortcut("ctrl-shift-w")],
        ),
        CommandGroup::new(
            "Panes",
            [
                CommandItem::new("Split Right").detail("a zone to the right"),
                CommandItem::new("Split Down").detail("a zone below"),
                CommandItem::new("Attach").detail("no detached session").disabled(true),
            ],
        )
        .separator(true),
        CommandGroup::unnamed(["Reload Config"]).separator(true),
    ]
}

// ---- command hosts ------------------------------------------------------------

/// Where a [`CommandHost`] shows its command list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chrome {
    Dialog,
    Popover,
}

/// A managed view around a [`Command`]: in a dialog or in a popover. It
/// turns `Cancelled` into its own dismissal, and on `Confirmed` closes
/// first, then records the item.
pub struct CommandHost {
    focus: FocusHandle,
    pub command: Entity<Command>,
    chrome: Chrome,
    confirmed: Confirmed,
    _subscription: Subscription,
}

impl EventEmitter<DismissEvent> for CommandHost {}

impl Focusable for CommandHost {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FocusStops for CommandHost {
    fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        vec![self.command.focus_handle(cx)]
    }
}

impl CommandHost {
    pub(crate) fn new(chrome: Chrome, confirmed: Confirmed, cx: &mut Context<Self>) -> Self {
        let command = cx.new(|cx| Command::new(command_groups(), cx).with_name("Commands", cx));
        let subscription = cx.subscribe(&command, |this, command, event: &CommandEvent, cx| match event {
            CommandEvent::Confirmed(ix) => {
                let label = command.read(cx).item(*ix).map(|item| item.label.to_string());
                // Close before acting on the item.
                cx.emit(DismissEvent);
                if let Some(label) = label {
                    this.confirmed.borrow_mut().push(label);
                }
            }
            CommandEvent::Cancelled => cx.emit(DismissEvent),
            // This list takes no item menus.
            CommandEvent::ItemMenu { .. } => {}
        });
        Self { focus: cx.focus_handle(), command, chrome, confirmed, _subscription: subscription }
    }
}

impl Render for CommandHost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let panel = match self.chrome {
            Chrome::Dialog => Dialog::new("command-dialog", "Run a command")
                .title("Run a command")
                .description("Type to filter; enter runs the highlighted command.")
                .child(self.command.clone())
                .into_any_element(),
            Chrome::Popover => PopoverContent::new("command-popover", "Run a command").p_0().child(self.command.clone()).into_any_element(),
        };
        div().track_focus(&self.focus).child(panel)
    }
}

impl Gallery {
    pub(crate) fn command_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        div().flex().flex_col().gap_3().child(heading("Command (inline)", cx)).child(recorded(
            div()
                .w(px(420.))
                .rounded(t.radius_md())
                .border_1()
                .border_color(t.border)
                .shadow_sm()
                .child(self.command.clone()),
            "command",
            &self.records,
        ))
    }

    /// The command list in a dialog and in a popover.
    pub(crate) fn command_hosts_section(&self, cx: &mut Context<Self>) -> Div {
        let confirmed = self.confirmed.clone();
        let trigger_handle = self.handle("command-popover");
        let count = self.count("command-popover");
        let command_popover = Popover::new(
            "command-popover",
            move |trigger| {
                let toggle = trigger.on_click();
                Button::new("command-popover-trigger", "Command popover")
                    .variant(ButtonVariant::Outline)
                    .focus(&trigger_handle)
                    .on_click(move |event, window, cx| {
                        count(event, window, cx);
                        toggle(event, window, cx);
                    })
            },
            move |_, cx| cx.new(|cx| CommandHost::new(Chrome::Popover, confirmed.clone(), cx)),
        );
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(
                Button::new("open-command-dialog", "Command dialog")
                    .variant(ButtonVariant::Secondary)
                    .focus(&self.handle("open-command-dialog"))
                    .on_click(cx.listener(|this, _, window, cx| this.open_command_dialog(window, cx))),
            )
            .child(recorded(command_popover, "command-popover", &self.records))
    }
}

pub(crate) async fn command_focused(c: &mut Checker) -> Result<Entity<brindle_ui::Command>, Failure> {
    let command = c.with(|gallery, _, cx| {
        gallery.command.update(cx, |command, cx| command.set_query("", cx));
        gallery.command.clone()
    })?;
    let handle = c.read(&command, |command, cx| command.focus_handle(cx))?;
    c.focus_handle(&handle).await?;
    Ok(command)
}

pub(crate) async fn command_filter(c: &mut Checker) -> Check {
    let command = command_focused(c).await?;
    for key in ["s", "p", "r"] {
        c.key(key).await?;
    }
    let (query, matches, highlighted) = c.with(move |_, _, cx| {
        let command = command.read(cx);
        (command.query(cx), command.rows().matches().to_vec(), command.highlighted())
    })?;
    ensure!(query == "spr", "the filter reads {query:?}");
    ensure!(matches == [2], "the matches are {matches:?}, expected Split Right alone");
    ensure!(highlighted == Some(2), "Split Right isn't highlighted");
    Ok(())
}

pub(crate) async fn command_nothing_matches(c: &mut Checker) -> Check {
    let command = command_focused(c).await?;
    for key in ["z", "z", "z"] {
        c.key(key).await?;
    }
    let (empty, rows) = c.with(move |_, _, cx| {
        let rows = command.read(cx).rows();
        (rows.is_empty(), rows.rows().len())
    })?;
    ensure!(empty && rows == 0, "nothing should match, but {rows} rows are listed");
    Ok(())
}

pub(crate) async fn command_wraps(c: &mut Checker) -> Check {
    let command = command_focused(c).await?;
    let read = |c: &mut Checker| {
        let command = command.clone();
        c.with(move |_, _, cx| command.read(cx).highlighted())
    };
    ensure!(read(c)? == Some(0), "the first item isn't highlighted at the start");
    // 0 New Tab, 1 Close Tab, 2 Split Right, 3 Split Down, 4 Attach (disabled), 5 Reload Config.
    for (key, expected) in [("down", 1), ("down", 2), ("down", 3), ("down", 5), ("down", 0), ("up", 5), ("ctrl-p", 3), ("ctrl-n", 5)] {
        c.key(key).await?;
        let highlight = read(c)?;
        ensure!(highlight == Some(expected), "{key} highlighted {highlight:?}, expected {expected}");
    }
    Ok(())
}

/// Replaces the inline command list's items, naming the item to keep
/// highlighted by its key (its label), and reads back the filter text
/// and the highlighted item.
pub(crate) fn command_replace(
    c: &mut Checker,
    command: &Entity<brindle_ui::Command>,
    items: &[&str],
    keep: Option<&str>,
) -> Result<(String, Option<usize>), Failure> {
    let groups = vec![brindle_ui::CommandGroup::unnamed(items.iter().copied())];
    let keep = keep.map(brindle_ui::ItemKey::from);
    let command = command.clone();
    c.with(move |_, _, cx| {
        command.update(cx, |command, cx| command.set_groups(groups, keep, cx));
        (command.read(cx).query(cx), command.read(cx).highlighted())
    })
}

/// The spec's "Items replaced": `alpha`, `beta` and `gamma` with `beta`
/// highlighted, replaced by `alpha`, `beta`, `delta` and `gamma` naming
/// `beta`: it is still highlighted and the filter text is unchanged.
pub(crate) async fn command_items_replaced(c: &mut Checker) -> Check {
    let command = command_focused(c).await?;
    let result = command_items_replaced_in(c, &command).await;
    let groups = crate::command_groups();
    c.with(move |_, _, cx| command.update(cx, |command, cx| command.set_groups(groups, None, cx)))?;
    result
}

pub(crate) async fn command_items_replaced_in(c: &mut Checker, command: &Entity<brindle_ui::Command>) -> Check {
    command_replace(c, command, &["alpha", "beta", "gamma"], None)?;
    c.key("down").await?;
    let highlighted = c.read(command, |command, _| command.highlighted())?;
    ensure!(highlighted == Some(1), "down highlighted {highlighted:?}, expected beta (1)");
    let (query, highlighted) = command_replace(c, command, &["alpha", "beta", "delta", "gamma"], Some("beta"))?;
    ensure!(highlighted == Some(1), "beta isn't highlighted after the items were replaced: {highlighted:?}");
    ensure!(query.is_empty(), "the filter text changed to {query:?}");
    Ok(())
}

/// The spec's "Named item filtered out": with the filter `ga`, replacing
/// the items and naming `beta`, which doesn't match, highlights the
/// first item matching `ga`.
pub(crate) async fn command_named_item_filtered_out(c: &mut Checker) -> Check {
    let command = command_focused(c).await?;
    let result = command_named_item_filtered_out_in(c, &command).await;
    let groups = crate::command_groups();
    c.with(move |_, _, cx| {
        command.update(cx, |command, cx| {
            command.set_groups(groups, None, cx);
            command.set_query("", cx);
        })
    })?;
    result
}

pub(crate) async fn command_named_item_filtered_out_in(c: &mut Checker, command: &Entity<brindle_ui::Command>) -> Check {
    command_replace(c, command, &["alpha", "beta", "gamma"], None)?;
    for key in ["g", "a"] {
        c.key(key).await?;
    }
    let (query, highlighted) = command_replace(c, command, &["alpha", "beta", "delta", "gamma"], Some("beta"))?;
    ensure!(query == "ga", "the filter text changed to {query:?}");
    ensure!(highlighted == Some(3), "gamma (3) isn't highlighted under `ga`: {highlighted:?}");
    Ok(())
}

/// Reads the inline command list's pixels: the line under the filter
/// is drawn, and the highlighted row's background reaches across the
/// list to the group's padding at the right, not just past its text,
/// while the padding at the left stays clear.
pub(crate) async fn command_rows_fill_the_width(c: &mut Checker) -> Check {
    let command = c.with(|gallery, _, cx| {
        gallery.command.update(cx, |command, cx| command.set_query("", cx));
        gallery.command.clone()
    })?;
    ensure!(c.read(&command, |command, _| command.highlighted())? == Some(0), "New Tab isn't highlighted");
    let (popover, accent, border) = c.with(|_, _, cx| {
        let t = cx.ui_theme();
        (t.popover, t.accent, t.border)
    })?;
    let (accent, border, panel) = (over(accent, popover), over(border, popover), over(popover, popover));
    let close = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
    let frame = c.reveal("command").await?;
    // The frame's 1px border, then the filter row: h-9 with a 1px
    // border at its bottom.
    let under_filter = point(frame.center().x, frame.top() + px(1. + 35.5));
    let line = c.pixel(under_filter).await?;
    ensure!(close(line, border), "no border under the filter: {line:?} at {under_filter:?}, the border is {border:?}");
    // Down the list, near the right edge and inside the left padding.
    let (right, left) = (frame.right() - px(10.), frame.left() + px(3.));
    let ys: Vec<Pixels> = (0..40).map(|step| frame.top() + px(40. + 2. * step as f32)).collect();
    let points: Vec<_> = ys.iter().flat_map(|&y| [point(right, y), point(left, y)]).collect();
    let shown = c.pixels(&points).await?;
    for (at, colour) in points.iter().zip(&shown).skip(1).step_by(2) {
        ensure!(!close(*colour, accent) || accent == panel, "the highlight reaches into the group's padding at {at:?}");
    }
    let highlight_right = shown.iter().step_by(2).any(|colour| close(*colour, accent));
    ensure!(highlight_right, "the highlighted row's background doesn't reach the list's right side (x = {right:?})");
    Ok(())
}

/// Reads the inline command list's pixels: below the highlighted New
/// Tab, the separator between Tabs and Panes is a thin line in the
/// border colour that reaches into the groups' padding at both sides
/// (shadcn's `-mx-1`), where the highlight stops short.
pub(crate) async fn command_separator_spans_the_list(c: &mut Checker) -> Check {
    let command = c.with(|gallery, _, cx| {
        gallery.command.update(cx, |command, cx| command.set_query("", cx));
        gallery.command.clone()
    })?;
    let rows = c.read(&command, |command, _| command.rows().rows().to_vec())?;
    ensure!(rows.contains(&brindle_ui::CommandRow::Separator(1)), "no separator is listed above Panes: {rows:?}");
    ensure!(c.read(&command, |command, _| command.highlighted())? == Some(0), "New Tab isn't highlighted");
    let (popover, accent, border) = c.with(|_, _, cx| {
        let t = cx.ui_theme();
        (t.popover, t.accent, t.border)
    })?;
    let (accent, border, panel) = (over(accent, popover), over(border, popover), over(popover, popover));
    let close = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
    let frame = c.reveal("command").await?;
    // Every device row from below the filter's line (the frame's 1px
    // border, then h-9 with its own border at the bottom), at the
    // list's centre and 3px in from each side of the frame: 2px into
    // the groups' 4px p-1.
    let scale = c.scale;
    let top = frame.top() + px(1. + 36. + 1.);
    let ys: Vec<Pixels> = (0..(200. * scale) as usize).map(|step| top + px(step as f32 / scale)).collect();
    let (left, centre, right) = (frame.left() + px(3.), frame.center().x, frame.right() - px(3.));
    let points: Vec<_> = ys.iter().flat_map(|&y| [point(left, y), point(centre, y), point(right, y)]).collect();
    let shown = c.pixels(&points).await?;
    let lines: Vec<&[[u8; 3]]> = shown.chunks(3).collect();
    let Some(highlight) = lines.iter().position(|line| close(line[1], accent)) else {
        fail!("the highlighted New Tab wasn't found at x = {centre:?} below {top:?}")
    };
    let border_across = |line: &&[[u8; 3]]| line.iter().all(|&colour| close(colour, border));
    let found = lines.iter().enumerate().skip(highlight).find(|(_, line)| border_across(line));
    let Some((at, _)) = found else {
        let seen: Vec<_> = lines[highlight..]
            .iter()
            .map(|line| line[1])
            .filter(|&colour| !close(colour, panel) && !close(colour, accent))
            .take(8)
            .collect();
        fail!(
            "below New Tab no device row is the border colour {border:?} at both sides and the centre; colours at the centre other than the panel's: {seen:?}"
        )
    };
    // A line, not a box: 2px above and below it, the groups' padding
    // shows the panel.
    let margin = (2. * scale).round() as usize;
    let (above, below) = (at.checked_sub(margin).and_then(|row| lines.get(row)), lines.get(at + margin));
    for (side, line) in [("above", above), ("below", below)] {
        let colour = line.map(|line| line[1]);
        ensure!(
            colour.is_some_and(|colour| close(colour, panel)),
            "2px {side} the separator at {:?} the centre is {colour:?}, not the panel {panel:?}",
            ys[at]
        );
    }
    Ok(())
}

pub(crate) async fn command_enter_and_escape_inline(c: &mut Checker) -> Check {
    command_focused(c).await?;
    for key in ["s", "p", "r"] {
        c.key(key).await?;
    }
    c.key("enter").await?;
    let log = c.with(|gallery, _, _| gallery.command_log.clone())?;
    ensure!(log.last().map(String::as_str) == Some("confirmed:Split Right"), "enter reported {:?}", log.last());
    c.key("escape").await?;
    let log = c.with(|gallery, _, _| gallery.command_log.clone())?;
    ensure!(log.last().map(String::as_str) == Some("cancelled"), "escape reported {:?}", log.last());
    ensure!(c.layers()? == 0, "an inline command list opened a layer");
    Ok(())
}

/// G24: shift-F10 on the inline list's highlighted item (Close Tab,
/// one down) tells the gallery, which opens its context menu for it,
/// focused and highlighting nothing; escape closes it, and focus goes
/// back to the filter.
pub(crate) async fn command_item_menu_by_key(c: &mut Checker) -> Check {
    let command = command_focused(c).await?;
    c.key("down").await?;
    c.key("shift-f10").await?;
    let log = c.with(|gallery, _, _| gallery.command_log.clone())?;
    ensure!(log.last().map(String::as_str) == Some("menu:Close Tab"), "shift-f10 reported {:?}", log.last());
    let open = c.with(|gallery, _, cx| gallery.context_menu.read(cx).is_open())?;
    ensure!(open, "the item's menu didn't open");
    c.key("escape").await?;
    let open = c.with(|gallery, _, cx| gallery.context_menu.read(cx).is_open())?;
    ensure!(!open, "escape didn't close the item's menu");
    let filter = c.read(&command, |command, cx| command.focus_handle(cx))?;
    ensure!(c.focused(&filter)?, "focus didn't go back to the filter");
    Ok(())
}

pub(crate) async fn command_dialog(c: &mut Checker) -> Check {
    c.focus("open-command-dialog").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    let host = c.with(|gallery, _, _| gallery.command_dialog.view().cloned())?;
    let Some(host) = host else { fail!("enter didn't open the command dialog") };
    let command = c.read(&host, |host, _| host.command.clone())?;
    let filter = c.read(&command, |command, cx| command.focus_handle(cx))?;
    ensure!(c.focused(&filter)?, "the command's filter isn't focused in the dialog");
    c.key("c").await?;
    c.key("l").await?;
    let query = c.with({
        let command = command.clone();
        move |_, _, cx| command.read(cx).query(cx)
    })?;
    ensure!(query == "cl", "typing gave {query:?}");
    c.key("escape").await?;
    ensure!(!c.with(|gallery, _, _| gallery.command_dialog.is_open())?, "escape (Cancelled) didn't close the dialog");
    ensure!(c.focused_name("open-command-dialog")?, "focus didn't return to the opener");
    // Again, confirming this time.
    let before = c.with(|gallery, _, _| gallery.confirmed.borrow().len())?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.with(|gallery, _, _| gallery.command_dialog.is_open())?, "enter didn't reopen the command dialog");
    for key in ["s", "p", "r"] {
        c.key(key).await?;
    }
    c.key("enter").await?;
    ensure!(!c.with(|gallery, _, _| gallery.command_dialog.is_open())?, "enter didn't close the dialog");
    let confirmed = c.with(|gallery, _, _| gallery.confirmed.borrow().clone())?;
    ensure!(confirmed.len() == before + 1 && confirmed.last().map(String::as_str) == Some("Split Right"), "the host recorded {confirmed:?}");
    if c.key_up("enter").await? {
        ensure!(!c.with(|gallery, _, _| gallery.command_dialog.is_open())?, "the enter key-up reopened the dialog");
    }
    Ok(())
}

/// gpui's keyboard click fires on key-up for whatever is focused then.
/// Enter in the command (key-down) confirms, the host closes and focus
/// returns to the opener button; the key-up must not click it open again.
pub(crate) async fn command_popover_hazard(c: &mut Checker) -> Check {
    c.focus("command-popover").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.layers()? == 1, "enter on the trigger didn't open the command popover ({} layers)", c.layers()?);
    ensure!(!c.focused_name("command-popover")?, "focus stayed on the trigger instead of the filter");
    for key in ["s", "p", "r"] {
        c.key(key).await?;
    }
    let before = c.with(|gallery, _, _| gallery.confirmed.borrow().len())?;
    c.key("enter").await?;
    let confirmed = c.with(|gallery, _, _| gallery.confirmed.borrow().clone())?;
    ensure!(confirmed.len() == before + 1, "enter didn't confirm ({confirmed:?})");
    ensure!(c.layers()? == 0, "the host didn't close on Confirmed");
    ensure!(c.focused_name("command-popover")?, "focus didn't return to the trigger");
    if !c.key_up("enter").await? {
        return Err(Failure::Skip(NO_KEY_UP.to_string()));
    }
    c.tick().await;
    ensure!(c.layers()? == 0, "the enter key-up clicked the trigger and reopened the popover");
    Ok(())
}
