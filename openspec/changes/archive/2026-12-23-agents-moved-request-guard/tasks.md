# Tasks

## 1. The rule

- [x] 1.1 Add `model/request_places.rs`: the layouts of the last half second, a person's scroll carried through them, and whether a press counts. Verify: unit tests for the bound on both sides, a new request, text's drift both ways, a far move, another button of the same request, another conversation, a scroll, a slide then a scroll, a request gone in a scrolled frame, and the history's size.
- [x] 1.2 List it with the whole pure modules. Verify: `cargo test -p brindle --test architecture`.

## 2. The components

- [x] 2.1 Have `Confirmation` report its buttons' places and ask its owner as the pointer goes down. Verify: a component test for the press, focus, what is around it, enter, and the places.
- [x] 2.2 Count a `MessageScroller`'s scrolls. Verify: a component test with items changing at the end and away from it, and each kind of scroll.

## 3. The zone

- [x] 3.1 Guard every pending request the conversation shown draws. Verify: view tests, written first, that fail without the guard: two slow clicks, a request withdrawn under the pointer, a new request, the conversation's own requests, and a row that grows far.
- [x] 3.2 Keep what must still work. Verify: view tests for a request answered while text moves it up and down, four requests answered in a row, one that kept its place, enter and space, a wheel, a key's scroll, and a resize.
- [x] 3.3 Leave an inactive zone inactive for a press held back. Verify: a zone tree test.

## 4. Docs and end to end

- [x] 4.1 Have the e2e cases that press a request hover it first, and say so in `docs/reference/debug-hooks.md`. Verify: `agent-subagent-ask-main`, `agent-subagent-attention`, and `agent-pointer-turn` pass, headless.
- [x] 4.2 Update `docs/code-map.md`, `ui/README.md`, `fcis`'s table, and the manual checks.
- [x] 4.3 Run `cargo test --workspace` and clippy, for Linux and Windows. Verify: all pass.
