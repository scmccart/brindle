# Tasks

The user's decisions of 2026-12-24 are in proposal.md and design.md. Never run `cargo fmt`: the repository isn't rustfmt-formatted. No `_ =>` arm on any Brindle enum (`railway R3`). No wire change: every existing fixture stays byte for byte.

## 1. The input (`brindle-ui`)

- [x] 1.1 Keep the texts handed over in order in `EditState` (`ui/src/text_input.rs`): `hand_over_rest`, `rest`, and `take_handed` taking the first (design decision 2), with `TextArea` and `PromptInput` passing them on. Verify: unit tests there for a rest before, after, and on both sides of the first text; edits in and around each; tokens; a composition; and the existing `handed_*` tests unchanged.
- [x] 1.2 Pass enter and ctrl-enter on while submitted (`enter_submits`; Prompt Input, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input), the button staying disabled. Verify: the pure rule's test and the component's key test.

## 2. The model

- [x] 2.1 Add `model/behind.rs` (`Behind`, `Ahead`), `Submit::Behind`, `typed_ahead`, and `release` (design decisions 1 to 4), with `Outbox` taking a send's attachments as they were at the enter. Verify: unit tests for a prompt accepted with no turn, during a turn, and with the slot taken; enter twice; markers, plain attachments, and pictures; uploads of both prompts; commands; a launch's prompt, a predicted prompt, and a Retry ahead.
- [x] 2.2 Forget the enter in each case of design decision 5's table. Verify: a unit test for each row, and that nothing is sent by a later acceptance.

## 3. The zone

- [x] 3.1 Carry the released enter out in `Agent` after each answer, a command taking only its own text out of the input, and forget it in `Agent::cancel` (design decision 6). Verify: entity tests in `src/agent/tests.rs`.
- [x] 3.2 Have `AgentView` give the model what the input holds besides the prompt on its way, at an enter and as the text changes. Verify: view tests in `src/agent/view/tests/in_flight.rs` with real keys: the text and cursor after each answer, text typed around both, the first text edited, emptying, escape in its three cases, pasted texts, and the reason line.
- [x] 3.3 Test it on a real core with the fake agent (`src/agent/view/tests/real_core/`): the first prompt's answer held back, the second entered meanwhile, queued once, and received once after the first; and with an attachment each. Verify: the tests pass with `BRINDLE_TEST_REQUIRE=built-helpers,git`.

## 4. Docs and checks

- [x] 4.1 Update `docs/code-map.md`, `README.md`'s part on a prompt sent while the agent works, and `ui/README.md`. Verify: each says what the code does.
- [x] 4.2 Run `cargo test --workspace`, the clippy command from AGENTS.md, the e2e cases on prompts and the queue under `scripts/with-xvfb`, and `openspec validate agents-enter-while-sending --strict`. Verify: all pass.

## 5. Review fixes (2026-12-24)

- [x] 5.1 Take a remembered enter back when what was entered changes: an edit inside its text, or one of its attachments or markers removed, during the first prompt's uploads too (design decision 5). Verify: model, view, and `EditState` tests that fail without it, with the first prompt's text edited and a text typed over.
- [x] 5.2 Run a Brindle command that is all the input holds at once, on every path to an enter, and remember one behind the first prompt's text (design decision 4). Verify: view tests of each path against what `62568d54` does, for each prompt that can be ahead.
- [x] 5.3 Keep a remembered enter through a submit while an input method composes, and say that a prompt is already queued at a second enter. Verify: view tests.
- [x] 5.4 Run the checks of 4.2 again. Verify: all pass.

## 6. Second review (2026-12-24)

- [x] 6.1 Ask before `/clear`, `/exit`, and closing while a prompt is on its way (`close_busy`, design decision 4), the status shown unchanged. Verify: model, zone tree, and view tests on every path.
- [x] 6.2 Stop a prompt's uploads before a clear that goes ahead. Verify: an entity test, and a real-core test that the new conversation never gets that prompt.
- [x] 6.3 Keep the second enter's line through an empty slot, and put a new list item in at the cursor, not inside the next item. Verify: model and view tests.
- [x] 6.4 Run the checks of 4.2 again, with the clear cases. Verify: all pass.

## Workflow follow-up

- Archive on the implementation PR.
