//! The settings dialog's Secrets section, the view half (OpenSpec change
//! `env-secrets`, tasks 6.2): the secrets as an `ItemGroup` listbox of
//! `Item` options (the approved gap G34, `ui/README.md`) with a
//! `Badge::destructive` "missing" for a mapped name the store lacks, a
//! Global `Switch` in each row's actions, an `Empty` when there are none,
//! `Alert`s for a store that is locked (with Unlock), unavailable (with
//! Check again) or unreadable, and two modal
//! `Dialog`s: the Set and Replace form (a `Field` per input, the value in a
//! masked `Input`, gap G-S1) and the delete confirmation. It composes
//! `brindle-ui` components and sets no styling of its own (`design R5`,
//! `agent_views_compose_only` in `tests/architecture.rs`).
//!
//! The rows and every rule are [`super::secrets_model`]'s. This shell reads
//! the lock from the app's [`Secrets`], lists the store's names on the
//! background executor, locked or not (`process R13`), and writes and
//! deletes there too, while it is open (OpenSpec change
//! `secrets-unlock-on-request`): only the first secret's Save in a store
//! that holds none asks for the unlock ([`Secrets::unlocked`]); with one
//! held, the section's Unlock comes first. No value is kept: it is in the
//! form's masked input until the write, and in [`SecretValue`], which
//! wipes itself, from there to the store.
//!
//! Deviation: the delete confirmation is a `Dialog` with Cancel focused
//! first, as the close and link confirmations are, because brindle-ui has no
//! `AlertDialog` yet (OpenSpec change `ui-alert-dialog`).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, AsyncWindowContext, ClickEvent, WeakEntity, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement, Render, StatefulInteractiveElement as _,
    Styled, Subscription, Window, div,
};

use brindle_ui::{
    Alert, AlertAction, AlertVariant, Badge, Button, ButtonVariant, Dialog, Empty, Field as UiField, FieldDescription,
    FieldError, FieldLabel, FocusStops, HitTargetExt as _, Input, Item, ItemGroup, ItemOption, ItemSize, ItemVariant,
    Label, Switch, TextInput, TextInputEvent,
};

use super::secrets_model::{self, Dialog as Open, FormProblem, ListFor, Row, StoreSync, StoreView};
use super::{Btn, Section, SettingsDialog, SettingsConfirm, field_name};
use crate::pointer_hook::HitName;
use crate::secrets::Secrets;
use crate::secrets::lock::{Held, LockState, Unavailable};
use crate::secrets::names::{SecretName, SecretValue};
use crate::secrets::store::{Store, StoreError};

/// The selected row's Global switch, which the dump's `field=` reports.
pub const GLOBAL: &str = "Global";
/// The locked alert's action: its key and its hit target's label.
const UNLOCK_KEY: &str = "Unlock";
/// The Set form's name field.
const FORM_NAME: &str = "Secret name";
/// The form's value field, masked.
const FORM_VALUE: &str = "Secret value";

// ---- the Set and Replace form ---------------------------------------------

/// The user pressed Save in the form, with fields that parse.
pub struct SecretSubmit {
    pub name: SecretName,
    pub value: SecretValue,
}

/// Set (a new secret, its name typed) or Replace (its name fixed): the
/// modal `Dialog` the section opens.
pub struct SecretForm {
    /// The name a Replace keeps; none for Set.
    fixed: Option<SecretName>,
    name: Option<Entity<TextInput>>,
    value: Entity<TextInput>,
    problem: FormProblem,
    /// Why the last write failed, which keeps the form open.
    error: Option<String>,
    /// A write is under way (it may wait for the unlock prompt).
    busy: bool,
    focus: FocusHandle,
    cancel: FocusHandle,
    save: FocusHandle,
    close: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for SecretForm {}
impl EventEmitter<SecretSubmit> for SecretForm {}

impl Focusable for SecretForm {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FocusStops for SecretForm {
    /// The body (the name, then the value), the footer, then the close `X`.
    fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        let mut stops: Vec<FocusHandle> = self.name.iter().map(|name| name.focus_handle(cx)).collect();
        stops.extend([self.value.focus_handle(cx), self.cancel.clone(), self.save.clone(), self.close.clone()]);
        stops
    }

    /// The name for Set, the value for Replace.
    fn initial_focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.name.as_ref().map_or_else(|| self.value.focus_handle(cx), |name| name.focus_handle(cx)))
    }
}

impl SecretForm {
    pub fn new(fixed: Option<SecretName>, cx: &mut Context<Self>) -> Self {
        let value = cx.new(|cx| TextInput::new("", cx).masked().with_name(FORM_VALUE));
        let name = fixed.is_none().then(|| cx.new(|cx| TextInput::new("", cx).with_placeholder("openai").with_name(FORM_NAME)));
        // Typing again clears what the last try said.
        let subscriptions = name
            .iter()
            .chain(std::iter::once(&value))
            .map(|input| {
                cx.subscribe(input, |this, _, _: &TextInputEvent, cx| {
                    this.problem = FormProblem::default();
                    this.error = None;
                    cx.notify();
                })
            })
            .collect();
        Self {
            fixed,
            name,
            value,
            problem: FormProblem::default(),
            error: None,
            busy: false,
            focus: cx.focus_handle(),
            cancel: cx.focus_handle(),
            save: cx.focus_handle(),
            close: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// The form's inputs, for the dump's `--- input` line and `--send`.
    pub fn inputs(&self) -> impl Iterator<Item = &Entity<TextInput>> {
        self.name.iter().chain(std::iter::once(&self.value))
    }

    /// The label of the control with focus, for the dump's `field=`.
    pub fn focused_label(&self, window: &Window, cx: &App) -> Option<&'static str> {
        if self.name.as_ref().is_some_and(|name| name.read(cx).is_focused(window)) {
            Some(FORM_NAME)
        } else if self.value.read(cx).is_focused(window) {
            Some(FORM_VALUE)
        } else if self.cancel.is_focused(window) {
            Some("Cancel secret")
        } else if self.save.is_focused(window) {
            Some("Save secret")
        } else if self.close.is_focused(window) {
            Some("close")
        } else {
            None
        }
    }

    /// Whether a button (not an input) has focus: it takes enter itself.
    fn on_button(&self, window: &Window) -> bool {
        self.cancel.is_focused(window) || self.save.is_focused(window) || self.close.is_focused(window)
    }

    /// What the form says of itself for the dump: its name, and how long the
    /// masked value is. Never the value.
    pub fn describe(&self, cx: &App) -> String {
        let name = match (&self.fixed, &self.name) {
            (Some(name), _) => name.to_string(),
            (None, Some(input)) => input.read(cx).text().to_string(),
            (None, None) => String::new(),
        };
        // Counted as the input masks it, a bullet per grapheme.
        let length = brindle_ui::text_input::masked(self.value.read(cx).text()).chars().count();
        let error = self.error.as_ref().map(|error| format!(" error={error:?}")).unwrap_or_default();
        format!("name={name:?} value=masked({length}){}{error}", if self.busy { " busy" } else { "" })
    }

    /// Save: tries the fields, and reports a submission when they parse.
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let name = self.name.as_ref().map(|name| name.read(cx).text().to_string()).unwrap_or_default();
        let value = self.value.read(cx).text().to_string();
        match secrets_model::submission(self.fixed.as_ref(), &name, &value) {
            Ok((name, value)) => {
                self.problem = FormProblem::default();
                self.error = None;
                cx.emit(SecretSubmit { name, value });
            }
            Err(problem) => self.problem = problem,
        }
        cx.notify();
    }

    /// The write is under way (or is over, and failed).
    pub fn set_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        self.busy = busy;
        cx.notify();
    }

    /// The write failed: the form stays open and says why.
    pub fn fail(&mut self, reason: String, cx: &mut Context<Self>) {
        self.busy = false;
        self.error = Some(reason);
        cx.notify();
    }
}

impl Render for SecretForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match &self.fixed {
            Some(name) => format!("Replace {name}"),
            None => "Set a secret".to_string(),
        };
        let name_field = match (&self.fixed, &self.name) {
            (Some(name), _) => UiField::new()
                .child(FieldLabel::new("Name"))
                .child(FieldDescription::new(name.to_string()))
                .into_any_element(),
            (None, Some(input)) => UiField::new()
                .child(FieldLabel::new("Name"))
                .child(
                    div()
                        .child(Input::new(input).invalid(self.problem.name.is_some()))
                        .hit_target(field_name(FORM_NAME)),
                )
                .child(FieldDescription::new("Letters, digits, dots, underscores, and dashes. Profiles map a variable to it."))
                .children(self.problem.name.clone().map(FieldError::new))
                .into_any_element(),
            (None, None) => div().into_any_element(),
        };
        let value_field = UiField::new()
            .child(FieldLabel::new("Value"))
            .child(div().child(Input::new(&self.value).invalid(self.problem.value.is_some())).hit_target(field_name(FORM_VALUE)))
            .child(FieldDescription::new(
                "It goes to the operating system's secret store, and Brindle never shows it again.",
            ))
            .children(self.problem.value.clone().map(FieldError::new));
        div()
            .track_focus(&self.focus)
            // Enter in an input saves; on a button it is the button's.
            .on_action(cx.listener(|this, _: &SettingsConfirm, window, cx| {
                if this.on_button(window) {
                    cx.propagate();
                } else {
                    this.submit(cx);
                }
            }))
            .child(
                Dialog::new("secret-form", title.clone())
                    .title(title)
                    .close_focus(&self.close)
                    .on_close(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DismissEvent)))
                    .child(name_field)
                    .child(value_field)
                    .children(self.error.clone().map(|why| Alert::new("secret-form-error", "The secret wasn't stored").variant(AlertVariant::Destructive).description(why)))
                    .footer(
                        Button::new("secret-form-cancel", "Cancel")
                            .variant(ButtonVariant::Outline)
                            .focus(&self.cancel)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DismissEvent)))
                            .hit_target(field_name("Cancel secret")),
                    )
                    .footer(
                        Button::new("secret-form-save", if self.busy { "Saving" } else { "Save" })
                            .disabled(self.busy)
                            .focus(&self.save)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.submit(cx)))
                            .hit_target(field_name("Save secret")),
                    ),
            )
    }
}

// ---- the delete confirmation ----------------------------------------------

/// The user confirmed the delete.
pub struct DeleteConfirmed;

/// The delete confirmation: the secret and each mapping it leaves behind.
/// Cancel has focus when it opens, so an enter pressed by reflex keeps the
/// secret.
pub struct SecretDelete {
    name: SecretName,
    question: String,
    focus: FocusHandle,
    cancel: FocusHandle,
    delete: FocusHandle,
    close: FocusHandle,
}

impl EventEmitter<DismissEvent> for SecretDelete {}
impl EventEmitter<DeleteConfirmed> for SecretDelete {}

impl Focusable for SecretDelete {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FocusStops for SecretDelete {
    fn stops(&self, _: &App) -> Vec<FocusHandle> {
        vec![self.cancel.clone(), self.delete.clone(), self.close.clone()]
    }

    fn initial_focus(&self, _: &App) -> Option<FocusHandle> {
        Some(self.cancel.clone())
    }
}

impl SecretDelete {
    pub fn new(name: SecretName, question: String, cx: &mut Context<Self>) -> Self {
        Self {
            name,
            question,
            focus: cx.focus_handle(),
            cancel: cx.focus_handle(),
            delete: cx.focus_handle(),
            close: cx.focus_handle(),
        }
    }

    pub fn name(&self) -> &SecretName {
        &self.name
    }

    /// The label of the control with focus, for the dump's `field=`.
    pub fn focused_label(&self, window: &Window) -> Option<&'static str> {
        if self.cancel.is_focused(window) {
            Some("Cancel delete")
        } else if self.delete.is_focused(window) {
            Some("Delete secret")
        } else if self.close.is_focused(window) {
            Some("close")
        } else {
            None
        }
    }
}

impl Render for SecretDelete {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = format!("Delete {}?", self.name);
        div().track_focus(&self.focus).child(
            Dialog::new("secret-delete", title.clone())
                .title(title)
                .close_focus(&self.close)
                .on_close(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DismissEvent)))
                .child(FieldDescription::new(self.question.clone()))
                .footer(
                    Button::new("secret-delete-cancel", "Cancel")
                        .variant(ButtonVariant::Outline)
                        .focus(&self.cancel)
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DismissEvent)))
                        .hit_target(field_name("Cancel delete")),
                )
                .footer(
                    Button::new("secret-delete-confirm", "Delete")
                        .variant(ButtonVariant::Destructive)
                        .focus(&self.delete)
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DeleteConfirmed)))
                        .hit_target(field_name("Delete secret")),
                ),
        )
    }
}

// ---- the store, open ------------------------------------------------------

/// Which write the section makes: a Set or Replace, which for the first
/// secret asks for the unlock, or a Delete, which never does.
#[derive(Clone, Copy)]
enum Write {
    Set,
    Delete,
}

/// Runs `call` on the background executor on the open store
/// ([`Secrets::unlocked`]: the first secret's Save in a store that holds
/// none asks for the unlock; otherwise a locked store refuses, with no
/// prompt). A store found locked behind the lock's back (B1: a provider's
/// own lock) fails with "secrets are locked" and tells the lock, so the
/// section offers Unlock; it isn't asked again. Afterwards the lock checks
/// whether the store holds a Brindle secret.
async fn on_open_store<T: Send + 'static>(
    this: &WeakEntity<SettingsDialog>,
    cx: &mut AsyncWindowContext,
    write: Write,
    call: impl FnOnce(&Store) -> Result<T, StoreError> + Send + 'static,
) -> Result<T, StoreError> {
    let gone = || StoreError::Failed("secrets were shut down".into());
    let store = match write {
        Write::Set => {
            let unlocked = this.update(cx, |_, cx| Secrets::unlocked(cx)).map_err(|_| gone())?;
            match unlocked.await {
                Ok(Ok(store)) => store,
                Ok(Err(error)) => return Err(error),
                Err(_) => return Err(gone()),
            }
        }
        Write::Delete => this.update(cx, |_, cx| Secrets::open(cx)).map_err(|_| gone())??,
    };
    let outcome = cx.background_executor().spawn(async move { call(&store) }).await;
    this.update(cx, |_, cx| Secrets::written(&outcome, cx)).map_err(|_| gone())?;
    outcome
}

// ---- the section ------------------------------------------------------------

impl SettingsDialog {
    /// The section's stops after the list: the selected row's Global
    /// switch, while that row has one that works.
    pub(super) fn secrets_field_stops(&self, _: &App) -> Vec<FocusHandle> {
        let enabled = self.model.secrets.selected_row().is_some_and(|row| row.global_blocked().is_none());
        if enabled && self.model.secrets.read_only().is_none() { vec![self.secret_global_focus.clone()] } else { Vec::new() }
    }

    /// Whether one of the section's dialogs is open.
    pub(super) fn secret_dialog_open(&self) -> bool {
        self.secret_form.is_open() || self.secret_delete.is_open()
    }

    /// The inputs of an open form, for `--send` and the dump.
    pub(super) fn secret_form_inputs(&self, cx: &App) -> Vec<Entity<TextInput>> {
        self.secret_form.view().map(|form| form.read(cx).inputs().cloned().collect()).unwrap_or_default()
    }

    /// The label of the focused control in an open dialog.
    pub(super) fn focused_secret_label(&self, window: &Window, cx: &App) -> Option<&'static str> {
        if let Some(form) = self.secret_form.view() {
            return form.read(cx).focused_label(window, cx);
        }
        self.secret_delete.view()?.read(cx).focused_label(window)
    }

    /// What the open form says of itself, for the dump.
    pub(super) fn secret_dialog_description(&self, cx: &App) -> Option<String> {
        self.secret_form.view().map(|form| form.read(cx).describe(cx))
    }

    /// A row's Global switch was turned `on` or off: written at once.
    fn set_global_secret(&mut self, name: SecretName, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        match self.model.secrets.set_global(&name, on) {
            Ok(step) => {
                self.model.error = None;
                self.step(step, window, cx);
            }
            Err(why) => {
                self.model.error = Some(why);
                self.changed(window, cx);
            }
        }
    }

    /// Keeps the section's dialogs in step with the model.
    pub(super) fn sync_secrets_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.model.secrets.dialog().clone() {
            Open::None => {
                self.secret_form.close(window, cx);
                self.secret_delete.close(window, cx);
                self._secret_subscriptions.clear();
            }
            Open::Set => self.open_secret_form(None, window, cx),
            Open::Replace(name) => self.open_secret_form(Some(name), window, cx),
            Open::Delete(name) => self.open_secret_delete(name, window, cx),
        }
    }

    fn open_secret_form(&mut self, fixed: Option<SecretName>, window: &mut Window, cx: &mut Context<Self>) {
        if self.secret_form.is_open() {
            return;
        }
        let form = cx.new(|cx| SecretForm::new(fixed, cx));
        let submitted = cx.subscribe_in(&form, window, |this, form, submit: &SecretSubmit, window, cx| {
            this.write_secret(form.clone(), submit.name.clone(), submit.value.clone(), window, cx)
        });
        let dismissed = cx.subscribe_in(&form, window, |this, _, _: &DismissEvent, window, cx| {
            this.model.secrets.close_dialog();
            this.changed(window, cx);
        });
        self._secret_subscriptions = vec![submitted, dismissed];
        self.secret_form.open(form, |this| &mut this.secret_form, window, cx);
    }

    fn open_secret_delete(&mut self, name: SecretName, window: &mut Window, cx: &mut Context<Self>) {
        if self.secret_delete.is_open() {
            return;
        }
        let question = self.model.secrets.delete_question(&name);
        let dialog = cx.new(|cx| SecretDelete::new(name, question, cx));
        let confirmed = cx.subscribe_in(&dialog, window, |this, dialog, _: &DeleteConfirmed, window, cx| {
            let name = dialog.read(cx).name().clone();
            this.delete_secret(name, window, cx)
        });
        let dismissed = cx.subscribe_in(&dialog, window, |this, _, _: &DismissEvent, window, cx| {
            this.model.secrets.close_dialog();
            this.changed(window, cx);
        });
        self._secret_subscriptions = vec![confirmed, dismissed];
        self.secret_delete.open(dialog, |this| &mut this.secret_delete, window, cx);
    }

    // ---- the store ----

    /// Reads the lock's state into the section, and lists the store's names
    /// when they aren't listed for the lock as it is (locked or open). Only
    /// while the section is shown.
    pub(super) fn sync_secrets(&mut self, cx: &mut Context<Self>) {
        // The editors' Secrets lists offer the store's names too.
        if self.model.section() != Section::Secrets && !self.var_lists_shown() {
            return;
        }
        let Some(secrets) = Secrets::global(cx) else {
            self.model.secrets.set_store(StoreView::Unavailable(Unavailable::Unsupported));
            return;
        };
        let (sync, store) = {
            let secrets = secrets.read(cx);
            let listing = self.secrets_listing.as_ref().map(|(of, _)| *of);
            let sync = secrets_model::store_sync(secrets.state(), self.model.secrets.store(), listing);
            (sync, secrets.store().clone())
        };
        match sync {
            StoreSync::Show(view) => {
                self.secrets_listing = None;
                self.model.secrets.set_store(view);
            }
            StoreSync::List(of) => {
                self.model.secrets.set_store(StoreView::Reading);
                self.list_secrets(of, store, cx);
            }
            StoreSync::Keep => {}
        }
    }

    /// Lists the store again, after a write, for the lock as it is.
    fn relist_secrets(&mut self, cx: &mut Context<Self>) {
        if let Some(secrets) = Secrets::global(cx) {
            let (of, store) = {
                let secrets = secrets.read(cx);
                let of = match secrets.state() {
                    LockState::Unlocked { .. } => ListFor::Open,
                    LockState::Locked { .. }
                    | LockState::Unlocking { .. }
                    | LockState::Unavailable(_)
                    | LockState::Finding(_)
                    | LockState::CheckingFirst => ListFor::Locked,
                };
                (of, secrets.store().clone())
            };
            self.list_secrets(of, store, cx);
        }
    }

    /// Reads the store's names on the background executor, which needs no
    /// unlock; a later listing drops this one.
    fn list_secrets(&mut self, of: ListFor, store: Store, cx: &mut Context<Self>) {
        let listing = cx.background_executor().spawn(async move { store.list() });
        let task = cx.spawn(async move |this, cx| {
            let listed = listing.await;
            this.update(cx, |this, cx| {
                this.secrets_listing = None;
                let held = Secrets::global(cx).map_or(Held::Unknown, |secrets| secrets.read(cx).state().held());
                this.model.secrets.set_store(secrets_model::after_listing(of, listed, held));
                cx.notify();
            })
            .ok();
        });
        self.secrets_listing = Some((of, task));
    }

    /// Save in the form: writes the value in the background while the
    /// store is open, after the unlock it asks for when this is the first
    /// secret in a locked store. A refused prompt or a failed write
    /// (secrets locked meanwhile included) keeps the form open with the
    /// reason.
    fn write_secret(
        &mut self,
        form: Entity<SecretForm>,
        name: SecretName,
        value: SecretValue,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        form.update(cx, |form, cx| form.set_busy(true, cx));
        cx.spawn_in(window, async move |this, cx| {
            let outcome = on_open_store(&this, cx, Write::Set, move |store| store.set(&name, &value)).await;
            this.update_in(cx, |this, window, cx| match outcome {
                Ok(()) => {
                    this.model.secrets.close_dialog();
                    this.model.error = None;
                    this.relist_secrets(cx);
                    this.changed(window, cx);
                }
                Err(error) => form.update(cx, |form, cx| form.fail(error.to_string(), cx)),
            })
            .ok();
        })
        .detach();
    }

    /// Confirm in the delete confirmation: removes the secret from the
    /// open store, never with a prompt. The mappings stay in the config.
    fn delete_secret(&mut self, name: SecretName, window: &mut Window, cx: &mut Context<Self>) {
        self.model.secrets.close_dialog();
        self.changed(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = on_open_store(&this, cx, Write::Delete, move |store| store.delete(&name)).await;
            this.update_in(cx, |this, window, cx| {
                match outcome {
                    Ok(()) => this.model.error = None,
                    Err(error) => this.model.error = Some(format!("The secret wasn't deleted: {error}")),
                }
                this.relist_secrets(cx);
                this.changed(window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The Unlock button: asks for the unlock prompt.
    fn unlock_secrets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Secrets::ask_unlock(cx);
        self.sync_secrets(cx);
        self.changed(window, cx);
    }

    /// The unavailable alert's Check again: looks for the store without a
    /// prompt ([`Secrets::ask_recheck`]); the Unlock is offered once it is
    /// found locked and holding a secret.
    fn recheck_secrets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Secrets::ask_recheck(cx);
        self.sync_secrets(cx);
        self.changed(window, cx);
    }

    // ---- rendering ----

    pub(super) fn render_secrets(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.model.secrets;
        let rows = state.rows();
        let count = rows.len();
        let items = rows
            .into_iter()
            .enumerate()
            .map(|(ix, row)| self.secret_item(ix, count, row, state.selected_index() == Some(ix), cx))
            .collect::<Vec<_>>();
        let list: AnyElement = if items.is_empty() {
            Empty::new("No secrets")
                .description(match state.store() {
                    StoreView::Unlocking => "Waiting for the unlock prompt.",
                    StoreView::Reading => "Reading the store.",
                    StoreView::Listed(_)
                    | StoreView::Locked(_)
                    | StoreView::Unlisted(_)
                    | StoreView::Unavailable(_)
                    | StoreView::Failed(_) => {
                        "Set a secret, then map a variable to its name in a profile or a remote, or turn on its Global switch."
                    }
                })
                .into_any_element()
        } else {
            ItemGroup::new("secret-list").size(ItemSize::Sm).listbox("Secrets").children(items).into_any_element()
        };

        // The Unlock is the alert's own action (OpenSpec change
        // `secrets-editors-and-global-switch`, decision 8), keyed as the
        // pointer steps name it.
        let unlock = |alert: Alert, label: &'static str, cx: &mut Context<Self>| {
            alert
                .action(AlertAction::new(label).key(UNLOCK_KEY))
                .hit_targets(|_| field_name(UNLOCK_KEY))
                .on_action(cx.listener(|this, _: &brindle_ui::ItemKey, window, cx| this.unlock_secrets(window, cx)))
        };
        let notice = match state.store() {
            // Check again finds the store without a prompt, as the waiting
            // overlay's does; the Unlock it then offers is the person's to
            // choose.
            StoreView::Unavailable(why) => state.unavailable().map(|reason| {
                let alert = Alert::new("secrets-unavailable", "The secret store isn't available")
                    .variant(AlertVariant::Destructive)
                    .description(reason);
                if why.passes() {
                    alert
                        .action(AlertAction::new("Check again").key(UNLOCK_KEY))
                        .hit_targets(|_| field_name(UNLOCK_KEY))
                        .on_action(cx.listener(|this, _: &brindle_ui::ItemKey, window, cx| this.recheck_secrets(window, cx)))
                } else {
                    alert
                }
            }),
            StoreView::Failed(why) => Some(
                Alert::new("secrets-failed", "The secrets couldn't be listed")
                    .variant(AlertVariant::Destructive)
                    .description(why.clone()),
            ),
            // Locked with a Brindle secret held: writes wait for Unlock.
            // With none, nothing to unlock: Set's Save asks for it.
            StoreView::Locked(held) if !held.is_empty() => Some(unlock(
                Alert::new("secrets-locked", "Secrets are locked")
                    .description("Programs that need them wait. Unlock to set, replace or delete secrets, and to give them to the next start."),
                "Unlock",
                cx,
            )),
            // Not listed while locked (review S5): held by the saved flag
            // or the config.
            StoreView::Unlisted(Held::Secrets) => Some(unlock(
                Alert::new("secrets-locked", "Secrets are locked")
                    .description("Programs that need them wait. Unlock to see, set, replace or delete secrets, and to give them to the next start."),
                "Unlock",
                cx,
            )),
            StoreView::Locked(_) | StoreView::Unlisted(Held::Empty | Held::Unknown) => None,
            StoreView::Unlocking => Some(Alert::new("secrets-unlocking", "Waiting for the unlock prompt")),
            StoreView::Reading | StoreView::Listed(_) => None,
        };

        let outline = ButtonVariant::Outline;
        let buttons = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(self.button(Btn::New, "Set (n)", outline, cx, |this, window, cx| this.list_op(super::ListOp::New, window, cx)))
            .child(self.button(Btn::Edit, "Replace (e)", outline, cx, |this, window, cx| {
                this.list_op(super::ListOp::Edit, window, cx)
            }))
            .child(self.button(Btn::Delete, "Delete (d)", ButtonVariant::Destructive, cx, |this, window, cx| {
                this.list_op(super::ListOp::Delete, window, cx)
            }));

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(FieldDescription::new(
                "The secrets in the operating system's store, and where the config maps them. Brindle never shows a value.",
            ))
            .when_some(state.read_only().map(str::to_string), |d, e| d.child(FieldError::new(format!("Read-only: {e}"))))
            .children(notice)
            .child(self.list_frame(
                div()
                    .id("secret-list-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.secret_list_scroll)
                    .child(list),
                window,
                cx,
            ))
            .child(buttons)
            .into_any_element()
    }

    /// One row: the name, where it is mapped, and "missing" at its end.
    fn secret_item(&self, ix: usize, count: usize, row: Row, selected: bool, cx: &mut Context<Self>) -> AnyElement {
        let variant = if selected { ItemVariant::Muted } else { ItemVariant::Default };
        let mapped = row.mapped();
        let spoken = if row.missing { format!("{mapped}, missing") } else { mapped.clone() };
        let name = row.name.to_string();
        let option = ItemOption::new(("secret-option", ix), selected, ix, count).spoken(spoken);
        let item = Item::new()
            .variant(variant)
            .size(ItemSize::Sm)
            .title(name.clone())
            .description(mapped)
            .option(option)
            .when(row.missing, |item| item.action(Badge::destructive("missing")))
            .action(self.global_switch(ix, &row, selected, cx));
        div()
            .id(("secret", ix))
            .flex_none()
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                this.model.secrets.select(ix);
                if e.click_count() >= 2 {
                    this.list_op(super::ListOp::Edit, window, cx);
                } else {
                    this.changed(window, cx);
                }
            }))
            .child(item)
            .hit_target(HitName::SettingsRow(name).to_string())
            .into_any_element()
    }

    /// A row's Global switch beside its "Global" `Label` (shadcn's Switch
    /// demo): on while `global_secrets` lists the name; disabled, saying
    /// why, for a name that isn't a variable name. The label's click runs
    /// the switch's handler. The selected row's switch is the section's Tab
    /// stop.
    fn global_switch(&self, ix: usize, row: &Row, selected: bool, cx: &mut Context<Self>) -> AnyElement {
        let name = row.name.clone();
        let blocked = row.global_blocked().is_some() || self.model.secrets.read_only().is_some();
        let on = row.global;
        let switch = Switch::new(("secret-global", ix), format!("Global: {}", row.name), on)
            .description(row.global_blocked())
            .disabled(blocked)
            .when(selected, |switch| switch.focus(&self.secret_global_focus))
            .on_click({
                let name = name.clone();
                cx.listener(move |this, on: &bool, window, cx| this.set_global_secret(name.clone(), *on, window, cx))
            });
        let label = Label::new(("secret-global-label", ix), "Global").disabled(blocked).on_click(cx.listener(
            move |this, _: &ClickEvent, window, cx| this.set_global_secret(name.clone(), !on, window, cx),
        ));
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().child(switch).hit_target(field_name(&format!("Global {}", row.name))))
            .child(div().child(label).hit_target(field_name(&format!("Global label {}", row.name))))
            .into_any_element()
    }
}
