//! The settings dialog's Remotes section, the view half (OpenSpec change
//! `remotes-named`): the list of `[remotes.<name>]` tables as an `ItemGroup`
//! listbox of `Item` options (the approved gap G34, `ui/README.md`), an
//! `Empty` when there are none, an editor of `Field`s (inputs, selects and a
//! `Switch`), and `Alert`s for the delete question, the in-use refusal and
//! the rename warning. It composes `brindle-ui` components and sets no
//! styling of its own (`design R5`).
//!
//! The state and every rule are in [`super::remotes`].

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement, SharedString, StatefulInteractiveElement as _, Styled, Window,
    div, px,
};

use brindle_ui::{
    Alert, AlertVariant, Badge, ButtonVariant, Empty, Field as UiField, FieldDescription, FieldError, FieldLabel,
    FieldOrientation, HitTargetExt as _, Input, Item, ItemGroup, ItemOption, ItemSize, ItemVariant, Select,
    SelectEvent, SelectOption, Switch, TextInput, TextInputEvent, option_keyed,
};

use super::remotes::{Field, RemoteEditor, SELECT_FIELDS, TEXT_FIELDS, rename_warning};
use super::var_list::ListId;
use super::{Btn, ListMode, ListOp, Section, SettingsDialog, field_name};
use crate::pointer_hook::HitName;

/// The switch's note.
const CONNECT_NOTE: &str = "Connect when Brindle starts, not on first use";

impl SettingsDialog {
    /// Creates the remote editor's inputs and selects when it opens and
    /// drops them when it closes. Focus follows in `place_focus`.
    pub(super) fn sync_remote_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editing = self.model.section() == Section::Remotes && self.model.remotes.editor().is_some();
        if !editing {
            // A dropped select would leave an open menu's layer behind.
            for (_, select) in std::mem::take(&mut self.remote_selects) {
                select.update(cx, |s, cx| s.close(window, cx));
            }
            self.remote_inputs.clear();
            self._remote_subscriptions.clear();
            return;
        }
        if !self.remote_inputs.is_empty() {
            return;
        }
        let editor = self.model.remotes.editor().expect("editing").clone();
        for field in TEXT_FIELDS {
            let text = editor.text(field).to_string();
            let input =
                cx.new(|cx| TextInput::new(&text, cx).with_placeholder(field.placeholder()).with_name(field.label()));
            let changed = cx.subscribe_in(&input, window, move |this, input, _: &TextInputEvent, _, cx| {
                let text = input.read(cx).text().to_string();
                if let Some(editor) = this.model.remotes.editor_mut() {
                    editor.set_text(field, &text);
                }
                this.model.error = None;
                cx.notify();
            });
            self._remote_subscriptions.push(changed);
            self.remote_inputs.push((field, input));
        }
        for field in SELECT_FIELDS {
            let options: Vec<SelectOption> = editor
                .choice_labels(field)
                .into_iter()
                .enumerate()
                .map(|(ix, label)| SelectOption::new(label).key(ix.to_string()))
                .collect();
            let selected = editor.choice_index(field);
            let select = cx.new(|cx| Select::new(options, selected, cx).with_name(field.label()));
            let changed = cx.subscribe_in(&select, window, move |this, select, event: &SelectEvent, window, cx| {
                let SelectEvent::Changed(key) = event;
                if let Some(ix) = option_keyed(select.read(cx).options(), key) {
                    this.edit_remote_values(window, cx, |editor| editor.choose(field, ix));
                }
            });
            self._remote_subscriptions.push(changed);
            self.remote_selects.push((field, select));
        }
    }

    /// Shows the model's choices in the remote editor's selects.
    pub(super) fn sync_remote_selects(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.model.remotes.editor() else { return };
        for (field, select) in &self.remote_selects {
            let current = editor.choice_index(*field);
            if select.read(cx).selected() != current {
                select.update(cx, |s, cx| s.set_selected(current, cx));
            }
        }
    }

    /// Runs `f` on the remote editor, then redraws.
    fn edit_remote_values(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut RemoteEditor),
    ) {
        if let Some(editor) = self.model.remotes.editor_mut() {
            f(editor);
            self.model.error = None;
        }
        self.changed(window, cx);
    }

    /// Edit remote, from a profile: opens the Remotes section on `name`'s
    /// editor. Refused while the profile's editor has unsaved edits.
    pub(super) fn open_remote(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = super::config_edit::read_text(self.model.config_path());
        self.model.open_remote(name, &text);
        self.changed(window, cx);
    }

    fn remote_input(&self, field: Field) -> Option<&Entity<TextInput>> {
        self.remote_inputs.iter().find(|(f, _)| *f == field).map(|(_, i)| i)
    }

    fn remote_select(&self, field: Field) -> Option<&Entity<Select>> {
        self.remote_selects.iter().find(|(f, _)| *f == field).map(|(_, s)| s)
    }

    /// The focus handle of a shown remote field.
    fn remote_field_handle(&self, field: Field, cx: &App) -> Option<FocusHandle> {
        match field {
            Field::ConnectAtLaunch => Some(self.connect_handle.clone()),
            Field::Type | Field::Engine => self.remote_select(field).map(|s| s.focus_handle(cx)),
            Field::Name
            | Field::Host
            | Field::User
            | Field::Port
            | Field::Identity
            | Field::SshArgs
            | Field::Container
            | Field::ContainerUser
            | Field::Attachments
            | Field::DefaultDir => self.remote_input(field).map(|i| i.focus_handle(cx)),
            // The rows' controls are stops of their own ([`Self::remote_field_stops`]).
            Field::Secrets => None,
        }
    }

    /// The remote editor's field stops: its shown fields, in order, the
    /// Secrets list's rows' controls and Add among them.
    pub(super) fn remote_field_stops(&self, cx: &App) -> Vec<FocusHandle> {
        let Some(editor) = self.model.remotes.editor() else { return Vec::new() };
        let mut stops = Vec::new();
        for field in editor.visible_fields() {
            match field {
                Field::Secrets => stops.extend(self.var_list_stops(ListId::RemoteSecrets, cx)),
                Field::Name
                | Field::Type
                | Field::Host
                | Field::User
                | Field::Port
                | Field::Identity
                | Field::SshArgs
                | Field::Engine
                | Field::Container
                | Field::ContainerUser
                | Field::ConnectAtLaunch
                | Field::Attachments
                | Field::DefaultDir => stops.extend(self.remote_field_handle(field, cx)),
            }
        }
        stops
    }

    /// Scrolls the remote editor's focused field into view.
    pub(super) fn scroll_to_focused_remote_field(&self, window: &Window, cx: &App) {
        let Some(editor) = self.model.remotes.editor() else { return };
        let rows = editor.visible_fields();
        let focused = rows.iter().position(|&f| {
            self.remote_field_handle(f, cx).is_some_and(|h| h.is_focused(window))
                || (f == Field::Secrets && self.var_list_focused(ListId::RemoteSecrets, window, cx))
                || (SELECT_FIELDS.contains(&f) && self.remote_select(f).is_some_and(|s| s.read(cx).is_open()))
        });
        // The name sits above the scrolling body.
        if let Some(ix) = focused.filter(|ix| *ix > 0) {
            self.remote_editor_scroll.scroll_to_item(ix - 1);
        }
    }

    /// The label of the focused remote control, for the dump's `field=`.
    pub(super) fn focused_remote_label(&self, window: &Window, cx: &App) -> Option<&'static str> {
        if let Some((field, _)) = self.remote_inputs.iter().find(|(_, i)| i.read(cx).is_focused(window)) {
            return Some(field.label());
        }
        // A select whose menu is open still counts as the focused field.
        if let Some((field, _)) =
            self.remote_selects.iter().find(|(_, s)| s.read(cx).is_open() || s.focus_handle(cx).is_focused(window))
        {
            return Some(field.label());
        }
        self.connect_handle.is_focused(window).then_some(Field::ConnectAtLaunch.label())
    }

    /// Whether a remote select's menu is open.
    pub(super) fn remote_menu_open(&self, cx: &App) -> bool {
        self.remote_selects.iter().any(|(_, s)| s.read(cx).is_open())
    }

    // ---- rendering ----

    pub(super) fn render_remotes(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match self.model.remotes.editor().cloned() {
            Some(editor) => self.render_remote_editor(&editor, cx),
            None => self.render_remote_list(window, cx),
        }
    }

    fn render_remote_list(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.model.remotes;
        let rows = state.rows();
        let count = rows.len();
        // The list as an `ItemGroup` listbox of `Sm` items (G34): the
        // selected row `Muted`, the profiles naming a remote a badge at the
        // row's end, said in words after the name.
        let items = rows
            .into_iter()
            .enumerate()
            .map(|(ix, row)| {
                let name = row.name.clone();
                let variant = if row.selected { ItemVariant::Muted } else { ItemVariant::Default };
                let spoken = if row.used.is_empty() { row.detail.clone() } else { format!("{}, {}", row.detail, row.used) };
                let option = ItemOption::new(("remote-option", ix), row.selected, ix, count).spoken(spoken);
                let item = Item::new()
                    .variant(variant)
                    .size(ItemSize::Sm)
                    .title(row.name)
                    .description(row.detail)
                    .option(option)
                    .when(!row.used.is_empty(), |item| item.action(Badge::outline(row.used)));
                div()
                    .id(("remote", ix))
                    .flex_none()
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        this.model.remotes.select(ix);
                        if e.click_count() >= 2 {
                            this.list_op(ListOp::Edit, window, cx);
                        } else {
                            this.changed(window, cx);
                        }
                    }))
                    .child(item)
                    .hit_target(HitName::SettingsRow(name).to_string())
            })
            .collect::<Vec<_>>();
        let list: AnyElement = if items.is_empty() {
            Empty::new("No remotes")
                .description("A remote is a host or container that profiles run on. Add one with New.")
                .into_any_element()
        } else {
            ItemGroup::new("remote-list").size(ItemSize::Sm).listbox("Remotes").children(items).into_any_element()
        };

        let buttons = if state.list_mode() == ListMode::ConfirmDelete {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1())
                .child(self.button(Btn::Keep, "Keep", ButtonVariant::Outline, cx, |this, window, cx| {
                    let step = this.model.cancel();
                    this.step(step, window, cx);
                }))
                .child(self.button(Btn::ConfirmDelete, "Delete (enter)", ButtonVariant::Destructive, cx, |this, window, cx| {
                    let step = this.model.confirm();
                    this.step(step, window, cx);
                }))
        } else {
            let outline = ButtonVariant::Outline;
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(self.button(Btn::New, "New (n)", outline, cx, |this, window, cx| {
                    this.list_op(ListOp::New, window, cx)
                }))
                .child(self.button(Btn::Edit, "Edit (e)", outline, cx, |this, window, cx| {
                    this.list_op(ListOp::Edit, window, cx)
                }))
                .child(self.button(Btn::Delete, "Delete (d)", ButtonVariant::Destructive, cx, |this, window, cx| {
                    this.list_op(ListOp::Delete, window, cx)
                }))
                .child(div().flex_1())
        };
        // What the list asks or refuses, as an `Alert` above the buttons: the
        // delete question, or the profiles that keep a remote from going.
        let alert = if state.list_mode() == ListMode::ConfirmDelete {
            Some(Alert::new("remote-delete", state.delete_question()).description(
                "The remote's table is removed from the config. No profile names it.",
            ))
        } else {
            state.in_use().map(|refused| {
                Alert::new("remote-in-use", "Remote in use")
                    .variant(AlertVariant::Destructive)
                    .description(format!("{} It can't be deleted until they name another.", refused.text()))
            })
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(FieldDescription::new(
                "The hosts and containers profiles run on. A profile names one under Remote. Changes are saved as you make them.",
            ))
            .when_some(state.read_only.clone(), |d, e| d.child(FieldError::new(format!("Read-only: {e}"))))
            .child(self.list_frame(
                div()
                    .id("remote-list-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.remote_list_scroll)
                    .child(list),
                window,
                cx,
            ))
            .children(alert)
            .child(buttons)
            .into_any_element()
    }

    fn render_remote_editor(&self, editor: &RemoteEditor, cx: &mut Context<Self>) -> AnyElement {
        let errors = match self.model.remotes.editor_result() {
            Some(Err(errors)) => errors,
            Some(Ok(_)) | None => Vec::new(),
        };
        // A Secrets row's problem shows under the row, not under the field.
        let error_for = |field: Field| errors.iter().find(|e| e.field == field && e.row.is_none()).map(|e| e.why.clone());

        let row = |this: &Self, field: Field, cx: &mut Context<Self>| -> AnyElement {
            let error = error_for(field);
            let control: AnyElement = match field {
                Field::Secrets => this.render_var_list(ListId::RemoteSecrets, cx),
                Field::Type | Field::Engine => div()
                    .children(this.remote_select(field).cloned())
                    .hit_target(field_name(field.label()))
                    .into_any_element(),
                Field::ConnectAtLaunch => {
                    return UiField::new()
                        .orientation(FieldOrientation::Horizontal)
                        .child(div().w(px(120.)).flex_none().child(FieldLabel::new(field.label())))
                        .child(
                            Switch::new("remote-connect-at-launch", field.label(), editor.connect_at_launch())
                                .description(Some(CONNECT_NOTE))
                                .focus(&this.connect_handle)
                                .on_click(cx.listener(|this, _: &bool, window, cx| {
                                    this.edit_remote_values(window, cx, |e| e.toggle_connect_at_launch())
                                }))
                                .hit_target(field_name(field.label())),
                        )
                        .child(FieldDescription::new(CONNECT_NOTE))
                        .into_any_element();
                }
                Field::Name
                | Field::Host
                | Field::User
                | Field::Port
                | Field::Identity
                | Field::SshArgs
                | Field::Container
                | Field::ContainerUser
                | Field::Attachments
                | Field::DefaultDir => div()
                    .children(this.remote_input(field).map(|input| Input::new(input).invalid(error.is_some())))
                    .hit_target(field_name(field.label()))
                    .into_any_element(),
            };
            UiField::new()
                .orientation(FieldOrientation::Horizontal)
                .child(div().w(px(120.)).flex_none().child(FieldLabel::new(field.label())))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(control)
                        .children(field.description().map(FieldDescription::new))
                        .children(error.map(FieldError::new)),
                )
                .into_any_element()
        };

        let visible = editor.visible_fields();
        let name_row = row(self, Field::Name, cx);
        let rows: Vec<AnyElement> = visible.iter().skip(1).map(|&f| row(self, f, cx)).collect();
        let rename = editor.pending().map(|rename| {
            Alert::new("remote-rename", format!("Rename {:?} to {:?}?", rename.from, rename.to))
                .description(rename_warning(&rename.from, &rename.to))
        });
        let footer = if rename.is_some() {
            div()
                .flex_none()
                .flex()
                .gap_2()
                .child(self.button(Btn::Cancel, "Cancel", ButtonVariant::Outline, cx, |this, window, cx| {
                    let step = this.model.cancel();
                    this.step(step, window, cx);
                }))
                .child(self.button(Btn::Rename, "Rename", ButtonVariant::Default, cx, |this, window, cx| {
                    let step = this.model.confirm();
                    this.step(step, window, cx);
                }))
        } else {
            self.editor_buttons(cx)
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(FieldLabel::new(SharedString::from(editor.title())))
            .child(name_row)
            .child(
                div()
                    .id("remote-fields")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .overflow_y_scroll()
                    .track_scroll(&self.remote_editor_scroll)
                    .children(rows),
            )
            .children(rename)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(FieldDescription::new(
                            "Profiles name a remote, so a name can't change without them: renaming rewrites theirs.",
                        )),
                    )
                    .child(footer),
            )
            .into_any_element()
    }
}
