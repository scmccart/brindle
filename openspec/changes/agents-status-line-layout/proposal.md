# Proposal

**Depends on:** `agents-git-in-breadcrumb`, which puts the dock line's parts and their order in the pure model (`LinePart`, `line_segments`, `line_stops`) and the git badges after the directory.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-25).** This change has no design, specs or tasks yet. The user may want the layout of the agent zone's dock line, which is in effect its status line, to be configurable. `agents-git-in-breadcrumb` builds none of it, but keeps the line's parts and their order as plain data so this change needs no rework of the view. (`.openspec.yaml` sets `skip_specs` only so that the proposal validates on its own. The design stage removes it and writes the specs.)

## Why

The line above the prompt input says where the agent works, how its repository stands, which conversation shows, and what runs in the background. Where each part sits is the author's choice: the git state after the directory, the conversation next, the tasks last. A person who works mostly in one repository may not want the directory, one who never has a subagent has no use for the conversation's menu taking the second place, and one who wants the git state at the line's far end (as it was until 2026-12-25) has no way to have it.

## What a person could choose

- **Which parts show** (each part on or off): the directory, the git badges, the conversation, the tasks. The two menus are the conversation and the tasks, so "never go" for the narrow-zone rule would need to be settled against "off".
- **In what order** the parts go, left to right.
- **Which side** each part sits on: a part set to the right end would sit there, with the left parts keeping their order (the line's right end is empty today).
- **What each part shows,** possibly: which git badges (never the changed-files count, say), and the directory in full or short.

## The parts there are today

| Part | `LinePart` | Segment | Keyboard stop | Gives up room |
| --- | --- | --- | --- | --- |
| Directory | `Directory` | first | none | 6th (short), last (gone) |
| Git badges | `Git` | first, after the directory | one | 1st to 5th (details), 8th (branch cut) |
| Conversation | `Conversation` | second | while it is a menu | 9th (label cut), never gone |
| Tasks | `Tasks` | third, while there are tasks | one | 7th (short words), never gone |

## What it would change (to design)

- **Config keys** on the pattern of the settings dialog's forms (Clipboard and Fonts: a section of fields that are always shown, read on their own so that a mistake elsewhere in the file doesn't hide them, with a note naming a key of the wrong kind): an `[agent]` key such as `status_line`, an array of part names in order (`["directory", "git", "conversation", "tasks"]`), a part left out is off, and a settings dialog section, "Agents" or inside "Profiles", with a switch per part and a way to move it. Whether a per-profile override is wanted is a question below.
- **The pure model** takes the choice (a `StatusLine` of `LinePart`s, parsed at the boundary: a closed list, no duplicates, `types R1`) and `line_segments`, `line_stops` and `fit_line` follow it, with the give-up order a function of the choice.
- **The view** is unchanged but for reading the model's segments.

## Questions to settle before a design

1. **May the conversation or the tasks be turned off?** Each is a menu the person may need (a waiting subagent's request shows in the main conversation only because the conversation button badges it). Recommended: the conversation always shows, and the tasks may be off.
2. **Sides.** Whether a right side is wanted, or order alone is enough. Recommended: order alone first, since it is one list.
3. **The narrow-zone order with a moved part.** The give-up order today is by part (git details, then the directory's words, then the tasks' words). Whether a moved part keeps its own place in that order (recommended) or the order follows the position.
4. **Separators.** Whether the chevron stays between every two parts when the git badges are not first or sit in the middle of the directory and conversation, or the git badges always share the directory's segment.
5. **Scope.** Global in `[agent]`, or per profile (a Claude profile and a Codex profile may want different lines). Recommended: global.
6. **Which badges.** Whether the git badges' own set (name, branch, worktree, ahead and behind, lines, changed files) is a choice too, as a second list. Recommended: later.
7. **A future status text.** Whether a part could run a command, as a shell prompt's status line does. Recommended: out of scope; it brings IO into a line that is measured in prepaint (`process R13`, `R14`).
8. **Accessibility.** The reading order and the tab order are the line's order, as `agents-git-in-breadcrumb` makes them; a choice keeps that.

## Capabilities

### Modified Capabilities

- `agent-zones`: the dock's one line, its keyboard stops, and its narrow-zone order.
- `settings-dialog`: the section.
- `configuration`: the key.

## Impact

`src/config.rs` and `config_edit.rs` (the key and its reading), `src/settings_dialog/` (a section), `src/agent/model/background.rs` and `git.rs` (the choice in `line_segments`, `line_stops` and `fit_line`), `src/agent/view.rs` (reads the model), `README.md`. No wire, state or checkpoint change; a new config key is additive.
