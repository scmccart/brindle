# Proposal

**Depends on:** nothing unbuilt. It builds on the permission flow as it is on main (`agents-sessions`, `agents-process-lifecycle`, `agents-event-bounds`, `agents-zone-attention`).
**Next:** `agents-url-elicitation` (proposal only) reuses this change's card, entry and message for ACP's URL mode. `agents-acp-v2` declares the same capability on v2 when it lands.

**Status: designed (2026-12-12), captures taken.** The user's decisions of 2026-12-12 are the design, its gaps G27, G28 and G29 are approved, and the captures (task 1.1) added the agent's own turn after a late answer. One question is open: how Codex's secret answers are kept (design, Open Questions).

## Why

Brindle answers every ACP `elicitation/create` with `-32601` and declares no `elicitation` client capability, so agents hide the tools that ask the person something. claude-agent-acp offers `AskUserQuestion` only to a client that declares `elicitation.form` (otherwise the tool is in `disallowedTools`), and codex-acp answers its `request_user_input` with empty answers. A person using Claude or Codex in Brindle never sees the agent's clarifying questions, its plan choices or Claude's refusal-fallback consent, and MCP servers that ask for input through the agent get nothing.

## What Changes

- The server declares `elicitation: { form: {} }` in `initialize` on ACP v1 (and on v2 once `agents-acp-v2` lands), and holds a session-scoped form elicitation for a person to answer, as it holds a permission request: no timeout, with or without a client attached, across core restarts and upgrades, sharing the cap of 16 waiting requests.
- Any ACP form schema over ACP's closed property set is shown: text (with the formats `email`, `uri`, `date` and `date-time`, and length bounds), number and integer (with bounds), boolean, single-select and multi-select (with item-count bounds). A form holding a property of a type Brindle doesn't know, or past one of the form bounds, is declined whole with a notice, never drawn in part.
- URL mode, any other mode and request-scoped elicitations are not offered and are refused with JSON-RPC errors (URL mode is `agents-url-elicitation`).
- A new transcript entry (a question: the form, and once answered its outcome with the values given in full) and a new client message (`AGENT_REPLY`) carry it, amending the unreleased client protocol 4 and the checkpoint format in place.
- The agent zone shows a waiting form as an inline card in its tool call's place (else at the conversation's end) with Submit and Skip, per-field errors, option previews beside the options, and Claude's and Codex's "Other" answers as a last choice with an inline text box. Once answered it collapses to a summary row. The zone shows `blocked` as for a permission, and a desktop notification says the agent needs an answer.
- Stopping the turn, the agent withdrawing the request, a trim past the cap or the agent's exit answer a waiting form `cancel`, shown as "Cancelled" or "No longer needed".
- Codex's default-mode question outlives the prompt that asked it, and a late answer makes Codex run a turn of its own with no prompt out. The server keeps that "agent's own turn" from Codex's `threadStatus`, and the zone shows it as the agent working: a prompt sent meanwhile waits in the queue, Stop sends `session/cancel`, and its end gives a turn's attention and notification. `agents-air-background-work` later drives the same state from Claude's autonomous turn.

## Capabilities

### New Capabilities

None: forms are part of the agent session and zone capabilities that hold permissions.

### Modified Capabilities

- `agent-sessions`: the requirement that answers every agent request (elicitation is no longer refused whole); new requirements for form elicitations: the declared capability, what forms are shown and declined, how they wait and are answered, cancelled and withdrawn, their bounds, the transcript entry, and their survival across restarts and upgrades; the session list's and the turn's `blocked` cover a waiting form; the agent's own turn, a prompt during it, and cancelling it.
- `agent-zones`: the question card, its fields, previews and "Other" answers, Submit and Skip, the summary row, the keyboard path, the prompt input while a form waits, the zone's status, and the working row and stop button during the agent's own turn.
- `desktop-notifications`: an agent waiting on a form raises the "needs an answer" notification, and the agent's own turn ending notifies as a turn does.
- `ui-components`: Field's label, description and set; a radio group's option preview and an "Other" choice with an inline input (both gaps to approve).

## Impact

- `brindle-transcript`: a new entry kind and event, the form's types, the pure answer check both sides use, and the agent's own turn (`AgentTurn`, `Event::AgentTurn`).
- `brindle-remote-protocol`: `AGENT_REPLY` (client message 77) in protocol 4.
- `brindle-remote-agent`: `acp/forms.rs`, `acp/v1/{decode, encode}.rs`, a new `acp/reduce/question.rs`, `acp/rpc.rs`, `acp/limits.rs`, `acp/checkpoint/`, the core's policy and the fake ACP agent.
- `brindle`: `src/server/client/`, `src/agent/model/`, the agent view, the dump, desktop notifications.
- `brindle-ui`: `field.rs` (label, description, set), and, once approved, the radio group's preview and "Other" row.
- `docs/architecture/process-architecture.md` R19, `docs/code-map.md`, `docs/reference/debug-hooks.md`, `docs/manual-checks/README.md`, `ui/README.md`.
