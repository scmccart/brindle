## Context

- `continue_agent_conversation` (`src/workspace/conversations.rs`) asks which profile when there are several, then `open_conversations` computes the directory with `list_dir` and starts a lister at once. `ask_cwd` is never read.
- A new tab or split decides with `launch::asks(kind, ask_cwd, pins)` (a private function in `src/workspace/launch.rs`, reached through `zone_start`): always for `ask_cwd = true`, never for `false`, and for an agent profile that sets neither `ask_cwd` nor a `cwd`.
- The directory palette (`src/workspace/directory.rs`) takes a `DirThen::{Tab, Split}` saying what the choice starts. `directory_confirmed` records a chosen directory with `record_dir`, as it is, then starts the tab or split.
- `open_plan` (`src/agent/conversations.rs`) opens a chosen conversation in the pane when that is an idle zone of the profile, without comparing directories. That was sound while the list was always for the pane's directory.
- `palette_lists` (`src/actions.rs`) lists `agent_continue` in every agent zone; `Agent::continue_conversation` (`src/agent/mod.rs`) returns silently on `Offer::None(_)`, whose `NoOffer` already carries a reason text. The workspace's `PaletteFacts` are built in `Workspace::open_commands` (`src/workspace.rs`), and `Agent::offer(cx)` gives a zone's offer.
- **`agents-remote-home-paths` (archived 2026-12-22, PR #330) is the ground this stands on:**
  - A directory is kept as it was picked or typed, its `~` included, in a zone, in what starts from it, in the session, and in the recent list. A remote's home only shows and compares directories (`directory_palette::{shown, expand}`).
  - A typed directory's own row is highlighted, so enter on typed text starts there.
  - A conversation chosen from a list another agent gave continues in that agent's full directory (`listed_in`, by `Agent::full_dir`), never in a `~` the core wouldn't expand.
  - `lister_plan` already compares directories in full with the host's home.

## Goals / Non-Goals

**Goals:**
- The list is of the directory the user means, asked once, with the same rule and palette as a new zone.
- The restart command says what it does, and is there only when it does it.

**Non-Goals:**
- Listing conversations of every directory at once.
- Asking on `brindle -c` or `-r`: a launch from the command line never asks.
- Changing the stopped zone's buttons, or continuing itself.

## Decisions

### 1. The same rule decides

`open_conversations` splits in two. A pure `list_start(profile, listed) -> ListStart::{Ask { host }, In { host, dir }}` in `src/workspace/launch.rs`, where `listed` is `list_dir`'s host and directory, calls the existing `asks` with `ProfileKind::Agent`, the profile's `ask_cwd` and `pins_directory()`; `continue_agent_conversation` obeys it. A profile that asks for a new tab asks here, with no second setting to keep in step. The host the palette is for is the one `list_dir` gives (the profile's own, or the pane's when it is a zone of that profile), the row `active zone` being `active_cwd_for(host)` as for a tab. `open_zone_conversations` (the zone's own list and buttons) doesn't call it: the zone has a directory already.

### 2. The palette's third outcome

`DirThen` gains `List { from: ZoneAt }`; every match on it is exhaustive (`railway R3`). `directory_confirmed` matches `then` before it builds a start, so a list can't start a tab. A directory goes to `list_conversations(profile, host, dir, from, …)`, the second half of today's `open_conversations`; the home row lists the home directory (`home_start`).

The directory goes on as it was picked or typed: a remote's `~/src/web` stays `~/src/web` in the palette's state, in its title (shown from home once the host says it), in the start the lister is asked for, and in the recent list, exactly as a new agent's would. Only what a conversation is continued in is a full path (decision 5).

The palettes run one after the other, never stacked: the first closes, focus returns to the zone, the second opens. Escape in the conversations palette closes it and doesn't go back.

### 3. Recents

Choosing a directory for a list records it as recent only when a conversation is opened from that list (`open_here`, `open_placed`), by `record_dir` as it was picked or typed (a conversation already open and shown isn't opened). The home row records nothing, as for a new agent. Looking isn't working there.

### 4. The lister must start where it was asked to

A chosen directory is required: `NewAgent::Choosing` (`src/zone_view/starts.rs`) carries whether its directory was chosen, and the request then sets the existing `Spawn.cwd_required`, as a chosen directory for a new agent does (`Agent::spawn_in`). A chosen directory is never without a directory, so it is one enum, `ChoosingDir::{Asked(Option<PathBuf>), Chosen(PathBuf)}`, and not a flag beside an `Option` (`types R1`). `Agent::spawn_choosing` sends a chosen directory as picked or typed, as `spawn_in` does (`AgentSpawnRequest::choosing_in`, `choosing()` then `required()`). A directory that went away is refused by the host, and the conversations palette shows the reason in its empty state: `ListerState::Failed` already reads the zone's alert, which names the directory and host (`named_place`). Without this the agent would start in the home directory and list its conversations under the wrong title.

### 5. In place only in the same directory

`open_plan` takes the listed directory, the host's home and its path style, and gives `Open::Here` only when the two directories are one. Both plans, `open_plan` and `lister_plan`, use one comparison (`zone_is_in`): two directories written alike are one; otherwise the zone's agent's real directory is compared with the listed one in full. A zone's `~` is the agent's own `HOME`'s, which a profile's `env.HOME` or the login shell can make another than the one the host says, so the real directory is the one the zone's conversation says (`Agent::own_dir`, `model::own_dir`: the zone's own directory when it is a full path, else its conversation's, with no home standing in), carried by `ZoneFacts.real`. Only while that isn't known is the zone's `~` expanded by the host's home, so a zone started in `~/src/web` and a list for `/home/u/src/web` on a remote that says `/home/u` are one until the conversation says otherwise. When the two can't be told apart (a `~` with no conversation yet and no home) they are different, so the plan asks where to open: a zone replaced by mistake is worse than one more question. A list typed with `~` against a zone written in full is expanded by the host's home. A chosen conversation of another directory gives `Open::Ask`. `Open::Show` is unchanged: a conversation already open is shown wherever it is.

What a conversation chosen opens in is unchanged from `agents-remote-home-paths`: the lister's full directory (`listed_in`), so a conversation listed for a chosen `~/src/web` continues in `/home/u/src/web` once the host has said its home.

### 6. The command

- The label in `src/actions.rs` becomes `Restart Agent and Continue`; the action's name, `agent_continue`, stays.
- `PaletteFacts` gains `agent_continue: bool`, true for `Offer::Restart` and `Offer::Respawn` of the active zone's `Agent::offer(cx)`, and `palette_lists` uses it as it does `agent_rewind`. It is false in a terminal zone, where `AgentContinue` is already unlisted.
- `Agent::continue_conversation` on `Offer::None(why)` emits the reason (`NoOffer::text`) for the window's notice line, along the path `AttachRefused` takes. It reads the offer before it needs the profile, so a profile gone says so too, as `NoOffer::ProfileGone` does for the prompt input.

Listing it only when it applies is how the name "says when": the other conditional agent commands work this way, and the palette has no second line for a description.

### 7. State and versions

No wire or stored state changes. A core restart or Brindle crash while the directory palette shows loses only the question. A lister is an ordinary choosing session, ended when its palette closes.

## Design system

| Part | Follows | Difference |
| --- | --- | --- |
| Directory palette before the list | Command, https://ui.shadcn.com/docs/components/command | none new: the existing palette with the same rows |
| Conversations palette | Command | none new |
| Notice for a continue with nothing to continue | the window's existing notice line | none new |

## Risks / Trade-offs

- [Two or three palettes in a row: profile, directory, conversation] → each highlights the likeliest row, so enter three times gives today's result. `ask_cwd = false` skips the middle one.
- [Someone looks for "Continue This Conversation"] → typing `continue` still finds it when it applies.
- [An agent profile with no `cwd` and no `ask_cwd` now gets a question it didn't get here before] → that is the feedback; question 1.

## Migration Plan

One PR, stacked on `agents-remote-home-paths` (PR #330, archived on its branch), so a chosen `~` directory on a remote compares equal to a zone's full path. Nothing to migrate.

## Questions for the user (answered)

**The recommendations were taken without asking (2026-12-22):** (a) in all three.

1. **Which profiles ask before listing?**
   - a. Those that ask for a new tab: `ask_cwd = true`, or an agent profile with neither `ask_cwd` nor `cwd` (recommended: one rule to remember).
   - b. Only `ask_cwd = true`.
2. **Should an agent zone's own Agent Conversations… ask too?**
   - a. No, it lists the zone's directory (recommended: the zone has already answered, and Continue Agent Conversation… is there for another directory).
   - b. Yes, with the zone's directory highlighted.
3. **Should the stopped zone's button, "Continue conversation", take the new name?**
   - a. Keep it (recommended: it stands beside the line saying that the agent stopped, and is short).
   - b. Rename it to "Restart Agent and Continue" as well.

The specs follow (a) in each.
