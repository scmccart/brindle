//! The variable lists of the profile and remote editors, the view half
//! (OpenSpec change `secrets-editors-and-global-switch`, decision 6): a
//! profile's Environment (a variable and its value) and Secrets (a variable
//! and the secret it takes its value from), and a remote's Secrets. Each is
//! a `FieldGroup` of rows, as the approved gap G-SE1 says (`ui/README.md`):
//! two controls side by side (a Secrets row's second a `Combobox` over the
//! store's secrets, or the config's names while it can't be listed), a ghost
//! icon `Button` to Remove, an outline `Button` to Add under the last row,
//! a `FieldError` under an invalid row, and a `FieldDescription` while there
//! are no rows. It composes `brindle-ui` components and sets no styling of
//! its own (`design R5`).
//!
//! The rows and every rule are in [`super::var_rows`] (`fcis R1`); this
//! keeps a pair of controls per row by the row's id (`types R3`), carries
//! what they say to the model, and draws it.

use std::borrow::Cow;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _,
    IntoElement, ParentElement, Styled, Subscription, Window, div,
};

use brindle_ui::{
    Button, ButtonSize, ButtonVariant, Combobox, ComboboxEvent, CommandGroup, Field as UiField, FieldDescription,
    FieldError, FieldGroup, FieldOrientation, HitTargetExt as _, Icon, Input, TextInput, TextInputEvent,
    TooltipFor as _,
};

use super::profiles::Field;
use super::var_rows::{RowCheck, RowId, RowKind, VarRows};
use super::{SettingsDialog, field_name};

/// A variable list of an editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ListId {
    ProfileEnv,
    ProfileSecrets,
    RemoteSecrets,
}

impl ListId {
    pub(super) const ALL: [ListId; 3] = [ListId::ProfileEnv, ListId::ProfileSecrets, ListId::RemoteSecrets];

    /// The list's label, which the dump and the pointer steps call it by.
    fn label(self) -> &'static str {
        match self {
            ListId::ProfileEnv => Field::Env.label(),
            ListId::ProfileSecrets | ListId::RemoteSecrets => Field::Secrets.label(),
        }
    }

    fn kind(self) -> RowKind {
        match self {
            ListId::ProfileEnv => RowKind::Env,
            ListId::ProfileSecrets | ListId::RemoteSecrets => RowKind::Secret,
        }
    }

    /// The Add button's words.
    fn add_text(self) -> &'static str {
        match self.kind() {
            RowKind::Env => "Add variable",
            RowKind::Secret => "Add secret",
        }
    }

    /// The Add button's name for the dump and the pointer steps.
    fn add_label(self) -> &'static str {
        match self.kind() {
            RowKind::Env => "Add Environment",
            RowKind::Secret => "Add Secrets",
        }
    }

    /// The Add button's element id.
    fn add_id(self) -> &'static str {
        match self {
            ListId::ProfileEnv => "profile-env-add",
            ListId::ProfileSecrets => "profile-secrets-add",
            ListId::RemoteSecrets => "remote-secrets-add",
        }
    }

    /// The prefix of the Remove buttons' element ids.
    fn element(self) -> &'static str {
        match self {
            ListId::ProfileEnv => "profile-env",
            ListId::ProfileSecrets => "profile-secrets",
            ListId::RemoteSecrets => "remote-secrets",
        }
    }
}

/// A row's second control: text for a value, a combobox for a secret.
enum ValueCell {
    Text(Entity<TextInput>),
    Pick(Entity<Combobox>),
}

impl ValueCell {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            ValueCell::Text(input) => input.focus_handle(cx),
            ValueCell::Pick(combobox) => combobox.focus_handle(cx),
        }
    }
}

/// One row's controls, kept by the row's id, with the subscriptions that
/// carry what they say to the model.
struct RowInputs {
    id: RowId,
    var: Entity<TextInput>,
    value: ValueCell,
    remove: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// The controls of one list: a pair per row and the Add button's handle.
pub(super) struct VarList {
    id: ListId,
    rows: Vec<RowInputs>,
    add: FocusHandle,
}

impl VarList {
    pub(super) fn new(id: ListId, cx: &mut App) -> Self {
        Self { id, rows: Vec::new(), add: cx.focus_handle() }
    }

    fn row(&self, id: RowId) -> Option<&RowInputs> {
        self.rows.iter().find(|row| row.id == id)
    }
}

/// The labels of the options in `groups`, in order.
fn labels(groups: &[CommandGroup]) -> Vec<String> {
    groups.iter().flat_map(|group| group.items.iter().map(|item| item.label.to_string())).collect()
}

/// The options of a Secrets row's combobox: the known secret `names`, and
/// the row's own `value` when it is none of them (a name the file has that
/// the store lacks: a row read from the file keeps its name), so the choice
/// always has its option; and which of them the row has. No other name can
/// be entered.
fn secret_options(names: &[String], value: &str) -> (Vec<CommandGroup>, Option<usize>) {
    let value = value.trim();
    let mut options: Vec<String> = names.to_vec();
    if !value.is_empty() && !options.iter().any(|name| name == value) {
        options.push(value.to_string());
    }
    let selected = options.iter().position(|name| name == value).filter(|_| !value.is_empty());
    (vec![CommandGroup::unnamed(options)], selected)
}

impl SettingsDialog {
    fn var_list(&self, list: ListId) -> &VarList {
        self.var_lists.iter().find(|candidate| candidate.id == list).expect("every list has its controls")
    }

    /// The rows of `list`, while its editor is open.
    pub(super) fn var_rows(&self, list: ListId) -> Option<&VarRows> {
        match list {
            ListId::ProfileEnv => self.model.profiles.editor()?.var_rows(Field::Env),
            ListId::ProfileSecrets => self.model.profiles.editor()?.var_rows(Field::Secrets),
            ListId::RemoteSecrets => Some(self.model.remotes.editor()?.secrets()),
        }
    }

    /// The checks of `list`'s rows, in order.
    fn var_checks(&self, list: ListId) -> Vec<RowCheck> {
        match list {
            ListId::ProfileEnv => self.model.profiles.editor().map(|e| e.var_checks(Field::Env)),
            ListId::ProfileSecrets => self.model.profiles.editor().map(|e| e.var_checks(Field::Secrets)),
            ListId::RemoteSecrets => self.model.remotes.editor().map(|e| e.secret_checks()),
        }
        .unwrap_or_default()
    }

    /// Runs `f` on `list`'s rows, while its editor is open.
    fn edit_var_rows<R>(&mut self, list: ListId, f: impl FnOnce(&mut VarRows) -> R) -> Option<R> {
        match list {
            ListId::ProfileEnv => self.model.profiles.editor_mut()?.var_rows_mut(Field::Env).map(f),
            ListId::ProfileSecrets => self.model.profiles.editor_mut()?.var_rows_mut(Field::Secrets).map(f),
            ListId::RemoteSecrets => Some(f(self.model.remotes.editor_mut()?.secrets_mut())),
        }
    }

    /// Whether an editor with a list is open: the lists' controls exist
    /// then, and the store's names are wanted.
    pub(super) fn var_lists_shown(&self) -> bool {
        ListId::ALL.iter().any(|list| self.var_rows(*list).is_some())
    }

    /// The secrets a Secrets row can choose: the store's while it is
    /// listed, else the names the config uses.
    fn secret_names(&self) -> Vec<String> {
        self.model.secrets.choosable_names().iter().map(ToString::to_string).collect()
    }

    /// Keeps a pair of controls per row of each open list, dropping those
    /// of removed rows, and each Secrets combobox over the names known now.
    pub(super) fn sync_var_lists(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let names = self.secret_names();
        for list in ListId::ALL {
            let rows: Vec<(RowId, String, String)> = match self.var_rows(list) {
                Some(rows) => rows.rows().iter().map(|row| (row.id, row.var.clone(), row.value.clone())).collect(),
                None => {
                    if let Some(shown) = self.var_lists.iter_mut().find(|candidate| candidate.id == list) {
                        shown.rows.clear();
                    }
                    continue;
                }
            };
            let Some(ix) = self.var_lists.iter().position(|candidate| candidate.id == list) else { continue };
            self.var_lists[ix].rows.retain(|inputs| rows.iter().any(|(id, ..)| *id == inputs.id));
            for (id, var, value) in rows {
                if self.var_lists[ix].row(id).is_none() {
                    let inputs = self.new_row_inputs(list, id, &var, &value, &names, window, cx);
                    self.var_lists[ix].rows.push(inputs);
                } else if let Some(ValueCell::Pick(combobox)) = self.var_lists[ix].row(id).map(|inputs| &inputs.value) {
                    let (groups, selected) = secret_options(&names, &value);
                    let combobox = combobox.clone();
                    if labels(combobox.read(cx).groups()) != labels(&groups) || combobox.read(cx).selected() != selected {
                        combobox.update(cx, |combobox, cx| combobox.set_groups(groups, selected, cx));
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments, reason = "one row's initial text, and the window it is made in")]
    fn new_row_inputs(
        &mut self,
        list: ListId,
        id: RowId,
        var: &str,
        value: &str,
        names: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> RowInputs {
        let label = list.label();
        let var_input = cx.new(|cx| TextInput::new(var, cx).with_placeholder("variable").with_name(format!("{label} variable")));
        let on_var = cx.subscribe_in(&var_input, window, move |this, input, _: &TextInputEvent, _, cx| {
            let text = input.read(cx).text().to_string();
            this.edit_var_rows(list, |rows| rows.set_var(id, &text));
            this.model.error = None;
            cx.notify();
        });
        let (value, on_value) = match list.kind() {
            RowKind::Env => {
                let input = cx.new(|cx| TextInput::new(value, cx).with_placeholder("value").with_name(format!("{label} value")));
                let on_value = cx.subscribe_in(&input, window, move |this, input, _: &TextInputEvent, _, cx| {
                    let text = input.read(cx).text().to_string();
                    this.edit_var_rows(list, |rows| rows.set_value(id, &text));
                    this.model.error = None;
                    cx.notify();
                });
                (ValueCell::Text(input), on_value)
            }
            RowKind::Secret => {
                let (groups, selected) = secret_options(names, value);
                let combobox = cx.new(|cx| {
                    Combobox::new(groups, selected, cx)
                        .with_placeholder("secret")
                        .with_name(format!("{label} secret"))
                        .with_search_placeholder("Search secrets…")
                        .with_empty_message("No secrets")
                });
                let on_value = cx.subscribe_in(&combobox, window, move |this, _, event: &ComboboxEvent, window, cx| {
                    let ComboboxEvent::Changed(key) = event;
                    let text = key.as_str().to_string();
                    this.edit_var_rows(list, |rows| rows.set_value(id, &text));
                    this.model.error = None;
                    this.changed(window, cx);
                });
                (ValueCell::Pick(combobox), on_value)
            }
        };
        RowInputs { id, var: var_input, value, remove: cx.focus_handle(), _subscriptions: vec![on_var, on_value] }
    }

    /// Add: a blank row last, its variable focused.
    fn add_var_row(&mut self, list: ListId, window: &mut Window, cx: &mut Context<Self>) {
        let added = self.edit_var_rows(list, VarRows::add);
        self.model.error = None;
        self.changed(window, cx);
        let var = added.and_then(|id| self.var_list(list).row(id)).map(|inputs| inputs.var.focus_handle(cx));
        if let Some(var) = var {
            window.focus(&var, cx);
        }
    }

    fn remove_var_row(&mut self, list: ListId, id: RowId, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_var_rows(list, |rows| rows.remove(id));
        self.model.error = None;
        self.changed(window, cx);
        // Focus would be left on a dropped control.
        window.focus(&self.var_list(list).add, cx);
    }

    /// The list's stops: each row's variable, value and Remove, then Add.
    pub(super) fn var_list_stops(&self, list: ListId, cx: &App) -> Vec<FocusHandle> {
        let shown = self.var_list(list);
        let mut stops = Vec::new();
        for row in self.var_rows(list).map(VarRows::rows).unwrap_or_default() {
            if let Some(inputs) = shown.row(row.id) {
                stops.extend([inputs.var.focus_handle(cx), inputs.value.focus_handle(cx), inputs.remove.clone()]);
            }
        }
        if self.var_rows(list).is_some() {
            stops.push(shown.add.clone());
        }
        stops
    }

    /// Whether one of the list's controls has focus, or its combobox is open.
    pub(super) fn var_list_focused(&self, list: ListId, window: &Window, cx: &App) -> bool {
        self.var_list_stops(list, cx).iter().any(|stop| stop.is_focused(window))
            || self.var_list(list).rows.iter().any(|row| match &row.value {
                ValueCell::Pick(combobox) => combobox.read(cx).is_open(),
                ValueCell::Text(_) => false,
            })
    }

    /// The options of the first Secrets row's combobox, for the window tests.
    #[cfg(test)]
    pub fn secret_choices(&self, cx: &App) -> Vec<String> {
        let combobox = self.var_lists.iter().flat_map(|list| &list.rows).find_map(|row| match &row.value {
            ValueCell::Pick(combobox) => Some(combobox),
            ValueCell::Text(_) => None,
        });
        combobox.map(|combobox| labels(combobox.read(cx).groups())).unwrap_or_default()
    }

    /// Whether a list's combobox is open, which holds focus while it is.
    pub(super) fn var_menu_open(&self, cx: &App) -> bool {
        self.var_lists.iter().flat_map(|list| &list.rows).any(|row| match &row.value {
            ValueCell::Pick(combobox) => combobox.read(cx).is_open(),
            ValueCell::Text(_) => false,
        })
    }

    /// Whether a list's Add or Remove button has focus: such a button takes
    /// enter itself.
    pub(super) fn var_button_focused(&self, window: &Window) -> bool {
        self.var_lists.iter().any(|list| list.add.is_focused(window) || list.rows.iter().any(|row| row.remove.is_focused(window)))
    }

    /// The text inputs of the lists, an open combobox's search included.
    pub(super) fn var_inputs(&self, cx: &App) -> Vec<Entity<TextInput>> {
        let mut inputs = Vec::new();
        for row in self.var_lists.iter().flat_map(|list| &list.rows) {
            inputs.push(row.var.clone());
            match &row.value {
                ValueCell::Text(input) => inputs.push(input.clone()),
                ValueCell::Pick(combobox) => {
                    inputs.extend(combobox.read(cx).command(cx).map(|command| command.read(cx).filter_input().clone()));
                }
            }
        }
        inputs
    }

    /// The focused list control, `Environment N variable|value|remove`
    /// (`Secrets N secret` for a secret) by the row's place, or the Add
    /// button's name.
    pub(super) fn focused_var_label(&self, window: &Window, cx: &App) -> Option<Cow<'static, str>> {
        for list in ListId::ALL {
            let Some(rows) = self.var_rows(list) else { continue };
            let shown = self.var_list(list);
            if shown.add.is_focused(window) {
                return Some(Cow::Borrowed(list.add_label()));
            }
            for inputs in &shown.rows {
                let part = if inputs.var.read(cx).is_focused(window) {
                    "variable"
                } else if match &inputs.value {
                    ValueCell::Text(input) => input.read(cx).is_focused(window),
                    ValueCell::Pick(combobox) => {
                        let combobox = combobox.read(cx);
                        combobox.is_open() || combobox.focus_handle(cx).is_focused(window)
                    }
                } {
                    "value"
                } else if inputs.remove.is_focused(window) {
                    "remove"
                } else {
                    continue;
                };
                return Some(Cow::Owned(format!("{} {} {part}", list.label(), rows.place(inputs.id)?)));
            }
        }
        None
    }

    /// The list: a row of two controls and Remove per variable, an error
    /// under an invalid row, and Add.
    pub(super) fn render_var_list(&self, list: ListId, cx: &mut Context<Self>) -> AnyElement {
        let Some(rows) = self.var_rows(list) else { return div().into_any_element() };
        let shown = self.var_list(list);
        let label = list.label();
        let items: Vec<AnyElement> = rows
            .rows()
            .iter()
            .zip(self.var_checks(list))
            .enumerate()
            .filter_map(|(ix, (row, check))| {
                let inputs = shown.row(row.id)?;
                let id = row.id;
                let name = move |part: &str| field_name(&format!("{label} {} {part}", ix + 1));
                // Each Remove is named by its row, so a screen reader tells
                // them apart.
                let remove_name = match row.var.trim() {
                    "" => format!("Remove {label} {}", ix + 1),
                    var => format!("Remove {var}"),
                };
                let value: AnyElement = match &inputs.value {
                    ValueCell::Text(input) => Input::new(input).invalid(check.value.is_some()).into_any_element(),
                    ValueCell::Pick(combobox) => combobox.clone().into_any_element(),
                };
                let line = UiField::new()
                    .orientation(FieldOrientation::Horizontal)
                    .child(div().w_1_3().flex_none().min_w_0().child(Input::new(&inputs.var).invalid(check.var.is_some())).hit_target(name("variable")))
                    .child(div().flex_1().min_w_0().child(value).hit_target(name("value")))
                    .child(
                        Button::icon_only((list.element(), id.get()), Icon::X, remove_name)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::IconSm)
                            .focus(&inputs.remove)
                            .tooltip_for("Remove", None)
                            .on_click(cx.listener(move |this, _, window, cx| this.remove_var_row(list, id, window, cx)))
                            .hit_target(name("remove")),
                    );
                Some(
                    UiField::new()
                        .child(line)
                        .children(check.var.map(FieldError::new))
                        .children(check.value.map(FieldError::new))
                        .into_any_element(),
                )
            })
            .collect();
        let body: AnyElement = if items.is_empty() {
            FieldDescription::new("No variables").into_any_element()
        } else {
            FieldGroup::new().children(items).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_2()
            .child(body)
            .child(
                div().flex().child(
                    Button::new(list.add_id(), list.add_text())
                        .icon(Icon::Plus)
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .focus(&shown.add)
                        .on_click(cx.listener(move |this, _, window, cx| this.add_var_row(list, window, cx)))
                        .hit_target(field_name(list.add_label())),
                ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The options a Secrets row offers: the known names, and the row's own
    /// value when it is none of them, chosen (the file's name is kept).
    #[test]
    fn a_secret_row_offers_the_known_names_and_its_own() {
        let names = vec!["github".to_string(), "openai".to_string()];
        let (groups, selected) = secret_options(&names, "");
        assert_eq!(labels(&groups), ["github", "openai"]);
        assert_eq!(selected, None);
        let (groups, selected) = secret_options(&names, "openai");
        assert_eq!(labels(&groups), ["github", "openai"]);
        assert_eq!(selected, Some(1));
        let (groups, selected) = secret_options(&names, "openai-2");
        assert_eq!(labels(&groups), ["github", "openai", "openai-2"], "the file's name the store lacks is kept");
        assert_eq!(selected, Some(2));
    }
}
