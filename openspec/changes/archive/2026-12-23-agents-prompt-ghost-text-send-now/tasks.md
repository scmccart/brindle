# Tasks

Never run `cargo fmt`. No `_ =>` arm on a Brindle enum. Agents never run a real agent.

## 0. Capture

- [x] 0.1 Ask the brindle-windows session for captures of `_session/steering` with `idleBehavior: "promptRequired"`: Claude mid-turn, with a permission open, and idle; Codex mid-turn and while compacting; Copilot 1.0.127 (it reported 1.0.129) mid-turn. Verify: scrubbed fixtures are in `remote-agent/tests/fixtures/acp/`, and design.md's table is corrected where they differ.

## 1. Shared contracts

- [x] 1.1 Add `Slot::Sending {text, attachments, how}` with closed `SendingHow::{Steering, Stopping}`, `HoldReason::Unconfirmed`, and the agent state's optional `steering` to `brindle-transcript`, with fold and round-trip tests. Verify: `cargo test -p brindle-transcript`.
- [x] 1.2 Add `AGENT_SEND_NOW` and `Welcome::send_now` to `brindle-remote-protocol`, with transcripts (old-client variant included), fuzz cases, and the module doc. Verify: `cargo test -p brindle-remote-protocol`.

## 2. The terminal server

- [x] 2.1 Decode `_meta.steering.supported`, encode the steering request, and decode its answers into a closed `Steered::{Injected, PromptRequired}` in `acp/v1/`, through `forms.rs` and `Dialect`; an unknown outcome is an error. Verify: unit tests over 0.1's fixtures; `cargo test -p brindle --test architecture`.
- [x] 2.2 Add the pure `send_now` decision with a test per row of design decision 3's table. Verify: `cargo test -p brindle-remote-agent send_now`.
- [x] 2.3 Add `Purpose::Steer` and `Step::send_now`, with the answers of decision 4: injected, prompt required with and without a turn, refused, unreadable (held as `Unconfirmed`), turn ended first, discarded, stopped by the user, the agent's exit, and a clear. Verify: a reducer test for each, one of them with an image and a file attached.
- [x] 2.4 Send a `Stopping` prompt at the cancelled turn's end, answering open permission requests and questions cancelled. Verify: reducer tests for a cancelled, a normal, and a failed end, for removal meanwhile, and for an exit.
- [x] 2.5 Checkpoint `Sending` and `Purpose::Steer` before the request is written, and update `acp/limits.rs`'s sums. Verify: checkpoint round-trip tests, and restore tests with the answer arriving after and with the output lost.
- [x] 2.6 Handle `AGENT_SEND_NOW` in `server/core/agents.rs` and set the capability. Verify: a core test for `OK`, each refusal, and a client that isn't attached.
- [x] 2.7 Teach `brindle-fake-acp-agent` steering (advertise, inject, prompt required, refuse) and describe it in `docs/reference/e2e.md`. Verify: its parser tests.

## 3. The prompt input (`brindle-ui`)

- [x] 3.1 Add ghost text to `PromptInput` (AI Elements Prompt Input's placeholder, shadcn `Kbd`): `ghost_shown`, the `PromptGhost` key context, fill as one edit (the text area has no undo), its semantics naming the text and the key, the `Brindle addition` line, `ui/README.md`, and a gallery entry. Verify: GPUI window tests for Tab, shift-tab, enter, typing, composing, an attachment, and a multi-line and an over-long prediction.
- [x] 3.2 Add a text action before the queue row's remove button (AI Elements Queue) and the `Sending…` state. Verify: component tests for its press, stop, and order.

## 4. The zone

- [x] 4.1 Pass the prediction to the input as ghost text; remove the suggestion row, its focus handle, its hit target, and `suggestion_label` if unused. Verify: view tests for fill, edit, and send; for the setting off; and that nothing shows during a turn or in a subagent's conversation.
- [x] 4.2 Add the `Sending` arm to `queue_row` and the rule for when `Send now` shows and its tooltip. Verify: model tests over each state, disconnected and an old server included.
- [x] 4.3 Add the `agent_send_now` action to `src/actions.rs`, the palette, and the README's list; wire the button and the action to the client. Verify: view and action tests; a refusal shows on the notice line.
- [x] 4.4 Dump the sending slot and update `docs/reference/debug-hooks.md`. Verify: dump tests.

## 5. End to end and docs

- [x] 5.1 Add an e2e case with the fake agent: `Send now` steers into a running turn, and with steering off stops and sends. Run it under `scripts/with-xvfb`. Verify: the case passes.
- [x] 5.2 Update `docs/code-map.md` and `docs/manual-checks/README.md`: the ghost text replaces the button's entry; add an IME check on ghost text, and `Send now` with real Claude, Codex, and Antigravity.
- [x] 5.3 Run `cargo test --workspace` and the clippy command from AGENTS.md. Verify: both pass.

## 6. Review fixes (2026-12-23)

- [x] 6.1 Keep in `Purpose::Steer` that the person stopped the agent, and hold a message the agent then didn't take (design decision 4). Verify: reducer tests over every ending, the stop that travels, and the agent's own turn; a restart test.
- [x] 6.2 Hold every unanswered steer as `Unconfirmed`, with a row that doesn't say `not sent` and a notice that starts with what matters. Verify: reducer, view, and component tests; screenshots in a narrow zone.
- [x] 6.3 Mark a steered user entry and check every reader of user entries (design decision 9). Verify: tests for `Retry`, commentary, and rewind points; a new fixture, with no existing one changed.
- [x] 6.4 Don't call a lost answer a refusal, and say why `agent_send_now` does nothing on a launch's prompt or an older server. Verify: model tests.
- [x] 6.5 Add the `command-line` and `ui-components` deltas and the missing `agent-zones` and `agent-sessions` entries; give ghost text G39. Verify: `openspec validate --strict`.

## Workflow follow-up

- Archive on the implementation PR.
