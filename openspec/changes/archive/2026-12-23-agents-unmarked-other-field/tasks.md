# Tasks

Never run `cargo fmt`. No `_ =>` arm on a Brindle enum. Agents never run a real agent.

## 1. The rule

- [x] 1.1 Capture Antigravity's question form (`antigravity-1.6.1-question-form-1` to `-3`). Verify: the logs are in `remote-agent/tests/fixtures/acp/`, masked, with a README line.
- [x] 1.2 Add the pure `unmarked_other` to `acp/reduce/question.rs` and fold such a field into the select before it after the marked ones, remembering which fields carry a mark of any shape. Verify: `cargo test -p brindle-remote-agent --bin brindle-remote acp::reduce::question`, with a test for each condition broken in turn, a marked field winning, six pairs, a title or description that says more, and the three captured replies.
- [x] 1.3 Decode the captures. Verify: `antigravitys_captured_question_forms_decode_with_no_mark`.

## 2. The zone

- [x] 2.1 Test that six questions with their `Other` rows are six pages and a review, that the three replies go under both keys, and that the review row reads as Claude's. Verify: the two view tests in `src/agent/view/tests/question.rs`, and one on a real core.

## 3. Docs

- [x] 3.1 Update `docs/code-map.md`'s Questions entry. Verify: it names the rule.
- [x] 3.2 Run `cargo test --workspace`, the clippy command from AGENTS.md, and `openspec validate --strict`.

## Workflow follow-up

- Archive on the implementation branch, in a commit of its own.
