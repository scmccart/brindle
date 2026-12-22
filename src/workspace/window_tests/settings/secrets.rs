//! The settings dialog's Secrets section and the Secrets fields of its
//! editors (OpenSpec change `env-secrets`, tasks 6.2 to 6.4), in the
//! `Workspace` test window over the secrets' stand-in store
//! (`Store::stand_in`), one test per scenario of the `settings-dialog`
//! delta. The dump's `--- settings` line says what the section shows, and
//! no test reads a value from it: the stand-in is asked what it holds.

use super::*;
use crate::secrets::store::Store;
use crate::secrets::store::stand_in::{Fixture, Missing, Outcome};

/// The config: `github` a global secret, and the profile `codex` mapping
/// `OPENAI_API_KEY` to `openai-2`, which the store lacks.
const MAPPED: &str = "global_secrets = [\"github\"]\n\n[[profiles]]\nname = \"codex\"\nsecrets = { OPENAI_API_KEY = \"openai-2\" }\n";

/// A store holding `github` and `openai`.
fn fixture(locked: bool, prompts: Vec<Outcome>) -> Fixture {
    Fixture {
        unavailable: None,
        locked,
        prompts,
        secrets: [("github".to_string(), "gh-1".to_string()), ("openai".to_string(), "sk-1".to_string())]
            .into_iter()
            .collect(),
        ..Default::default()
    }
}

/// A window over `toml`, its app's secrets over `fixture`.
fn window_over(toml: &str, fixture: Fixture) -> Window {
    let launch = Launch::Attach { session: 1, target: Box::new(Err("first".into())) };
    Window::launched_with(toml, launch, Starts::Server, LocalServer::unused(), Some(Store::stand_in(fixture)))
}

/// A window over `toml`, its app's secrets over `fixture`, with the
/// dialog opened on its Secrets section.
fn on_secrets(toml: &str, fixture: Fixture) -> Window {
    let mut w = window_over(toml, fixture);
    w.actions(&["open_settings", "settings_section_next", "settings_section_next"]);
    w
}

impl Window {
    /// The settings line, which must be the Secrets section's.
    fn secrets_line(&mut self) -> String {
        let shown = self.shown();
        assert!(shown.starts_with("section=Secrets mode=list "), "{shown}");
        shown
    }

    /// What the stand-in holds under `name`.
    fn stored(&mut self, name: &str) -> Option<String> {
        self.cx.update(|_, cx| {
            let secrets = crate::secrets::Secrets::global(cx).expect("secrets installed");
            secrets.read(cx).store().as_stand_in().expect("the stand-in").value(name)
        })
    }

    /// How many unlock prompts showed.
    fn prompts_shown(&mut self) -> usize {
        self.cx.update(|_, cx| {
            let secrets = crate::secrets::Secrets::global(cx).expect("secrets installed");
            secrets.read(cx).store().as_stand_in().expect("the stand-in").prompts_shown()
        })
    }

    /// A press on the control the dump names `LABEL` (`settings-field:LABEL`).
    fn press_field(&mut self, label: &str) {
        self.press(&format!("settings-field:{label}"));
    }
}

/// The store's and the config's names, as the section lists them for
/// [`MAPPED`] over [`fixture`].
const LISTED: &str =
    "secrets=[github (global), openai (not used), openai-2 missing (profile codex OPENAI_API_KEY)]";

/// A locked store that holds no Brindle secret.
fn empty_locked(prompts: Vec<Outcome>) -> Fixture {
    let mut empty = fixture(true, prompts);
    empty.secrets.clear();
    empty
}

/// "Listing" and "Locked store": while locked the section lists the
/// store's names and the config's, read with no prompt, and with a secret
/// held Set, Replace and Delete are off until the section's Unlock. Once
/// unlocked the list is the same, and they work.
#[test]
fn the_section_lists_the_stores_secrets_and_the_names_the_config_maps() {
    let mut w = on_secrets(MAPPED, fixture(true, vec![Outcome::Accept]));
    let shown = w.secrets_line();
    assert!(shown.contains("state=locked") && shown.contains(LISTED), "locked, and listed: {shown}");
    for key in ["n", "e", "d"] {
        w.keys(key);
        assert!(w.secrets_line().contains("dialog=\"none\""), "{key} opened a dialog while locked: {}", w.shown());
    }
    assert_eq!(w.prompts_shown(), 0, "opening the section prompts for nothing");
    w.press_field("Unlock");
    let shown = w.secrets_line();
    assert!(shown.contains("state=listed") && shown.contains(LISTED), "{shown}");
    assert_eq!(w.prompts_shown(), 1);
    w.keys("n");
    assert!(w.secrets_line().contains("dialog=\"set "), "unlocked: Set opens: {}", w.shown());
    assert_eq!(w.config_text(), MAPPED, "listing wrote nothing");
}

/// A store the provider unlocked at login is found open when the section
/// opens: listed, with no Unlock needed and no prompt.
#[test]
fn a_store_open_already_is_listed_with_no_prompt() {
    let mut w = on_secrets(MAPPED, fixture(false, vec![Outcome::Accept]));
    let shown = w.secrets_line();
    assert!(shown.contains("state=listed") && shown.contains(LISTED), "{shown}");
    assert_eq!(w.prompts_shown(), 0);
}

/// "Set": the name and the value typed, the value masked wherever it shows;
/// Save stores it, closes the form, and lists the name.
#[test]
fn set_stores_a_masked_value_and_lists_the_name() {
    let mut w = on_secrets(MAPPED, fixture(false, vec![Outcome::Accept]));
    w.press_field("New");
    let shown = w.secrets_line();
    assert!(shown.contains("dialog=\"set name=\\\"\\\" value=masked(0)\""), "{shown}");
    assert_eq!(w.stop().as_deref(), Some("Secret name"), "the form opens on the name");
    w.send("brand-new");
    w.keys("tab");
    assert_eq!(w.stop().as_deref(), Some("Secret value"));
    w.send("sk-123");
    let dump = w.dump();
    assert!(dump.contains("value=masked(6)"), "{dump}");
    assert!(!dump.contains("sk-123"), "the dump holds the value: {dump}");
    w.press_field("Save secret");
    let shown = w.secrets_line();
    assert!(shown.contains("dialog=\"none\""), "the form closed: {shown}");
    assert!(shown.contains("brand-new (not used)"), "listed: {shown}");
    assert_eq!(w.stored("brand-new").as_deref(), Some("sk-123"));
    assert_eq!(w.config_text(), MAPPED, "a value never reaches the config");
}

/// `While a secret's form is open` (the Toggle Sidebar command does nothing
/// while a dialog is open over the settings tab): ctrl-shift-b and the
/// action, in a wide window and in a narrow one, change nothing and leave
/// focus in the form.
#[test]
fn toggle_sidebar_does_nothing_while_a_secrets_form_is_open() {
    use brindle_ui::SidebarPresentation::{Expanded, Sheet};
    let mut w = on_secrets(MAPPED, fixture(false, vec![]));
    w.press_field("New");
    assert_eq!(w.stop().as_deref(), Some("Secret name"), "the form opens on the name");
    w.keys("ctrl-shift-b");
    assert_eq!(w.sidebar(), Expanded, "wide");
    w.action("toggle_sidebar");
    assert_eq!(w.sidebar(), Expanded, "wide, by the action");
    assert_eq!(w.stop().as_deref(), Some("Secret name"));
    w.cx.simulate_resize(gpui::size(gpui::px(600.), gpui::px(600.)));
    w.settle();
    w.keys("ctrl-shift-b");
    assert_eq!(w.sidebar(), Sheet { open: false }, "narrow");
    assert_eq!(w.stop().as_deref(), Some("Secret name"), "focus stays in the form");
}

/// "First secret in a locked store": with no Brindle secret held there is
/// nothing to unlock, so Set stays on and no Unlock is offered; Save shows
/// the unlock prompt, and the value is stored once it succeeds.
#[test]
fn the_first_secrets_save_unlocks_first_and_stores_after() {
    let mut w = on_secrets(MAPPED, empty_locked(vec![Outcome::Accept]));
    let shown = w.secrets_line();
    assert!(shown.contains("state=locked"), "{shown}");
    w.press_field("New");
    w.send("fresh");
    w.keys("tab");
    w.send("v-1");
    assert_eq!(w.prompts_shown(), 0, "nothing prompted while the form was typed into");
    w.press_field("Save secret");
    assert_eq!(w.prompts_shown(), 1, "the prompt showed");
    assert_eq!(w.stored("fresh").as_deref(), Some("v-1"));
    assert!(w.secrets_line().contains("state=listed"), "unlocked, so listed");
}

/// A locked store that, as Linux's, isn't listed while locked.
fn unlisted(fixture: Fixture) -> Fixture {
    Fixture { lists_while_locked: false, ..fixture }
}

/// Review S5 of `secrets-unlock-on-request`: a locked store that isn't
/// listed while locked (searching it could make the provider prompt). The
/// section shows the config's names only, as `state=locked-unlisted`; with
/// a secret mapped and no flag saved, one counts as held, so Set, Replace
/// and Delete wait for the section's Unlock, which prompts once and lists.
#[test]
fn a_locked_store_that_isnt_listed_shows_the_configs_names_and_offers_unlock() {
    let mut w = on_secrets(MAPPED, unlisted(fixture(true, vec![Outcome::Accept])));
    let shown = w.secrets_line();
    assert!(shown.contains("state=locked-unlisted"), "{shown}");
    let names = "secrets=[github (global), openai-2 (profile codex OPENAI_API_KEY)]";
    assert!(shown.contains(names), "the config's names, none missing: {shown}");
    for key in ["n", "e", "d"] {
        w.keys(key);
        assert!(w.secrets_line().contains("dialog=\"none\""), "{key} opened a dialog while locked: {}", w.shown());
    }
    assert_eq!(w.prompts_shown(), 0, "opening the section prompts for nothing");
    w.press_field("Unlock");
    let shown = w.secrets_line();
    assert!(shown.contains("state=listed") && shown.contains(LISTED), "{shown}");
    assert_eq!(w.prompts_shown(), 1);
}

/// Review S5, with neither a saved flag nor a secret mapped: whether the
/// locked store holds a secret isn't known, so no Unlock is offered and
/// nothing prompts; Set stays on, and its Save, the person's own, asks for
/// the unlock and stores the first secret.
#[test]
fn with_neither_flag_nor_mapping_only_the_first_secrets_save_prompts() {
    let mut w = on_secrets("", unlisted(empty_locked(vec![Outcome::Accept])));
    assert!(w.secrets_line().contains("state=locked-unlisted"), "{}", w.shown());
    assert_eq!(w.prompts_shown(), 0, "no Unlock offered, and nothing prompted");
    w.press_field("New");
    w.send("fresh");
    w.keys("tab");
    w.send("v-1");
    w.press_field("Save secret");
    assert_eq!(w.prompts_shown(), 1, "the Save's prompt");
    assert_eq!(w.stored("fresh").as_deref(), Some("v-1"));
    assert!(w.secrets_line().contains("state=listed"), "unlocked, so listed: {}", w.shown());
}

/// "First secret in a locked store", the other way: a dismissed prompt
/// stores nothing and keeps the form open with the reason.
#[test]
fn a_dismissed_unlock_stores_nothing_and_keeps_the_form_open() {
    let mut w = on_secrets(MAPPED, empty_locked(vec![Outcome::Dismiss]));
    w.press_field("New");
    w.send("fresh");
    w.keys("tab");
    w.send("v-1");
    w.press_field("Save secret");
    let shown = w.secrets_line();
    assert!(shown.contains("dialog=\"set name=\\\"fresh\\\" value=masked(3) error="), "the form stayed open: {shown}");
    assert!(shown.contains("dismissed"), "{shown}");
    assert_eq!(w.stored("fresh"), None, "nothing stored");
    assert_eq!(w.stop().as_deref(), Some("Save secret"), "focus stays in the form");
}

/// "Copy refused": the value field's text, selected and copied, leaves the
/// clipboard as it was; cut too.
#[test]
fn copying_the_value_field_leaves_the_clipboard_as_it_was() {
    let mut w = on_secrets(MAPPED, fixture(false, vec![Outcome::Accept]));
    w.press_field("New");
    w.keys("tab");
    w.send("sk-123");
    w.cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".to_string()));
    w.actions(&["text_input_select_all", "text_input_copy"]);
    assert_eq!(w.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("before"), "after copy");
    w.actions(&["text_input_select_all", "text_input_cut"]);
    assert_eq!(w.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("before"), "after cut");
    assert!(w.dump().contains("value=masked(6)"), "cut removed nothing");
}

/// Replace: the name is fixed, and a mapped name the store lacks can be
/// given a value, which clears its "missing".
#[test]
fn replace_keeps_the_name_and_gives_a_missing_name_a_value() {
    let mut w = on_secrets(MAPPED, fixture(false, vec![Outcome::Accept]));
    w.press("settings-row:openai-2");
    w.press_field("Edit");
    let shown = w.secrets_line();
    assert!(shown.contains("dialog=\"replace openai-2 name=\\\"openai-2\\\" value=masked(0)\""), "{shown}");
    assert_eq!(w.stop().as_deref(), Some("Secret value"), "Replace opens on the value");
    w.send("sk-2");
    w.keys("enter");
    assert_eq!(w.stored("openai-2").as_deref(), Some("sk-2"), "enter in the value saved");
    let shown = w.secrets_line();
    assert!(shown.contains("openai-2 (profile codex OPENAI_API_KEY)"), "no longer missing: {shown}");
}

/// "Delete a mapped secret": the confirmation names the mappings, Cancel
/// has focus, and Delete removes the secret from the store while its
/// mapping stays in the config, the row marked missing.
#[test]
fn delete_names_the_mappings_removes_the_secret_and_leaves_them_missing() {
    let mut w = on_secrets(MAPPED, fixture(false, vec![Outcome::Accept]));
    w.press("settings-row:github");
    w.press_field("Delete");
    let shown = w.secrets_line();
    assert!(shown.contains("dialog=\"delete github\""), "{shown}");
    assert_eq!(w.stop().as_deref(), Some("Cancel delete"), "Cancel has focus first");
    assert_eq!(w.stored("github").as_deref(), Some("gh-1"), "asking deleted nothing");
    w.press_field("Delete secret");
    assert_eq!(w.stored("github"), None, "removed from the store");
    let shown = w.secrets_line();
    assert!(shown.contains("dialog=\"none\""), "{shown}");
    assert!(shown.contains("github missing (global)"), "{shown}");
    assert_eq!(w.config_text(), MAPPED, "the mapping stays");
}

/// Cancelling the confirmation, and escape, delete nothing.
#[test]
fn cancelling_the_delete_keeps_the_secret() {
    let mut w = on_secrets(MAPPED, fixture(false, vec![Outcome::Accept]));
    w.press("settings-row:openai");
    w.keys("d");
    assert!(w.secrets_line().contains("dialog=\"delete openai\""));
    w.keys("enter");
    assert!(w.secrets_line().contains("dialog=\"none\""), "enter on the focused Cancel");
    w.keys("d");
    w.keys("escape");
    assert!(w.secrets_line().contains("dialog=\"none\""), "escape");
    assert_eq!(w.stored("openai").as_deref(), Some("sk-1"));
}

/// "No provider": the section says the store isn't available and why, Set,
/// Replace, and Delete are off, and the config's names still list, with
/// their Global switches working.
#[test]
fn without_a_provider_the_section_says_why_and_still_edits_the_global_list() {
    let mut missing = fixture(true, Vec::new());
    missing.unavailable = Some(Missing::NoSecretService);
    let mut w = on_secrets(MAPPED, missing);
    let shown = w.secrets_line();
    assert!(shown.contains("state=unavailable") && shown.contains("Secret Service"), "{shown}");
    assert!(shown.contains("secrets=[github (global), openai-2 (profile codex OPENAI_API_KEY)]"), "{shown}");
    for key in ["n", "e", "d"] {
        w.keys(key);
        assert!(w.secrets_line().contains("dialog=\"none\""), "{key} opened a dialog: {}", w.shown());
    }
    // The buttons are disabled, so they are no stops: the list, then the
    // selected row's Global switch.
    w.keys("tab");
    assert_eq!(w.stop().as_deref(), Some("Global"));
    w.press_field("Global github");
    assert!(!w.config_text().contains("global_secrets"), "{}", w.config_text());
}

/// S1: opening the section checks again, without a prompt, for a store
/// that wasn't there; its Unlock checks too, while the reason can pass.
#[test]
fn opening_the_section_finds_a_provider_started_since() {
    let mut missing = fixture(true, vec![Outcome::Accept]);
    missing.unavailable = Some(Missing::NoSecretService);
    let mut w = on_secrets(MAPPED, missing);
    assert!(w.secrets_line().contains("state=unavailable"));
    w.cx.update(|_, cx| crate::secrets::Secrets::global(cx).unwrap().read(cx).store().as_stand_in().unwrap().appear());
    w.actions(&["settings_section_next", "settings_section_prev"]);
    let shown = w.secrets_line();
    assert!(shown.contains("state=locked"), "found, and locked: {shown}");
    assert_eq!(w.prompts_shown(), 0, "the check prompts for nothing");
    w.press_field("Unlock");
    assert!(w.secrets_line().contains("state=listed"));
}

/// "Provider started after Brindle", in the section: the unavailable
/// alert's Check again finds the store without a prompt and shows the
/// locked alert; only that alert's Unlock prompts.
#[test]
fn the_unavailable_alerts_check_again_finds_the_store_without_a_prompt() {
    let mut missing = fixture(true, vec![Outcome::Accept]);
    missing.unavailable = Some(Missing::NoSecretService);
    let mut w = on_secrets(MAPPED, missing);
    assert!(w.secrets_line().contains("state=unavailable"));
    w.cx.update(|_, cx| crate::secrets::Secrets::global(cx).unwrap().read(cx).store().as_stand_in().unwrap().appear());
    w.press_field("Unlock");
    let shown = w.secrets_line();
    assert!(shown.contains("state=locked"), "found, and locked: {shown}");
    assert_eq!(w.prompts_shown(), 0, "Check again prompts nothing");
    w.press_field("Unlock");
    assert!(w.secrets_line().contains("state=listed"));
    assert_eq!(w.prompts_shown(), 1);
}

/// "Store locked by its provider": the store locked itself behind the
/// lock's back after the section listed it. Save finds it locked, shows no
/// prompt, keeps the form open saying secrets are locked, and the section
/// offers Unlock.
#[test]
fn a_store_its_provider_locked_fails_the_save_with_no_prompt() {
    let mut w = on_secrets(MAPPED, fixture(false, vec![Outcome::Accept]));
    assert!(w.secrets_line().contains("state=listed"));
    w.cx.update(|_, cx| crate::secrets::Secrets::global(cx).unwrap().read(cx).store().as_stand_in().unwrap().relock());
    w.press_field("New");
    w.send("brand-new");
    w.keys("tab");
    w.send("sk-9");
    w.press_field("Save secret");
    let shown = w.secrets_line();
    assert!(shown.contains("error=\\\"secrets are locked\\\"\""), "the form stayed open, saying why: {shown}");
    assert!(shown.contains("state=locked"), "{shown}");
    assert_eq!(w.prompts_shown(), 0, "no prompt");
    assert_eq!(w.stored("brand-new"), None);
    w.keys("escape");
    w.press_field("Unlock");
    assert_eq!(w.prompts_shown(), 1);
    assert!(w.secrets_line().contains("state=listed"));
}

/// "Global switch per secret": turning a row's switch on writes
/// `global_secrets` at once, comments and the rest of the file kept, and the
/// row says it is global; turning it off takes the name out again.
#[test]
fn a_rows_global_switch_writes_global_secrets_at_once() {
    let config = "# mine\nglobal_secrets = [\"github\"] # always\n\n[[profiles]]\nname = \"codex\"\n";
    let mut w = on_secrets(config, fixture(false, vec![Outcome::Accept]));
    let shown = w.secrets_line();
    assert!(shown.contains("openai (not used)"), "{shown}");
    w.press_field("Global openai");
    assert_eq!(
        w.config_text(),
        "# mine\nglobal_secrets = [\"github\", \"openai\"] # always\n\n[[profiles]]\nname = \"codex\"\n"
    );
    assert!(w.secrets_line().contains("openai (global)"), "{}", w.shown());
    w.press_field("Global github");
    w.press_field("Global openai");
    assert_eq!(w.config_text(), "# mine\nglobal_secrets = [] # always\n\n[[profiles]]\nname = \"codex\"\n", "the comments stay");
}

/// Each row's switch has a visible "Global" label beside it, and a click on
/// the label runs the switch's handler: turning it on writes
/// `global_secrets`, and again takes the name out.
#[test]
fn a_rows_global_label_turns_its_switch() {
    let mut w = on_secrets("", fixture(false, vec![Outcome::Accept]));
    assert!(w.cx.debug_bounds("label").is_some(), "no Global label drawn: {}", w.shown());
    w.press_field("Global label openai");
    assert_eq!(w.config_text(), "global_secrets = [\"openai\"]\n");
    assert!(w.secrets_line().contains("openai (global)"), "{}", w.shown());
    w.press_field("Global label openai");
    assert_eq!(w.config_text(), "", "the last name out takes the key with it");
    assert!(!w.secrets_line().contains("openai (global)"), "{}", w.shown());
}

/// A disabled switch's label asks nothing either.
#[test]
fn a_disabled_rows_global_label_writes_nothing() {
    let mut store = fixture(false, vec![Outcome::Accept]);
    store.secrets.insert("openai-work".to_string(), "sk-w".to_string());
    let mut w = on_secrets("", store);
    w.press_field("Global label openai-work");
    assert_eq!(w.config_text(), "");
}

/// "Name that can't be global": `openai-work` isn't a variable name, so
/// its row's switch is disabled and turning it on writes nothing.
#[test]
fn a_name_that_isnt_a_variable_has_its_global_switch_disabled() {
    let mut store = fixture(false, vec![Outcome::Accept]);
    store.secrets.insert("openai-work".to_string(), "sk-w".to_string());
    let mut w = on_secrets("", store);
    w.press_field("Global openai-work");
    assert_eq!(w.config_text(), "", "a disabled switch writes nothing");
    assert!(!w.secrets_line().contains("openai-work (global)"), "{}", w.shown());
}

impl Window {
    /// Tabs forward until the dialog's focused stop is `label`.
    fn tab_to(&mut self, label: &str) {
        for _ in 0..40 {
            if self.stop().as_deref() == Some(label) {
                return;
            }
            self.action("settings_next_field");
        }
        panic!("no stop {label:?}: {}", self.dump());
    }

    /// Types `text` into the focused control: an input's text, or a
    /// secret field's search, then chooses what the search finds (enter).
    fn type_secret(&mut self, text: &str) {
        self.keys("enter");
        self.send(text);
        self.keys("enter");
    }

    /// The names the first Secrets combobox of the editor offers.
    fn secret_choices(&mut self) -> Vec<String> {
        self.ws.read_with(self.cx, |ws, cx| ws.settings_view().expect("the settings tab is open").read(cx).secret_choices(cx))
    }
}

/// The profile `codex` in its editor, over a store holding `github` and
/// `openai`.
fn editing_codex(toml: &str) -> Window {
    let mut w = on_secrets(toml, fixture(false, vec![Outcome::Accept]));
    w.actions(&["settings_section_first", "settings_edit"]);
    assert!(w.shown().starts_with("section=Profiles mode=editor name=\"codex\""), "{}", w.shown());
    w
}

/// "Add a variable" and "Value with spaces and quotes": Add under
/// Environment, typed, saved; the value is written as typed.
#[test]
fn an_environment_row_is_added_and_written_as_typed() {
    let mut w = Window::new("[[profiles]]\nname = \"Work\"\n");
    w.actions(&["open_settings", "settings_edit"]);
    w.tab_to("Add Environment");
    w.keys("enter");
    assert_eq!(w.stop().as_deref(), Some("Environment 1 variable"), "Add focuses the new row's variable");
    w.send("PAGER");
    w.action("settings_next_field");
    assert_eq!(w.stop().as_deref(), Some("Environment 1 value"));
    w.send("less -R");
    assert!(w.shown().contains("env=[PAGER=value(7)] secrets=[]"), "{}", w.shown());
    w.action("settings_confirm");
    assert!(w.config_text().contains("env = { PAGER = \"less -R\" }"), "{}", w.config_text());

    w.action("settings_edit");
    w.tab_to("Add Environment");
    w.keys("enter");
    w.send("GREETING");
    w.action("settings_next_field");
    w.send("it's \"here\"");
    w.action("settings_confirm");
    assert!(w.config_text().contains(r#"GREETING = "it's \"here\"""#), "{}", w.config_text());
}

/// "Empty row": an Add left empty is dropped on save.
#[test]
fn an_empty_row_is_dropped_on_save() {
    let config = "[[profiles]]\nname = \"Work\"\n";
    let mut w = Window::new(config);
    w.actions(&["open_settings", "settings_edit"]);
    w.tab_to("Add Environment");
    w.keys("enter");
    assert!(w.shown().contains("invalid=[] can_save=true"), "{}", w.shown());
    w.action("settings_confirm");
    assert!(!w.config_text().contains("env"), "{}", w.config_text());
}

/// "Duplicate variable" and "Bad environment word": a bad row is marked at
/// its place in its list, and Save writes nothing.
#[test]
fn a_bad_environment_row_is_marked_and_blocks_save() {
    let config = "[[profiles]]\nname = \"Work\"\nenv = { EDITOR = \"vi\" }\n";
    let mut w = Window::new(config);
    w.actions(&["open_settings", "settings_edit"]);
    w.tab_to("Add Environment");
    w.keys("enter");
    w.send("EDITOR");
    let shown = w.shown();
    assert!(shown.contains("invalid=[\"Environment 2 variable\"] can_save=false"), "{shown}");
    w.action("settings_confirm");
    assert_eq!(w.config_text(), config, "a refused save wrote");
    w.action("text_input_select_all");
    w.send("MY VAR");
    assert!(w.shown().contains("invalid=[\"Environment 2 variable\"] can_save=false"), "{}", w.shown());
    w.action("text_input_select_all");
    w.send("PAGER");
    assert!(w.shown().contains("invalid=[] can_save=true"), "{}", w.shown());
}

/// "Variable list validation": a Secrets row's variable is held to the same
/// rule as an Environment row's, and a bad one blocks Save.
#[test]
fn a_bad_secrets_variable_is_marked_and_blocks_save() {
    let config = "[[profiles]]\nname = \"codex\"\n";
    let mut w = editing_codex(config);
    w.tab_to("Add Secrets");
    w.keys("enter");
    w.send("MY VAR");
    w.action("settings_next_field");
    w.type_secret("openai");
    assert!(w.shown().contains("invalid=[\"Secrets 1 variable\"] can_save=false"), "{}", w.shown());
    w.action("settings_confirm");
    assert_eq!(w.config_text(), config, "a refused save wrote");
    w.tab_to("Secrets 1 variable");
    w.action("text_input_select_all");
    w.send("OPENAI_API_KEY");
    assert!(w.shown().contains("invalid=[] can_save=true"), "{}", w.shown());
}

/// "Pick a secret" and "Map a secret in a profile": a Secrets row's secret
/// field offers the store's names, and typing one that isn't there chooses
/// nothing; Save writes the profile's `secrets` table.
#[test]
fn a_secrets_row_offers_only_the_stores_names_and_is_written() {
    let mut w = editing_codex("[[profiles]]\nname = \"codex\"\n");
    w.tab_to("Add Secrets");
    w.keys("enter");
    assert_eq!(w.stop().as_deref(), Some("Secrets 1 variable"));
    w.send("OPENAI_API_KEY");
    w.action("settings_next_field");
    assert_eq!(w.stop().as_deref(), Some("Secrets 1 value"));
    assert_eq!(w.secret_choices(), ["github", "openai"], "the store's names");
    // A name the store lacks offers nothing to choose: the row stays empty.
    w.type_secret("other");
    w.keys("escape");
    assert!(w.shown().contains("invalid=[\"Secrets 1 value\"] can_save=false"), "{}", w.shown());
    assert_eq!(w.secret_choices(), ["github", "openai"], "typing added no option");
    w.type_secret("open");
    assert!(w.shown().contains("secrets=[OPENAI_API_KEY=openai]"), "a name from the store: {}", w.shown());
    w.action("settings_confirm");
    assert!(w.config_text().contains("secrets = { OPENAI_API_KEY = \"openai\" }"), "{}", w.config_text());
}

/// "Missing secret read from the file": a row mapping a secret the store
/// lacks shows it, the field offers it besides the store's names, and
/// saving without changing it keeps the mapping.
#[test]
fn a_secrets_row_read_from_the_file_keeps_a_name_the_store_lacks() {
    let mut w = editing_codex(MAPPED);
    assert!(w.shown().contains("secrets=[OPENAI_API_KEY=openai-2]"), "{}", w.shown());
    assert_eq!(w.secret_choices(), ["github", "openai", "openai-2"], "the store's names and the row's own");
    w.tab_to("Name");
    w.action("settings_confirm");
    assert_eq!(w.config_text(), MAPPED, "a save of nothing changed nothing");
}

/// "Rows open sorted": the Environment list shows the variables sorted,
/// whatever order the file has them in.
#[test]
fn environment_rows_open_sorted_by_variable() {
    let mut w = Window::new("[[profiles]]\nname = \"Work\"\nenv = { PAGER = \"less\", EDITOR = \"nvim\" }\n");
    w.actions(&["open_settings", "settings_edit"]);
    assert!(w.shown().contains("env=[EDITOR=value(4), PAGER=value(4)]"), "{}", w.shown());
}

/// "Remove a mapping": the row's Remove, then Save, leaves no `secrets`.
#[test]
fn removing_the_last_secrets_row_writes_no_secrets_key() {
    let mut w = editing_codex("[[profiles]]\nname = \"codex\"\nsecrets = { OPENAI_API_KEY = \"openai\" }\n");
    assert!(w.shown().contains("secrets=[OPENAI_API_KEY=openai]"), "{}", w.shown());
    w.tab_to("Secrets 1 remove");
    w.keys("enter");
    assert_eq!(w.stop().as_deref(), Some("Add Secrets"), "focus moves off the dropped row");
    assert!(w.shown().contains("secrets=[]"), "{}", w.shown());
    // Enter saves from a field, not from a button.
    w.tab_to("Name");
    w.action("settings_confirm");
    assert!(!w.config_text().contains("secrets"), "{}", w.config_text());
}

/// "Clash with Environment": a variable in both lists marks the Secrets
/// row, naming it, and blocks Save.
#[test]
fn a_variable_in_environment_and_secrets_blocks_the_profiles_save() {
    let config = "[[profiles]]\nname = \"codex\"\nenv = { OPENAI_API_KEY = \"x\" }\n";
    let mut w = editing_codex(config);
    w.tab_to("Add Secrets");
    w.keys("enter");
    w.send("OPENAI_API_KEY");
    w.action("settings_next_field");
    w.type_secret("openai");
    let shown = w.shown();
    assert!(shown.contains("invalid=[\"Secrets 1 variable\"] can_save=false"), "{shown}");
    assert!(shown.contains("!OPENAI_API_KEY is also set in Environment"), "{shown}");
    w.action("settings_confirm");
    assert_eq!(w.config_text(), config, "a refused save wrote");
    // Naming another variable makes it savable again.
    w.tab_to("Secrets 1 variable");
    w.action("text_input_select_all");
    w.send("OTHER");
    assert!(w.shown().contains("invalid=[] can_save=true"), "{}", w.shown());
}

/// A Secrets row with no secret name blocks the profile's save too.
#[test]
fn a_secrets_row_without_a_name_blocks_the_profiles_save() {
    let mut w = Window::new("[[profiles]]\nname = \"codex\"\n");
    w.actions(&["open_settings", "settings_edit"]);
    w.tab_to("Add Secrets");
    w.keys("enter");
    w.send("OPENAI_API_KEY");
    assert!(w.shown().contains("invalid=[\"Secrets 1 value\"] can_save=false"), "{}", w.shown());
}

/// "Map a secret in a remote": the remote editor's Secrets list writes the
/// remote's table, and removing its last row removes the key.
#[test]
fn the_remote_editors_secrets_list_writes_the_remotes_table() {
    let config = "[[profiles]]\nname = \"Shell\"\n\n[remotes.a8]\ntype = \"ssh\"\nhost = \"a8\"\n";
    let mut store = fixture(false, vec![Outcome::Accept]);
    store.secrets.insert("openai-work".to_string(), "sk-w".to_string());
    let mut w = window_over(config, store);
    w.actions(&["open_settings", "settings_section_next", "settings_edit"]);
    assert!(w.shown().starts_with("section=Remotes mode=editor name=\"a8\""), "{}", w.shown());
    w.tab_to("Add Secrets");
    w.keys("enter");
    w.send("OPENAI_API_KEY");
    w.action("settings_next_field");
    w.type_secret("openai-work");
    assert!(w.shown().contains("secrets=[OPENAI_API_KEY=openai-work]"), "{}", w.shown());
    w.action("settings_confirm");
    assert!(w.config_text().contains("secrets = { OPENAI_API_KEY = \"openai-work\" }"), "{}", w.config_text());
    // The list shows the remote again; editing and removing the row removes the key.
    w.actions(&["settings_edit"]);
    w.tab_to("Secrets 1 remove");
    w.keys("enter");
    w.tab_to("Name");
    w.action("settings_confirm");
    assert!(!w.config_text().contains("secrets"), "{}", w.config_text());
}

/// A profile or remote the editors didn't map keeps what the file has:
/// opening and saving a profile with `secrets` leaves them.
#[test]
fn saving_a_profile_keeps_the_mappings_the_editor_showed() {
    let mut w = Window::new(MAPPED);
    w.actions(&["open_settings", "settings_edit"]);
    assert!(w.shown().contains("name=\"codex\""), "{}", w.shown());
    w.action("settings_confirm");
    assert_eq!(w.config_text(), MAPPED, "a save of nothing changed nothing");
}
