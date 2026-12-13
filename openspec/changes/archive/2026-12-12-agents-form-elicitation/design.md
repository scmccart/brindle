# Design

## Context

See `proposal.md` for why. Today the core answers every `elicitation/create` with `-32601` (`acp/v1/decode.rs`'s `request_kind` maps it to `RequestKind::Unoffered`; `process R19` lists it among the unoffered methods), and `initialize`'s `clientCapabilities` (`acp/v1/encode.rs`, beside the `AIR` constant) declares no `elicitation`.

The permission request is the model this change copies end to end, and the reason it can be small:

- **Core:** the reducer adds `Entry::Permission`, marks the turn `Blocked`, and `Rpc` keeps the request's JSON-RPC id by entry (`permissions: BTreeMap<EntryId, Id>`, at most `MAX_PENDING_PERMISSIONS` 16). It answers only on `AGENT_PERMISSION` (client message 18), a cancel, a `$/cancel_request`, a trim, past the cap, or when its agent can no longer read the answer. The checkpoint keeps `rpc.permissions`, and adoption checks that the log's pending permissions are exactly `Rpc`'s (`Unreadable::Entry { name: "permissions" }`). Moments checkpoint on arrival and on answer.
- **Bounds:** `acp/limits.rs` derives that every event fits `MAX_EVENT` (I1) and every checkpoint `MAX_CHECKPOINT_LEN` (I2), with a row and a `const` assertion per event (`PERMISSION_EVENT`).
- **Brindle:** the client's `Session::answer` (ledgered `Waiting::Agent`), the chat model's `Facts` (which tool entry each pending permission shows), the row that stands in its call's place, the focus stops after the login row's, `attention.rs`'s `blocked` and the "needs permission" notification.

What ACP and the two adapters send is in the proposal's sources: ACP v1's `CreateElicitationRequest` (schema crate 1.22.0, `src/v1/elicitation.rs`, stable, not behind a feature), claude-agent-acp's `elicitation.js` and codex-acp's `request_user_input`. Copilot has no elicitation path.

Designed changes beside this one: `agents-air-session-management` claims client messages 70 to 73 and core message 48; `agents-air-background-work` claims client messages 74 to 76, gaps G25 and G26, and adds an optional `thread` to `AGENT_PERMISSION` (it adds the same field to `AGENT_REPLY` if this change lands first, or this change adds it if that one does); `agents-acp-v2` declares the same capability on v2 (its proposal is updated to say so).

## Goals / Non-Goals

**Goals:**

- Every ACP v1 form schema over ACP's closed property set, shown whole or declined whole.
- A waiting form held with the permission's guarantees: no timeout, no client needed, across core restarts and upgrades, answered exactly once.
- The answer kept in full in the log, so a replay, another client and a reopened zone show it.
- The turn Codex runs on its own after a late answer shown as the agent working, ended and stoppable like a prompt's turn (decision 14).

**Non-Goals:**

- URL mode (`agents-url-elicitation`), request-scoped elicitations, and any mode Brindle doesn't know.
- Keeping a half-filled form across a Brindle crash: drafts live in the zone (decision 9).
- ACP v2: `agents-acp-v2` maps its elicitation onto the same forms.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `Entry::Question`, `Form`, `Field`, `FieldKind`, `Choice`, `OtherAnswer`, `TextFormat`, `FormValue`, `QuestionOutcome`; `Event::Replied` | pure, shared contract | `brindle-transcript`, `transcript/src/event.rs` |
| The answer check, the format and pattern checks, `FieldProblem`, the summary lines | pure, shared by core and Brindle | `brindle-transcript`, `transcript/src/form.rs` (new) |
| The fold, replay and pages of a question | pure, shared contract | `transcript/src/{lib, fold, page, fuzz}.rs` |
| `AgentTurn`, `Event::AgentTurn`, its fold, replay and page | pure, shared contract | `transcript/src/{event, lib, fold, page, fuzz}.rs` |
| `AGENT_REPLY` (77), `AgentReply`, `Reply::{Submit, Skip}` | wire codec, shared contract | `brindle-remote-protocol`, `remote-protocol/src/client.rs` (+ `fuzz.rs`) |
| The forms: `RequestKind::Elicitation`, `Elicitation`, `AskedForm`, `AskedProperty`, `Request::ElicitationAnswer`, `Refusal::{FormOnly, InvalidParams}` | pure, plain data | `brindle-remote-agent`, `acp/forms.rs` |
| ACP v1: reading `elicitation/create`, writing its answer, declaring `elicitation.form`; reading Codex's `threadStatus` | pure | `acp/v1/{decode, encode}.rs` |
| AIR's custom-answer mark, in Claude's and Codex's shapes | pure | `acp/air.rs` |
| The agent's own turn: starting, ending, stopping, the slot while it runs | pure (the reducer) | `acp/reduce/turn.rs`, called from `acp/reduce/{mod, info, lifecycle, clear}.rs` |
| Turning an asked form into a `Form` or a decline, holding, answering, cancelling, withdrawing | pure (the reducer) | `acp/reduce/question.rs` (new), called from `acp/reduce/{mod, permission, lifecycle}.rs` |
| One waiting map for both asks, the shared cap | pure | `acp/rpc.rs` |
| `MAX_FORM_*`, `FORM_LIMIT`, `MAX_ANSWER_TEXT`, `QUESTION_EVENT`, `REPLIED_EVENT` | pure | `acp/limits.rs` |
| `rpc.questions` in the checkpoint, the adoption check | pure | `acp/checkpoint/{format, state, mod}.rs` |
| Gating and routing `AGENT_REPLY` to the session | shell (core loop) | `remote-agent/src/server/core/policy.rs` and the core's dispatch |
| `Session::reply`, `Requests::reply`, `Sent::Reply` | shell (client) | `brindle`, `src/server/client/{connection, session}.rs`, `src/agent/{sink, shared}.rs` |
| `QuestionDraft`, its problems, the values to send, the preview shown, the placement, the summary, the focus stops | GPUI-free model | `src/agent/model/question.rs` (new), `model/{mod, change, attention, steps, notices}.rs` |
| The dump lines | GPUI-free model | `src/agent/model/dump.rs` |
| The notification's title and body | pure | `src/agent/model/attention.rs`, `src/notify/` policy |
| The working row, status and stop for the agent's own turn | GPUI-free model | `src/agent/model/{attention, mod}.rs` |
| The card, its fields and focus handles | shell (entity) | `src/agent/view.rs` (with a `question` submodule) |
| `FieldSet`, `FieldLegend`, `FieldLabel`, `FieldDescription` beside `FieldError` | component | `brindle-ui`, `ui/src/components/field.rs` |
| `ChoicePreview` (G27), the `Other` row (G28) | component | `ui/src/components/{choice_preview, radio_group, checkbox}.rs` |

No crate reference changes direction: `brindle-transcript` keeps `serde` and `serde_json` alone (`ports R3`, `fcis R4`), `brindle-remote-protocol` carries the reply's values as JSON and never names the transcript's types (`ports R1`), and the core parses them against the form at the boundary (`types R6`). The new pure modules join `PURE_MODULES` in `tests/architecture.rs`.

## Decisions

### 1. Brindle's own form (`types R1`, `R2`, `R7`, `R11`)

```rust
Entry::Question {
    call: Option<String>,          // the tool entry it stands in for, when the log holds it
    message: String,
    form: Form,
    outcome: Option<QuestionOutcome>,   // None: waiting
}
struct Form { title: Option<String>, description: Option<String>, fields: Vec<Field> }
struct Field { key: String, title: Option<String>, description: Option<String>, required: bool, kind: FieldKind }
enum FieldKind {
    Text { format: Option<TextFormat>, min_length: Option<u32>, max_length: Option<u32>, pattern: Option<String>, default: Option<String> },
    Number { minimum: Option<Number>, maximum: Option<Number>, default: Option<Number> },
    Integer { minimum: Option<i64>, maximum: Option<i64>, default: Option<i64> },
    Boolean { default: Option<bool> },
    Single { choices: Vec<Choice>, default: Option<String>, other: Option<OtherAnswer> },
    Multi { choices: Vec<Choice>, min_items: Option<u32>, max_items: Option<u32>, default: Vec<String>, other: Option<OtherAnswer> },
}
struct Choice { value: String, title: String, description: Option<String>, preview: Option<String> }
struct OtherAnswer { key: String, title: String, description: Option<String> }
enum TextFormat { Email, Uri, Date, DateTime }
enum FormValue { Text(String), Number(Number), Integer(i64), Boolean(bool), Many(Vec<String>) }
enum QuestionOutcome { Answered { values: BTreeMap<String, FormValue> }, Skipped, Cancelled, Withdrawn }
```

`Number` is `serde_json::Number`, so the types keep `Eq` and a number goes back to the agent as it came. What the types rule out: values without an answer (only `Answered` carries them), a skip with values, bounds on a kind that has none (no length on a boolean, no choices on a text field), an "Other" answer on anything but a select, a preview outside an option, and a waiting question with an outcome. The fields keep the agent's order. The values are a `BTreeMap`, so their encoding is deterministic (`process R6`).

A form the core declines never becomes an entry: it is a notice, so the entry has no "declined" outcome to show (decision 4).

### 2. What the decoder reads (`acp/forms.rs`, `acp/v1/decode.rs`; `ports R14`)

`request_kind("elicitation/create")` becomes `RequestKind::Elicitation`, and `Dialect::elicitation(params)` returns

```rust
enum Elicitation { Form(AskedForm), Url, OtherMode { mode: String }, RequestScoped, }
```

or an error for params that don't read. `AskedForm` is plain data in Brindle's words: the session id, the tool call id, the message, the schema's title, description and `required` list, and its properties in the agent's order, each an `AskedProperty::{Known(..), Unknown { kind: String }}`. Three readings are by hand, on the request's `Value`, around the schema crate's types:

- **The properties' order.** ACP v1's `ElicitationSchema.properties` is a `BTreeMap`, so the crate sorts the keys (`question_10` before `question_2`). The schema crate turns on `serde_json`'s `preserve_order`, so the decoder walks `requestedSchema.properties` as a `Map` in the line's order and decodes each value as an `ElicitationPropertySchema`.
- **AIR's custom-answer mark** (`_meta.jetbrains.air.customAnswer`, and the root `_askUserQuestionCustomAnswer` released AIR versions read) is read by `acp/air.rs` as an `AirRecord<CustomAnswer>`, as the other AIR records are. Each spelling comes in two shapes (the captures):
  - **Claude's object**, `{ questionId, isCustomAnswer }`: the select is `questionId`.
  - **Codex's `true`**: the select is `_meta.codex.questionId` on the same property (Codex's note field, `<id>_note`, also carries `role: "user_note"`). With `true` and no `questionId` there, the mark names nothing and the field stays an ordinary text field.

  Any other value is `Unread`, which leaves the field ordinary too. Batch A's `CustomAnswer { question }` already fits both shapes; only its reader (task 2.1) and its doc comment change. Claude's request-level `customAnswerFields` list and Codex's `_meta.codex.isOther: true` on the select itself say the same thing as the mark, so neither is needed: a select whose `isOther` has no marked field gets no `Other` row.
- **Claude's option preview** (`_meta["_claude/askUserQuestionOption"].preview`) is read by the v1 decoder from an `EnumOption`'s `_meta`; a v2 decoder reads the same key (noted in `agents-acp-v2`).

`initialize` adds `"elicitation":{"form":{}}` to the hand-written `clientCapabilities` line, beside `plan`.

### 3. Which requests are refused, and how (`railway R7`)

| Request | Answer | Why |
| --- | --- | --- |
| Form mode, session scope | held (decision 5) or declined (decision 4) | offered |
| URL mode, session scope | error `-32602`, "Brindle offers form elicitation only" | Brindle declared `form` alone, so a URL request breaks the capability contract. ACP names no code; MCP, whose elicitation ACP follows, answers an undeclared mode with `-32602`. A `decline` would tell the model the person refused, which no one did. |
| An unknown mode | the same `-32602` | the same reasons |
| Request scope (any mode) | error `-32601`, as today | the user's decision (2026-12-12): out of scope, refused as before |
| Params that don't read | error `-32602`, with a notice | not a person's refusal either |

Each goes through `Refusal`, which gains `FormOnly` and `InvalidParams` (both `-32602`, each its own message), and none adds an entry.

### 4. Showing whole or declining whole (`acp/reduce/question.rs`; `railway R5`)

`question::shown(asked) -> Shown::{Show(Form), Decline(Why)}` is pure. It declines when a property's kind is `Unknown`, when a field's bounds contradict each other (a minimum past its maximum, `minLength` past `maxLength`, `minItems` past `maxItems` or past the number of choices), when one select repeats a value, or past a bound (decision 6). `Why` is a closed enum (`UnknownKind { field, kind }`, `Contradiction { field }`, `Repeated { field, value }`, `Past(Bound)`), and its notice names the field and the reason: "the agent asked a question Brindle can't show (field `colour` is of type `color`), which was declined". The answer is `decline`, as the user decided. A default that isn't a valid value of its field (a choice not offered, text past its bounds) is dropped, not a reason to decline. A `required` name that isn't a property is ignored.

A custom-answer field whose mark names a select of the same form is folded into that select's `other` and leaves the field list; one naming nothing stays an ordinary text field. The custom field keeps its own key and title (Claude's `question_0_custom` titled `Other`, Codex's `question_0_note` titled `Additional answer or note`), so the answer sends it as its own key, as the adapters read it.

A single-select's custom text is the person's own answer when it comes alone, and a note beside the pick when it comes with one ("a note beside a pick", the user, 2026-12-12, widening G28): `form::check` accepts a pick with its custom text, and the summary reads the pick with its note, `Postgres (note: only for tests)`. Both agents take it: Claude's adapter maps a pick with custom text to `annotations[question].notes`, and Codex titles its field `Additional answer or note`. A multi-select's custom text joins its picks, as before.

The question names its tool call only when the log holds a tool entry of that id (`call: Some`); otherwise the card goes at the conversation's end.

### 5. Holding, answering and cancelling (`acp/rpc.rs`; `process R19`)

`Rpc::permissions` becomes one map of what waits on a person:

```rust
waiting: BTreeMap<EntryId, Waiting>
struct Waiting { id: Id, ask: Ask }
enum Ask { Permission, Question }
```

`hold(entry, id, ask)` refuses past `MAX_WAITING` (the old `MAX_PENDING_PERMISSIONS`, still 16) for both kinds together. Every existing path that answers a waiting permission `cancelled` now answers each waiting entry by its `ask`: a permission `cancelled`, a question with the action `cancel` and `Event::Replied { outcome: Cancelled }`. That covers `cancel_permissions` after `session/cancel`, `close` for an agent process the session is done with (recorded, answered to no one), a trim of the entry, a failed handling, and `withdraw` for `$/cancel_request` (a question's outcome is `Withdrawn` there). The turn is `Blocked` while anything waits, and `unblock` checks the whole map. `TurnState::Blocked`'s doc becomes "waiting on a person".

`Command::Reply { entry, reply }` comes from `AGENT_REPLY`: refused while the agent can't take answers (`readiness`, as `answer` does), for an entry that isn't a waiting question ("question N was already answered" or "entry N isn't a question"), and for a submit that fails `form::check` ("question N: field `name` is required"). A submit writes `accept` with the checked values as `content`; a skip writes `decline`. Both emit `Event::Replied`, unblock, and checkpoint (`Moment::Question`, on arrival and on answer, as `Moment::Permission`).

The core checks the values itself even though Brindle checked them: the core is the agent's only client and the log's only writer, and a client of another build may check differently (`types R6`).

Three cases the captures settle:

- **A cancel before a withdrawal.** Claude sends `$/cancel_request` for a waiting form right after the client's `session/cancel` (every Claude capture). The cancel has already answered the form `cancel` and recorded `Cancelled` in its own step, so the map no longer holds the id: `withdraw` finds nothing, the `$/cancel_request` is ignored, nothing more is written to the agent, and the outcome stays `Cancelled`. A reducer test plays the capture's order.
- **The same form twice.** Codex can send the same `request_user_input` twice in one turn (late-cancel and late-prompt). They are two requests with two ids, so they become two questions and two cards, each answered on its own; nothing de-duplicates them.
- **A form that outlives its turn.** Codex's default-mode question (`request_user_input_async`) is still waiting when its prompt's answer ends the turn `end_turn`. The turn ends by its stop reason as usual, and the question keeps waiting with its id; the zone stays `blocked` through it, since attention counts a waiting question whatever the turn (decision 9). With no turn running, a prompt is sent at once (late-cancel: Codex answers it while its second form still waits), and a late answer starts the agent's own turn (decision 14).

### 6. Bounds (`acp/limits.rs`; I1, I2)

| Bound | Value | Past it |
| --- | --- | --- |
| `MAX_FORM_FIELDS` (properties, custom fields included) | 32 | declined |
| `MAX_FORM_CHOICES` (options of one select) | 32 | declined |
| `MAX_FORM_KEY` (a property key; sent back, never cut) | 256 bytes, non-empty, no control character | declined |
| `MAX_CHOICE_VALUE` (an option's value; sent back, never cut) | 1 KiB (`MAX_PERMISSION_ID`), non-empty, no control character | declined |
| `MAX_FORM_TITLE` (the form's, a field's, an option's title) | 1 KiB | declined |
| `MAX_FORM_PATTERN` (a text field's pattern) | 1 KiB; compiled under `MAX_PATTERN_PROGRAM`, 1 MiB | declined past 1 KiB; past the program limit or not compilable, the field is left unchecked with a notice |
| `MAX_FORM_DESCRIPTION` (descriptions; a default text) | 4 KiB | declined |
| `MAX_FORM_MESSAGE` | 16 KiB | declined |
| `MAX_FORM_PREVIEW` (one option's preview) | 16 KiB | declined |
| `FORM_LIMIT` (the whole entry, call, message and form, measured encoded) | 192 KiB | declined |
| `MAX_ANSWER_TEXT` (one typed value) | 4 KiB | the submit is refused; Brindle's input stops there |
| Waiting asks (`MAX_WAITING`, permissions and questions together) | 16 | answered `cancel`, with a notice |

Nothing is cut, since a cut title or option would draw a form the agent didn't ask; every bound declines whole, as the user decided. The numbers follow the permission's (`MAX_PERMISSION_ID`, `MAX_PERMISSION_NAME`) and keep the largest event well inside `MAX_EVENT`:

- `QUESTION_EVENT` (an `Added` of a question in a replay, its outcome included) = `FORM_LIMIT` + `FORM_LIMIT` (an answer's choice values are among the form's, so they encode within what the form's do) + `MAX_FORM_FIELDS` × (2 × `MAX_ANSWER_TEXT` + 2 × `MAX_FORM_KEY` + 64) + `EVENT_FIELDS` ≈ 658 KiB, under `MAX_EVENT` (1 MiB less 1 KiB).
- `REPLIED_EVENT` = `FORM_LIMIT` + `MAX_FORM_FIELDS` × (2 × `MAX_ANSWER_TEXT` + 2 × `MAX_FORM_KEY` + 64) + `EVENT_FIELDS`.

Each gets its row in the module's table, a `const` assertion, an extreme in the derivation test, and a generator in the property test. I2 is unchanged: a question is far below `LARGEST_ENTRY`, and the checkpoint holds at most 16 waiting ids, as before.

### 7. The wire (`process R4`–`R6`, `R15`; `types R9`)

- **Transcript:** `Entry::Question` (kind name `question`) in `Event::Added`, and `Event::Replied { id, outcome }`. A replay sends the entry as it stands; a page holding a waiting question reaches back to its tool entry, as a waiting permission's does. `Event::AgentTurn { state }` (kind name `agent_turn`, decision 14) joins them; a replay and a page carry it when it isn't `idle`.
- **Client message 77, `AGENT_REPLY` (client → core, protocol 4):** `{ req, session, entry, reply }`, where `reply` is `{"action":"submit","values":{…}}` or `{"action":"skip"}` (`Reply::{Submit { values: BTreeMap<String, Value> }, Skip}`), answered `OK` or `ERROR`. Only the client that has the session attached may send it, as `AGENT_PERMISSION`. 77 is the first free client number after the claims of the designed changes (70 to 76); the numbers below 32 are all taken.
- **Versions:** client protocol 4 has not shipped, so it is amended in place: a protocol 4 client and core of this build meet with the new kind and message, and no released build speaks 4 (the user's rule for unreleased protocols, and the requirement "Transcript event forms are fixed for each protocol version", which binds once 4 ships). The checkpoint format is amended in place too: `rpc.questions`, a list of `[entry, id]` beside `rpc.permissions`, left out when empty, so a checkpoint with no question encodes as before.
- **Pinned by:** transcript tests of `AGENT_REPLY` (both actions, a value of every kind) in `client.rs`, and of `Added` of a question (waiting, and with each outcome), `Replied` and `AgentTurn` (each state) in `brindle-transcript`; both decoders fuzzed (`remote-protocol/src/fuzz.rs`, `transcript/src/fuzz.rs`); a checkpoint round trip with a waiting question, and adoption refusing a checkpoint whose `questions` and log disagree (`Unreadable::Entry { name: "questions", entry }`).

### 8. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

- **Core restart (SIGKILL):** the question's entry and its id reached the holder in the checkpoint taken on arrival (`Moment::Question`); a request read but not yet checkpointed is in the tail and read again by the new core. The new core adopts the waiting question with its id, and the agent has had no answer. A reply's bytes and its `Replied` event go out in one step with the checkpoint `Moment::Question` takes, the same ordering a permission's answer has, so the request is answered once (the requirement "The server answers the agent's requests").
- **Upgrade:** the old core checkpoints before stepping down; the new one adopts the question, and a reply after the upgrade goes to the request id the agent sent.
- **Brindle crash:** nothing in the core changes; the form keeps waiting. The reopened zone's replay shows the waiting card with its defaults: what the person had typed lived only in the zone and is gone (decision 9).
- **The holder** stores the checkpoint as opaque bytes and doesn't change (`process R1`).
- **The agent's exit, or a hang-up to start it again:** the question is recorded cancelled in the same step and answered to no one, as a permission is.
- **The agent's own turn** survives each of these as the turn's state does (decision 14).

### 9. Brindle's model (`src/agent/model/question.rs`; `fcis R1`, `R5`, `R8`)

`QuestionDraft` holds, per waiting question, a value per field (`FieldDraft::{Text(String), Number(String), Boolean(bool), Single(Option<SingleChoice>), Multi { checked: BTreeSet<String>, other: Option<String> }}`, with `SingleChoice::{Option { value: String, note: String }, Other(String)}`, a pick holding its optional note) and the fields the person has left (`touched`), starting from the defaults. Pure functions over it:

- `problems(form, draft) -> BTreeMap<String, FieldProblem>` through `brindle_transcript::form`, shown under a field only once touched or after a press of `Submit`; `can_submit` is "no problem".
- `values(form, draft) -> BTreeMap<String, Value>`: empty optional fields left out, a single-select's `Other` sent as the custom key alone, a pick's non-empty note sent as the custom key beside the pick, a multi-select's `Other` text sent as the custom key beside the checked values, a boolean always sent.
- `shown_preview(form, field, focused, chosen) -> Option<&str>`: the focused option's preview, else the chosen one's.
- `placement(width) -> Placement::{Beside, Below}`: beside the options from 720 px of conversation width, below under it (the width is the one the view laid out last, passed in).
- `summary(form, outcome) -> Summary::{Values(Vec<(String, String)>), Skipped, Cancelled, NoLongerNeeded}`, with option titles for values, a multi-select's titles joined by `, `, typed text whole.

The drafts sit in the chat model by entry and are dropped when the entry gets its outcome, which is also how another client's answer collapses this one's card. `FieldProblem` is a closed enum in `form.rs` (`Missing`, `TooShort { min }`, `TooLong { max }`, `NotANumber`, `NotAnInteger`, `Below { min }`, `Above { max }`, `NotEmail`, `NotUri`, `NotDate`, `NotDateTime`, `NoPatternMatch`, `NotAChoice`, `TooFewChoices { min }`, `TooManyChoices { max }`, `UnknownField`) with its words beside it.

The format checks are hand-written in `form.rs`, with no new dependency: `email` (one `@`, non-empty sides, no whitespace, no empty domain label), `uri` (an RFC 3986 scheme, `:`, no whitespace or control character), `date` (RFC 3339 `full-date`, with the month's real last day) and `date-time` (RFC 3339 `date-time`, `T`, seconds, an optional fraction, `Z` or an offset). Lengths count characters, as JSON Schema does.

A text field's `pattern` is checked (the user's decision, 2026-12-12; ACP v1's `StringPropertySchema.pattern`, which v2's schema drops). It is compiled with the `regex` crate, which joins `brindle-transcript`'s closed list (`ports R3`): `regex` 1.13.2 is already in `Cargo.lock` through gpui, so it adds no new crate to the build, and `docs/architecture/README.md` and `tests/architecture.rs` change in the same commit. The match is a search, unanchored, as JSON Schema's is, so `^…$` in the pattern anchors it. `regex` runs in linear time, so a hostile pattern can't stall the check; it is compiled with a size limit (`MAX_PATTERN_PROGRAM`, 1 MiB) and a pattern over 1 KiB is past a bound (the form is declined, decision 6). JSON Schema's ECMA-262 syntax and `regex`'s mostly agree; a pattern `regex` can't compile (lookaround, backreferences) or that passes the size limit leaves its field unchecked, and the log gets a detail notice naming the field ("the agent's pattern for field `name` can't be checked"); the form is still shown, and the agent can refuse the answer itself. A default that doesn't match is dropped, as other invalid defaults are.

`attention.rs` counts a waiting question as blocking, and its notice is titled ` needs an answer`, its body the message's first line and the field titles (`question_body`). `steps.rs` makes a question a step, and a group holding a waiting one open. The focus stops gain each waiting question's field stops, then `Skip`, then `Submit`, after the permissions' and before the newest failure's. `Facts` records which tool entry each waiting question stands in for, as for permissions, so the call's line isn't drawn while it waits.

### 10. The zone (`design R1`, `R5`; `process R13`, `R14`)

The card is a `Card` holding a `FieldSet` whose legend is the agent's message (wrapping), then a `Field` per field, then a row of `Button`s: `Skip` (outline) and `Submit` (default, disabled while `can_submit` is false). Text is a `TextInput` (a `date` or `date-time` with its format as the placeholder, gap G29), a number a `TextInput` that takes a number, a boolean a `Checkbox`, a single-select a `RadioGroup` with each option's description, a multi-select a `FieldSet` of `Checkbox`es. A select with previews sits in a `ChoicePreview` (G27) whose card draws the preview with `Response` (and its `CodeBlock`s), capped at `MAX_FORM_PREVIEW`. A select with an `other` ends in the `Other` row (G28), and a single-select with an `other` shows an `Add a note` field under its choices once a real option is picked. Escape inside the card (outside an IME composition, which keeps escape) presses `Skip`. Enter in a text field presses `Submit` when it is enabled. Answered, the card becomes an `Item` (message-circle media, the message as title, the summary as wrapping description) in the card's place, and a named tool call's line shows again.

The prompt input's placeholder, while a question waits during a turn (Brindle's or the agent's own, decision 14) and the input is empty, reads `Answer the question above first; a message now waits until then`; a prompt sent is queued as today (Brindle's server queues during any turn, so nothing reaches the agent before the turn ends), and the queue row's text says it waits for the answer. A question still waiting after its turn ended (decision 5) leaves the usual placeholder, since a prompt then goes to the agent at once. Claude's adapter holds a steer while an elicitation is open too, so the words stay true when `agents-acp-v2` hands prompts to the agent.

Accessibility (`design R9`): the card is a group named by the message, each control named by its field's label, a required control marked required, errors read as the field's description; the summary row is an item read by its text.

The view does no IO in `render` or `prepaint`: the drafts, problems and previews are the model's, and a press calls `Agent::reply`, which sends through `Session::reply` off the UI thread as `Session::answer` does.

### 11. Failures shown where they belong (`railway R6`, `R8`)

A declined form, an unreadable request and a past-the-cap cancel are notices in the conversation that asked. A refused reply (already answered, a check failure from a client of another build) is the zone's reason beside the card's buttons, as a refused permission answer is beside its row, naming the question and the field. Nothing fails the session.

### 12. Tests (`testing R1`, `R13`, `R19`)

- **Unit:** `form.rs` (every kind, bound, format and problem, the leap day, the summary words), `question.rs` in the reducer (every decline reason, the fold of a custom field, the shared cap, cancel, withdraw, a withdrawal after a cancel, two identical forms, a form outliving its turn, trim, exit, reply refusals), `rpc.rs` (the joint cap, `close` answering by kind), `limits.rs`'s extremes and property test, the v1 decoder (order kept past ten fields, the AIR mark in both spellings and both shapes, previews, each mode and scope, `threadStatus`), `initialize`'s line, the agent's own turn in `turn.rs` (decision 14's transitions), `model/question.rs` (drafts, values, previews, placement, summary), `attention.rs` (the questions, and the agent's own turn's row, status and end) and `steps.rs`.
- **Captures:** the eight elicitation logs in the v1 decoder's capture list (every line reads), and replayed through the reducer: the forms of each, Claude's cancel then withdrawal, Codex's form outliving its turn, its own turn started, stopped (late-cancel) and with a prompt waiting through it (late-prompt), and two spans for two late answers (two-forms).
- **Transcript:** decision 7's.
- **Real-process (`remote-agent/tests`):** a question answered after attaching; across SIGKILL and across an upgrade; withdrawn; past the cap with permissions waiting; cancelled by a cancel; the URL-mode refusal; the agent's own turn after a late answer, stopped, with a prompt waiting through it, and across SIGKILL.
- **View or `Workspace` tests in a GPUI test window:** the card in its call's place and at the end; tab order into the card and back; escape skips; `Submit` disabled until valid and the error after leaving a field; the `Other` row choosing on typing; the note box showing once a pick is made and its note sent beside the pick; the preview following focus, beside and below; the summary for each outcome; the placeholder and the queue row's words, during a turn and after it; the focused control scrolled into view and focus given back; the working row and stop button during the agent's own turn.
- **e2e (named cases, the fake ACP agent):** `agent_question_answered` (one journey: the script sends a form with a single-select with previews and an `Other`, a required text field and a boolean, the case answers it with `--key` and `--click @NAME`, the script's `expect` gates on the `accept` it reads, and `--dump-screen-after` shows the summary), and `agent_question_withdrawn` (the script sends `$/cancel_request`, the dump shows `No longer needed`). The fake agent's `send` and `expect` steps play both as whole lines; no new step is needed.
- **Manual:** decision 13.

### 13. What only a person can check (`testing R16`)

IME composition in a text field and in the `Other` input, escape during a composition not skipping, a real pointer on radio rows, checkboxes and the `Other` input, and Orca reading the card's fields and errors. They go on `docs/manual-checks/README.md` with a throwaway script that plays the fake agent's form.

### 14. The agent's own turn (the user's decision, 2026-12-12; `types R1`, `R2`, `fcis R1`, `process R1`–`R3`, `R12`)

A late answer to Codex's default-mode question makes Codex run a turn of its own: no `session/prompt` is out, so nothing answers it and nothing carries a stop reason, and it is bounded only by `session_info_update._meta.codex.threadStatus` going `{"type":"active"}` and later `{"type":"idle"}`. Each late answer starts its own span (capture results). This change shows that turn, ends it, and lets the person stop it.

```rust
/// The agent working on its own, with no prompt of Brindle's out.
enum AgentTurn { Idle, Running, Stopping }
Event::AgentTurn { state: AgentTurn }   // kind name `agent_turn`
```

- **State.** `brindle-transcript` keeps it beside `TurnState` (`Transcript::agent_turn`, `idle` by default), set only by `Event::AgentTurn` and set back to `Idle` by `Event::Cleared`, as the turn's state is. `TurnState` is what Brindle's prompt is doing and `AgentTurn` what the agent does with none out. Keeping them apart means a turn no one answers can't take a stop reason, and Brindle's prompt never reads as the agent's. What the type rules out: a stopping agent turn with no agent turn (`Stopping` replaces `Running`), and an agent turn ended twice.
- **Reading** (`ports R14`). The v1 decoder reads `threadStatus.type` from a `session_info_update`'s `_meta.codex` as `Activity::{Active, Inactive}`, plain data beside the session info it already keeps. `active` is `Active`, and any other type is `Inactive` (`idle` in every capture). An absent or unreadable status is no activity, and the info is kept as today either way.
- **The reducer** (`acp/reduce/turn.rs`, pure):
  - `Active` while no prompt of Brindle's is out (the turn isn't `Working` or `Cancelling`, nor `Blocked` with a prompt awaiting its answer) and the agent turn is `Idle` makes it `Running`.
  - `Inactive` while it is `Running` or `Stopping` makes it `Idle`.
  - Either one while a prompt of Brindle's is out changes nothing: that is the prompt's own turn, which Codex reports too, `idle` just before the prompt's answer.
  - The agent process exiting or being hung up to start again, and a handling fault, make it `Idle` in the same step that records the waiting asks cancelled.
  - Each change is checkpointed (`Moment::AgentTurn`).
- **A prompt** sent while the agent turn isn't `Idle` waits in the slot. Brindle's existing queue takes it, since `running()` counts the agent turn, and it can be unqueued as any waiting prompt. It is sent when the agent turn ends, with the agent ready and no clear waiting. If a request still waits on a person with no prompt out at that moment, it is sent instead once that request is answered (`unblock`). The late-prompt capture shows Codex would queue it itself (its own turn ran on, then the prompt's); waiting keeps Brindle's queue rule the same for every turn. A retry is refused likewise while it runs.
- **Stop** (`AGENT_CANCEL`, `cancel` in `reduce/turn.rs`) while it is `Running`:
  - holds a waiting prompt first, as a cancel does;
  - sends `session/cancel` with no prompt in flight;
  - answers every waiting ask by its kind (a permission `cancelled`, a question `cancel` recorded `Cancelled`);
  - makes the agent turn `Stopping`, until `Inactive` makes it `Idle`. The late-cancel capture went idle 0.5 s later, with no stop reason anywhere.

  A turn `Blocked` with no prompt out ends `cancelled`, as today. A second stop while `Stopping` changes nothing.
- **A clear** while it runs sends `session/cancel` as a stop does, then `session/new` at once, since there is no prompt answer to wait for; the `Cleared` event ends it.
- **The zone** (`attention.rs`). `WorkingRow` gains `Agent`, drawn `<profile name> is working` (`Codex is working`), shown while the agent turn is `Running` and nothing waits on a person. While it is `Stopping` the row is the existing `Stopping…`. The zone's status is `working` while it runs. Its end gives what a prompt turn's end gives: `done` with its attention and desktop notification when `Inactive` ends a `Running` turn, and `idle` when it ends a stopped one, as a cancelled prompt turn is. The prompt input's stop button shows while it is `Running`.
- **Restarts and crashes.** A core restart keeps it in the checkpoint; the agent ran on, and an `idle` it wrote while no core ran is in the tail, applied on adoption. An upgrade moves it with the log. A reopened Brindle's replay or page shows the working row, and a replayed state notifies nothing. The holder doesn't change.
- **Wire.** `agent_turn` is a new event kind in the unreleased protocol 4, amended in place as decision 7 says, with fixtures under `transcript/tests/fixtures/v4/`, fuzz generators, and an `AGENT_TURN_EVENT` row in `acp/limits.rs`. An older protocol 4 client of the same unreleased series can't decode it, the accepted risk `agents-air-background-work` decision 14 names for its own events.
- **`agents-air-background-work`** later feeds the same state from Claude: its autonomous turn (the `kind: Turn` task, its decision 7) makes `AgentTurn` `Running` while it runs and `Idle` at its end, and its stop is this decision's `session/cancel` (its decision 8). That change's design carries a cross-reference.

### 15. Codex's secret answers (the user's decision, 2026-12-12)

Codex marks a question `_meta.codex.isSecret` on its select and its note field (`false` in every capture). A field marked secret (`Field.secret: bool`, omitted when false) is drawn masked: its text box is shadcn's Input with `type="password"` (a `TextInput` that draws a bullet per character), and a secret select's choices are drawn as usual. Its value goes to the agent and nowhere else: the core writes it into the `accept` content, and the log's `QuestionOutcome::Answered` records the key with `FormValue::Hidden` instead of the value, so no checkpoint, replay, page, or other client ever holds it. `form::summary` reads `answered, hidden` for it. A draft in the zone keeps it only until the card collapses. The user's earlier rule (answers kept whole) stays for every field not marked secret.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The question card | Card, https://ui.shadcn.com/docs/components/card | none: content only, no header (a header's title is cut to one line, the message wraps in the legend) |
| The message and the fields | Field (`FieldSet`, `FieldLegend`, `FieldLabel`, `FieldDescription`, `FieldError`), https://ui.shadcn.com/docs/components/field | none; `brindle-ui` builds the parts it lacks (only `FieldError` exists) |
| A text field | Input, https://ui.shadcn.com/docs/components/input | none |
| A secret field (Codex's `isSecret`) | Input (`type="password"`), https://ui.shadcn.com/docs/components/input | constraint: gpui has no password input, so a `TextInput` draws a bullet per character; the value is kept out of the log (decision 15) |
| A number or integer field | Input (`type="number"`), https://ui.shadcn.com/docs/components/input | constraint: gpui has no number input, so a `TextInput` takes the number as text, with no stepper |
| A `date` or `date-time` field | Date Picker, https://ui.shadcn.com/docs/components/date-picker | **approved gap, G29** (user, 2026-12-12): a text Input with the format as its placeholder and the format check, rather than a Calendar in a Popover (`brindle-ui` has no Calendar, and the adapters send no dates today) |
| A boolean field | Checkbox in a Field, https://ui.shadcn.com/docs/components/checkbox | none |
| A single-select | Radio Group, https://ui.shadcn.com/docs/components/radio-group | none (its rows already take a description) |
| A multi-select | Field's checkbox group (FieldSet of Checkboxes), https://ui.shadcn.com/docs/components/field | none |
| Option previews | Radio Group or the checkbox group beside a Card holding Response (https://ui.shadcn.com/docs/ai-elements/radix/chat, the Message pattern's Markdown) and Code Block (https://ui.shadcn.com/docs/components/code-block) | **approved gap, G27** (user, 2026-12-12): shadcn has no choice list with a preview; `ChoicePreview`, the list and a Card side by side (stacked when narrow), the Card showing the focused option's preview, else the chosen one's; a Brindle addition to Radio Group (it tells its owner the focused row) |
| The `Other` choice | Radio Group and Checkbox rows with an Input, https://ui.shadcn.com/docs/components/radio-group | **approved gap, G28** (user, 2026-12-12): a last `Other` row holding an Input inline after its label, as the Claude CLI's picker does; typing chooses or checks the row; a Brindle addition to Radio Group and Checkbox. Widened by the user (2026-12-12, "a note beside a pick"): once a single-select's real option is picked, an `Add a note` Field with an Input shows under the Radio Group, its text sent as the custom key beside the pick |
| `Skip` and `Submit` | Button (`outline`, `default`), https://ui.shadcn.com/docs/components/button | none |
| The answered question's row | Item, https://ui.shadcn.com/docs/components/item | none |
| The placeholder while a question waits; the queue row's words | Prompt Input, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input | none (words only) |
| The zone's and tab's `blocked` dot | existing | none |
| The agent's own turn: the working row's `<profile name> is working` and `Stopping…`, the stop button | existing (the working row's `Shimmer`; Prompt Input's submit as stop, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input) | none (words only) |

The pending card isn't tinted: a question isn't a risk, unlike a permission (`agents-zone-attention`), and the zone's dot and the notification carry the attention. Considered and not taken: AI Elements' Confirmation (https://ui.shadcn.com/docs/ai-elements/radix/confirmation), which is an approval with fixed actions and no fields.

## Capture results (task 1.1)

The captures are in `remote-agent/tests/fixtures/acp/`, made with `scripts/capture-elicitation.py`, which declares Brindle's `initialize` with `"elicitation":{"form":{}}` added: Claude in `claude-agent-acp-0.117.1-elicitation-{single,multi,two}.log`, Codex in `codex-acp-2.14.0-elicitation-codex-{plan,default}.log` and, for its own turn, `codex-acp-2.14.0-elicitation-{late-cancel,late-prompt,two-forms}.log`. What they show:

- **Claude's forms.** Each `AskUserQuestion` is one form naming its tool call. Question `n` is a property `question_<n>`: a `oneOf` string, or for a multi-select an `array` of `anyOf` items, titled with the question's header, and with two questions its `description` is the question. It is followed by `question_<n>_custom`, titled `Other`, which carries both custom-answer marks as objects; the request lists the custom fields in `_meta.jetbrains.air.customAnswerFields`. Previews arrive on each option as `_meta["_claude/askUserQuestionOption"].preview`.
- **Claude's answers.** An `accept` with the custom field alone, with two picks and a custom text, or with a pick and a custom text in a single-select ends the turn `end_turn`, as `decline` does. A `session/cancel` while a form waits is followed at once by `$/cancel_request` for the form's id, and the prompt then ends `cancelled` (decision 5's cancel before a withdrawal).
- **Codex in plan mode** (`collaboration_mode` `plan`) sends `request_user_input` with `_meta.codex.autoResolutionMs: null`: it waits indefinitely (180 s watched), nothing is withdrawn, and the prompt stays open until the answer.
- **Codex in the default mode** sends `request_user_input_async` (`_meta.codex.delivery: "async"`, no `autoResolutionMs`, and a schema `description` saying Codex keeps working while the person answers). The prompt ends `end_turn` about 6 s after the form arrives, while the form stays open (decision 5's form that outlives its turn).
- **Codex's fields** are keyed by its question id (`fruit`, `question_0`). The select carries `_meta.codex.isOther: true` and `isSecret`, and is followed by `<id>_note`, titled `Additional answer or note`, whose `_meta.codex` holds `questionId`, `role: "user_note"` and `isSecret`, and whose two custom-answer marks are `true`, not objects (decision 2). Codex forms name no tool call.
- **Codex's own turn.** A late `accept` turns the thread `active` at once, and `session/update`s follow with no `session/prompt` out until `idle` (decision 14). Each late answer starts its own span: two forms waiting at once and answered in reverse order both reach the model, each answer bounded by its own `active` and `idle` (two-forms).
- **Stopping it.** A `session/cancel` sent during that turn, with no prompt out, stops it: `idle` 0.5 s later, with no text and no stop reason anywhere. The next prompt's answer says Codex is still waiting for the choice, so the cancelled answer never reached the model (late-cancel).
- **A prompt during it** neither steers it nor is refused. The agent's turn runs on (a shell call, its text, `idle` at 35 s), then the thread goes `active` again for the prompt, whose answer arrives at 37.5 s (late-prompt).
- **The same form twice.** In late-cancel and late-prompt Codex asked its question twice in its first turn; the second form was left open (decision 5).
- **Auto-resolution** was never reached: plan mode has no timer, and the default mode's question doesn't time out, it outlives the prompt instead. codex-acp 2.14.0's source, when `autoResolutionMs` is a number, aborts the request on the timer, and its connection then sends `$/cancel_request` for the request's id (`prepareRequest`'s `cancel`), which the withdraw path covers.
- **Claude's refusal fallback** wasn't captured: it needs a model refusal with a fallback model, which a benign prompt doesn't provoke.

## Risks / Trade-offs

- [Codex's default-mode question outlives its prompt, and a late answer starts a turn no prompt bounds] → decision 14 shows it from `threadStatus` and stops it with `session/cancel`. If Codex stops reporting `threadStatus`, a late answer's turn shows as entries with no working row; if an `idle` never comes after a stop, the row reads `Stopping…` until the agent exits or is started again. An auto-resolution timer (a number in `autoResolutionMs`, not seen in any capture) withdraws by `$/cancel_request` in codex-acp's source, which the withdraw path covers; a version that stopped waiting without one would leave the card waiting, and its late answer would start the agent's own turn like any other (no timer in Brindle: the client never sees `autoResolutionMs`).
- [A pattern in ECMA-262 syntax `regex` doesn't accept goes unchecked] → the notice names the field, and the agent can refuse the answer itself; neither Claude nor Codex sends a pattern today.
- [Declining a form for one unknown property hides a form that was mostly showable] → the user's rule (never drawn in part); the notice names the field, so a capture can show what to add.
- [Claude reads `decline` as "the person skipped", so a form Brindle couldn't show reads to the model as skipped] → the user's decision; the notice tells the person.
- [A half-typed answer is lost when Brindle crashes] → drafts would need a new client-side state file; the form itself survives.
- [192 KiB of form in the log per question] → within the log's trim and the event bound; past it the form is declined.

## Migration Plan

Nothing to migrate: protocol 4 and the checkpoint format are unreleased and amended in place, and a checkpoint with no question encodes as before. The capability is declared by the new core only; an older core in the fleet doesn't declare it, so its agents send no forms.

## Open Questions

None. Settled by the user on 2026-12-12:
1. **Patterns** are checked, as "The answer check" says.
2. **Request-scoped elicitations** are refused with `-32601`, as before.
3. **The gaps G27, G28 and G29** are approved, G28 widened to a note beside a single-select's pick.
4. **The agent's own turn** after a late answer is handled in this change (decision 14).
5. **Secret answers** are masked and kept out of the log (decision 15).
