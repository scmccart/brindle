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
| `AGENT_REPLY` (77), `AgentReply`, `Reply::{Submit, Skip}` | wire codec, shared contract | `brindle-remote-protocol`, `remote-protocol/src/client.rs` (+ `fuzz.rs`) |
| The forms: `RequestKind::Elicitation`, `Elicitation`, `AskedForm`, `AskedProperty`, `Request::ElicitationAnswer`, `Refusal::{FormOnly, InvalidParams}` | pure, plain data | `brindle-remote-agent`, `acp/forms.rs` |
| ACP v1: reading `elicitation/create`, writing its answer, declaring `elicitation.form` | pure | `acp/v1/{decode, encode}.rs` |
| AIR's custom-answer mark | pure | `acp/air.rs` |
| Turning an asked form into a `Form` or a decline, holding, answering, cancelling, withdrawing | pure (the reducer) | `acp/reduce/question.rs` (new), called from `acp/reduce/{mod, permission, lifecycle}.rs` |
| One waiting map for both asks, the shared cap | pure | `acp/rpc.rs` |
| `MAX_FORM_*`, `FORM_LIMIT`, `MAX_ANSWER_TEXT`, `QUESTION_EVENT`, `REPLIED_EVENT` | pure | `acp/limits.rs` |
| `rpc.questions` in the checkpoint, the adoption check | pure | `acp/checkpoint/{format, state, mod}.rs` |
| Gating and routing `AGENT_REPLY` to the session | shell (core loop) | `remote-agent/src/server/core/policy.rs` and the core's dispatch |
| `Session::reply`, `Requests::reply`, `Sent::Reply` | shell (client) | `brindle`, `src/server/client/{connection, session}.rs`, `src/agent/{sink, shared}.rs` |
| `QuestionDraft`, its problems, the values to send, the preview shown, the placement, the summary, the focus stops | GPUI-free model | `src/agent/model/question.rs` (new), `model/{mod, change, attention, steps, notices}.rs` |
| The dump lines | GPUI-free model | `src/agent/model/dump.rs` |
| The notification's title and body | pure | `src/agent/model/attention.rs`, `src/notify/` policy |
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
- **AIR's custom-answer mark** (`_meta.jetbrains.air.customAnswer { questionId, isCustomAnswer }`, and the root `_askUserQuestionCustomAnswer` released AIR versions read) is read by `acp/air.rs` as an `AirRecord`, as the other AIR records are. The request's `customAnswerFields` list says the same and isn't needed.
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

A custom-answer field whose mark names a select of the same form is folded into that select's `other` and leaves the field list; one naming nothing stays an ordinary text field. The custom field keeps its own key, so the answer sends it as its own key, as the adapters read it.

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

- **Transcript:** `Entry::Question` (kind name `question`) in `Event::Added`, and `Event::Replied { id, outcome }`. A replay sends the entry as it stands; a page holding a waiting question reaches back to its tool entry, as a waiting permission's does.
- **Client message 77, `AGENT_REPLY` (client → core, protocol 4):** `{ req, session, entry, reply }`, where `reply` is `{"action":"submit","values":{…}}` or `{"action":"skip"}` (`Reply::{Submit { values: BTreeMap<String, Value> }, Skip}`), answered `OK` or `ERROR`. Only the client that has the session attached may send it, as `AGENT_PERMISSION`. 77 is the first free client number after the claims of the designed changes (70 to 76); the numbers below 32 are all taken.
- **Versions:** client protocol 4 has not shipped, so it is amended in place: a protocol 4 client and core of this build meet with the new kind and message, and no released build speaks 4 (the user's rule for unreleased protocols, and the requirement "Transcript event forms are fixed for each protocol version", which binds once 4 ships). The checkpoint format is amended in place too: `rpc.questions`, a list of `[entry, id]` beside `rpc.permissions`, left out when empty, so a checkpoint with no question encodes as before.
- **Pinned by:** transcript tests of `AGENT_REPLY` (both actions, a value of every kind) in `client.rs`, and of `Added` of a question (waiting, and with each outcome) and `Replied` in `brindle-transcript`; both decoders fuzzed (`remote-protocol/src/fuzz.rs`, `transcript/src/fuzz.rs`); a checkpoint round trip with a waiting question, and adoption refusing a checkpoint whose `questions` and log disagree (`Unreadable::Entry { name: "questions", entry }`).

### 8. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

- **Core restart (SIGKILL):** the question's entry and its id reached the holder in the checkpoint taken on arrival (`Moment::Question`); a request read but not yet checkpointed is in the tail and read again by the new core. The new core adopts the waiting question with its id, and the agent has had no answer. A reply's bytes and its `Replied` event go out in one step with the checkpoint `Moment::Question` takes, the same ordering a permission's answer has, so the request is answered once (the requirement "The server answers the agent's requests").
- **Upgrade:** the old core checkpoints before stepping down; the new one adopts the question, and a reply after the upgrade goes to the request id the agent sent.
- **Brindle crash:** nothing in the core changes; the form keeps waiting. The reopened zone's replay shows the waiting card with its defaults: what the person had typed lived only in the zone and is gone (decision 9).
- **The holder** stores the checkpoint as opaque bytes and doesn't change (`process R1`).
- **The agent's exit, or a hang-up to start it again:** the question is recorded cancelled in the same step and answered to no one, as a permission is.

### 9. Brindle's model (`src/agent/model/question.rs`; `fcis R1`, `R5`, `R8`)

`QuestionDraft` holds, per waiting question, a value per field (`FieldDraft::{Text(String), Number(String), Boolean(bool), Single(Option<SingleChoice>), Multi { checked: BTreeSet<String>, other: Option<String> }}`, with `SingleChoice::{Option(String), Other(String)}`) and the fields the person has left (`touched`), starting from the defaults. Pure functions over it:

- `problems(form, draft) -> BTreeMap<String, FieldProblem>` through `brindle_transcript::form`, shown under a field only once touched or after a press of `Submit`; `can_submit` is "no problem".
- `values(form, draft) -> BTreeMap<String, Value>`: empty optional fields left out, a single-select's `Other` sent as the custom key alone, a multi-select's `Other` text sent as the custom key beside the checked values, a boolean always sent.
- `shown_preview(form, field, focused, chosen) -> Option<&str>`: the focused option's preview, else the chosen one's.
- `placement(width) -> Placement::{Beside, Below}`: beside the options from 720 px of conversation width, below under it (the width is the one the view laid out last, passed in).
- `summary(form, outcome) -> Summary::{Values(Vec<(String, String)>), Skipped, Cancelled, NoLongerNeeded}`, with option titles for values, a multi-select's titles joined by `, `, typed text whole.

The drafts sit in the chat model by entry and are dropped when the entry gets its outcome, which is also how another client's answer collapses this one's card. `FieldProblem` is a closed enum in `form.rs` (`Missing`, `TooShort { min }`, `TooLong { max }`, `NotANumber`, `NotAnInteger`, `Below { min }`, `Above { max }`, `NotEmail`, `NotUri`, `NotDate`, `NotDateTime`, `NoPatternMatch`, `NotAChoice`, `TooFewChoices { min }`, `TooManyChoices { max }`, `UnknownField`) with its words beside it.

The format checks are hand-written in `form.rs`, with no new dependency: `email` (one `@`, non-empty sides, no whitespace, no empty domain label), `uri` (an RFC 3986 scheme, `:`, no whitespace or control character), `date` (RFC 3339 `full-date`, with the month's real last day) and `date-time` (RFC 3339 `date-time`, `T`, seconds, an optional fraction, `Z` or an offset). Lengths count characters, as JSON Schema does.

A text field's `pattern` is checked (the user's decision, 2026-12-12; ACP v1's `StringPropertySchema.pattern`, which v2's schema drops). It is compiled with the `regex` crate, which joins `brindle-transcript`'s closed list (`ports R3`): `regex` 1.13.2 is already in `Cargo.lock` through gpui, so it adds no new crate to the build, and `docs/architecture/README.md` and `tests/architecture.rs` change in the same commit. The match is a search, unanchored, as JSON Schema's is, so `^…$` in the pattern anchors it. `regex` runs in linear time, so a hostile pattern can't stall the check; it is compiled with a size limit (`MAX_PATTERN_PROGRAM`, 1 MiB) and a pattern over 1 KiB is past a bound (the form is declined, decision 6). JSON Schema's ECMA-262 syntax and `regex`'s mostly agree; a pattern `regex` can't compile (lookaround, backreferences) or that passes the size limit leaves its field unchecked, and the log gets a detail notice naming the field ("the agent's pattern for field `name` can't be checked"); the form is still shown, and the agent can refuse the answer itself. A default that doesn't match is dropped, as other invalid defaults are.

`attention.rs` counts a waiting question as blocking, and its notice is titled ` needs an answer`, its body the message's first line and the field titles (`question_body`). `steps.rs` makes a question a step, and a group holding a waiting one open. The focus stops gain each waiting question's field stops, then `Skip`, then `Submit`, after the permissions' and before the newest failure's. `Facts` records which tool entry each waiting question stands in for, as for permissions, so the call's line isn't drawn while it waits.

### 10. The zone (`design R1`, `R5`; `process R13`, `R14`)

The card is a `Card` holding a `FieldSet` whose legend is the agent's message (wrapping), then a `Field` per field, then a row of `Button`s: `Skip` (outline) and `Submit` (default, disabled while `can_submit` is false). Text is a `TextInput` (a `date` or `date-time` with its format as the placeholder, gap G29), a number a `TextInput` that takes a number, a boolean a `Checkbox`, a single-select a `RadioGroup` with each option's description, a multi-select a `FieldSet` of `Checkbox`es. A select with previews sits in a `ChoicePreview` (G27) whose card draws the preview with `Response` (and its `CodeBlock`s), capped at `MAX_FORM_PREVIEW`. A select with an `other` ends in the `Other` row (G28). Escape inside the card (outside an IME composition, which keeps escape) presses `Skip`. Enter in a text field presses `Submit` when it is enabled. Answered, the card becomes an `Item` (message-circle media, the message as title, the summary as wrapping description) in the card's place, and a named tool call's line shows again.

The prompt input's placeholder, while a question waits and the input is empty, reads `Answer the question above first; a message now waits until then`; a prompt sent is queued as today (Brindle's server queues during any turn, so nothing reaches the agent before the turn ends), and the queue row's text says it waits for the answer. Claude's adapter holds a steer while an elicitation is open too, so the words stay true when `agents-acp-v2` hands prompts to the agent.

Accessibility (`design R9`): the card is a group named by the message, each control named by its field's label, a required control marked required, errors read as the field's description; the summary row is an item read by its text.

The view does no IO in `render` or `prepaint`: the drafts, problems and previews are the model's, and a press calls `Agent::reply`, which sends through `Session::reply` off the UI thread as `Session::answer` does.

### 11. Failures shown where they belong (`railway R6`, `R8`)

A declined form, an unreadable request and a past-the-cap cancel are notices in the conversation that asked. A refused reply (already answered, a check failure from a client of another build) is the zone's reason beside the card's buttons, as a refused permission answer is beside its row, naming the question and the field. Nothing fails the session.

### 12. Tests (`testing R1`, `R13`, `R19`)

- **Unit:** `form.rs` (every kind, bound, format and problem, the leap day, the summary words), `question.rs` in the reducer (every decline reason, the fold of a custom field, the shared cap, cancel, withdraw, trim, exit, reply refusals), `rpc.rs` (the joint cap, `close` answering by kind), `limits.rs`'s extremes and property test, the v1 decoder (order kept past ten fields, the AIR mark in both spellings, previews, each mode and scope), `initialize`'s line, `model/question.rs` (drafts, values, previews, placement, summary), `attention.rs` and `steps.rs`.
- **Transcript:** decision 7's.
- **Real-process (`remote-agent/tests`):** a question answered after attaching; across SIGKILL and across an upgrade; withdrawn; past the cap with permissions waiting; cancelled by a cancel; the URL-mode refusal.
- **View or `Workspace` tests in a GPUI test window:** the card in its call's place and at the end; tab order into the card and back; escape skips; `Submit` disabled until valid and the error after leaving a field; the `Other` row choosing on typing; the preview following focus, beside and below; the summary for each outcome; the placeholder and the queue row's words; the focused control scrolled into view and focus given back.
- **e2e (named cases, the fake ACP agent):** `agent_question_answered` (one journey: the script sends a form with a single-select with previews and an `Other`, a required text field and a boolean, the case answers it with `--key` and `--click @NAME`, the script's `expect` gates on the `accept` it reads, and `--dump-screen-after` shows the summary), and `agent_question_withdrawn` (the script sends `$/cancel_request`, the dump shows `No longer needed`). The fake agent's `send` and `expect` steps play both as whole lines; no new step is needed.
- **Manual:** decision 13.

### 13. What only a person can check (`testing R16`)

IME composition in a text field and in the `Other` input, escape during a composition not skipping, a real pointer on radio rows, checkboxes and the `Other` input, and Orca reading the card's fields and errors. They go on `docs/manual-checks/README.md` with a throwaway script that plays the fake agent's form.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The question card | Card, https://ui.shadcn.com/docs/components/card | none: content only, no header (a header's title is cut to one line, the message wraps in the legend) |
| The message and the fields | Field (`FieldSet`, `FieldLegend`, `FieldLabel`, `FieldDescription`, `FieldError`), https://ui.shadcn.com/docs/components/field | none; `brindle-ui` builds the parts it lacks (only `FieldError` exists) |
| A text field | Input, https://ui.shadcn.com/docs/components/input | none |
| A number or integer field | Input (`type="number"`), https://ui.shadcn.com/docs/components/input | constraint: gpui has no number input, so a `TextInput` takes the number as text, with no stepper |
| A `date` or `date-time` field | Date Picker, https://ui.shadcn.com/docs/components/date-picker | **approved gap, G29** (user, 2026-12-12): a text Input with the format as its placeholder and the format check, rather than a Calendar in a Popover (`brindle-ui` has no Calendar, and the adapters send no dates today) |
| A boolean field | Checkbox in a Field, https://ui.shadcn.com/docs/components/checkbox | none |
| A single-select | Radio Group, https://ui.shadcn.com/docs/components/radio-group | none (its rows already take a description) |
| A multi-select | Field's checkbox group (FieldSet of Checkboxes), https://ui.shadcn.com/docs/components/field | none |
| Option previews | Radio Group or the checkbox group beside a Card holding Response (https://ui.shadcn.com/docs/ai-elements/radix/chat, the Message pattern's Markdown) and Code Block (https://ui.shadcn.com/docs/components/code-block) | **approved gap, G27** (user, 2026-12-12): shadcn has no choice list with a preview; `ChoicePreview`, the list and a Card side by side (stacked when narrow), the Card showing the focused option's preview, else the chosen one's; a Brindle addition to Radio Group (it tells its owner the focused row) |
| The `Other` choice | Radio Group and Checkbox rows with an Input, https://ui.shadcn.com/docs/components/radio-group | **approved gap, G28** (user, 2026-12-12): a last `Other` row holding an Input inline after its label, as the Claude CLI's picker does; typing chooses or checks the row; a Brindle addition to Radio Group and Checkbox |
| `Skip` and `Submit` | Button (`outline`, `default`), https://ui.shadcn.com/docs/components/button | none |
| The answered question's row | Item, https://ui.shadcn.com/docs/components/item | none |
| The placeholder while a question waits; the queue row's words | Prompt Input, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input | none (words only) |
| The zone's and tab's `blocked` dot | existing | none |

The pending card isn't tinted: a question isn't a risk, unlike a permission (`agents-zone-attention`), and the zone's dot and the notification carry the attention. Considered and not taken: AI Elements' Confirmation (https://ui.shadcn.com/docs/ai-elements/radix/confirmation), which is an approval with fixed actions and no fields.

## Capture results (task 1.1)

As built, from the logs in `remote-agent/tests/fixtures/acp/` (`claude-agent-acp-0.117.1-elicitation-{single,multi,two}.log`, `codex-acp-2.14.0-elicitation-codex-{plan,default}.log`; `scripts/capture-elicitation.py`, declaring Brindle's `initialize` plus `"elicitation":{"form":{}}`):

- **Claude** sends each AskUserQuestion as one form: `question_<n>` (a `oneOf` string, or an `array` of `anyOf` for a multi-select, with `title` the header and, with two questions, `description` the question) followed by `question_<n>_custom` (title `Other`) carrying both custom-answer marks, and the request's `_meta.jetbrains.air.customAnswerFields`. Previews arrive as `_meta["_claude/askUserQuestionOption"].preview` on each option. Accept with the custom field alone, with two picks and a custom text, and with a pick and a note all end the turn `end_turn`; `decline` too. A `session/cancel` while a form waits is followed at once by `$/cancel_request` for the form's id; the prompt then ends `cancelled` (the capture answered `-32800`).
- **Codex** never auto-resolved in these captures. In plan mode (`collaboration_mode` `plan`) `request_user_input` comes with `_meta.codex.autoResolutionMs: null`: it waits indefinitely, nothing is withdrawn (180 s watched), and the prompt stays open until the answer. In the default mode it is `request_user_input_async` (`_meta.codex.delivery: "async"`, no `autoResolutionMs`): the turn ends `end_turn` about 6 s after the form arrives while the form stays open, and a later `accept` starts a turn of the agent's own, with `session/update`s and no `session/prompt`. Its fields are keyed by Codex's question id (`fruit` / `question_0`) with a `<id>_note` field (title `Additional answer or note`) carrying the custom-answer marks with `true` as the value, not an object.
- **Codex's own turn after a late answer** (`codex-acp-2.14.0-elicitation-{late-cancel,late-prompt,two-forms}.log`): a late `accept` turns the thread `active` at once. A `session/cancel` sent then, with no prompt out, stops it: `idle` 0.5 s later, no text, no stop reason anywhere (nothing carries one without a prompt), and the next prompt's answer says Codex is still waiting for the choice, so the cancelled answer didn't reach the model. A `session/prompt` sent during that turn neither steers nor is refused: the agent's turn runs on (a shell call, its text, `idle` at 35 s), then the thread goes `active` again for the prompt, whose result arrives at 37.5 s. Two forms waiting at once and answered in reverse order both reach the model, each answer starting its own turn (`active` … `idle`). In late-cancel and late-prompt Codex asked the question twice in its first turn; the second form was left open.
- **The first risk**: no capture reached an auto-resolution, so none showed whether it withdraws. codex-acp 2.14.0's source, when `autoResolutionMs` is a number, aborts the request on the timer, and its connection then sends `$/cancel_request` for the request's id (`prepareRequest`'s `cancel`); the existing withdraw path covers it.
- **Refusal fallback**: not captured; it needs a model refusal with a fallback model, which a benign prompt doesn't provoke.

## Risks / Trade-offs

- [codex-acp's auto-resolution might stop waiting without a `$/cancel_request`] → the card would wait until answered, and the late answer would be ignored by the agent. Task 1.1 captures it; if no withdrawal comes, a follow-up decides (no timer in Brindle: the client never sees `autoResolutionMs`).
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
3. **The gaps G27, G28 and G29** are approved.
