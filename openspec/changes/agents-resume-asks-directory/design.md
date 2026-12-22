## Context

- `continue_agent_conversation` (`src/workspace/conversations.rs`) asks which profile when there are several, then `open_conversations` computes the directory with `list_dir` and starts a lister at once. `ask_cwd` is never read.
- A new tab or split decides with `launch::asks(kind, ask_cwd, pins)`: always for `ask_cwd = true`, never for `false`, and for an agent profile that sets neither `ask_cwd` nor a `cwd`.
- The directory palette (`src/workspace/directory.rs`) takes a `DirThen::{Tab, Split}` saying what the choice starts.
- `open_plan` opens a chosen conversation in the pane when that is an idle zone of the profile, without comparing directories. That was sound while the list was always for the pane's directory.
- `palette_lists` (`src/actions.rs`) lists `agent_continue` in every agent zone; `Agent::continue_conversation` returns silently on `Offer::None(_)`, whose `NoOffer` already carries a reason text.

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

`open_conversations` splits in two. A pure `list_start(profile, listed) -> ListStart::{Ask, In { host, dir }}` in `src/workspace/launch.rs` calls the existing `asks`; `continue_agent_conversation` obeys it. A profile that asks for a new tab asks here, with no second setting to keep in step. `open_zone_conversations` (the zone's own list and buttons) doesn't call it: the zone has a directory already.

### 2. The palette's third outcome

`DirThen` gains `List { from: ZoneAt }`; every match on it is exhaustive (`railway R3`). `directory_confirmed` matches `then` before it builds a start, so a list can't start a tab. A directory goes to `list_conversations(profile, host, dir, from, …)`, the second half of today's `open_conversations`; the home row lists the home directory (`home_start`).

The palettes run one after the other, never stacked: the first closes, focus returns to the zone, the second opens. Escape in the conversations palette closes it and doesn't go back.

### 3. Recents

Choosing a directory for a list records it as recent only when a conversation is opened from that list (`open_here`, `open_placed`). Looking isn't working there.

### 4. The lister must start where it was asked to

A chosen directory is required: `NewAgent::Choosing` carries whether its `cwd` was chosen, and the request then sets the existing `Spawn.cwd_required`, as a chosen directory for a new agent does. A directory that went away is refused by the host, and the conversations palette shows the reason in its empty state. Without this the agent would start in the home directory and list its conversations under the wrong title.

### 5. In place only in the same directory

`open_plan` takes the listed directory and the host's path style, and gives `Open::Here` only when `same_dir` holds for the pane. A chosen conversation of another directory gives `Open::Ask`. `Open::Show` is unchanged: a conversation already open is shown wherever it is.

### 6. The command

- The label in `src/actions.rs` becomes `Restart Agent and Continue`; the action's name, `agent_continue`, stays.
- `PaletteFacts` gains `agent_continue: bool`, true for `Offer::Restart` and `Offer::Respawn`, and `palette_lists` uses it as it does `agent_rewind`.
- `Agent::continue_conversation` on `Offer::None(why)` emits the reason (`NoOffer::text`) for the window's notice line, along the path `AttachRefused` takes.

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

One PR, after `agents-remote-home-paths`, so a chosen `~` directory on a remote compares equal to a zone's full path. Nothing to migrate.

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
