# Design

## Context

See proposal.md for why. Facts this design rests on, from main at 09a38877:

- **Starting values** (`agents-option-defaults`): a profile's `options` become `SPAWN_AGENT`'s `options` (`spawn::starting_options`, `src/agent/spawn.rs`), which the server matches by category, then id, then name, sets model first and then in the order given, before the agent is ready, for new conversations only (a new tab, a split, a stopped zone's New conversation, a choosing session's New conversation). A value the agent doesn't offer is a notice; a starting mode adds `Mode: NAME`.
- **The person's changes** go through `AgentZone::set_option` (`src/agent/mod.rs`): the options palette, the footer's menus, option commands (`/model sonnet`) and `agent_next_mode` all end there, sending `AGENT_SET_OPTION` and recording `Sent::SetOption` in the ledger (`src/agent/model/ledger.rs`). The server's `OK` means only that the request went to the agent; the new value comes later as the agent's options (`Event::Options`), and a refusal as a notice (`option_set`'s `not_changed`). So the zone learns that a change took when its options show it current.
- **Brindle's small state files**: `recent-dirs.toml` (`src/recent_dirs.rs`) is the pattern: pure `parse`/`to_text` with a format `VERSION` (a newer one is `Newer`, neither read nor written), the shell reading it at start through `session::StateFile` (`main.rs`), held as a global, written by the instance alone, off the UI thread, within seconds of a change and at quit (`session-restore`'s "Recent agent directories are kept").
- **Profile renames** from the settings dialog reach the workspace as `renames: &[(String, String)]` in `Workspace::apply_config`, matched ignoring case (`renamed`).
- **Config checks**: an agent-only key on a terminal profile loads and is reported with `ConfigFinding::AgentOnly { key, profile }` (`options` is the precedent).

**Re-read at 99cd509c (task 1.1), on `agents-option-flags`' branch:** `agents-option-flags` has landed there: `spawn::starting_options(profile, launch)` layers the profile's and a launch's values (`LaunchOption`, at the crate root); `Agent::spawned` computes the list once for the request and the pending chips, while `agent_spawn_request` still puts the profile's alone, which `renew` (a stopped zone's New conversation, a continue in a new session) and a restart used; the launch's merged bound is checked once, in `main.rs`'s `agent_profile`. The chat model is split into owned parts (`Session`, `ChatList`, `Ledger`, …): the pending choices are a new part, `Chosen`, beside the options in `agent/model/options.rs`. `Sent::SetOption` carries only the option's name. No wire message, reducer or checkpoint change, so no message number is claimed.

## Goals / Non-Goals

**Goals:** a profile that opts in starts each new conversation the way the person last set it up in that profile, on this machine, without editing the config; one action goes back to the profile's fixed values; nothing changes for a profile that doesn't opt in.

**Non-Goals:** remembering per directory, per endpoint or across machines; remembering for continued conversations (they get their own values: `agents-option-restore`, `agents-option-restore-fresh`); editing `remember_options` in the settings dialog (`settings-agent-profiles`); a list form of the key to pick which options are remembered. No wire, reducer, checkpoint or dump change.

**Assumes:** `agents-option-flags` landed first: its layered `spawn::starting_options` (its decision 5) gets the remembered layer between the profile's and the launch's. If this change lands first, it adds the layering with two layers and `agents-option-flags` adds its own on top. `agents-option-restore-fresh` adds its `[[conversations]]` table to this change's file (decision 7); this change defines the file.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `Remembered` (per profile: a bounded list of `RememberedValue { key, value: OptionSetting }`), `remember`, `forget`, `rename`, the file's `parse`/`to_text` keeping unknown tables, `AgentOptionsLoad` | pure | `brindle`, new `src/agent_options.rs` (beside `recent_dirs.rs`, in the `fcis` pure list) |
| The recorded key for an option (`remembered_key`) and a value's setting (`remembered_setting`) | pure | `src/agent_options.rs` |
| A zone's pending choices and their confirmation (`Chosen`, `confirmed`) | pure (GPUI-free model) | `src/agent/model/options.rs` |
| The remembered layer in `starting_options` and its trim to 32 | pure | `src/agent/spawn.rs` |
| `Profile::remember_options` and its finding | pure (config parsing) | `src/config.rs` |
| Reading and writing the file, the global, recording on a confirmed choice, forgetting, renames | shell (entities, the state writer) | `src/main.rs`, `src/workspace.rs`, `src/agent/mod.rs` (`AgentZone`) |
| `agent_forget_options` | action | `src/actions.rs` |

No crate reference or closed dependency list changes (`ports R1`, `R3`); no platform code.

## Decisions

Each was **decided by the implementer, flagged** for review (the user was away; see `~/.cache/claude-tasks/brindle/agents-options/decisions.md`). **UX** and **CONFIG** mark the calls the user sees.

### 1. Where the choice is kept: Brindle's state directory, per profile, per machine (Q1; flagged)

- In `agent-options.toml` beside `session.toml` (decision 7), one entry per profile name.
- *Why Brindle:* a profile is Brindle's: the server knows only the name it is given, and a remote host's terminal server is shared by every Brindle that reaches it, each with its own config, where the same name may be a different agent. The server keeps no state outside its sessions' checkpoints, so a per-endpoint store would be a new persistent file in the server with its own upgrade story (`process R2`, `R15`), and a new message to read and write it. Brindle already keeps such a file (`recent-dirs.toml`).
- *Alternative:* the terminal server, per endpoint: values would follow a person across machines on one host, and survive with no Brindle running (where nothing starts a conversation anyway). Not worth a server store and a protocol message.
- *Consequence:* two machines remember separately; a profile on a remote host remembers on the machine that runs Brindle.

### 2. What counts as a choice: the person's own changes, once they take (Q2; flagged)

- A value is remembered when the person changed it in a zone of the profile in this Brindle, through any of `AgentZone::set_option`'s callers, and the agent's next options show that option's current value equal to the one sent.
- **The pending choice** (`Chosen`, pure, in the zone's model): `set_option` records `(option id, value)`; each `Event::Options` while the agent is ready checks it (`confirmed`): current → remembered and cleared; the agent stopping, a new conversation, or a later choice for the same option clears or replaces it. A refusal leaves no options showing it, so it is never remembered.
- Not remembered: the agent's own changes (Claude leaving plan mode on its own, Codex's model updates), starting values, values set back on a continue or carried by a clear (none goes through `set_option`), and changes another attached client makes.
- *Why the person's only:* a starting value that follows the agent's own moves would drift (an agent that switches itself to plan mode for one task would start every later conversation there).
- Choices made in a continued conversation count: the person chose them all the same.

### 3. Which wins, and going back (Q3; **UX**, flagged)

- **Order** (`spawn::starting_options`' layers): the profile's `options` < remembered values < a launch's `-o` values, a later layer's key replacing an earlier entry's with the same key ignoring ASCII case, and the list sent in that order so a later layer's value for the same option under another spelling is set later (`agents-option-flags` decision 5).
- *Why remembered over the profile:* turning the key on means "start where I left off"; the profile's values then fill what was never changed. A launch's `-o` is the most specific.
- **Going back:** the action `agent_forget_options` (decision 6) forgets the active zone's profile's values. Setting `remember_options = false` stops reading and writing them; the file keeps them, and turning the key back on brings them back. *Alternative:* forget on turning off: a config reload would then write state, and an accidental toggle would lose them.

### 4. Opting in: `remember_options = true` (Q4; **CONFIG**, flagged)

- A boolean on an agent profile, `false` by default, so nothing changes for anyone who doesn't set it: a script's `-p` launch keeps its profile's fixed values.
- Another type is a config error at its line (toml's), as `terminals` is. On a terminal profile it loads and the config line says `profile "NAME": remember_options is ignored: only an agent profile takes it` (`ConfigFinding::AgentOnly`, as `options`).
- Additive: a new optional key. `config_edit` (`toml_edit`) keeps it untouched when the dialog edits the profile.
- *Alternative:* always on: a silent change to every agent profile's starting values, surprising for scripted launches.

### 5. The recorded form: the key a profile would write, the exact value

- `remembered_key` (pure): the category word (`mode`, `model`, `model_config`, `thought_level`) when the option is the first of that category among the agent's options, else the option's id. So a remembered value merges with the profile's `mode = "plan"` by key, and reaches the same option on an agent version that renamed its id but kept its category.
- `remembered_setting`: a select's choice value exactly, as text (the server matches a choice's value first, `agents-option-defaults` decision 2); a toggle's on/off as a flag.
- *What the types rule out:* `RememberedValue { key, value: OptionSetting }` is the profile's entry type, checked by `config::check_option_entry` (`agents-option-flags` decision 3) when read from the file, so a remembered value is never one the server would refuse.

### 6. Forgetting: an action and the notice line (**UX**, flagged)

- `agent_forget_options`, titled Forget Remembered Options, listed in the command palette while the active zone is an agent zone of a profile with `remember_options = true` (the palette's existing filter for agent actions, as `agent_paste_image`'s). It forgets that profile's values and puts `Claude's remembered options were forgotten; new conversations start with its options` on the window's notice line. With nothing remembered it says `Claude has no remembered options`.
- It changes nothing in any open zone: their options are the agents'.
- *Alternative:* a row in the settings dialog: the dialog doesn't edit agent profiles yet (`settings-agent-profiles`), and a dialog row with no counterpart part would be a design-system gap. The palette and the notice line are existing parts.

### 7. The file: `agent-options.toml`, shared with `agents-option-restore-fresh` (`process R15`)

```toml
version = 1

[[profiles]]
name = "Claude"
options = { model = "opus", mode = "plan" }   # most recently chosen last
```

- Beside `session.toml`; read by the instance at start, written only by the instance through `session::StateFile` (temporary file and rename), within a few seconds of a change (coalesced) and at quit, off the UI thread (`process R13`), as `recent-dirs.toml`. `--no-restore` doesn't skip it; with no state directory the values last for the run.
- **Bounds:** 32 values per profile (`MAX_STARTING_OPTIONS`), a new key evicting the least recently chosen; 64 profiles, the least recently written dropped.
- **Shared, and across versions:** top-level keys other than `version` and `profiles` (`agents-option-restore-fresh`'s `[[conversations]]`, or a later one's) are kept as read (a `toml::Table` of the rest) and written back unchanged, so two Brindle versions sharing a state directory never drop each other's tables. A table is added without a version bump; the version moves only for a change an older reader would misread, which then leaves the file alone (`AgentOptionsLoad::Newer`).
- **Bad files** (`AgentOptionsLoad::Bad`): ignored with one log line naming the file and the problem, the next write replacing it. An entry that can't be read (a value of another type, a key the entry check refuses) is left out and the rest kept.
- **Debug runs** beside the instance (`--dump-screen-after`) never write it, as for `recent-dirs.toml`.

### 8. Renames, and the merged bound

- **Renames:** `Workspace::apply_config`'s `renames` move a profile's entry to its new name (`Remembered::rename`, case ignored). A name changed by hand in the file is a new profile; the old entry stays until trimmed, and comes back if the name does.
- **The merged bound:** the profile's values (≤ 32) and the remembered ones (≤ 32) can together exceed 32. `starting_options` keeps every launch value, drops the profile's entries that no later layer names from the end of the table, then, if still over, the least recently chosen remembered values, logging how many at debug. A launch is still refused only when its own values and the profile's exceed 32 (`agents-option-flags` decision 5): the remembered values, which the person can't see from the command line, never fail a launch.

### 9. Safety: a remembered mode (**UX**)

A person who switches to a permissive mode (Claude's `bypassPermissions`, Copilot's `allow_all` on) in one conversation of a remembering profile starts its later conversations in it. That is what opting in asks for, and every starting mode already adds the `Mode: NAME` notice to the conversation (`agents-option-defaults` decision 4), so it is never silent.

- **Answered (2026-12-14), the user's decision:** a remembering profile remembers whatever the person selected, a permissive mode included. No mode is left out, and no list form is planned.

### 10. Types and failures (`types R1`, `R6`; `railway R1`, `R6`, `R10`)

- `Remembered` holds only checked entries and its bounds; `Chosen` is `None | Pending { option, value }` per option, so a confirmed choice can't also be pending.
- `AgentOptionsLoad::{Read, Bad(String), Newer(u32)}` is closed; each is a log line, never a dialog: a lost remembered value is a starting value missing, which the pending chips show.
- No failure is shown on a tab: a remembered value the agent no longer offers is the server's existing notice in the conversation.

### 11. Design system

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| Forget Remembered Options in the command palette | shadcn/ui Command, https://ui.shadcn.com/docs/components/command, as built for the command palette | none | none |
| The notice line saying the values were forgotten | the window's notice line, as built for transient notices | none | none |
| Remembered values as pending chips under the prompt input | as built for `agents-option-defaults` ("Pending starting options") | none: values from the merged list | none |

No new part and no gap to approve.

### 12. Restarts and versions

- A Brindle crash loses at most the last few seconds' choice (the coalesced write), as `recent-dirs.toml` does; quit writes it (`Workspace::quit`, `process R16`).
- The terminal server sees only starting values, as today: a core restart or an upgrade changes nothing here.
- A Brindle from before this change reads a config with `remember_options` as an unknown key, which fails the config (`process R15`, unknown keys rejected): as any new key, it needs the newer Brindle, and the config line says which key.

## Chosen in implementation

Small choices the design left open, made while applying it:

- **Where `remembered_key` and `remembered_setting` live:** in `agent/model/options.rs`, beside `Chosen`, not in `agent_options.rs`: they read the agent's `SessionOption`, which only the `agent` band (4) can name, and `agent_options` joins `recent_dirs` in band 5 (`ports R15`, the band table and `APP_BANDS` changed together) and `fcis`'s whole pure modules (`PURE_MODULES`).
- **The file's reader:** `toml_edit`'s `DocumentMut`, not `toml` into a struct: it keeps the items Brindle doesn't know byte for byte, and the inline table's order (most recently chosen last), which `toml` 0.8's sorted `Table` would lose. A profile left with no readable value is left out.
- **The store:** `session.rs`'s `AgentOptionsStore`, as `RecentStore` (owner, newer, dirty, touched); its `starting(profile, cx)` gives the remembered layer, empty unless the profile sets `remember_options`. A newer file's values aren't read, and choices made while it stands apply for the run only.
- **How the layer reaches a start:** the code that builds a new conversation's `NewAgent::{Spawn, Choosing, Chosen}` fills its `remembered` from the store, so a `Workspace` test sees what each start asked for; `Agent::new_conversation` reads it for a stopped zone's New conversation, and `renew` now takes the start's values (none for a continue) and shows them pending (`ChatModel::show_pending_options`).
- **The merged bound:** `spawn::layered` returns the trimmed list and how many it left out, which `Agent` logs at debug (the module stays pure); `main.rs`'s launch check counts the list and the left-out values over the profile's and the launch's alone.
- **Renames:** applied once, in `main.rs`'s `apply_config`, before the windows apply the config, rather than in each window's `Workspace::apply_config`.
- **Whose values:** the zone's session profile (`Agent::remembering_profile`, the profile a continue runs, found in the config by name), which also decides whether Forget Remembered Options is listed and what it forgets.
- **A choice is recorded** only once `AGENT_SET_OPTION` was sent; the agent's never starting, a lost or broken session clear it as a stop does.
- **`remember_options = false` on a terminal profile** gives no finding: false is the default, so nothing is ignored.

## Risks / Trade-offs

- [The remembered value hides the profile's in a way the person forgets] → opt-in, the pending chips show the values while the agent starts, and Forget Remembered Options goes back.
- [A permissive mode carries over] → decision 9.
- [Choices made in two zones of one profile at once] → the last confirmed wins; both are the person's.
- [An agent update renames an option id] → category keys survive it; id keys miss with the server's notice.
- [A remembered value the agent stops offering] → the server's notice each start until the person changes or forgets it.

## Migration Plan

Nothing to migrate: the key is new and defaults off, and the file is new. Rollback is reverting; an older Brindle ignores `agent-options.toml` (it never reads it) and refuses the config key until it is removed.

## Open Questions

None that changes the specs or the tasks.
