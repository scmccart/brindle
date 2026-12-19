# Design

## Context

See `proposal.md` for why. The directory palette is `agents-directory-picker`'s (archived 2026-12-06):

- **Model.** `src/agent/directory.rs` (pure, in `PURE_MODULES`): `DirectoryModel` (the rows, the lookups' state, the typed path), `DirChoice::{In(path), Home}`. Nothing in it is agent-specific but its place and names.
- **Shell.** `src/workspace/directory.rs`: `ask_directory(profile, host, then: DirThen::{Tab, Split}, …)` opens the palette; `pinned(profile)` is the profile's non-empty `cwd`; recording a recent directory goes through `RecentStore` (`recent-dirs.toml`, one list per `Host`).
- **When.** `launch::agent_start(requested, host, pins, opened, has_tabs) -> AgentStart::{Start, Ask}` (`src/workspace/launch.rs`): ask only for `OpenedBy::Window`, no usable request, no pin, and a window that has a tab. `zone_tree::split_dir(split_dir, same_host, pins, kind) -> SplitDir::{In, Default, Ask}`: a split asks only for an agent with nothing to inherit and no pin.
- **Lookups.** `FIND_DIRS`/`DIRS`, gated by `WELCOME.find_dirs`, answered by the core's finder workers (`process R8`), work for local, SSH and container hosts alike.
- **Refusal.** `SPAWN_AGENT.cwd_required` makes the core call `platform::required_directory` and answer `ERROR "<dir> isn't a directory here"` rather than start in home (`remote-agent/src/server/core/agents.rs`). The terminal `SPAWN` has no such field: the holder's `start_directory` falls back to home for a missing directory.
- **After `remotes-default-directory`:** `remote_start` and `local_start` (`src/start_dir.rs`) resolve requested > active zone > profile `cwd` > remote `cwd` > `~`; this change adds `Requested::Chosen` (and its `Source`) for a palette choice, as it is the first to produce one, and the palette lists `active zone`, `remote directory`, `recent`, `home directory` in that order.

## Matched to main

Checked against main at `a4f1df7f` (after #295, #296, #302 and #303), before building:

- **`start_dir` as built.** `Requested::{Path, Active}` (the active zone's directory is `Requested::Active`, followed only when the profile pins no `cwd`, inside the pure order), `Source::{Requested, ActiveZone, Profile, Remote, Home}`, `Inputs { requested, profile_cwd }`, `remote_start(inputs, remote_cwd) -> StartDir` and `local_start(inputs, home: Option<&str>) -> Option<StartDir>` (no home and nothing named is `None`). `terminal::spawn_request` returns `(SpawnRequest, String)` and no `Source`; `with_checked_dir(request, is_dir, home)` replaces a directory that isn't one with home. This change adds `Requested::Chosen` and `Source::Chosen`; `spawn_request` turns `Source::Chosen` into the request's `cwd_required`, which `with_checked_dir` reads (decision 4).
- **Agents never follow the active zone on main** (`agent::spawn::directory`: "an agent never follows the active zone: it asks"). The `agent-zones` scenario "Never asks" has an agent with `ask_cwd = false` start in the active zone's directory, so an agent that doesn't ask, opened at the window with nothing requested, follows the active zone as a terminal does (`new_tab_cwd`'s rule: unless the profile pins a `cwd`). An agent that asks is unchanged, and `brindle agent` still starts in its launch directory (decision 2). A directory followed so isn't recorded as recent: nobody chose it, as a terminal's followed directory isn't recorded either.
- **The home row.** On main `DirChoice::Home` is sent as no directory on this machine (`home_start`). With a profile that sets a `cwd` and asks (`ask_cwd = true`), no directory would start in the profile's `cwd`, so the home row names home on both kinds of host: this machine's home path (none only when no home is known), `~` on a remote (decision 4).
- **Who opened a launch.** A forwarded `brindle terminal NAME` reaches the window as `LaunchWith::Profile`, the same value as the profile menu, and a terminal launch has no `OpenedBy`. `zone_start` therefore takes an `Opener::{Window, Launch}` rather than `&OpenedBy`, and `LaunchWith` gains `Scripted`: `brindle terminal` without `-e`, and a restored tab with no record, which open the profile as it is and never ask (D7.2). An agent's opener is `Launch` for `OpenedBy::AgentCommand` and for `Scripted`, else `Window` (decision 2).
- **A split's palette.** `ask_directory` on main computes the `active zone` row itself, for a tab only (a split asked only with nothing to inherit). A split of an `ask_cwd = true` profile has the split zone's directory to offer, so the split's `DirectoryAsk` carries it (when the new zone runs on the split zone's host) and `ask_directory` takes the row's directory from its caller (decision 3).
- **The `profile directory` row is not checked** by a lookup, as the `active zone` row isn't: it is the default a person accepts with enter, and one that is gone is refused when the terminal starts (`tabs` "The profile's directory chosen and gone"), rather than shown `not found` and refused in the palette (decision 3).
- **The wire.** `Spawn.cwd_required` claims no message number and no `WELCOME` field, so it meets neither `agents-quota-status` (client 81, core 51, on main) nor `agents-git-status` (open: client 79, core 50, `WELCOME.git`). Brindle sets it on whatever protocol the link agreed: a core that knows the field speaks 4, and one that doesn't ignores it as an unknown field, the fallback decision 5 accepts, so no gate is added in the connection's writer (decision 5).
- **The refusal's words.** A terminal that can't start shows "Brindle could not <start the program or open a shell on HOST>:" and the cause on its next line (`terminal::server::Sink::failed`). The core's cause "`<dir>` isn't a directory here" is reworded there to name the host, "`<dir>` isn't a directory on HOST", by the one rule the agent zone's alert uses too (`server::named_place`, which replaced `terminal::server::named_place` and `agent::model::phase::named_endpoint`, two copies of it). In the terminal's cause, and in every alert of an agent zone (`AgentZone::names`), HOST is the remote's config name (`Host::label`: `A8`, "this machine" locally), not the SSH target `Host::name` gives (`root@host:2222`), as the `tabs` and `agent-zones` scenarios read: the user's decisions of 2026-12-19, after review. Every remote endpoint has a name (`remotes-named`: a `[remotes.<name>]` key is never empty, an inline remote table is refused), so there is no unnamed remote to fall back to its target for. The terminal's "could not open a shell on HOST" line above the cause keeps `Host::name`, and so do the connection-level messages (the connecting step, "the terminal server on HOST is too old", a lost connection); moving them to names too is `remotes-named`'s open question (decision 4).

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
| `zone_start` (was `agent_start` and `new_tab_cwd`), `DirStart::{Start, Ask}`, `Opener`, `AgentOpener`, `LaunchWith::Scripted`, `recorded_dir` taking the `NewTabCwd` | pure | `src/workspace/launch.rs` |
| `Requested::Chosen`, `Source::Chosen` | pure | `src/start_dir.rs` |
| `split_dir` taking `AskCwd` | pure | `src/zone_tree.rs` |
| `DirectoryModel`, `DirChoice`, the `profile directory` row (`profile_dir`), `terminal_start` | pure (moved, in `PURE_MODULES`) | `src/directory_palette.rs` (new place, Band 5, `ports R15`) |
| `ask_directory` for both kinds, `DirThen` carrying the zone's kind | shell (entity) | `src/workspace/directory.rs` |
| `Host::label`, `named_place` (shared with the agent alert) | pure | `src/server/host.rs` |
| A chosen terminal directory sent as required; the refusal shown in the tab | shell | `src/terminal/mod.rs`, `src/server/client/relay.rs` |
| The Windows holder's start directory (home for one that isn't there) | platform seam | `brindle-remote-agent`, `remote-agent/src/server/platform/windows/pty.rs` |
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
pub enum Opener { Window, Launch }
pub enum DirStart { Start(NewTabCwd), Ask }
pub fn zone_start(requested: Option<PathBuf>, host: &Host, kind: ProfileKind, ask: AskCwd, pins: bool, opener: Opener, has_tabs: bool) -> DirStart;
```

The result is `DirStart`, not `ZoneStart`, which `zone_view` already names (what a new zone shows) and `workspace` imports; it carries `NewTabCwd` (`Given`, `FollowActive`, `ProfileDefault`), which replaces `new_tab_cwd`, so one function decides both kinds' directories. A usable request always starts (restore, `-d`, a forwarded launch). Otherwise only `Opener::Window` with a tab in the window can ask (D7.2: the first tab, launch commands and restores never do), and it asks when `ask` is `Always`, or `KindDefault` for an agent that doesn't pin. `Never`, and `KindDefault` for a terminal, start. Table-tested over every combination, replacing `agent_start`'s tests. `Opener` and `LaunchWith::Scripted` are "Matched to main"'s: a terminal launch has no `OpenedBy`, and a forwarded `brindle terminal NAME` was `LaunchWith::Profile`.

An agent that starts without asking, opened at the window with nothing requested, follows the active zone's directory on its host unless its profile pins a `cwd`, as a new terminal tab does (`new_tab_cwd`); with `ask_cwd = false` that is the `agent-zones` scenario "Never asks". `brindle agent` keeps its launch directory. What a started agent records as recent is `recorded_dir`'s, which takes the `NewTabCwd` (`Given` records it, `ProfileDefault` the pin or `brindle agent`'s directory, `FollowActive` nothing), so the window only applies it; `agent_cwd` (`-c`, `-r`) gives a `NewTabCwd` too (`Given` or `ProfileDefault`, never `FollowActive`). An agent's `LaunchPlan` carries one `AgentOpener::{Command(dir), Window, Scripted}`, which gives both its `OpenedBy` and its `Opener`, so a pairing of the two that means nothing (`brindle agent` at the window) can't be built (`types R1`).

`split_dir` gains `ask`: `Always` asks for every split (the split zone's directory, when on the same host, is the palette's `active zone` row and so the highlighted default); `Never` never asks (a pinless agent splitting onto another host starts in its default directory); `KindDefault` keeps today's rule.

### 3. The palette for both kinds

`src/agent/directory.rs` moves to `src/directory_palette.rs` unchanged in behaviour (Band 5 beside `recent_dirs`, which it already uses; `palette_rows` is Band 6), so `workspace` and `zone_view` reach it without naming `agent` (`ports R15`). `ask_directory` takes the profile of either kind; `DirThen::{Tab, Split}` already carries what to open, and the zone it opens follows the profile's kind. The palette's title names the profile as today.

The `active zone` row's directory comes from `ask_directory`'s caller: the active zone's for a tab, the split zone's for a split (carried by `DirectoryAsk`), each only on the palette's host.

The rows (from `remotes-default-directory`'s order) gain one before all others: the profile's `cwd`, when the profile sets one (so it asks only by `Always`), marked `profile directory`, as its host reads it (`~` expanded on this machine, left for a remote's core: `directory_palette::profile_dir`), and not checked by a lookup (the `active zone` row isn't either): one that is gone is refused when the zone starts (decision 4). The highlighted row is the first: the profile's directory, else the active zone's, else the remote's, else the most recent directory (today's agent behaviour, kept so a person who works across checkouts gets their last one first). The order is `start_dir`'s, so "pre-filled with the default" means the default is the highlighted row whenever the default is anything but `~`.

A directory chosen for either kind is recorded as the host's most recent (one list per endpoint, shared, as the palette offers it to both; for a remote the endpoint is its name, as `remotes-named` makes it, so two remotes on one machine keep two lists). Choosing `~` records nothing, as today.

### 4. A chosen directory is required (D7.3; `railway R6`)

A palette choice reaches `start_dir` as `Requested::Chosen(dir)`, a variant this change adds (`remotes-default-directory` has none). For a terminal, the spawn request carries `cwd_required = true` with that directory; `DirChoice::Home` is sent as home with `cwd_required = false` (home can't be gone): `~` on a remote, this machine's home path locally, for both kinds, never as no directory, which a profile with a `cwd` would turn into its `cwd`. The terminal's half is the pure `directory_palette::terminal_start(choice, on_this_machine, local_home) -> Option<Requested>`, beside `home_start`, which the palette's shell calls. Locally, `with_checked_dir` leaves a chosen directory alone for the core to judge, so local and remote refuse the same way: `spawn_request` sets the request's `cwd_required` from `Source::Chosen`, and `with_checked_dir` reads that rather than being given the `Source` again (one fact, carried once).

The core's `client_spawn` (terminal) does what `client_spawn_agent` does: with `cwd_required`, `platform::required_directory(cwd, env)` gives the absolute directory sent to the holder, or the request is answered `ERROR { req, message: "<dir> isn't a directory here" }` and nothing starts. The check is one `stat` on the loop, as the agent's is today (not a walk; `process R8` needs no new worker kind). Brindle shows the refusal in the tab as a start failure, naming the directory and the host by its remote's name ("Brindle could not open a shell on A8: `/srv/app` isn't a directory on A8", the core's "here" reworded as the agent zone's alert words it; see "Matched to main", "The refusal's words"), and the zone has no session; closing it is the way out, as for any start failure today.

An unrequired directory that isn't one still starts the program in home, on every host (`terminal-server` "Not required"). The Linux holder always did (`pty::start_directory`); the Windows holder passed the directory straight to `CreateProcessW`, which fails on a missing one ("The directory name is invalid", os error 267), found by the core test's unrequired case on Windows. It now chooses the directory by the same pure rule (`pty::program::{expand_home, start_dir}`, with the request's `USERPROFILE`, else `HOME`, as home: `platform::windows::pty::start_directory`), inside its platform seam (`ports R4`).

### 5. The wire (`process R4`–`R6`)

`Spawn` gains `cwd_required: bool`, `#[serde(default, skip_serializing_if = "is_false")]`, so every existing encoding is byte for byte the same (`process R5`). It amends client protocol 4 in place, per the user's rule that protocols aren't binding while the user is their only consumer, though 0.4.0 shipped protocol 4 (as `agents-git-status` does; the alternative is protocol 5 for one optional field). Brindle sets it whatever protocol the link agreed: a core that knows it speaks 4, and one that doesn't ignores it. Versions meeting:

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
