# Proposal

**Depends on:** nothing unlanded.

## Why

Antigravity asked six questions and Brindle drew twelve pages and a review. Antigravity sends each question's "Other" as a text field of its own (`q1_other` after the select `q1`), with no custom-answer mark, so Brindle took it for an ordinary field and gave it a page that repeated the question behind `Optional free-form answer to:`. The form is captured (`antigravity-1.6.1-question-form-1` to `-3`): one `elicitation/create`, no `_meta`, no `required`, and Antigravity accepts picks alone, `Other` alone, and a pick together with `Other` on a single choice.

## What Changes

- A text field with no custom-answer mark SHALL be taken as the "Other" answer of the select directly before it when its key is that select's key and `_other`, it is a plain optional text (no format, length bound, pattern, default, or secret mark), the select has no custom answer yet, and its title is `Other` or absent and its description absent or ending with the select's title (all it says is the question again). By structure alone, never by the wording of its texts.
- Such a field is shown as Claude's marked one is: the last row of the question's own page, read `Other`. The answer goes back under both fields' own keys, as for a marked field.
- A mark always wins. A field that says more than `Other` and the question stays an ordinary field, so the person sees what it asks.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: the custom answer field rule, and the replies Antigravity's captures show.
- `agent-zones`: an "Other" answer's sentence on unmarked text fields, and its scenario of six questions.

## Impact

- `remote-agent/src/acp/reduce/question.rs`: `folded` and the pure `unmarked_other`.
- Tests: the reducer's, the decoder's (`acp/v1/decode.rs`), and the zone's view test (`src/agent/view/tests/question.rs`).
- Docs: `docs/code-map.md`.
