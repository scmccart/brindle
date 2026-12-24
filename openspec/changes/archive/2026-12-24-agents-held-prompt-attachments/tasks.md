# Tasks

Never run `cargo fmt`: the repository isn't rustfmt-formatted. No wire change: every existing fixture stays byte for byte.

## 1. The model

- [x] 1.1 Take one snapshot of the row at every enter (`Outbox::entered`, shared with the remembered enter), send exactly it, and drop `Submitted`. Verify: `a_held_prompt_leaves_a_paste_made_after_enter_for_the_next_one`, changed to keep a later file, and the other tests of `attach.rs` and `behind.rs`.
- [x] 1.2 Take what the person removes from the row out of the snapshot, not what a deleted marker leaves, and drop a held prompt with nothing left to send. Verify: model tests.

## 2. The zone

- [x] 2.1 View tests in `src/agent/view/tests/in_flight.rs`: attached after the enter, removed while held, held again, dropped for good, a pasted text removed, a launch's prompt, and the limit of 8. Verify: those of the new rules fail without 1.1 and 1.2.

## 3. Docs and checks

- [x] 3.1 Update `docs/code-map.md`. Verify: it says what the code does.
- [x] 3.2 Run `cargo test --workspace`, the clippy command from AGENTS.md, the e2e cases on prompts and attachments under `scripts/with-xvfb`, and `openspec validate agents-held-prompt-attachments --strict`. Verify: all pass.

## Workflow follow-up

- Archive on the implementation PR.
