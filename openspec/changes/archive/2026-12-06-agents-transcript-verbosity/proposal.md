# Proposal

**Depends on:** nothing open. It builds on the conversation's notices (`agents-sessions`, `agents-commands`, `agents-tool-content`), all archived.
**Coordinates with:** `agents-ui-reference-gaps`, which also changes what the conversation draws and also amends the unreleased client protocol 4 (`Entry::Relayed`, `Event::Cited`). Neither changes the other's requirements. Both amendments are additive, so they land in either order. This change's toggle doesn't build on the per-zone tool-details toggle, which that change retires.

## Why

In the user's session of 2026-12-06, the conversation showed lines such as "the agent offered 112 commands; 100 are kept". That line is Brindle reporting its own bounds, and the user doesn't need it in the conversation. Every notice the terminal server adds is drawn, whatever it is about, so Brindle's bookkeeping sits beside what the agent did. The user asked for verbosity settings for the transcript.

## What Changes

- **Every notice has a weight.** A notice is `normal` (what happened to the conversation: a mode change, a restart, a permission answered cancelled, a lost line of output) or `detail` (Brindle's own bookkeeping: how many commands or options were kept, permission options left out, content items it couldn't read). The terminal server sets the weight where it adds the notice. Today's notices are sorted once, in the design.
- **A new setting, `[agent] transcript`,** takes `quiet`, `normal` (the default) or `verbose`:
  - `verbose` draws every notice;
  - `normal` draws every notice except `detail` ones;
  - `quiet` also leaves out `info` notices, and keeps warnings and errors.
  Messages, thoughts, tool calls, permissions, plans and alerts are drawn at every level. A changed setting applies to open zones at once, because the notices stay in the log and only the drawing changes.
- **A per-zone toggle.** The command palette's **Toggle Detail Notices** draws a zone's hidden notices, or hides them again, without editing the config. It lasts until the zone closes.
- **The dump** lists only the notices drawn, plus one `--- notices-hidden count=N` line when some are hidden, so e2e cases see what the user sees.
- **Client protocol 4 and the transcript are amended** (both unreleased): `Entry::Notice` gains `weight`, omitted when `normal`. An older log's notices read as `normal`.

Not in this change: hiding or folding tool calls, thoughts or plans (`agents-ui-reference-gaps` moves tool details into a Sheet and retires `[agent] tool_details`, `tool_details_when_done` and Toggle Tool Details; `plan_details` stays); per-profile settings; the settings dialog (it shows the key when `settings-agent-profiles` or a later change adds an agent section).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: notices drawn by weight and the `[agent] transcript` setting; the Toggle Detail Notices action.
- `agent-sessions`: a notice's weight, and which of the server's notices are `detail`.
- `configuration`: the `[agent] transcript` key.
- `command-line`: the dump's notices and the `--- notices-hidden` line.

## Impact

- `transcript/` (`brindle-transcript`): `NoticeWeight { Normal, Detail }` on `Entry::Notice`, serde default and skipped when `Normal`; new fixtures, existing ones unchanged.
- `remote-agent/src/acp/reduce/`: `notice` takes a weight; the sites in `options.rs`, `permission.rs` and `tools.rs` pass `Detail`.
- `src/config.rs`: `Transcript { Quiet, Normal, Verbose }` under `[agent]`, read as `tool_details` is.
- `src/agent/model/`: a pure `notice_shown(level, weight, transcript, toggled) -> bool` used by the block list, the per-zone toggle state, the dump line.
- `src/actions.rs`: `toggle_detail_notices`.
- Tests: unit tests of the filter and the config key, transcript fixtures, a view test, and the e2e dump of one case. Docs: `docs/code-map.md`'s agent entry, README.md's `[agent]` keys, CLAUDE.md's dump paragraph.
