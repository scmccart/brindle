# Design

## Context

The terminal server's reducer adds every notice through one function, `notice(level, text)` (`remote-agent/src/acp/reduce/mod.rs:991`). It emits `Entry::Notice { level, text }` (`transcript/src/event.rs`, `NoticeLevel { Info, Warning, Error }`). Brindle draws each one as a block (`src/agent/model/blocks.rs:287`) and dumps it as `--- entry N notice level=… "…"` (`dump.rs:729`). Nothing decides whether a notice is drawn. Per-zone overrides already exist for tool rows: `toggle_tool_details` (`blocks.rs:479`) returns splices for the rows it opens or closes, and lasts as long as the zone.

The reducer has about 30 notice sites. Most report something that happened to the conversation. A few report only Brindle's own bounds and cleaning:
- `options.rs:301`: `the agent offered {total} commands; {kept} are kept`;
- `options.rs:318`: `the agent offered {total} options; {kept} are kept`;
- `permission.rs:130`: a permission's options of an unknown kind, which aren't shown;
- `permission.rs:139`: a permission's options left out past the bound, or with an id Brindle can't send back;
- `tools.rs:667`: `{unreadable} content items of tool call {title} couldn't be read`.

Client protocol 4 and the transcript format are unreleased, so an additive field is amended in place (the unreleased-protocols rule followed by `agents-fast-start` and `agents-directory-picker`).

## Goals / Non-Goals

**Goals:** the weight is decided where the notice is made, with the facts at hand. Hiding is a pure function of the notice, the setting and the zone's toggle. A changed setting re-draws open zones without asking the server.

**Non-Goals:** dropping notices from the log or the checkpoint, so `verbose` can always show them later. Levels for anything but notices.

## Decisions

### 1. The weight is the server's, the filter is Brindle's

`brindle-transcript` gains:

```rust
#[serde(rename_all = "snake_case")]
pub enum NoticeWeight { Normal, Detail }
Entry::Notice { level: NoticeLevel, #[serde(default, skip_serializing_if = "NoticeWeight::is_normal")] weight: NoticeWeight, text: String }
```

The reducer's `notice` becomes `notice(level, weight, text)`, and every call site names its weight. That's an exhaustive, compile-checked sort, with no default to forget (`types R2`). The five sites above pass `Detail`, and all the others pass `Normal`.

*Rejected:* a fourth `NoticeLevel` (`Debug`). Level and weight are independent: a detail can be a warning (the commands bound is one). *Rejected:* classifying in Brindle by text. The text is prose and changes, and `railway`'s typed outcomes argue against parsing it back. *Rejected:* the server not sending detail notices at all. A user who sets `verbose` after the fact would see nothing.

### 2. The filter is one pure function

In `src/agent/model/` (`fcis R1`):

```rust
pub enum Transcript { Quiet, Normal, Verbose }            // src/config.rs, [agent] transcript
pub fn notice_shown(level: NoticeLevel, weight: NoticeWeight, transcript: Transcript, details: Details) -> bool
```

`Details` is the zone's toggle state (`Shown` or `AsSetting`), an enum and not a bool (`types R1`). The truth table:

| transcript | detail | normal `info` | `warning`, `error` |
|---|---|---|---|
| `verbose` | shown | shown | shown |
| `normal` | hidden | shown | shown |
| `quiet` | hidden | hidden | shown |

The zone's toggle makes every hidden notice drawn, at any level. The function has an exhaustive match and unit tests over the whole table.

The block list skips a hidden notice as it skips an entry with no blocks. `Entry::Notice` already gives `Vec::new()` in `change.rs:340` for tool updates, so splices stay consistent. A changed setting or toggle rebuilds the notice blocks through the block list's splice path, the one `toggle_tool_details` uses today. It doesn't call `toggle_tool_details`, because `agents-ui-reference-gaps` retires it.

### 3. Config and action

`[agent] transcript = "normal"` is read the way `tool_details` is (`src/config.rs`). An unknown value is a config error, which keeps the defaults and is shown as a config notice, like `tool_details`. A config reload applies to open zones (`settings.rs`' existing reload path re-reads `[agent]`).

`toggle_detail_notices` in `src/actions.rs`, titled **Toggle Detail Notices** in the palette, flips the focused zone's `Details`. It isn't bound to a key.

### 4. The dump (`testing R2`)

The dump lists only drawn notices. When some are hidden it adds `--- notices-hidden count=N`, so a case can assert that a detail notice exists without drawing it. A drawn detail notice's line gains ` weight=detail`.

### 5. Versions, restarts and upgrades (`process R4`–`R6`, `R1`–`R3`, `R12`)

The field is additive and omitted when `normal`. An older core sends no weight, and Brindle reads its notices as `normal`, so an old core's bookkeeping lines still show until the core is upgraded, which the per-build copy does on the next launch. A newer core talking to an older Brindle sends a field that the older client ignores as unknown. Checkpoints carry the field through serde, so a core restart or an adopted session keeps the weights. Transcript fixtures: one notice with `weight: detail`, and the existing fixtures unchanged, which pins both directions.

### Design system

| Part | Reference | Difference |
|---|---|---|
| A notice line | unchanged (`agent-zones`, "Notices in the conversation") | none: this change only decides whether it is drawn |
| Toggle Detail Notices | Command (palette item), https://ui.shadcn.com/docs/components/command | none |

Nothing new is drawn, so there is no gap to approve.

## Risks / Trade-offs

- [A notice the user needed is sorted as `detail`] → only Brindle's own bounding notices are, and `verbose` or the toggle shows them. A notice whose loss changes what the user sees (a dropped line, a cancelled permission) stays `normal`.
- [`quiet` hides "Mode: Plan" and "continued an earlier conversation"] → that is what `quiet` means. The footer still shows the mode.
- [A future notice site that forgets to think about the weight] → it can't: `notice` takes the weight as an argument.

## Migration Plan

None. The default `normal` hides only the five bookkeeping notices. `transcript = "verbose"` gives today's behaviour. To roll back, revert. Logs written with the field read fine before it, because the unknown key is ignored.
