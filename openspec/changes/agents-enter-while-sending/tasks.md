# Tasks

The user's decisions of 2026-12-24 are in proposal.md and design.md. Never run `cargo fmt`: the repository isn't rustfmt-formatted. No `_ =>` arm on any Brindle enum (`railway R3`). No wire change: every existing fixture stays byte for byte.

## 1. The input (`brindle-ui`)

- [ ] 1.1 Keep the texts handed over in order in `EditState` (`ui/src/text_input.rs`): `hand_over_rest`, `rest`, and `take_handed` taking the first (design decision 2), with `TextArea` and `PromptInput` passing them on. Verify: unit tests there for a rest before, after, and on both sides of the first text; edits in and around each; tokens; a composition; and the existing `handed_*` tests unchanged.
- [ ] 1.2 Pass enter and ctrl-enter on while submitted (`enter_submits`; Prompt Input, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input), the button staying disabled. Verify: the pure rule's test and the component's key test.

## 2. The model

- [ ] 2.1 Add `model/behind.rs` (`Behind`, `Ahead`), `Submit::Behind`, `typed_ahead`, and `release` (design decisions 1 to 4), with `Outbox` taking a send's attachments as they were at the enter. Verify: unit tests for a prompt accepted with no turn, during a turn, and with the slot taken; enter twice; markers, plain attachments, and pictures; uploads of both prompts; commands; a launch's prompt, a predicted prompt, and a Retry ahead.
- [ ] 2.2 Forget the enter in each case of design decision 5's table. Verify: a unit test for each row, and that nothing is sent by a later acceptance.

## 3. The zone

- [ ] 3.1 Carry the released enter out in `Agent` after each answer, a command taking only its own text out of the input, and forget it in `Agent::cancel` (design decision 6). Verify: entity tests in `src/agent/tests.rs`.
- [ ] 3.2 Have `AgentView` give the model what the input holds besides the prompt on its way, at an enter and as the text changes. Verify: view tests in `src/agent/view/tests/in_flight.rs` with real keys: the text and cursor after each answer, text typed around both, the first text edited, emptying, escape in its three cases, pasted texts, and the reason line.
- [ ] 3.3 Test it on a real core with the fake agent (`src/agent/view/tests/real_core/`): the first prompt's answer held back, the second entered meanwhile, queued once, and received once after the first; and with an attachment each. Verify: the tests pass with `BRINDLE_TEST_REQUIRE=built-helpers,git`.

## 4. Docs and checks

- [ ] 4.1 Update `docs/code-map.md`, `README.md`'s part on a prompt sent while the agent works, and `ui/README.md`. Verify: each says what the code does.
- [ ] 4.2 Run `cargo test --workspace`, the clippy command from AGENTS.md, the e2e cases on prompts and the queue under `scripts/with-xvfb`, and `openspec validate agents-enter-while-sending --strict`. Verify: all pass.

## Workflow follow-up

- Archive on the implementation PR.
