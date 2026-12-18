# Tasks

Before starting:
- G34 (the remote list, design "Design system") must be answered by the user. Task 4.3 draws what the answer chooses; the rest doesn't depend on it. Re-check that G34 is still free in `ui/README.md`'s gap list and in the open changes' designs.
- No wire, holder, core or state-file change belongs in this change. If a task seems to need one, stop and raise it as a design issue.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. Config (pure, `src/config.rs`)

- [ ] 1.1 Add `Config.remotes: BTreeMap<String, Remote>` (`[remotes.<name>]`, today's `RemoteTarget` keys with `connect_at_launch` and `attachments_dir`) and `RemoteRef::{Named, Inline}` with a hand-written `Deserialize` (a string or a table) on `Profile.remote` (design decisions 1 and 2). Verify with unit tests: a named remote parses; a profile's `remote = "A8"` reads `Named`; an inline table reads `Inline` as before; a typo inside an inline table reports serde's unknown-field text naming the key; `remote = 3` is a type error.
- [ ] 1.2 Add `ConfigFinding::{InlineRemote { profile }, UnknownRemote { name, profile }}` with their `Display` text, and `Config::profile_remote` returning `ProfileRemote::{Local, Remote, Unknown}` (decision 3). Verify with unit tests: one finding per inline profile; an unknown name is a finding and not a parse error, and the rest of the file loads; `profile_remote` resolves named, inline and unknown; the config line's text for both findings.
- [ ] 1.3 Make `Host::of` take the config and return `Result<Host, UnknownRemote>` (`src/server/host.rs`), leaving `identity()` and `PartialEq`/`Hash` unchanged, and move every consumer of `Profile.remote` to `profile_remote` (`session.rs`, `agent/spawn.rs`'s `attachments_dir`, `workspace/launch.rs`, `reattach.rs`, `picker/sessions.rs`, `settings_dialog/usage_model.rs`, `agent_options.rs`, `zone_tree.rs`). Verify with unit tests in `host.rs` that a named remote and an inline table with the same target give equal `Host`s and the same hash, and that two names for one target are one `Host`; run `cargo test -p brindle` to catch every moved site.
- [ ] 1.4 Make `reattach::eager_hosts` return every remote with `connect_at_launch`, named or inline, referenced or not, once per `Host` (decision 5). Verify with unit tests: an unreferenced named remote is eager; a named and an inline remote with the same target give one host; an inline table's flag still counts.
- [ ] 1.5 Add `Launch::Refused(Refusal::UnknownRemote(name))` to the pure launch decision (`src/workspace/launch.rs`) for a profile whose remote is unknown and no recorded session to attach. Verify with unit tests: a new tab refused; a restored zone with a session record attaches its recorded host; a restored zone without one refused.

## 2. Config edits (pure, `src/config_edit.rs`)

- [ ] 2.1 Add `ConfigEdit::SaveRemote { original, name, remote }` writing `[remotes.<name>]` (blank optional keys absent, `connect_at_launch` only when on) and, on a rename, renaming the table in place and every profile's `remote = "old"` (decision 6). Verify with unit tests over text with comments around the table and the profiles: a new remote; an edit keeping comments; a rename rewriting two profiles and leaving a third that names another remote.
- [ ] 2.2 Add `ConfigEdit::DeleteRemote { name }`, refused with `EditError::InUse(profiles)` when the text it applies to has a profile naming it. Verify with unit tests: an unused remote removed; an in-use one refused naming the profiles in config order.
- [ ] 2.3 Add `ConfigEdit::MoveRemote { at, name }` and make `write_profile` write `remote = "name"` for a named choice and keep an untouched inline table as written. Verify with unit tests: an inline table moved with its keys; a second identical inline table moved to the same name changes only the profile; a taken name with other keys refused; a profile saved with no remote change keeps its inline table byte for byte.

## 3. The Remotes section's model (pure, `src/settings_dialog/remotes.rs`)

- [ ] 3.1 Add `RemotesState` (decision 7): the list from the file's text (name order, target text, profile count, an unreadable remote with its error), the editor's fields and validation (today's target validation plus the name rule), and `ListMode` as the Theme list has it; add the file to `PURE_MODULES` and fcis's "Whole pure modules" table. Verify with unit tests: the list's rows and counts; a remote listed when another part of the file has an error; an empty list; a blank host, a bad port, a taken name and a name with a space each block saving; `SaveRemote` planned with `original` on a rename.
- [ ] 3.2 Add `RemotesState::delete` returning `DeleteCheck::{Delete, InUse(profiles)}` (decision 8). Verify with unit tests: an unused remote asks to confirm; an in-use one returns its profiles and plans no edit.
- [ ] 3.3 Add the profile editor's Remote choice to the profiles model (`src/settings_dialog/profiles.rs`: `none`, each named remote, `inline (…)` for an inline profile; the inline fields only on `inline`; the Attachments field on `inline` only) and Move to Remotes's name offer (from the host or container, made unique) (decision 9), and the profile list's remote text (decision 10). Verify with unit tests: the choice's options for a named, an inline and a local profile; the offered name `A8`, then `A8-2` when `A8` is a remote with other keys; the list text `A8`, `inline ssh:A8` and `lab (not defined)`.
- [ ] 3.4 Add the Remotes section's dump line (`--- settings section=Remotes …`) and `settings-row:NAME` for a remote's row. Verify with unit tests of the line in list and editor modes; update `docs/reference/debug-hooks.md` in the same commit.

## 4. The settings dialog (shell)

- [ ] 4.1 Add `Section::Remotes` after Profiles in `src/settings_dialog.rs` (the section list, ctrl-tab order, wrap, leaving it with unsaved edits held). Verify with view tests in a GPUI test window: the section list's order; shift-tab then down shows Remotes; an editor with unsaved edits holds the section.
- [ ] 4.2 Add `src/settings_dialog/remotes_view.rs`, composing `brindle-ui` only: the editor's `Field`, `Input`, `Select` and `Switch` (https://ui.shadcn.com/docs/components/field, …/input, …/select, …/switch), the `Button`s (https://ui.shadcn.com/docs/components/button), the delete confirmation and the in-use refusal as `Alert` (https://ui.shadcn.com/docs/components/alert), the list drawn as plain `Item`s (https://ui.shadcn.com/docs/components/item) until G34 is answered; add the file to `agent_views_compose_only`. Verify with view tests: New, type, save writes the table; a rename rewrites the profiles; delete of an in-use remote shows the refusal naming the profiles; delete of an unused one after confirming; and `cargo test -p brindle --test architecture` passes.
- [ ] 4.3 After G34 is answered: record the answer in design.md and `ui/README.md`'s gap list (with the date) and any Brindle addition in "Brindle additions"; build the list as chosen (for the proposed one, `Item`'s listbox and option semantics through `a11y::Semantic`, marked `//! Brindle addition (G34): …`, with component tests). Verify the component tests, the list's tree test in `src/test_support/a11y.rs`, and `brindle_additions_are_listed` pass.
- [ ] 4.4 Draw the profile editor's Remote choice, the target text beneath it, Edit remote, and Move to Remotes with its name prompt (`Select`, `FieldDescription`, `Button`, `Input`), and the profile list's remote text. Verify with view tests: picking `A8` saves `remote = "A8"`; an inline profile shows `inline ssh:A8` with its fields and saves an edited port inline; Move to Remotes writes the table and the name and the choice then shows `A8`; Edit remote opens the Remotes section on `A8`.

## 5. Launch and the tab (shell)

- [ ] 5.1 Apply `Launch::Refused(UnknownRemote)` in the workspace: open the tab with the notice "remote `NAME` isn't defined in the config" and start no session. Verify with a Workspace test in a GPUI test window: opening a profile naming an undefined remote gives one tab with that notice and no session request.
- [ ] 5.2 Show the two new findings on the config line. Verify with a Workspace test: a config with an inline profile and an unknown remote shows both findings, and saving the file without them clears the line.

## 6. End to end, docs

- [ ] 6.1 Add the e2e case `remote_named_profile` (`tests/e2e/cases/`): a config with `[remotes.box]` on the Docker test container and a profile naming it opens a tab whose shell runs in the container, and a second profile with the same target in an inline table shares its connection (one relay in the dump). Verify with `BRINDLE_E2E=1 scripts/with-xvfb cargo test --test e2e remote_named` run from a `systemd-run --user --scope`, skipped where Docker isn't available as the existing remote cases are.
- [ ] 6.2 Update README's "Remote hosts and containers" (the `[remotes.<name>]` form first, `remote = "<name>"` on a profile, the inline form as still read with its finding, `connect_at_launch` and `attachments_dir` on the remote, the Remotes section), and `assets/default-config.toml`'s commented example. Verify by loading the default config in a unit test (`Config::parse` of `DEFAULT_CONFIG` has no finding) and reading the README against the specs.
- [ ] 6.3 Update `docs/code-map.md`: `config.rs` (`remotes`, `RemoteRef`, `profile_remote`, the findings), `server/` (`Host::of` resolving a name, identity unchanged), `settings.rs`'s dialog sections (Remotes). Verify by reading it against the code.
- [ ] 6.4 Add a manual check to `docs/manual-checks/README.md`: the Remotes section with real keys and a pointer (list navigation, the editor's tab order, Orca reading a remote row and the in-use refusal). Verify by reading the steps against the built section.

## 7. Integration

- [ ] 7.1 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify both pass.

## Workflow follow-up

- Archive the change in the implementation PR once the review is done, syncing the four delta specs into the main specs.
- `remotes-default-directory` adds `cwd` to `Remote` next; it depends on 1.1 and 4.2.
