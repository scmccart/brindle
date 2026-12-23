# Proposal

**Depends on:** `agents-prompt-ghost-text-send-now` (archived 2026-12-23, PR #339), which took the predicted prompt's button out of the dock; this branch is stacked on it.
**Next:** `agents-moved-request-guard`, from this change's review. It meets the open `agents-subagent-spawn-line` (design.md, decision 8); either can land first.

**Status: in progress; every question is answered** (design.md, "Questions for the user"). From the user's feedback of 2026-12-22, with the approved mockup. Refreshed on 2026-12-23 against the code after Send now, the remote home paths, the resume directory question, and table copy.

## Why

The directory, the background-work dropdown, and the git badges take two dock rows, and one dropdown mixes conversations with tasks under a label that keeps changing. A long subagent's conversation disappears once it ends, though its end is the part worth reading. A subagent's permission request shows only in that subagent's conversation, so the person watching the main one has to go and find it.

## What Changes

- One dock line: directory › conversation › tasks, then the git badges. **BREAKING:** the git row is no longer a row of its own.
- The conversation item always shows, `Main conversation` or the shown subagent's name; with subagents it opens a menu of the conversations.
- The tasks item (`2 tasks`) opens a menu of the tasks, grouped by the conversation that owns them. Choosing one shows that conversation and opens the task.
- A subagent's pending permission request shows in the main conversation, naming the subagent, and is answered there. It still shows in the subagent's own conversation. It also marks the zone `blocked` and notifies, which a subagent's request doesn't do today. While a request waits that the shown conversation doesn't show, the conversation button carries a `waiting` badge (the user's choice, 2026-12-22, since by default Brindle doesn't notify about the tab being looked at). The background-work button's waiting count goes.
- Every one of the 64 subagents keeps its log: four up to 624 KiB, the rest their last 64 KiB. A trimmed log starts with a marker that says how many entries went. "This subagent's conversation was too long to keep" goes.
- In a narrow zone the line drops git details first, then shortens the directory and the tasks' label.
- Client protocol 4, amended in place by the user's decision as its only consumer, gains three transcript events and loses a subagent record's `log` field.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: the dock line and its menus, a subagent's request in the main conversation, the trim marker, and the dump.
- `agent-sessions`: which subagent logs are kept and how they are trimmed, and telling the main conversation of a subagent's requests.
- `ui-components`: a double click answers a confirmation once.

## Impact

- `transcript/`: `Event::Asked`, `Event::AskSettled`, `Event::Cut`; `Child::log` and `ChildLog` go.
- `remote-agent/`: `acp/limits.rs`, `acp/rpc.rs`, `acp/reduce/children.rs`, `acp/reduce/permission.rs`, `acp/checkpoint/state.rs`, `server/core/agents.rs`, `server/core/policy.rs`.
- `ui/`: a menu item in `Breadcrumb`; its `badge` addition (G26) stays, on the menu item. `Confirmation` takes a double click once.
- `src/agent/`: `model/children.rs`, `model/background.rs`, `model/git.rs`, `model/attention.rs`, `model/list/`, `model/dump.rs`, `view.rs`.
- Docs: `docs/code-map.md`, `docs/reference/debug-hooks.md`, `docs/manual-checks/README.md`, `ui/README.md`.
