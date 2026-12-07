# Design

## Context

See proposal.md for why. What the code does today, as far as it shapes this design:

- **The editor** (`src/settings_dialog/profiles.rs`) is a GPUI-free model, `ProfileEditor`, with a view half on `SettingsDialog`. `Field` is a closed enum of 18 settings in `FIELDS` order; `visible_fields` hides the other remote kinds' fields; `Values` holds the text fields (`TEXT_FIELDS`), theme, remote kind, engine, and two values it keeps without showing (`connect_at_launch` while local, the remote's `attachments_dir` always); `result(others) -> Result<Profile, Vec<(Field, String)>>` validates; `preview` gives the profile's open zones a theme and font size. `Target` is `New` or `Saved(ProfileKey)`.
- **Agent profiles are refused in three places:** `ProfilesState::selected_terminal_entry` (Edit, Duplicate, enter and a double-click), `enabled(Btn::Edit | Btn::Duplicate)`, and `config_edit::upsert_profile`, which refuses an agent `Profile` and any table whose `type` is `agent`, because `write_profile` writes no `type`. `ProfilesState::note` shows `AGENT_PROFILES_IN_FILE` under the list.
- **The dialog reads each `[[profiles]]` entry with serde alone** (`config_edit::profiles`, `try_into::<Profile>()`), past errors elsewhere in the file. `Config::parse`'s agent checks (a command; `options_error`'s bounds: 32 entries, no empty key, no key or text over 1 KiB or with a control character) run only on a whole load. So the dialog already reads an agent profile that made the config fall back to its defaults.
- **A save rewrites every key it knows** (`write_profile`): `name`, `remote` (rebuilt as an inline table, which also turns a `[profiles.remote]` sub-table inline), `command`, `args`, `cwd`, `env` (rebuilt), `theme`, `font_size`, and removes the `tmux*` keys. It never touches `type`, `options` or `terminals`.
- **Open zones already follow the config:** `Workspace::apply_config` calls `ZoneTreeView::follow_profiles` (by name, through the dialog's renames) and `restyle`, whose `ZoneContent::set_profile` reaches an agent zone (`AgentView::set_profile`, `Agent::set_profile_name`); the editor's preview goes the same way (`set_profile_preview`). A continue builds its request from the profile as the config has it now (`spawn::continuing_profile`, `Agent::restart`, `Agent::renew`), as does a split (`split_choice`) and a stopped zone's New conversation (`renew`). `continuing` and `continuing_listed` send no starting values. A zone's `ZoneSpec.host` never changes, and `split_host` keeps a split of the zone's own profile on it.
- **`brindle-ui`** has what the form needs: `Input`/`TextInput`, `Select`, `Switch`, `Checkbox`, `Button` with `ButtonVariant::{Outline, Ghost}`, `ButtonSize::{Sm, IconSm}` and `Icon::{Plus, X}`. It has no `Field`, `FieldSet` or `InputGroup`; the editor lays out shadcn's horizontal Field by hand (a 120 px label column, controls at least `FIELD_HEIGHT` tall, the error under the control at its natural height).
- **Exceptions:** `profiles.rs` holds three of `railway R3`'s thirteen `_ =>` allows, on `Field` (`choice_index`, `choose`, `profile_field_handle`), each to be removed "when its `match` is next changed".

## Goals / Non-Goals

**Goals:** every agent profile key the config has is editable in the dialog; a new agent profile can be made there; a profile the editor saves is one the config loads; an edit never restarts or disturbs a running agent; every decision is in the GPUI-free model or a pure function with unit tests (`fcis R1`, `R8`); the agent's table keeps what the user didn't change.

**Non-Goals:** reading an agent's options from a session (decision 4); templates for named agents (decision 3); changing a saved profile's type (decision 2); restarting running agents on a save (decision 8); the `[agent]` table (`tool_details`, `plan_details`, `attachments_dir`, `attachments_keep_days`), which isn't a profile's; editing the environment as rows (open question 2); any change to the terminal server, the wire, the session state or the config's keys.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `ProfileEditor`: the type, option rows, `terminals`, the attachments directory, `visible_fields` by type, `result` → `Invalid`, placeholders and notes by type | pure model | `brindle`, `src/settings_dialog/profiles.rs` |
| `ProfilesState`: Edit and Duplicate of agent profiles, `save` with the opened profile, `describe` | pure model | same |
| `option_text_problem` (shared by `options_error` and the editor), `OptionSetting::{from_field, field_text}`, building an agent `Profile` | pure | `src/config.rs` |
| `upsert_profile`'s type check, `write_profile` writing only what changed, `type`, `options`, `terminals`, `attachments_dir` | pure (a `toml_edit` document in, the same document out) | `src/config_edit.rs` |
| The Type select, option rows' inputs and buttons, the Run commands switch, focus stops, `field=` names | shell (the dialog entity's render and subscriptions) | `src/settings_dialog/profiles.rs` view half, `src/settings_dialog.rs` |
| Applying a save to open zones | shell, unchanged | `Workspace::apply_config`, `ZoneTreeView::{follow_profiles, restyle}` |

No crate reference changes (`ports R1`); `brindle-ui` gains nothing (`ports R2`); no platform `cfg` (`ports R4`). The view only gathers input, calls the model and applies its answer (`fcis R1`, `R10`): which fields show, what is invalid, which row "Add option" made (`fcis R9`: the model returns its id for the view to focus) and what a save writes are all the model's.

## Decisions

### 1. One editor, its fields by type (`types R1`, `R2`)

The terminal profile's editor gains the agent's fields rather than a second editor or section. `Field` gains `Type`, `AttachmentsDir`, `Options` and `Terminals`; `FIELDS` becomes Name, Type, Remote, the ssh fields, the container fields, Connect at launch, Attachments, Command, Arguments, Directory, Environment, Starting options, Run commands, Theme, Font size, Default. `visible_fields` adds three filters: Type only for a new profile, Starting options and Run commands only for an agent, Attachments only for an agent on a remote. `Field::placeholder` and the heading take the type: an agent's command reads "an ACP agent's command, e.g. codex-acp", its arguments "shell words, e.g. --acp", its directory "default (home, or where brindle agent ran)".

*Why one editor:* every other field means the same for both types (`agents-profiles` decision 2 kept one `Profile` struct for that reason), and the remote target's fields, validation, preview and save are shared. *Rejected:* an agent editor of its own, which would duplicate all of that.

### 2. The type: chosen for a new profile, fixed once saved

A new profile's editor (New, or Duplicate) shows a Type select (`terminal`, `agent`) after the name, as Remote is a select that shows and hides fields. `ProfileEditor::choose_kind` does nothing on a saved target, and `Field::Type` is never visible there, so a saved profile's type can't change; the heading says `Edit agent "Claude"`. Values typed into a hidden type's fields are kept while the editor is open, as `connect_at_launch` is kept while local, and `result` builds the `Profile` from the chosen type's fields only.

*Why fixed:* a saved profile's type decides what its open zones are. Changing it would leave a terminal zone whose profile is now an agent profile (its splits then ask `split_choice` for a terminal profile and find another one) or an agent zone whose Continue finds no agent profile (`ProfileFound::Gone`); and it would have to drop or keep the other type's keys (`terminals` on a terminal profile is a config error). *Rejected:* a Type field on saved profiles; a menu on New, or a second New button, which add a control where the editor's own select already fits shadcn's form.

### 3. Creating one: a blank agent profile, or a duplicate; no templates (stub Q3)

New with Type `agent` gives an agent profile with no command, named `Profile N` as New does today; its command field is marked until one is typed (decision 5). Duplicate copies an agent profile with all its keys, type included (`Values` keeps `attachments_dir`, and now `options` and `terminals`).

*Rejected:* built-in templates for Claude, Codex, Copilot and Antigravity. Their command lines are third-party and change between adapter releases (README already notes `@zed-industries/claude-code-acp` giving way to `@agentclientprotocol/claude-agent-acp`), differ per platform (`cmd /c npx …` on Windows) and per install, so Brindle would ship command lines it can't keep right. README's examples and Duplicate cover the need. Open question 3 leaves the door open.

### 4. Starting options: typed rows, not read from a session (stub Q1)

The options are rows of a key field, a value field and a remove button, with an "Add option" button after them: shadcn's array-field pattern (the Field docs' "Array Fields": a `FieldSet` with its legend and description, a row per item with its own `FieldError`, a ghost `icon-xs` remove button with an `X`, and an outline `sm` "Add …" button). `brindle-ui` has no `InputGroup`, so the remove button sits beside the two inputs rather than inside the value's, a ghost `IconSm` button with `Icon::X` and the tooltip "Remove option"; "Add option" is an outline `Sm` button with `Icon::Plus`. The rows sit in the Starting options field's control column, with the description under them (how keys and values match, and that the model is set first).

```rust
pub struct OptionRowId(u32);          // minted by the editor, never reused
struct OptionRow {
    id: OptionRowId,
    key: String,
    value: String,
    /// The entry the row was read with, so a row left as it was gives it back as the file had it.
    read: Option<(String, OptionSetting)>,
}
```

- **Rows are named by `OptionRowId`, never by place** (`types R3`, `R4`): the view keeps one pair of inputs and a remove button per id, so removing row 2 of 3 can't hand row 3's inputs to another row. The dump numbers rows by place, for display only.
- **Values:** a value of exactly `true` or `false` is `OptionSetting::Flag`, any other text `Text` (`OptionSetting::from_field`); a row whose key and value are as read gives back `read`, so `fast = "true"` stays a string unless its row is edited. Rows open in key order (the config's `BTreeMap`), and added rows go last until the next open.
- **Bounds:** "Add option" is disabled at `MAX_STARTING_OPTIONS` (32) rows; a row whose key and value are both blank is left out of the save, so an unused "Add option" doesn't block it.
- **Not read from a session.** The config's keys are agent-independent on purpose (`agents-option-defaults` decisions 1 and 2: category words first, then ids, then names), matched by the server at each start against what the agent offers then, so the dialog can't know which agent version a profile will run (a remote endpoint, a `PATH` change, an adapter update). Reading a session would mean starting or attaching an agent from the dialog (a round trip and perhaps a login, off the UI thread, `process R13`), or reading an open zone's options and matching keys against them with a second copy of the server's `acp/reduce/starting.rs::resolve`, which the app can't call (`ports R1`) and which would drift. *Rejected:* a select of the options an open zone offers (open question 1 keeps it as a possible follow-up); one line of `KEY=VALUE` shell words like Environment, which can't tell the text `"true"` from the flag, needs quoting for names with spaces (`"Fast mode"`), and puts every entry's error on one field.

### 5. Validation: the config's own checks, inline, from one function (stub Q2)

`result` returns `Result<Profile, Vec<Invalid>>`:

```rust
pub enum OptionPart { Key, Value }
pub enum At { Field(Field), Option(OptionRowId, OptionPart) }
pub struct Invalid { pub at: At, pub why: String }
```

- An agent profile's blank command: "an agent profile needs a command" (`Config::parse`'s words).
- Each option row: a value without a key ("give the option's key"), a key without a value ("give a value: a choice, or true or false"), a key an earlier row has exactly ("\"mode\" is set above"), and `option_text_problem(text) -> Option<OptionTextProblem { TooLong, ControlCharacter }>` on the key and a text value. `config::options_error` calls the same function, so the editor and the config can't disagree (`types R6`: one parse, one rule); a test runs every bound through both.
- The editor is stricter than the config in one place: a key with a blank value, which the config loads (`mode = ""`) but which can't name a choice. Opening such a profile marks the row, as a word that can't be quoted is marked today.
- Errors show at their field or row, Save is unavailable while any is shown, and the dump's `invalid=[…]` lists their labels (`railway R7`, `R10`: findings, collected and shown together, not errors).
- **Not checked:** whether the agent offers an option (decision 4), and whether the command exists, which needs IO the model doesn't do (`fcis R3`) and means nothing for a remote profile; the zone reports both when it runs the profile (`agents-profiles` decision 13, `agents-option-defaults` decision 3).
- So the dialog can fix a profile the config refused: an agent profile with no command, or options past the bounds, reads in the dialog (Context) and opens with its problems marked.

### 6. The agent's other settings

- **Run commands** (`terminals`): a `Switch` with a clickable note, as Connect at launch has: "Let the agent have commands run on its host as you, outside its own sandbox". On writes nothing new (the key is removed unless the file's `true` was left as it was, decision 7); off writes `terminals = false`. `Values.terminals: bool`; `Profile` gains a setter for `terminals_key`, as it does a constructor for an agent `kind` (both `pub(crate)` and documented as config-only today).
- **Attachments** (`attachments_dir`): a text field, for an agent on an ssh or container target, placeholder "the remote user's cache directory". `Values` already keeps the value; it becomes editable. A terminal profile keeps it hidden and unchanged, as today. The label is "Attachments", since no field label may wrap (`settings-dialog`'s "Profile editor rows share one control height"); "Starting options" and "Run commands" are no longer than "Connect at launch".
- **The note beside the buttons** by type: today's for a terminal profile; for an agent, "Theme and font size show on this profile's zones now. Running agents keep the rest; new zones and continued conversations take it, and starting options apply to new conversations."

### 7. A save writes only what changed, and keeps the type

```rust
ConfigEdit::SaveProfile { at: Option<ProfileRef>, opened: Option<Profile>, profile: Profile, default: DefaultChange }
```

- `Target::Saved` carries the profile the editor opened (`Target::Saved { key, opened }`), so "opened" exists exactly when the profile does (`types R1`); `save` passes it on.
- `write_profile(table, opened, profile)` writes a setting only when it differs from `opened`'s, compared by meaning (`Profile::terminals()`, not the key's spelling; the remote target as a whole). `env` and `options` change entry by entry through `TableLike`, which an inline table and a `[profiles.options]` sub-table both are, so untouched entries keep their comments and the table its form. A new profile (`opened` is `None`) writes every non-blank setting, as today, with `type = "agent"` after the name for an agent. The `tmux*` keys are still removed on every save.
- **The type check:** `upsert_profile` reads the table's type (no `type`, or `"terminal"`, is a terminal; `"agent"` an agent; anything else neither) and refuses a save whose profile's type differs, with `PROFILE_TYPE_CHANGED` ("The profile's type changed in the config file since the profiles were read; reopen the Profiles section."), beside `PROFILES_CHANGED`. It replaces `AGENT_PROFILES_IN_FILE` and its refusal.
- *Why only what changed:* an agent table is hand-written more than a terminal's (`options` often with a comment per entry, `[profiles.options]` sub-tables, a remote with `attachments_dir`), and today's rewrite would flatten them on any save. It also stops a save from overwriting a key changed in the file after the dialog read it, when the user didn't change that key. Terminal profiles get the same behaviour; their saved values are unchanged. *Rejected:* rewriting the whole table, as today.

### 8. Edits and open zones: nothing restarts

A save reloads the config as today, and each open zone takes what applies to it through code that exists (Context): theme and font size now (and as a preview while editing); a rename now; command, arguments, environment and `terminals` at the next agent the profile starts (a new zone, a split, a stopped zone's New conversation, Continue conversation, a terminal login's restart); the directory at new zones; starting options at new conversations; the remote target at new tabs; where attachments are kept at the next session's start (`Keeping::of`). The editor's note (decision 6) says so, and the `profiles` delta specifies it.

*Rejected:* restarting a profile's running agents on a save, or asking whether to: a restart ends a turn the user can't get back (`agents-profiles` decision 1's reason for asking before a close), and Continue conversation, a split or a new tab already start the agent with the saved settings when the user wants them.

### 9. The dump and the debug hooks (`testing R2`)

- The editor's dump line gains, after `connect_at_launch=…`: ` kind=terminal|agent terminals=on|off|- options=[KEY=VALUE, …]|-` (the rows as typed, `-` for a terminal profile). Existing checks on the line keep matching.
- `field=` names an option row's controls by place, `option N key`, `option N value` and `option N remove`, and the button `Add option`; `focused_label` returns a `Cow<'static, str>` for that.
- No new hook: the cases reach the Type select, the rows and the buttons with `settings_next_field`, `--key` (enter, down, space) and `--send`, as the Connect at launch case does.

### 10. The `railway R3` exceptions in `profiles.rs` end

`choice_index`, `choose` and `profile_field_handle` match `Field`, which this change grows, so each becomes exhaustive and loses its `#[allow(clippy::wildcard_enum_match_arm, …)]`. `docs/architecture/README.md`'s exception row drops `src/settings_dialog/profiles.rs 3` and counts 10.

## Config, versions and the server

- **No config key is added or changed** (`process R15`): the dialog writes `type`, `options`, `terminals` and `remote.attachments_dir`, which this build reads and documents. A Brindle from before `agents-profiles` rejects a config with an agent profile and runs on defaults, as it does with a hand-written one (`agents-profiles` decision 2); the dialog adds no new way to reach that.
- **No wire message, state file or server behaviour changes**, so `process R1`–`R6` and `R12` aren't touched: a save reaches the server only through what a new zone, split or continue already sends.

## Tests

- **Unit** (`fcis R8`, `testing R1`): `profiles.rs` — an agent profile opens with its fields and values; Edit, Duplicate, enter and a double-click open it; the Type select only for a new profile and `choose_kind` a no-op on a saved one; hidden type's values kept and not saved; rows added, edited and removed by id (a removed middle row leaves the others' text); `Add option` disabled at 32; a blank row dropped; `true`/`false` as flags and an untouched `"true"` kept; every `Invalid` with its `At`; `save` carrying `opened`; the dump line. `config.rs` — `option_text_problem` and `options_error` agree on every bound. `config_edit.rs` — a new agent profile's table (`type`, `options`, `terminals = false`, a remote's `attachments_dir`); a save that changed only `font_size` leaves the rest of a commented agent table, with a `[profiles.options]` sub-table, byte for byte; `env` and `options` changed entry by entry; the type check both ways (replacing `a_profile_save_onto_an_agent_table_is_refused`); `every_edit_keeps_an_agent_table_byte_for_byte` kept for every edit but a save of that profile.
- **E2E** (`testing R13`, `R15`), in `tests/e2e/cases/agent.rs`, replacing `agent-settings-profiles`: `agent-settings-profile-edit` (the list, Edit on the agent profile, a changed argument, an added option, Run commands off, saved: the table's other lines byte for byte; then a move), `agent-settings-profile-new` (New, Type `agent`, Save unavailable until a command is typed, an option added, saved; the profile opened by its ctrl-alt-N action, its fake agent set to the option before it is ready), `agent-settings-profile-invalid` (a repeated key, a key without a value, a refused config fixed and loaded) and `agent-settings-profile-zones` (with a zone of the profile ready, the arguments changed to a second fake agent script and saved: the zone stays ready on its session, and a split runs the second script, whose agent name the dump shows; a previewed theme shows on the zone in a capture and Discard puts it back).
- **Manual** (`testing R16`): pointer presses on Add option, a row's remove button, the Run commands switch and its note, and the Type select; the rows' look in brindle-light, brindle-dark and solarized-dark and at a large UI font, with no label wrapping.

## Risks / Trade-offs

- [The user expects a save to reach a running agent] → the editor's note says it doesn't; Continue, a split or a new tab take it.
- [The editor and the config drift on what is valid] → one `option_text_problem`, and a test that runs every bound through both.
- [`true` typed in a row becomes a flag, where the user meant the text] → an untouched row keeps the file's form; on a toggle the server matches both forms alike, and on a select of `off`/`on` only the flag matches `on`, which is what `true` means there.
- [Writing only what changed keeps a value the file has but the editor doesn't show] → the editor shows every key it writes; it never wrote the others either.
- [Option rows add focus stops] → three per row and one Add button, at most 32 rows, in the editor's scrolling body.

## Migration Plan

Nothing to migrate: no key, format or default changes. Rollback is reverting the change; a config the dialog wrote stays valid.

## Open Questions

Each is deferrable: none changes the specs or the tasks above. Recommendations are the implementer's; the user decides.

1. **Suggest an open zone's options.** "Add option" could offer the options an open zone of the profile currently offers, and a row could list a known option's choices. *Recommendation:* a follow-up change, if wanted, after moving `resolve` somewhere both binaries can call it (perhaps `brindle-transcript`, where `SessionOption` lives), so a hint never disagrees with what the server sets.
2. **Environment as rows** for both types, matching the options. *Recommendation:* a follow-up of its own, since it changes the terminal profile's editor and its spec ("environment, as one line of `KEY=value` shell words").
3. **Templates for known agents.** *Recommendation:* none (decision 3); revisit if adapters settle on stable commands.
4. **An Agents section** for the `[agent]` table. *Recommendation:* a separate change; those keys aren't a profile's.
