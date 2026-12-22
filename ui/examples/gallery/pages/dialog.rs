//! The Dialog page.

use crate::*;
use crate::check::*;
use super::select::{selected, trigger_handle};

// ---- the dialog ---------------------------------------------------------------

/// The demo dialog: an input, a select and two buttons, with a close `X`.
/// The stubborn one answers `Dismiss` itself, so Escape and the backdrop
/// leave it open with a warning, and only Discard (or Save) closes it.
pub struct DemoDialog {
    focus: FocusHandle,
    pub name: Entity<TextInput>,
    pub shell: Entity<Select>,
    pub cancel: FocusHandle,
    pub save: FocusHandle,
    pub close: FocusHandle,
    pub discard: FocusHandle,
    pub stubborn: bool,
    pub warned: bool,
    pub dismiss_requests: usize,
    pub saves: usize,
    /// The select trigger's painted bounds, for the pointer checks.
    pub shell_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl EventEmitter<DismissEvent> for DemoDialog {}

impl Focusable for DemoDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FocusStops for DemoDialog {
    /// The body, the footer, then the close button, as in shadcn's markup.
    fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        let mut stops = vec![
            self.name.focus_handle(cx),
            self.shell.focus_handle(cx),
            self.cancel.clone(),
        ];
        if self.warned {
            stops.push(self.discard.clone());
        }
        stops.push(self.save.clone());
        stops.push(self.close.clone());
        stops
    }
}

impl DemoDialog {
    pub(crate) fn new(stubborn: bool, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            name: cx.new(|cx| TextInput::new("", cx).with_placeholder("Profile name").with_name("Name")),
            shell: cx.new(|cx| Select::new(["bash", "fish", "foot"], Some(0), cx).with_name("Shell")),
            cancel: cx.focus_handle(),
            save: cx.focus_handle(),
            close: cx.focus_handle(),
            discard: cx.focus_handle(),
            stubborn,
            warned: false,
            dismiss_requests: 0,
            saves: 0,
            shell_bounds: Rc::default(),
        }
    }

    /// What a dismiss request does: the plain dialog closes, the stubborn
    /// one warns and stays.
    fn request_close(&mut self, cx: &mut Context<Self>) {
        self.dismiss_requests += 1;
        if self.stubborn {
            self.warned = true;
            cx.notify();
        } else {
            cx.emit(DismissEvent);
        }
    }
}

impl Render for DemoDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.ui_theme();
        let field = |name: &'static str, control: gpui::AnyElement| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(div().w(px(64.)).flex_none().text_color(t.muted_foreground).child(name))
                .child(div().flex_1().child(control))
        };
        let shell_bounds = self.shell_bounds.clone();
        let shell = div().child(self.shell.clone()).on_children_prepainted(move |painted, _, _| {
            if let Some(first) = painted.first() {
                shell_bounds.set(Some(*first));
            }
        });
        div()
            .track_focus(&self.focus)
            // The stubborn dialog answers Dismiss itself; the layer's
            // default (closing) never sees it.
            .when(self.stubborn, |d| d.on_action(cx.listener(|this, _: &Dismiss, _, cx| this.request_close(cx))))
            .child(
                Dialog::new("profile-dialog", if self.stubborn { "Unsaved profile" } else { "Edit profile" })
                    .title(if self.stubborn { "Unsaved profile" } else { "Edit profile" })
                    .description("The name shows in the tab strip; the shell starts in new tabs.")
                    .close_focus(&self.close)
                    .on_close(cx.listener(|this, _: &ClickEvent, _, cx| this.request_close(cx)))
                    .child(field("Name", Input::new(&self.name).into_any_element()))
                    .child(field("Shell", shell.into_any_element()))
                    .when(self.warned, |d| {
                        d.child(div().text_color(t.destructive).child("Unsaved changes: discard them to close."))
                    })
                    .footer(
                        Button::new("cancel", "Cancel")
                            .variant(ButtonVariant::Outline)
                            .focus(&self.cancel)
                            .on_click(cx.listener(|this, _, _, cx| this.request_close(cx))),
                    )
                    .when(self.warned, |d| {
                        d.footer(
                            Button::new("discard", "Discard")
                                .variant(ButtonVariant::Destructive)
                                .focus(&self.discard)
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                        )
                    })
                    .footer(Button::new("save", "Save").focus(&self.save).on_click(cx.listener(|this, _, _, cx| {
                        this.saves += 1;
                        cx.emit(DismissEvent);
                    }))),
            )
    }
}


impl Gallery {
    pub(crate) fn dialog_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Dialog", cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(recorded(
                        Button::new("open-dialog", "Open dialog")
                            .focus(&self.handle("open-dialog"))
                            .on_click(cx.listener(|this, _, window, cx| this.open_dialog(false, window, cx))),
                        "open-dialog",
                        &self.records,
                    ))
                    .child(
                        Button::new("open-stubborn", "Open stubborn dialog")
                            .variant(ButtonVariant::Secondary)
                            .focus(&self.handle("open-stubborn"))
                            .on_click(cx.listener(|this, _, window, cx| this.open_dialog(true, window, cx))),
                    )
                    .child(
                        Button::new("open-sticky", "Open sticky dialog")
                            .variant(ButtonVariant::Secondary)
                            .focus(&self.handle("open-sticky"))
                            .on_click(cx.listener(|this, _, window, cx| this.open_sticky_dialog(window, cx))),
                    )
                    .child(self.behind_button("Behind the dialog")),
            )
    }

    /// The plain enabled button the checks press and focus beside the
    /// control under test; the Dialog page draws it behind the dialog, the
    /// Button, Checkbox and Popover pages beside theirs. One page is drawn
    /// at a time, so the name is the same on each.
    pub(crate) fn behind_button(&self, text: &'static str) -> impl IntoElement {
        recorded(
            Button::new("behind", text)
                .variant(ButtonVariant::Ghost)
                .focus(&self.handle("behind"))
                .on_click(self.count("behind")),
            "behind",
            &self.records,
        )
    }
}

pub(crate) async fn dialog_opens_focusing_input(c: &mut Checker) -> Check {
    let dialog = open_dialog(c, false).await?;
    let name = c.read(&dialog, |dialog, _| dialog.name.clone())?;
    let input = c.read(&name, |input, cx| input.focus_handle(cx))?;
    ensure!(c.focused(&input)?, "the dialog's input isn't focused on open");
    c.key("a").await?;
    c.key("b").await?;
    let text = c.with(move |_, _, cx| name.read(cx).text().to_string())?;
    ensure!(text == "ab", "typing into the opened dialog gave {text:?}");
    Ok(())
}

pub(crate) async fn dialog_tab_cycles(c: &mut Checker) -> Check {
    let dialog = open_dialog(c, false).await?;
    let stops = c.with({
        let dialog = dialog.clone();
        move |_, _, cx| {
            let d = dialog.read(cx);
            vec![
                ("name", d.name.focus_handle(cx)),
                ("shell", d.shell.focus_handle(cx)),
                ("cancel", d.cancel.clone()),
                ("save", d.save.clone()),
                ("close", d.close.clone()),
            ]
        }
    })?;
    ensure!(c.focused(&stops[0].1)?, "focus doesn't start on the input");
    for (ix, (name, handle)) in stops.iter().enumerate().skip(1) {
        c.key("tab").await?;
        ensure!(c.focused(handle)?, "tab {ix} didn't reach {name}");
    }
    c.key("tab").await?;
    ensure!(c.focused(&stops[0].1)?, "tab from the last stop didn't wrap to the input");
    c.key("shift-tab").await?;
    ensure!(c.focused(&stops[4].1)?, "shift-tab from the first stop didn't wrap to the close button");
    c.key("shift-tab").await?;
    ensure!(c.focused(&stops[3].1)?, "shift-tab didn't move back to save");
    ensure!(c.modality()? == Modality::Keyboard, "tabbing didn't leave the keyboard modality (no ring)");
    Ok(())
}

pub(crate) async fn dialog_escape_returns_focus(c: &mut Checker) -> Check {
    open_dialog(c, false).await?;
    c.key("escape").await?;
    ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "escape didn't close the dialog");
    ensure!(c.layers()? == 0, "a layer is still open");
    ensure!(c.focused_name("open-dialog")?, "focus didn't return to the opener");
    Ok(())
}

pub(crate) async fn dialog_backdrop_returns_focus(c: &mut Checker) -> Check {
    open_dialog(c, false).await?;
    let viewport = c.viewport()?;
    c.press(backdrop_point(viewport)).await?;
    ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "a backdrop press didn't close the dialog");
    ensure!(c.focused_name("open-dialog")?, "focus didn't return to the opener");
    Ok(())
}

pub(crate) async fn dialog_blocks_press_beneath(c: &mut Checker) -> Check {
    let behind = c.recorded("behind")?;
    let before = c.clicks("behind")?;
    let dialog = open_dialog(c, true).await?;
    c.press(center(behind)).await?;
    ensure!(c.clicks("behind")? == before, "the button beneath the backdrop ran its action");
    let (open, requests) = c.with({
        let dialog = dialog.clone();
        move |gallery, _, cx| (gallery.dialog.is_open(), dialog.read(cx).dismiss_requests)
    })?;
    ensure!(open, "the stubborn dialog closed on a backdrop press");
    ensure!(requests == 1, "the dialog was asked to dismiss {requests} times, not once");
    Ok(())
}

/// Opens the sticky dialog (its slot ignores backdrop presses) from its
/// button with the keyboard and returns the view.
async fn open_sticky(c: &mut Checker) -> Result<Entity<crate::DemoDialog>, Failure> {
    c.focus("open-sticky").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    let view = c.with(|gallery, _, _| gallery.sticky_dialog.view().cloned())?;
    let Some(view) = view else { fail!("enter on open-sticky didn't open the dialog") };
    ensure!(c.layers()? == 1, "the dialog isn't the one open layer ({} open)", c.layers()?);
    Ok(view)
}

pub(crate) async fn sticky_backdrop_press_keeps_it_open(c: &mut Checker) -> Check {
    let behind = c.recorded("behind")?;
    let before = c.clicks("behind")?;
    open_sticky(c).await?;
    let focus = c.with(|_, window, cx| window.focused(cx))?;
    ensure!(focus.is_some(), "nothing has focus in the open dialog");
    let viewport = c.viewport()?;
    c.press(backdrop_point(viewport)).await?;
    ensure!(c.with(|gallery, _, _| gallery.sticky_dialog.is_open())?, "a backdrop press closed the dialog");
    ensure!(c.layers()? == 1, "{} layers open, expected the dialog alone", c.layers()?);
    // Focus stays where it was.
    ensure!(c.with(|_, window, cx| window.focused(cx))? == focus, "the backdrop press moved focus");
    // The backdrop still blocks the pointer.
    c.press(center(behind)).await?;
    ensure!(c.clicks("behind")? == before, "the button beneath the backdrop ran its action");
    ensure!(c.with(|gallery, _, _| gallery.sticky_dialog.is_open())?, "the dialog closed");
    Ok(())
}

pub(crate) async fn sticky_escape_still_closes(c: &mut Checker) -> Check {
    open_sticky(c).await?;
    c.key("escape").await?;
    ensure!(!c.with(|gallery, _, _| gallery.sticky_dialog.is_open())?, "escape didn't close the dialog");
    ensure!(c.layers()? == 0, "a layer is still open");
    ensure!(c.focused_name("open-sticky")?, "focus didn't return to the opener");
    Ok(())
}

pub(crate) async fn sticky_menu_outside_press_closes_menu_only(c: &mut Checker) -> Check {
    let dialog = open_sticky(c).await?;
    let (shell, bounds) = c.read(&dialog, |dialog, _| (dialog.shell.clone(), dialog.shell_bounds.get()))?;
    let Some(trigger) = bounds else { fail!("the dialog's select recorded no painted bounds") };
    c.key("tab").await?;
    c.key("down").await?;
    ensure!(c.layers()? == 2, "the menu didn't open over the dialog");
    // The dialog's own body, in the name row above the select.
    let in_body = Point { x: trigger.origin.x + px(8.), y: trigger.origin.y - px(30.) };
    c.press(in_body).await?;
    ensure!(!is_open(c, &shell)?, "the press in the dialog's body didn't close the menu");
    ensure!(c.with(|gallery, _, _| gallery.sticky_dialog.is_open())?, "the dialog closed with the menu");
    ensure!(c.layers()? == 1, "{} layers open, expected the dialog alone", c.layers()?);
    Ok(())
}

pub(crate) async fn dialog_stubborn(c: &mut Checker) -> Check {
    let dialog = open_dialog(c, true).await?;
    c.key("escape").await?;
    let (open, warned) = c.with({
        let dialog = dialog.clone();
        move |gallery, _, cx| (gallery.dialog.is_open(), dialog.read(cx).warned)
    })?;
    ensure!(open, "escape closed a dialog that handles Dismiss itself");
    ensure!(warned, "the dialog didn't show its warning");
    // Discard is now a stop; it closes the dialog.
    let discard = c.with({
        let dialog = dialog.clone();
        move |_, _, cx| dialog.read(cx).discard.clone()
    })?;
    c.focus_handle(&discard).await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "Discard didn't close the dialog");
    ensure!(c.focused_name("open-stubborn")?, "focus didn't return to the opener");
    Ok(())
}

/// The dialog's select opens a menu above it: escape closes the menu
/// alone, and focus goes back to the select's trigger.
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
