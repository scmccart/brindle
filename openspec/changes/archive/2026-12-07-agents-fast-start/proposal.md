# Proposal

**Depends on:** `agents-client-state-fixes` (the session handle and the first prompt's state, which this change generalises), `agents-option-defaults` (the starting values set before the agent is ready), `agents-login` (the first prompt shown while a login runs, which this change replaces) and `agents-zone-attention` (the motion clock, `Loader` and `Shimmer`), all implemented and archived.
**Coordinates with:** `agents-ui-ai-elements`, which adds brindle-ui's `Marker` and `Spinner` and reshapes the footer items (this change uses them, or adds `Marker` as that change specifies it if implemented first; see design decision 14), and `agents-directory-picker`, which also changes how an agent zone opens.
**Next:** nothing depends on it.

**Status: designed (2026-11-30).** design.md's open questions are the user's to answer; each has a recommendation.

**Feedback folded in (user, 2026-12-06):** while the agent starts, "Connecting to the terminal server" shows on the reason line inside the input's bottom row and pushes the add button to the middle, and the input looks enabled but takes no typing. This change already moves the startup message into the conversation (decision 8) and makes the input take typing (decision 7). Decision 15 covers the states that stay disabled: they look disabled, and their reason moves out of the bottom row.

## Why

Opening an agent profile leaves the prompt input read-only for several seconds. On the user's Windows machine the Claude profile (`cmd /c npx -y @agentclientprotocol/claude-agent-acp`) took 2.3–5.1 s just to answer `initialize` (about 1.0 s when node runs the same adapter directly, so npx alone costs 1.5–4 s), and its `session/new` then starts Claude Code before the agent is ready. Brindle's own part (connecting, placing the spawn on a holder, spawning the process) is milliseconds once a terminal server runs, and a few hundred at most when it must start one. Yet the zone makes the user wait for all of it: the input is read-only until the agent is ready, the session runs and the link is up, and the zone says only "the agent is starting".

## What Changes

- An agent zone's prompt input takes typing, pasted and dropped attachments and `@` file searches as soon as the zone opens. Enter while the agent starts queues the prompt: Brindle holds it until the session runs (well under a second), then the terminal server keeps it in the session's queue slot, shown in the queue row with its remove button, and sends it the moment the agent is ready, after the profile's starting options. A launch's `-p` prompt goes the same way.
- The terminal server takes a prompt while its agent starts or waits for a conversation to be chosen, into the queue slot, where it refused it as not ready. Every move to ready sends a waiting prompt; a start that fails holds it, as an exit holds a queued prompt today.
- The transcript's `starting` agent state carries the start's stage: launching the agent, opening or continuing the conversation, or setting the starting options.
- The zone shows a staged startup indicator where its conversation ends, shaped after AI Elements (https://ui.shadcn.com/docs/ai-elements): the finished steps in the past tense with a check, the running one as a Marker with a spinner and shimmering text, and its elapsed seconds once past one. A profile's starting options show under the input as pending until the agent reports its own.
- An input that still can't take a prompt (choosing a conversation, a login, reconnecting) looks disabled, after shadcn's Input Group and Textarea: its frame and text at half opacity with no caret. Its reason goes in the frame's top addon, above the text and still at full opacity, together with its action. It no longer sits beside the submit button, so the bottom row's add button and options keep their places.
- A prompt's attachment uploads begin as soon as the session runs, overlapping the agent's start.
- Brindle logs each agent zone's start times (typable, session running, each stage, ready), and a perf case, `agent-start`, reports open-to-typable and open-to-ready against an instant and a held fake agent.
- Changed behaviour: a launch's first prompt waiting for a login shows in the queue row and is sent after the login, no longer in the read-only input; one whose agent fails or exits before it is ready is held in the queue row (discard only), no longer put back as a draft; and one the server has queued survives a quit and is sent when the agent is ready, where an unsent first prompt was dropped.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-zones`: prompts while the agent starts, the launch's first prompt, the prompt input and its queue, the startup indicator, the motion clock while starting, pending starting options, the start times logged.
- `agent-sessions`: prompts and the queue slot while the agent starts; the starting stage in the transcript.
- `command-line`: the dump's startup lines, the `starting` prompt status and the pending options.
- `ui-components`: pending footer items. The `Marker` component is specified by `agents-ui-ai-elements`.

## Impact

- `transcript/`: `AgentState::Starting` gains an optional `stage` (`StartStage`), additive within the unreleased client protocol 4; new fixtures, the existing ones unchanged.
- `remote-agent/src/acp/reduce/`: queueing a prompt during the start phases, sending it from `become_ready`, emitting the stage; the checkpoint carries it through serde.
- `ui/`: a pending state for footer items; `Marker`, unless `agents-ui-ai-elements` has added it already.
- `src/agent/`: the early prompt (`Early`, replacing `FirstState`), `PromptStatus::Starting`, a pure `model/startup.rs` (indicator rows and start times), pending options, the start log line, the view's indicator block and typable frame mark, the dump.
- `tests/`: reducer, checkpoint, model and real-role tests; e2e cases `agent-type-while-starting`, `agent-start-stages` and `windows-agent-type-while-starting`, updates to the login first-prompt cases; the perf case `agent-start`.
- Docs: `CLAUDE.md`'s dump and perf descriptions, `docs/code-map.md`'s agent entries, `ui/README.md`.
