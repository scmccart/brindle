# Tasks

Before starting:
- The user's decision to amend client protocol 4 in place still stands (design decision 11). If not, stop: the new entry kind, event, and reply then need protocol 5.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. Captures and shared contracts

- [ ] 1.1 Ask the brindle-windows session for ACP captures with `elicitation.url` declared: Claude's MCP sign-in after `/mcp reconnect`, finished, declined, and left; Codex's MCP sign-in; Codex's `chat-gpt-device-code` login, finished and declined; an MCP server's own URL request through each agent. Replace identifying values, every code, and every address's query values but `redirect_uri`'s. Add them to `remote-agent/tests/fixtures/acp/`. Compare them with design.md's table and correct the design first where they differ.
- [ ] 1.2 Add `transcript/src/link.rs` (pure; in `PURE_MODULES` and `fcis`'s table): `LinkUrl` with `parse`, `site`, and checked decoding, `LinkProblem` with its words, `LinkWarning`, and `warnings` (design decisions 5 and 7). Verify with unit tests by table: each scheme; `HTTPS` in capitals; loopback forms, and `http://127.0.0.1.evil.example`, `http://localhost.evil.example`, and `http://2130706433` refused; user names; `\`; a non-ASCII host; bad ports; 8 KiB and one byte more; `xn--` in any label; a percent-encoded `redirect_uri`, one that is absent, one that is malformed. Add a fuzz case: no panic on any text.
- [ ] 1.3 Add `Entry::LinkRequest`, `LinkState`, `LinkEnd`, `LinkStep`, and `Event::LinkStep` to `brindle-transcript`, with their fold, replay, and page, and every `match` on `Entry` gaining its arm (no `_ =>`). Keep the waiting link entries' ids in the fold, and make `activity` `blocked` for `LoggingIn` while one waits. Verify with unit tests: each legal step; each illegal one changing nothing; no address after an end; `fold(replay(t)) == t`; the activity table. Add fixtures in `transcript/tests/fixtures/v4/` and generators in `fuzz.rs`, with no existing fixture changed.
- [ ] 1.4 Add `Reply::Open` (action `open`) to `brindle-remote-protocol` and its module table. Verify with a transcript and the fuzz case.
- [ ] 1.5 Add to `acp/forms.rs` `Elicitation::Url(AskedLink)` with its scope, `NotificationKind::ElicitationComplete`, `Answer::Open`, and the refusals' new words. Verify that `cargo test -p brindle --test architecture` passes.

## 2. Pure code in the server

- [ ] 2.1 Decode URL mode and `elicitation/complete` in `acp/v1/decode.rs`, and in `encode.rs` declare `"url":{}` and write `accept` with no content. Verify with unit tests (both scopes, missing fields, a `null` scope), the captures of 1.1, and the `initialize` line wherever it is pinned (`rpc.rs`, `reduce/lifecycle.rs`, `reduce/login.rs`, and `remote-agent/tests/`).
- [ ] 2.2 Add the bounds to `acp/limits.rs` (`MAX_LINK_URL`, `MAX_OPENED`, and the entry's and event's rows with their `const` assertions). Verify with the derivation and property tests.
- [ ] 2.3 Add `Ask::Link` and `opened` to `rpc.rs`, and `acp/reduce/link.rs` with every row of design decision 3's table, for the session's scope. Verify with a unit test per cell, the mixed cap of 16, the 17th opened one, a repeated id, and the invariant that the log's waiting and opened links are exactly `Rpc`'s.
- [ ] 2.4 Take a URL request scoped to the `authenticate` in flight (design decision 8), and end it in `cancel_login` and at the login's answer. Verify with unit tests: finished, declined, cancelled, the login failing with one waiting, another request id refused `-32601`, and a turn that had failed still failed afterwards.
- [ ] 2.5 Route by decision 9 in `share.rs`. Verify with unit tests: a request for a member's login reaches it alone; one that no member owns is answered once; `complete` reaches every member and changes only the holder.
- [ ] 2.6 Keep both maps in the checkpoint and check them on adoption. Verify a round trip, a checkpoint without links encoding as before, and a disagreeing one refused.

## 3. Server shell

- [ ] 3.1 Give the fake ACP agent's script what a URL request, `elicitation/complete`, and a login's request need, with its parser test. Update `docs/reference/e2e.md`.
- [ ] 3.2 Replace `a_url_mode_request_is_refused_invalid_params` in `remote-agent/tests/agents/form_elicitation.rs` with real-process tests in `remote-agent/tests/agents/link_requests.rs`: opened after attaching; opened and finished across SIGKILL and across an upgrade; finished before it is answered; a refused address; a login's device code. Verify that they pass in parallel with no sleep.
- [ ] 3.3 Change `process R19`'s text (design decision 13) in the commit that makes it true.

## 4. Client and model

- [ ] 4.1 Add `src/agent/model/link.rs`: the card's and rows' words, the warnings for the zone's host, the buttons by state, and a refused answer. Count link requests as waiting questions in `attention.rs`, the step groups, and the prompt input's words, and write the notification's body. Verify with unit tests for each.
- [ ] 4.2 Send `Reply::Open` from the agent entity, and open the address with `links::open_unnamed` on the server's `OK`. Verify with entity tests and a stand-in opener: opened once on `OK`, never on a refusal, a failing opener's notice without the address, and `Open again` sending nothing.

## 5. Zone

- [ ] 5.1 Take the card's frame out of `src/agent/view/question.rs` so both cards use it, and build the link card in `src/agent/view/link.rs` with Card, Field (`FieldSet`, `FieldLegend`, `FieldDescription`), Code Block, Alert, and Button in `CardFooter` (design's Design system table). The question's view tests pass unchanged.
- [ ] 5.2 Build the opened and ended rows with Item and its actions.
- [ ] 5.3 Add the focus stops and hit targets (`link-request:N:open`, `:copy`, `:cancel`, `:open-again`) and the dump's line, and describe them in `docs/reference/debug-hooks.md`.
- [ ] 5.4 Verify 5.1 to 5.3 with view tests in a GPUI test window: the whole address drawn in a narrow zone; each button by press and by key; the tab order; escape; no focus taken; each warning; the card in its call's place; the row in each state; the accessible names.

## 6. End to end

- [ ] 6.1 Add the e2e case `agent-link-request`: the fake agent asks for a page, the case presses `Open link`, and `BRINDLE_LINK_OPENER`'s stand-in program records the address. Only the launched app shows that the opener is run.

## 7. Integration

- [ ] 7.1 Update `docs/code-map.md` (the agent zone's and the server's entries, and the note at `CardButtons` that kept a place for this change) and README.md (a page an agent asks to open, which addresses are refused, and remotes).
- [ ] 7.2 Add to `docs/manual-checks/README.md`, for the user: a real browser opened from the card on Linux and on Windows, with a 4 KiB address on Windows; Claude's MCP sign-in and Codex's device-code login, for real; an agent on a remote, with and without its port forwarded; Orca reading the card and its warning.
- [ ] 7.3 Run `cargo test --workspace`, clippy as CI runs it, and the new e2e case, and review the diff against `docs/architecture/`.
