# Design

## Context

See `proposal.md` for why. The directory palette is `agents-directory-picker`'s (archived 2026-12-06):

- **Model.** `src/agent/directory.rs` (pure, in `PURE_MODULES`): `DirectoryModel` (the rows, the lookups' state, the typed path), `DirChoice::{In(path), Home}`. Nothing in it is agent-specific but its place and names.
- **Shell.** `src/workspace/directory.rs`: `ask_directory(profile, host, then: DirThen::{Tab, Split}, …)` opens the palette; `pinned(profile)` is the profile's non-empty `cwd`; recording a recent directory goes through `RecentStore` (`recent-dirs.toml`, one list per `Host`).
- **When.** `launch::agent_start(requested, host, pins, opened, has_tabs) -> AgentStart::{Start, Ask}` (`src/workspace/launch.rs`): ask only for `OpenedBy::Window`, no usable request, no pin, and a window that has a tab. `zone_tree::split_dir(split_dir, same_host, pins, kind) -> SplitDir::{In, Default, Ask}`: a split asks only for an agent with nothing to inherit and no pin.
- **Lookups.** `FIND_DIRS`/`DIRS`, gated by `WELCOME.find_dirs`, answered by the core's finder workers (`process R8`), work for local, SSH and container hosts alike.
- **Refusal.** `SPAWN_AGENT.cwd_required` makes the core call `platform::required_directory` and answer `ERROR "<dir> isn't a directory here"` rather than start in home (`remote-agent/src/server/core/agents.rs`). The terminal `SPAWN` has no such field: the holder's `start_directory` falls back to home for a missing directory.
- **After `remotes-default-directory`:** `remote_start` and `local_start` (`src/start_dir.rs`) resolve requested > active zone > profile `cwd` > remote `cwd` > `~`; this change adds `Requested::Chosen` (and its `Source`) for a palette choice, as it is the first to produce one, and the palette lists `active zone`, `remote directory`, `recent`, `home directory` in that order.

## Goals / Non-Goals

**Goals:**

- One palette, one model and one launch decision for both zone kinds.
- The default directory one keypress away: highlighted first, enter accepts it.
- A chosen directory is never silently replaced, for terminals as for agents.

**Non-Goals:**

- Asking on restore, reattach, the first tab or a launch command (D7.2).
- A per-launch "ask this time" command or key (a later change if wanted).
- Asking for a directory when a profile is opened by `brindle terminal`/`brindle agent` without `-d`: those are scripted launches and keep starting in the default.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `AskCwd::{KindDefault, Always, Never}` on `Profile` | pure (config parsing) | `brindle`, `src/config.rs` |
| `zone_start` (was `agent_start`), `ZoneStart::{Start, Ask}` | pure | `src/workspace/launch.rs` |
| `split_dir` taking `AskCwd` | pure | `src/zone_tree.rs` |
| `DirectoryModel`, `DirChoice`, the `profile directory` row | pure (moved, in `PURE_MODULES`) | `src/directory_palette.rs` (new place, Band 5, `ports R15`) |
| `ask_directory` for both kinds, `DirThen` carrying the zone's kind | shell (entity) | `src/workspace/directory.rs` |
| A chosen terminal directory sent as required; the refusal shown in the tab | shell | `src/terminal/mod.rs`, `src/server/client/relay.rs` |
| `Spawn.cwd_required` | codec | `brindle-remote-protocol`, `remote-protocol/src/client.rs` |
| The core's check | server role (loop) | `brindle-remote-agent`, `remote-agent/src/server/core/` |
| The profile editor's field | model + view (pre-rule file) | `src/settings_dialog/profiles.rs` |

## Decisions

### 1. `ask_cwd` (D7.1; `types R1`, `R6`)

```rust
pub enum AskCwd {
    /// Key absent: an agent profile asks when it pins no `cwd`; a terminal profile never asks.
    KindDefault,
    Always,
    Never,
}
```

Parsed from `ask_cwd = true | false` (absent is `KindDefault`), so a bool and an `Option` can't disagree. `false` on an agent profile replaces the `cwd = "~"` workaround; `cwd = "~"` keeps working, as a pin. The name follows `cwd`; `ask_directory` was the alternative.

### 2. One launch decision (`fcis R1`, `R8`)

```rust
pub enum ZoneStart { Start(Option<PathBuf>), Ask }
pub fn zone_start(requested: Option<PathBuf>, host: &Host, kind: ProfileKind, ask: AskCwd, pins: bool, opened: &OpenedBy, has_tabs: bool) -> ZoneStart;
```

A usable request always starts (restore, `-d`, a forwarded launch). Otherwise only `OpenedBy::Window` with a tab in the window can ask (D7.2: the first tab and launch commands never do), and it asks when `ask` is `Always`, or `KindDefault` for an agent that doesn't pin. `Never`, and `KindDefault` for a terminal, start. Table-tested over every combination, replacing `agent_start`'s tests.

`split_dir` gains `ask`: `Always` asks for every split (the split zone's directory, when on the same host, is the palette's `active zone` row and so the highlighted default); `Never` never asks (a pinless agent splitting onto another host starts in its default directory); `KindDefault` keeps today's rule.

### 3. The palette for both kinds

`src/agent/directory.rs` moves to `src/directory_palette.rs` unchanged in behaviour (Band 5 beside `recent_dirs`, which it already uses; `palette_rows` is Band 6), so `workspace` and `zone_view` reach it without naming `agent` (`ports R15`). `ask_directory` takes the profile of either kind; `DirThen::{Tab, Split}` already carries what to open, and the zone it opens follows the profile's kind. The palette's title names the profile as today.

The rows (from `remotes-default-directory`'s order) gain one before all others: the profile's `cwd`, when the profile sets one (so it asks only by `Always`), marked `profile directory`. The highlighted row is the first: the profile's directory, else the active zone's, else the remote's, else the most recent directory (today's agent behaviour, kept so a person who works across checkouts gets their last one first). The order is `start_dir`'s, so "pre-filled with the default" means the default is the highlighted row whenever the default is anything but `~`.

A directory chosen for either kind is recorded as the host's most recent (one list per endpoint, shared, as the palette offers it to both; for a remote the endpoint is its name, as `remotes-named` makes it, so two remotes on one machine keep two lists). Choosing `~` records nothing, as today.

### 4. A chosen directory is required (D7.3; `railway R6`)

A palette choice reaches `start_dir` as `Requested::Chosen(dir)`, a variant this change adds (`remotes-default-directory` has none). For a terminal, the spawn request carries `cwd_required = true` with that directory; `DirChoice::Home` is sent as `~` with `cwd_required = false` (home can't be gone). Locally, `with_checked_dir` (given the request's `Source` again, which this change restores in `spawn_request`'s result) leaves a chosen directory alone for the core to judge, so local and remote refuse the same way.

The core's `client_spawn` (terminal) does what `client_spawn_agent` does: with `cwd_required`, `platform::required_directory(cwd, env)` gives the absolute directory sent to the holder, or the request is answered `ERROR { req, message: "<dir> isn't a directory here" }` and nothing starts. The check is one `stat` on the loop, as the agent's is today (not a walk; `process R8` needs no new worker kind). Brindle shows the refusal on the tab's notice line as a start failure, naming the directory and the host ("can't start: `/srv/app` isn't a directory on A8"), and the zone has no session; closing it is the way out, as for any start failure today.

### 5. The wire (`process R4`–`R6`)

`Spawn` gains `cwd_required: bool`, `#[serde(default, skip_serializing_if = "is_false")]`, so every existing encoding is byte for byte the same (`process R5`). It amends client protocol 4 in place, per the user's rule that protocols aren't binding while the user is their only consumer, though 0.4.0 shipped protocol 4 (as `agents-git-status` does; the alternative is protocol 5 for one optional field). A client sends it only on a connection that negotiated 4. Versions meeting:

- New Brindle, new core: refused as above.
- New Brindle, a core from 0.4.0 or earlier: the field is ignored (`Spawn` has no `deny_unknown_fields`) and the holder's fallback starts the shell in home, today's behaviour. No `WELCOME` flag is added: the worst case is the old behaviour, and a flag would only let Brindle refuse locally what the old core would start in home (Open Questions).
- Old Brindle, new core: never sends it; unchanged.

Transcripts in `remote-protocol/tests/transcripts.rs`: `client-spawn-cwd-required` (the encoding) and `client-spawn-cwd-required-missing` (the `ERROR` answer, in the core's real-process transcript tests). The `SPAWN` decoder's fuzz seeds gain one with the field. The protocol notes in `client.rs` gain the field under protocol 4's amendments.

A core restart, a Brindle crash and an upgrade: the check happens once, at spawn; nothing is stored (`process R2`, `R12`).

### 6. The profile editor

"Ask for directory", a `Select` of `default` (its description saying what the profile's type does: "when no directory is set" for an agent, "never" for a terminal), `always` and `never`, after the working directory field. Written as `ask_cwd = true`/`false`, removed for `default`. `profiles.rs` is a pre-rule file (`design R5` exceptions); the field composes `Select` and `FieldDescription` and sets no styling.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The directory palette for a terminal profile | Command (a dialog of a filtered list), https://ui.shadcn.com/docs/components/command, as the agent palette today | none |
| The `profile directory` row | Command item with its mark text, as the palette's other rows | none |
| Ask for directory | Field and Select, https://ui.shadcn.com/docs/components/field, https://ui.shadcn.com/docs/components/select | none |
| The refusal on the tab | the tab's notice line, as every start failure | none (unchanged part) |

## Risks / Trade-offs

- [A profile that always asks interrupts every split] → that is what `always` says; `default` keeps today's quiet splits. The highlighted row is the split zone's own directory, so enter keeps today's result.
- [An old core starts a terminal in home where the user chose a directory that vanished] → only against cores of 0.4.0 or earlier, and only in that race; the next upgrade of the host's helper fixes it.
- [Moving `agent/directory.rs` touches many imports] → a move with no behaviour change, done first with its tests, so later tasks start from green.
- [The palette's highlighted row is a recent directory, not home, when no default is set] → today's agent behaviour, kept on purpose (decision 3); the `~` row is one keypress away.

## Migration Plan

Nothing migrates. A profile without `ask_cwd` behaves as today. Rollback: an older Brindle rejects `ask_cwd` as an unknown key (`process R15`) and falls back to defaults, saying why; the wire field is ignored by older cores.

## Open Questions

- Should a `WELCOME` flag tell Brindle whether the core honours `SPAWN.cwd_required`, so Brindle can check the directory with `FIND_DIRS` first against an older core? Recommended no; the old behaviour (home) is the fallback.
- Should `brindle terminal`/`brindle agent` without `-d` ask when the profile says `always` and a window exists? Recommended no (scripted launches); revisit if the user wants it.
