# Tasks

Before starting:
- Client protocol 4 and the checkpoint format are still unreleased. If a release has shipped protocol 4, stop and raise design decision 7: `AGENT_REPLY` and the question entry then need a new protocol version.
- Re-check the claimed numbers: client message 77 and gaps G27 to G29 must still be free (`agents-air-session-management` claims 70 to 73, `agents-air-background-work` 74 to 76 and G25, G26). If either change has landed first, add its optional `thread` to `AGENT_REPLY` as it adds it to `AGENT_PERMISSION`.
- The gaps G27, G28 and G29 are approved (2026-12-12).
- Never run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. Captures and shared contracts

- [ ] 1.1 Ask the brindle-windows session for ACP captures, with `elicitation.form` declared: Claude asking `AskUserQuestion` with one single-select (with previews), one multi-select and two questions, answered, skipped and cancelled; Claude's refusal-fallback dialog if it can be provoked; Codex's `request_user_input` answered, and left until its `autoResolutionMs` passes. Add the logs to `remote-agent/tests/fixtures/acp/` with identifying values replaced, and write in design.md an "As built" note on whether Codex's auto-resolution sends `$/cancel_request` (the first risk). Verify the logs replay through the existing capture tests.
- [ ] 1.2 Add to `brindle-transcript` (`event.rs`): `Entry::Question` (kind name `question`), `Form`, `Field`, `FieldKind`, `Choice`, `OtherAnswer`, `TextFormat`, `FormValue`, `QuestionOutcome` and `Event::Replied`, with the `match`es on `Entry` that gain the arm (no `_ =>`, `railway R3`). Verify with unit tests that each form and each outcome round-trips, that a waiting question with no outcome leaves the field out, and that `serde_json::Number` values come back as sent.
- [ ] 1.3 Add `transcript/src/form.rs` (pure, in `PURE_MODULES`): `check(form, values) -> Result<BTreeMap<String, FormValue>, (String, FieldProblem)>`, `FieldProblem` with its words, the four format checks, the pattern check (`regex` added to `transcript/Cargo.toml` with `cargo update -p regex` only, and to `brindle-transcript`'s closed list in `docs/architecture/README.md` and `tests/architecture.rs` in the same commit, `ports R3`), and `summary(form, outcome)`. Verify with unit tests for every kind, bound and problem, a pattern matched as a search (unanchored unless the pattern anchors it), a pattern `regex` can't compile left unchecked, a pattern past 1 KiB declining the form, a required field missing, an unknown key, a single-select's `Other` alone, a multi-select's `Other` beside its picks, a text answer past `MAX_ANSWER_TEXT`, `2024-02-29` valid and `2026-02-30` not, date-times with `Z` and an offset, and the summary of each outcome with option titles and a joined multi-select.
- [ ] 1.4 Fold `Replied` onto its entry, carry questions in `replay` and `page` (a page holding a waiting question reaches back to its tool entry, as a waiting permission's does), and add generators to `fuzz.rs`. Verify `fold(replay(t)) == t` and the page laws with questions, and write new fixtures in `transcript/tests/fixtures/v4/` (a question of every kind waiting, answered, skipped, cancelled and withdrawn; a `Replied`), with no existing fixture changed.
- [ ] 1.5 Add `AGENT_REPLY` (77) to `brindle-remote-protocol`'s `client.rs`: `AgentReply { req, session, entry, reply }`, `Reply::{Submit { values }, Skip}` tagged by `action`, refused by name below protocol 4, and its row in the module's table. Verify with encode and decode cases, a transcript of both actions holding a value of every kind and of the refusal below protocol 4, and the fuzz case in `fuzz.rs`.
- [ ] 1.6 Add to `acp/forms.rs`: `RequestKind::Elicitation`, `Elicitation::{Form, Url, OtherMode, RequestScoped}`, `AskedForm`, `AskedProperty::{Known, Unknown}`, `Request::ElicitationAnswer { id, answer }` with `Answer::{Accept, Decline, Cancel}`, and `Refusal::{FormOnly, InvalidParams}` with their codes and messages. Verify `cargo test -p brindle --test architecture` passes.

## 2. Pure code in the server

- [ ] 2.1 Decode `elicitation/create` in `acp/v1/decode.rs` through `Dialect::elicitation`: the mode and scope, the properties walked in the line's order, Claude's option previews, the `required` list; and read AIR's custom-answer mark (both spellings) in `acp/air.rs`. Verify with unit tests: twelve properties keep their order (`question_10` after `question_9`), each mode and scope, an unknown property type as `Unknown`, a preview that isn't a string left out, both mark spellings, unreadable params as an error, and the captures of 1.1.
- [ ] 2.2 In `acp/v1/encode.rs`, declare `"elicitation":{"form":{}}` in `initialize` and write `ElicitationAnswer` (`accept` with `content`, `decline`, `cancel`) and the two refusals. Verify by pinning the `initialize` line wherever it is pinned (`rpc.rs`, `reduce/lifecycle.rs`, `reduce/login.rs`, `tests/agents.rs`) and each answer's line.
- [ ] 2.3 Add the bounds to `acp/limits.rs` (`MAX_FORM_FIELDS`, `MAX_FORM_CHOICES`, `MAX_FORM_KEY`, `MAX_CHOICE_VALUE`, `MAX_FORM_TITLE`, `MAX_FORM_DESCRIPTION`, `MAX_FORM_MESSAGE`, `MAX_FORM_PREVIEW`, `FORM_LIMIT`, `MAX_ANSWER_TEXT`, `QUESTION_EVENT`, `REPLIED_EVENT`) with their table rows and `const` assertions. Verify the derivation test builds each extreme within its bound and the property test drives adversarial forms and answers with I1 and I2 holding.
- [ ] 2.4 Replace `Rpc::permissions` with `waiting: BTreeMap<EntryId, Waiting>` (`Ask::{Permission, Question}`), `MAX_WAITING` 16 for both, and every cancel path answering by kind. Verify with unit tests that 10 permissions and 6 questions fill the cap, `close` and `cancel_permissions` answer each by its kind, and `withdraw` names the kind.
- [ ] 2.5 Add `acp/reduce/question.rs`: `shown` (every decline reason, the custom fields folded, defaults dropped when invalid, the call kept only when the log holds it), holding with `Moment::Question`, `Command::Reply` with its refusals and `form::check`, cancel, withdraw, trim, exit, hang-up and a handling fault; the turn `Blocked` while anything waits. Verify with unit tests for each, the notices' words, and the invariant that the log's waiting questions are exactly `Rpc`'s.
- [ ] 2.6 Keep `rpc.questions` in the checkpoint (left out when empty) and check it against the log on adoption (`Unreadable::Entry { name: "questions" }`). Verify a round trip with a waiting question, a checkpoint with none encoding as before, and adoption refusing a disagreeing one.

## 3. The shell in the server

- [ ] 3.1 Route `AGENT_REPLY` in the core: `AgentRequest::Reply` in `policy.rs`'s gate (only the attached client), the dispatch to `Command::Reply`, `OK` or `ERROR`. Verify with the policy's unit tests and a client transcript of a reply and of a refusal from a client without the session attached.
- [ ] 3.2 Add real-process tests in `remote-agent/tests/` with the fake ACP agent: a form answered after attaching; across SIGKILL; across an upgrade; withdrawn by `$/cancel_request`; cancelled by `AGENT_CANCEL`; past the cap with permissions waiting; a URL-mode request refused `-32602`; a reply to an answered question refused. Verify each passes in parallel with no sleep (`testing R7`). If the fake agent can't `expect` a response to its own request, add that step to `fake_acp/script.rs` with its parser test.
- [ ] 3.3 Update `docs/architecture/process-architecture.md` R19 (the core holds a form elicitation as it holds a permission; URL and other modes refused) and `docs/code-map.md`'s `server/` entries (the question, `Rpc`'s waiting map, the bounds, the checkpoint field). Verify by reading both against the code.

## 4. Brindle's client and model

- [ ] 4.1 Add `Session::reply` (`AGENT_REPLY`, `Waiting::Agent`), `Requests::reply`, `AgentLink::reply` and `Sent::Reply` in the ledger, as `Session::answer`. Verify with the client's unit tests and a real-core test that a reply reaches the agent and a refusal comes back as the zone's reason.
- [ ] 4.2 Add `src/agent/model/question.rs` (GPUI-free, in `PURE_MODULES`): `QuestionDraft`, `problems`, `values`, `shown_preview`, `placement`, `summary`, the drafts kept by entry and dropped on an outcome, and `Facts` recording which tool entry each waiting question stands in for. Verify with unit tests for each, including a draft dropped when another client's answer arrives.
- [ ] 4.3 Make a waiting question block in `attention.rs` (status `blocked`, the notice's ` needs an answer` title and `question_body`) and a step in `steps.rs` (a group holding one open). Verify with unit tests, and a `BRINDLE_NOTIFY_LOG` real-core test that a question in a background tab notifies once and a replayed one doesn't.
- [ ] 4.4 Add the question to the dump (`model/dump.rs`): the card's state, each field with its kind, value and problem, the preview shown, and the summary once answered; document the lines in `docs/reference/debug-hooks.md`. Verify with the dump's unit tests.
- [ ] 4.5 Update `docs/code-map.md`'s agent model and zone entries for questions. Verify by reading it against the code.

## 5. The zone and `brindle-ui`

- [ ] 5.1 Build `FieldSet`, `FieldLegend`, `FieldLabel` and `FieldDescription` beside `FieldError` in `ui/src/components/field.rs` (follows shadcn's Field), with their semantics (`design R9`) and gallery entries. Verify with the component's tests and the a11y check.
- [ ] 5.2 Draw the question card in the agent view: a `Card` holding a `FieldSet` (the message as legend), a `Field` per field with a `TextInput`, a `Checkbox`, a `RadioGroup` or a `FieldSet` of `Checkbox`es, and `Skip` (`Button` outline) and `Submit` (`Button` default, disabled until valid); in its call's place or at the end; focus stops after the permissions'; escape skips outside an IME composition; enter in a text field submits when valid; the focused control revealed and focus given back when scrolled away. Verify with view tests in a GPUI test window for each of these.
- [ ] 5.3 Draw the answered question as an `Item` (follows shadcn's Item) with the summary, the call's line shown again, and the prompt input's placeholder and the queue row's words while a question waits (shadcn's Prompt Input). Verify with view tests for each outcome and for the placeholder and queue row.
- [ ] 5.4 A `date` or `date-time` field as a `TextInput` with its format as placeholder, listed in `ui/README.md` as an approved gap. Verify with a view test.
- [ ] 5.5 `ChoicePreview` in `ui/src/components/choice_preview.rs` (`//! Gap:` G27), `RadioGroup` telling its owner the focused row (`//! Brindle addition (G27)`), the preview drawn with `Response` and `CodeBlock`, beside or below by `placement`; listed in `ui/README.md`'s "Brindle additions". Verify with the component's tests and a view test that the preview follows focus, then the chosen option, beside and below.
- [ ] 5.6 The `Other` row with an inline `TextInput` in `RadioGroup` and the checkbox group (`//! Brindle addition (G28)`), typing choosing or checking the row; listed in `ui/README.md`. Verify with the component's tests and a view test that a typed `Other` answer is sent as the custom key.

## 6. End to end and manual checks

- [ ] 6.1 Add the e2e case `agent_question_answered` (`tests/e2e/cases/agent.rs`): the fake agent's script sends a form with a single-select with previews and an `Other`, a required text field and a boolean; the case answers with `--key` and `--click @NAME`, the script gates on the `accept` it expects, and `--dump-screen-after` shows the summary. Verify it passes under `scripts/with-xvfb` inside `systemd-run --user --scope`.
- [ ] 6.2 Add the e2e case `agent_question_withdrawn`: the script sends `$/cancel_request` for its waiting form, and the dump shows `No longer needed`. Verify as 6.1.
- [ ] 6.3 Add the manual checks to `docs/manual-checks/README.md` (IME in a text field and in `Other`, escape during a composition, a real pointer on rows, checkboxes and `Other`, Orca reading fields and errors) with a throwaway script that plays the fake agent's form. Verify by running the script once on a desktop the user has said is free, or handing it to the user.

## 7. Integration

- [ ] 7.1 Run `cargo test --workspace`, `cargo clippy --locked --workspace --all-targets -- -D warnings` and `openspec validate agents-form-elicitation --strict`, and verify each passes.

## Workflow follow-up

- Archive the change in the implementation PR, syncing its delta specs.
- Ask the user to reinstall the dogfooding build after it lands.
