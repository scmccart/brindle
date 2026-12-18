# Tasks

Before starting:
- `remotes-named` must be built first: `cwd` is a key of its `Remote`, and the Default directory field goes in its Remotes editor.
- No wire, holder or core change belongs in this change (design decision 2). If a task seems to need one, stop and raise it as a design issue.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. The order (pure)

- [ ] 1.1 Add `src/start_dir.rs` with `Requested::{Path, Chosen}`, `Inputs`, `Source` and `start_dir` (design decision 1); place it in Band 5 in `tests/architecture.rs`'s `APP_BANDS` and `ports R15`'s list, and in `PURE_MODULES` and fcis's "Whole pure modules" table. Verify with a table of unit tests covering every rung on both host kinds: requested wins; the active zone wins over the remote's `cwd` but not over the profile's; the profile's `cwd` over the remote's; the remote's over `~`; `~` for a remote and the given home path locally when nothing applies; and that the result never lacks a directory.
- [ ] 1.2 Add `Remote.cwd` (on `[remotes.<name>]`, the only remote form), on `Remote` rather than the `RemoteTarget` a `Host` carries, so out of the endpoint (the remote's name, `remotes-named`) and of serialization, and `ConfigFinding::RemoteCwd { remote, value }` for a value neither absolute nor `~`-led (decision 4). Verify with unit tests: `/srv/app` and `~/x` read; `src` gives the finding and reads as absent; one remote's `Host` before and after its `cwd` changes is equal, with the same hash.

## 2. Callers (pure decisions, then their shells)

- [ ] 2.1 Make `SpawnRequest::remote` (`src/server/client/relay.rs`) take the resolved `StartDir` and always send a `cwd` (decision 2). Verify with unit tests that a profile and remote with no `cwd` send `~`, a remote `cwd` is sent as written, and a profile's `cwd` wins.
- [ ] 2.2 Make `with_checked_dir` fall back to the home path for a local directory that isn't one, except for `Source::Chosen` (decision 3), and rewrite the tests that pinned "home isn't tried" (`src/terminal/mod.rs`). Verify with unit tests: a removed profile `cwd` gives home; a present one is kept; a chosen one is left for the caller to refuse.
- [ ] 2.3 Route `new_tab_cwd`'s outcome, `session::resolve_cwd`'s remote branch, `zone_tree::split_dir`'s `Default` and `agent/spawn.rs`'s `directory()` through `start_dir` (decision 5). Verify with unit tests in each module: a restored remote zone with no recorded directory resolves to the remote's `cwd`, else `~`; a split onto another host with a pinless profile resolves the same; a remote agent with no `cwd` sends the remote's `cwd` or `~`; a local agent still prefers the launch's directory over home.
- [ ] 2.4 Add the `remote directory` row to `DirectoryModel` (`src/agent/directory.rs`, decision 6): after the active zone's row, before recent rows, not repeated, checked like a recent row. Verify with unit tests: the row's place with and without an active zone on the host; a recent directory equal to it listed once; not shown for `~` or an unset `cwd`; `not found` when the host says so.

## 3. Settings (from `remotes-named`'s Remotes section)

- [ ] 3.1 Add Default directory to `RemotesState` (decision 7): blank means `~`; relative values marked; written only when not blank. Verify with unit tests of the validation and the planned `SaveRemote`.
- [ ] 3.2 Draw it in `remotes_view.rs` with `Field`, `Input` and `FieldDescription` (https://ui.shadcn.com/docs/components/field, https://ui.shadcn.com/docs/components/input). Verify with a view test in a GPUI test window: typing `/srv/app` and saving writes `cwd`; `src` blocks Save with its message.

## 4. Workspace and end to end

- [ ] 4.1 Workspace tests in a GPUI test window for the agent palette and the first tab: the palette for `A8 Claude` with remote `cwd = "/srv/app"` lists `remote directory` first when the active zone is local; the first tab of an agent default profile on that remote asks for `/srv/app` (the start request's directory). Verify they pass.
- [ ] 4.2 Add the e2e case `ssh_home_directory` (`tests/e2e/cases/remote.rs`, on the SSH test container): a terminal profile with no `cwd` on a remote with none opened from a local zone prints the home directory for `pwd`, not `/`; with `cwd = "/srv"` on the remote it prints `/srv`; with the profile's `cwd = "/tmp"` it prints `/tmp`. Verify with `BRINDLE_E2E=1 scripts/with-xvfb cargo test --test e2e ssh_home` run from a `systemd-run --user --scope`.
- [ ] 4.3 Update README's remote section (`cwd` on a remote, the order of directories), `assets/default-config.toml`'s example, and `docs/code-map.md` (`start_dir.rs`, the new-tab directory paragraph, `with_checked_dir`). Verify by reading them against the specs, and that `Config::parse(DEFAULT_CONFIG)` has no finding.

## 5. Integration

- [ ] 5.1 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify both pass.

## Workflow follow-up

- Archive the change in the implementation PR once the review is done, syncing the five delta specs. `remotes-named` must be archived first: this change's settings-dialog delta names its remote editor.
- `profiles-ask-directory` uses `Requested::Chosen` and the palette's row order next.
