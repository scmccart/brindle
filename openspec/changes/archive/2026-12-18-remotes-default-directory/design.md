# Design

## Context

See `proposal.md` for why. Where a new zone's directory comes from today (research of the feedback batch, section B, at `0fb8590e`):

- **New terminal tab.** `launch::new_tab_cwd(requested, host, pins)` (`src/workspace/launch.rs`) gives `Given(cwd)` (a usable request: any local path, a remote one only absolute or `~`-led), `FollowActive` (no request, profile pins no `cwd`) or `ProfileDefault`. Then `terminal::spawn_request` (`src/terminal/mod.rs`): locally `cwd_override.or(profile.working_directory(home)).or(home)`, then `with_checked_dir(request, is_dir)`, which drops a `cwd` that isn't a directory to `None` (the holder's own directory; a unit test pins "home isn't tried"). Remotely `SpawnRequest::remote` (`src/server/client/relay.rs`) sends `override.or(profile.cwd).filter(non-empty)`, `None` when neither is set.
- **The holder.** `remote-agent/src/pty/unix.rs`'s `command_for` sets the child's directory only for `Some(cwd)`, through `start_directory` (expanding `~`, then trying home for a missing one, `pty/program.rs`). With `None` the shell inherits the holder's directory, which `daemon::daemonize` set to `/`. That is the `/`.
- **Restore.** `session::resolve_cwd`'s remote branch gives the recorded directory, else the profile's `cwd`, else an empty path that `SpawnRequest::remote` filters to `None`.
- **Splits.** `zone_tree::split_dir` gives `In(dir)` (the split zone's, same host), `Default` (a terminal elsewhere, or a pinned profile), or `Ask` (an agent with no pin); `Default` reaches the same `None`.
- **Agents.** `agent/spawn.rs`'s `directory()` gives asked, else the profile's `cwd`, else locally the launch's directory or home, else remotely `None`, which the core's `agent_directory` maps to the agent's home. Agents already start in home; `launch::agent_start` asks only when the profile pins no `cwd`.
- **The palette.** `agent::directory::DirectoryModel` lists active zone, recent, home; `DirChoice::Home` is sent as no directory.

## Goals / Non-Goals

**Goals:**

- No zone of any kind on any host starts in the terminal server's own directory.
- One pure function decides the order, called by every path above, with a table of tests.
- A remote's default directory that never takes away an existing behaviour (following the active zone, the agent palette).

**Non-Goals:**

- Asking for a terminal's directory (`profiles-ask-directory`).
- Changing the holder or core to default `None` to home: the client-side fix needs no protocol note and works against every released core (D6.1). The holder still inherits its directory for a `SPAWN` with no `cwd` from an older Brindle.
- Windows remotes: a remote endpoint is Linux.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `start_dir` and its types | pure (`fcis R1`, added to `PURE_MODULES`) | `brindle`, `src/start_dir.rs` (new, Band 5 beside `zone_tree`, `ports R15`) |
| `Remote.cwd`, `ConfigFinding::RemoteCwd` | pure (config parsing) | `src/config.rs` |
| The callers: `new_tab_cwd`'s users, `spawn_request`, `with_checked_dir`, `SpawnRequest::remote`, `resolve_cwd`, `split_dir`'s `Default`, `agent/spawn.rs`'s `directory()` | pure decisions calling `start_dir`, shells applying them | as listed in Impact |
| The `remote directory` row | pure model | `src/agent/directory.rs` |
| The Default directory field | pure model + composed view | `src/settings_dialog/remotes.rs`, `remotes_view.rs` (from `remotes-named`) |

## Decisions

### 1. The order is one pure function (D6.2; `fcis R1`, `R8`; `types R1`)

```rust
pub enum Requested {
    Path(String),   // -d, a restore's record, a split's zone: tried, then home when it isn't a directory
    Active(String), // the active zone's directory, for a new tab on the same host
}

pub struct Inputs<'a> {
    pub requested: Option<&'a Requested>,
    pub profile_cwd: Option<&'a str>,   // a blank value is none
}

pub enum Source { Requested, ActiveZone, Profile, Remote, Home }

pub struct StartDir { pub dir: String, pub source: Source }

/// A remote: always a directory (`~` at the last).
pub fn remote_start(inputs: &Inputs<'_>, remote_cwd: Option<&str>) -> StartDir; // remote_cwd: already checked absolute or `~`-led
/// This machine: `None` only with no home and nothing named.
pub fn local_start(inputs: &Inputs<'_>, home: Option<&str>) -> Option<StartDir>;
```

A path asked for > the active zone's (`Requested::Active`, and only when `profile_cwd` is `None`) > profile's `cwd` > remote's `cwd` (a remote only) > `~`. The two entry points keep what a host can't do out of the types: `remote_start` has no `None` arm, so a remote's "send nothing" can't be expressed (`types R1`), and `local_start` takes the home as an `Option` and says `None` when nothing names a directory and no home is known, never a stand-in path (`types R7`); a remote's `cwd` isn't an input of the local one. Home is `"~"` for a remote (the host expands it) and the machine's home path locally (the caller passes it in; the functions read no environment, `fcis R2`). The remote's `cwd` sits below the profile's `cwd` and below following the active zone, so it is a default, never a pin; "pins" is one rule, `Profile::pins_directory` (a non-empty `cwd`), read by `new_tab_cwd`, `agent_start` and `split_dir`.

`Source` is kept so the shell knows when nothing named a directory (`agent::spawn::directory` then prefers `brindle agent`'s own directory to home) and so tests can say where a directory came from.

There is no `Requested::Chosen` yet. `profiles-ask-directory` adds it, together with its producer (the directory palette's choice), its `Source`, and the exception in `with_checked_dir` and `spawn_request` that leaves a chosen directory unreplaced (`types R12`: a variant waits for its kind).

Alternatives: the remote's `cwd` as a pin (a remote with `cwd = "/srv"` would stop every profile on it following the active zone or asking; rejected in D6.2); a holder-side default (decision 2).

### 2. The client sends `~` (D6.1; `process R5`)

`SpawnRequest::remote` takes the resolved directory (the `StartDir`'s `dir`, a plain `String`: `server` is Band 6 and `start_dir` Band 5, which `ports R15` doesn't let it name) and sends it, so a remote `SPAWN` always carries a directory. `~` and `~/x` are expanded by the holder's `start_directory`, which every released holder has, and a directory that doesn't exist there already falls back to home ("Missing directory"). No message, field or meaning changes, so no protocol version is touched and no transcript changes; the existing transcript of a `SPAWN` with a `cwd` covers the encoding.

A core restart, a Brindle crash and an upgrade change nothing here: the directory is decided before the `SPAWN` and the session records what its shell does from then on (`process R2`).

### 3. A local directory that is gone falls back to home (D6.1; `railway R6`)

`with_checked_dir(request, is_dir, home)` replaces a `cwd` that isn't a directory with `home` rather than `None` (a directory the user picked is `profiles-ask-directory`'s to refuse, and it adds that exception with its `Chosen` request). The check stays off the UI thread where it is today (`process R13`). The tab shows nothing new: as for a remote's missing directory, the shell simply starts at home. The unit tests at `terminal/mod.rs` that pin "home isn't tried" are rewritten to pin home.

### 4. A remote's `cwd` (D6.2; `types R6`)

`Remote.cwd: Option<String>`, on `[remotes.<name>]` tables (the only remote form once `remotes-named` drops inline tables), like `attachments_dir`: a key of `Remote`, not of the `RemoteTarget` a `Host` carries, so it is outside the endpoint (`remotes-named` makes the remote's name the identity and drops `RemoteTarget::endpoint()`), no state file records it, and changing it keeps the remote's identity and its connection. Parsing checks the value: absolute (`/…`) or `~`-led; anything else (`src`, `C:\x`) is `ConfigFinding::RemoteCwd { remote, value }` ("remote `A8`: cwd `src` must start with `/` or `~`; using `~`") and reads as absent. Absent means `~` (decision 1's last step).

### 5. Every caller (`fcis R3`)

- New tab: `new_tab_cwd`'s outcome feeds the start as `Requested::Path` (a usable asked directory), `Requested::Active` (the active zone's directory, when the profile pins none), or nothing; `NewTerminal.cwd` and `terminal::spawn_request` carry it, and the pin rule is `Profile::pins_directory`, so a blank `cwd` doesn't pin here either.
- Restore: `resolve_cwd` passes the recorded directory (same endpoint) as `requested`; no recorded directory falls to the profile, the remote, `~`. The "Remote endpoint identity" rule is `remotes-named`'s (directories reused only on the same remote name).
- Split: `SplitDir::In(dir)` is `requested`; `Default` falls to the profile, the remote, `~`.
- Agents: `agent/spawn.rs`'s `directory()` calls `remote_start` or `local_start` with no active zone's directory (agents never follow; they ask) and sends the result. Locally the launch's directory stays between the profile and home, as today (`brindle agent` run from a shell). For a remote the result is now the remote's `cwd` or `~` rather than `None`; the core expands `~` (`expand_home_in`), so the agent's `directory` is known from the start and the breadcrumb shows it at once.
- `DirChoice::Home` keeps meaning home: for an agent it is sent as `~` too, so one rule covers both kinds.

### 6. The palette's remote directory row

`DirectoryModel` gains a row for the profile's remote's `cwd`, when it is set and isn't `~`, marked `remote directory`, after the active zone's row (decision 1's order) and before the recent rows, and not repeated among them. It is checked like a recent row and shown `not found` when the host says it isn't a directory. `agent_start`'s decision doesn't change: a remote `cwd` doesn't stop the palette. The window's first tab and `brindle agent` without `-d` start in `start_dir`'s result, the remote's `cwd` when set.

### 7. The Remotes editor

`RemotesState` gains "Default directory" (blank means `~`), validated as decision 4 (absolute or `~`-led, else marked and Save blocked). Written as `cwd` only when not blank.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| Default directory field | Field and Input, https://ui.shadcn.com/docs/components/field, https://ui.shadcn.com/docs/components/input, with a `FieldDescription` "Blank means the home directory" | none |
| The `remote directory` palette row | Command item, https://ui.shadcn.com/docs/components/command, with its mark text as the palette's other rows | none (as the `recent` and `home directory` rows) |

## Risks / Trade-offs

- [Sending `~` is recorded in restore and dumps as `~`] → remote directories are already kept as the host writes them; `~` is a valid one, and the next `PROCESS` or OSC 7 report replaces it with the real path.
- [A local profile with a stale `cwd` now starts in home silently] → the same as a remote's missing directory today; a notice would be new UI for a case the user can fix in the editor. Open question.
- [The `directory` an agent zone shows before the core answers is `~` for a remote] → it was empty before; the breadcrumb shows `A8:~`, replaced by the expanded path when known.
- [An older Brindle against a newer core] → unchanged behaviour (it still sends `None`, the holder still inherits `/`); nothing on the host changes.

## Migration Plan

Nothing migrates. A remote with no `cwd` behaves as `~`, which is what users expected. Rollback: an older Brindle rejects `cwd` on a remote table as an unknown key (`process R15`) and falls back to defaults, saying why.

## Open Questions

- Should a local profile's `cwd` that is gone say so on the tab's notice line, rather than starting in home silently? Recommended no; the remote case is silent too.
- Should the holder also default a `SPAWN` with no `cwd` to home, for older Brindles? Recommended no: it would change the meaning of a shipped message for clients that no longer send it.
