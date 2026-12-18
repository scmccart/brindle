# Tasks

Before starting:
- G34 (the remote list, design "Design system") must be answered by the user. Task 4.3 draws what the answer chooses; the rest doesn't depend on it. Re-check that G34 is still free in `ui/README.md`'s gap list and in the open changes' designs.
- No wire, holder, core or state-file change belongs in this change. If a task seems to need one, stop and raise it as a design issue.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. Config (pure, `src/config.rs`)

- [ ] 1.1 Add `Config.remotes: BTreeMap<String, Remote>` (`[remotes.<name>]`, today's `RemoteTarget` keys with `connect_at_launch` and `attachments_dir`) and `RemoteRef::{Named(String), Table}` with a hand-written `Deserialize` on `Profile.remote`: a string is `Named`, a table is `Table` with its contents skipped, and no `RemoteTarget` is kept on a profile (design decisions 1 and 2; **breaking**). Verify with unit tests: a named remote parses; a profile's `remote = "A8"` reads `Named`; an inline table, even one with an unknown key, reads `Table` and the rest of the file loads; `remote = 3` is a type error.
- [ ] 1.2 Add `ConfigFinding::{InlineRemote { profile }, UnknownRemote { name, profile }}` with their `Display` text (the inline one saying the table is no longer read and to move it under `[remotes.<name>]`; not `ConfigFinding::Removed`, whose "is ignored" text would imply the profile runs locally), and `Config::profile_remote` returning `ProfileRemote::{Local, Remote, Unusable(RemoteProblem::{Unknown, InlineTable})}` (decision 3). Verify with unit tests: one finding per profile with an inline table; an unknown name is a finding and not a parse error, and the rest of the file loads; `profile_remote` resolves named, local, unknown and inline-table; the config line's text for both findings.
- [ ] 1.3 Make `Host::of` take the config and return `Result<Host, RemoteProblem>` (`src/server/host.rs`), leaving `identity()` and `PartialEq`/`Hash` unchanged, and move every consumer of `Profile.remote` to `profile_remote` (`session.rs`, `agent/spawn.rs`'s `attachments_dir`, `workspace/launch.rs`, `reattach.rs`, `picker/sessions.rs`, `settings_dialog/usage_model.rs`, `agent_options.rs`, `zone_tree.rs`). Verify with unit tests in `host.rs` that two names for one target are one `Host` with the same hash, that a named remote's `Host` equals a recorded target serialized by today's build from an inline table with the same keys, and that an inline-table profile gives `Err(InlineTable)`; run `cargo test -p brindle` to catch every moved site.
- [ ] 1.4 Make `reattach::eager_hosts` return every named remote with `connect_at_launch`, referenced or not, once per `Host` (decision 5). Verify with unit tests: an unreferenced named remote is eager; two named remotes with the same target give one host; an inline table's `connect_at_launch = true` connects nothing.
- [ ] 1.5 Add `Launch::Refused(Refusal::Remote(RemoteProblem))` to the pure launch decision (`src/workspace/launch.rs`) for a profile whose remote is unknown or an inline table and no recorded session to attach. Verify with unit tests: a new tab refused for each problem, never launched locally; a restored zone with a session record attaches its recorded host in both cases; a restored zone without one refused.

## 2. Config edits (pure, `src/config_edit.rs`)

- [ ] 2.1 Add `ConfigEdit::SaveRemote { original, name, remote }` writing `[remotes.<name>]` (blank optional keys absent, `connect_at_launch` only when on) and, on a rename, renaming the table in place and every profile's `remote = "old"` (decision 6). Verify with unit tests over text with comments around the table and the profiles: a new remote; an edit keeping comments; a rename rewriting two profiles and leaving a third that names another remote.
- [ ] 2.2 Add `ConfigEdit::DeleteRemote { name }`, refused with `EditError::InUse(profiles)` when the text it applies to has a profile naming it. Verify with unit tests: an unused remote removed; an in-use one refused naming the profiles in config order.
- [ ] 2.3 Make `write_profile` write `remote = "name"` for a named choice and remove `remote` for `none`, replacing an old inline table in either case, and never write a table. Verify with unit tests: a local profile given `A8`; a named profile set to `none`; an inline table replaced by `remote = "A8"` with the comments around the profile kept.

## 3. The Remotes section's model (pure, `src/settings_dialog/remotes.rs`)

- [ ] 3.1 Add `RemotesState` (decision 7): the list from the file's text (name order, target text, profile count, an unreadable remote with its error), the editor's fields and validation (today's target validation plus the name rule), and `ListMode` as the Theme list has it; add the file to `PURE_MODULES` and fcis's "Whole pure modules" table. Verify with unit tests: the list's rows and counts; a remote listed when another part of the file has an error; an empty list; a blank host, a bad port, a taken name and a name with a space each block saving; `SaveRemote` planned with `original` on a rename.
- [ ] 3.2 Add `RemotesState::delete` returning `DeleteCheck::{Delete, InUse(profiles)}` (decision 8). Verify with unit tests: an unused remote asks to confirm; an in-use one returns its profiles and plans no edit.
- [ ] 3.3 Replace the profile editor's remote fields with the Remote choice in the profiles model (`src/settings_dialog/profiles.rs`: `none` and each named remote; no target fields and no Attachments field, for any profile; an inline-table profile opening with no choice, an error on it and Save unavailable until a choice) (decision 9), and the profile list's remote text (decision 10). Verify with unit tests: the choice's options and selection for a named and a local profile; an inline-table profile's error and blocked save, then saving with `A8` planned; an agent profile on a remote has no Attachments field; the list text `A8`, `lab (not defined)` and `inline table (not read)`.
- [ ] 3.4 Add the Remotes section's dump line (`--- settings section=Remotes …`) and `settings-row:NAME` for a remote's row. Verify with unit tests of the line in list and editor modes; update `docs/reference/debug-hooks.md` in the same commit.

## 4. The settings dialog (shell)

- [ ] 4.1 Add `Section::Remotes` after Profiles in `src/settings_dialog.rs` (the section list, ctrl-tab order, wrap, leaving it with unsaved edits held). Verify with view tests in a GPUI test window: the section list's order; shift-tab then down shows Remotes; an editor with unsaved edits holds the section.
- [ ] 4.2 Add `src/settings_dialog/remotes_view.rs`, composing `brindle-ui` only: the editor's `Field`, `Input`, `Select` and `Switch` (https://ui.shadcn.com/docs/components/field, …/input, …/select, …/switch), the `Button`s (https://ui.shadcn.com/docs/components/button), the delete confirmation and the in-use refusal as `Alert` (https://ui.shadcn.com/docs/components/alert), the list drawn as plain `Item`s (https://ui.shadcn.com/docs/components/item) until G34 is answered; add the file to `agent_views_compose_only`. Verify with view tests: New, type, save writes the table; a rename rewrites the profiles; delete of an in-use remote shows the refusal naming the profiles; delete of an unused one after confirming; and `cargo test -p brindle --test architecture` passes.
- [ ] 4.3 After G34 is answered: record the answer in design.md and `ui/README.md`'s gap list (with the date) and any Brindle addition in "Brindle additions"; build the list as chosen (for the proposed one, `Item`'s listbox and option semantics through `a11y::Semantic`, marked `//! Brindle addition (G34): …`, with component tests). Verify the component tests, the list's tree test in `src/test_support/a11y.rs`, and `brindle_additions_are_listed` pass.
- [ ] 4.4 Draw the profile editor's Remote choice, the target text beneath it, the inline-table error and Edit remote (`Select`, `FieldDescription`, `FieldError`, `Button`), and the profile list's remote text. Verify with view tests: picking `A8` saves `remote = "A8"`; an inline-table profile shows the error with Save unavailable, and picking `A8` then saving replaces the table; Edit remote opens the Remotes section on `A8`.

## 5. Launch and the tab (shell)

- [ ] 5.1 Apply `Launch::Refused(Refusal::Remote(…))` in the workspace: open the tab with the reason on its notice line ("remote `NAME` isn't defined in the config", or that the profile's inline remote table is no longer read and to move it under `[remotes.<name>]`) and start no session, local or remote. Verify with Workspace tests in a GPUI test window: opening a profile naming an undefined remote gives one tab with that notice and no session request; opening a profile whose `remote` is an inline table gives one tab with the inline-table notice and no session request, local or remote.
- [ ] 5.2 Show the two new findings on the config line. Verify with a Workspace test: a config with an inline-table profile and an unknown remote shows both findings, and saving the file without them clears the line.

## 6. End to end, docs

- [ ] 6.1 Add the e2e case `remote_named_profile` (`tests/e2e/cases/`): a config with `[remotes.box]` on the Docker test container and a profile naming it opens a tab whose shell runs in the container, and a second remote with the same target under another name shares its connection (one relay in the dump). Verify with `BRINDLE_E2E=1 scripts/with-xvfb cargo test --test e2e remote_named` run from a `systemd-run --user --scope`, skipped where Docker isn't available as the existing remote cases are.
- [ ] 6.2 Update README's "Remote hosts and containers" (the `[remotes.<name>]` form, `remote = "<name>"` on a profile, inline tables no longer read with the proposal's before/after edit, `connect_at_launch` and `attachments_dir` on the remote, the Remotes section), and `assets/default-config.toml`'s commented example. Verify by loading the default config in a unit test (`Config::parse` of `DEFAULT_CONFIG` has no finding) and reading the README against the specs.
- [ ] 6.3 Update `docs/code-map.md`: `config.rs` (`remotes`, `RemoteRef`, `profile_remote`, the findings), `server/` (`Host::of` resolving a name, identity unchanged), `settings.rs`'s dialog sections (Remotes). Verify by reading it against the code.
- [ ] 6.4 Add a manual check to `docs/manual-checks/README.md`: the Remotes section with real keys and a pointer (list navigation, the editor's tab order, Orca reading a remote row and the in-use refusal). Verify by reading the steps against the built section.

## 7. Integration

- [ ] 7.1 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify both pass.

## Workflow follow-up

- The implementation PR's title marks the break with `!` (for example `feat(remotes)!: name remotes under [remotes.<name>]`).
- Archive the change in the implementation PR once the review is done, syncing the five delta specs into the main specs.
- `remotes-default-directory` adds `cwd` to `Remote` next; it depends on 1.1 and 4.2.
