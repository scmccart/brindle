# Spec Delta

## MODIFIED Requirements

### Requirement: The server answers the agent's requests
The server SHALL answer every request the agent sends. A request for a method the server did not offer (file system, terminal when not offered, or any other) SHALL get JSON-RPC error `-32601`. A notification the server does not know SHALL be ignored. A permission request SHALL be answered only as "Permission requests wait for the client's choice" says, a terminal request as the requirements on an agent's commands say, and an elicitation request as the requirements on form elicitations say. Each request SHALL be answered once, even when the core restarts or is upgraded between reading the request and the agent's next message.

#### Scenario: File read refused
- **WHEN** the agent sends `fs/read_text_file`
- **THEN** it receives error `-32601` for that request id, and the session carries on

#### Scenario: Terminal refused when not offered
- **WHEN** the agent of a session started without terminals allowed sends `terminal/create`
- **THEN** it receives error `-32601` for that request id, nothing is run, and the session carries on

#### Scenario: Unknown notification
- **WHEN** the agent sends a notification `_vendor/ping`
- **THEN** nothing is added to the transcript and the session carries on

#### Scenario: Refused request across a core restart
- **WHEN** the agent sends `fs/read_text_file` with id 7, and the core is killed with SIGKILL right after it answers, before anything else happens in the session
- **THEN** after a new core adopts the session, the agent has received exactly one answer for id 7, error `-32601`

#### Scenario: A form is not refused
- **WHEN** the agent sends `elicitation/create` in form mode for its session
- **THEN** it receives no error, and the request waits as a question in the log

### Requirement: The transcript log
The server SHALL keep each agent session's conversation as a log of entries, whether or not a client is attached: user messages, agent messages, thoughts, tool calls, permission requests with their outcome, questions (form elicitations) with their outcome, and notices, each with an id that stays the same for the session's life, plus the turn state, the agent's own turn and the agent's state. Streamed chunks SHALL merge into one entry, and a tool call's updates SHALL change its entry.

#### Scenario: Chunks merge
- **WHEN** the agent sends three `agent_message_chunk` updates `Hel`, `lo` and `!` in one turn
- **THEN** the log holds one agent message entry with text `Hello!`

#### Scenario: Tool call updated by id
- **WHEN** the agent sends `tool_call` with id `call_1` and status `pending`, then `tool_call_update` for `call_1` with status `completed`
- **THEN** the log holds one tool call entry for `call_1`, with its title and status `completed`

#### Scenario: Unknown update kind
- **WHEN** the agent sends a `session/update` with an update kind the server does not know, then an agent message chunk
- **THEN** the unknown update changes nothing, and the chunk is added as usual

#### Scenario: A question in the log
- **WHEN** the agent sends a form elicitation asking `Which database?` and the client answers it
- **THEN** the log holds one question entry with the form and the values the client sent

### Requirement: Agent sessions survive core restarts and upgrades
A core restart or an upgrade SHALL keep every agent session with its agent's pid, its log and its entry ids, its turn state, the agent's own turn, its queue slot (a waiting or held prompt), its pending permission requests and its waiting forms, including a turn in flight. Output the agent wrote while no core was running SHALL be applied when a core adopts the session.

#### Scenario: Core killed mid-turn
- **WHEN** the core is killed with SIGKILL while an agent session streams a turn, and the agent finishes the turn before a new core adopts the holder
- **THEN** after the client reconnects, its replay holds the whole turn with its end, and the agent has the same pid

#### Scenario: Pending permission across an upgrade
- **WHEN** the core is upgraded while an agent waits on a permission request, and the client then answers it
- **THEN** the agent receives the client's choice for the request id it sent

#### Scenario: Waiting form across an upgrade
- **WHEN** the core is upgraded while an agent waits on a form elicitation, and the client then submits it
- **THEN** the agent receives the action `accept` with the client's values for the request id it sent

#### Scenario: Waiting form across a core restart
- **WHEN** the core is killed with SIGKILL while an agent waits on a form elicitation, and a new core adopts the holder
- **THEN** a client attaching afterwards is shown the same waiting form, and the agent has received no answer for it

#### Scenario: The agent's own turn across a core restart
- **WHEN** the core is killed with SIGKILL while the agent runs a turn of its own, and the agent reports itself idle before a new core adopts the holder
- **THEN** after the client reconnects, the agent's own turn has ended, and a prompt that waited through it has been sent

#### Scenario: Queued prompt across a core restart
- **WHEN** the core is killed with SIGKILL while a turn runs with a prompt waiting, a new core adopts the holder, and the turn ends with `end_turn`
- **THEN** the agent receives the waiting prompt once, as the next turn

#### Scenario: Held prompt across an upgrade
- **WHEN** a prompt is held and the core is upgraded
- **THEN** a client attaching afterwards is shown the same held prompt, and can send it again

### Requirement: A faulty agent is confined to its session
Output from an agent SHALL NOT end the core, the holder or another session. A line that is not a JSON-RPC message SHALL be skipped and counted in a notice. A line over 8 MiB SHALL be dropped up to its end, with a notice. Control characters other than newline and tab SHALL be replaced in transcript text. A failure while handling one agent's output SHALL stop only that session's ACP handling, with its reason in the transcript. Nothing the failed handling asked to send SHALL reach the agent: the only messages the agent receives from then on are `cancelled` answers to its waiting permission requests and `cancel` answers to its waiting forms. After such a failure, the attached client's log and the server's stored state SHALL hold the same entries as the server's log.

#### Scenario: Not JSON
- **WHEN** an agent writes `hello world` on its own line, then a valid agent message chunk
- **THEN** the transcript holds a notice that a line was not an ACP message and the chunk's text, and the session carries on

#### Scenario: Escape sequences in text
- **WHEN** an agent's message text holds `ESC [ 2 J`
- **THEN** the transcript entry holds U+FFFD in place of the escape character

#### Scenario: Handling fault
- **WHEN** handling one agent session's output fails inside the core
- **THEN** that session's agent state says ACP handling failed and why, its prompts are refused from then on, its agent runs until the session is closed, and other sessions are unaffected

#### Scenario: A fault after part of a step was applied
- **WHEN** handling a prompt fails after the prompt's user entry was added to the log
- **THEN** the attached client receives a fresh replay that holds the user entry and the failed state, the agent never receives the prompt, and a core that adopts the session after a SIGKILL has the same log

#### Scenario: Events after a fault
- **WHEN** a session's handling failed after part of a step was applied, and its agent then exits
- **THEN** the attached client shows the agent's exit after the failure, with every entry the server's log holds

#### Scenario: A waiting form at a fault
- **WHEN** a form elicitation waits and handling the session's output then fails
- **THEN** the agent receives the action `cancel` for it, and the question is recorded as cancelled

### Requirement: Cancelling a turn
A client attached to an agent session SHALL be able to cancel the running turn. The server SHALL first hold a waiting prompt, then send `session/cancel`, answer each of the session's pending permission requests with the `cancelled` outcome and record that outcome, and end the turn when the agent answers the prompt. While the agent is logging in, a cancel SHALL cancel the login instead (see "A login can be cancelled"). A cancel with no turn, agent's own turn or login running SHALL do nothing.

#### Scenario: Cancel while waiting for permission
- **WHEN** a turn is waiting on a permission request and the client cancels
- **THEN** the agent receives `session/cancel` and the `cancelled` outcome for that request, and the turn ends with stop reason `cancelled` once the agent answers

#### Scenario: Cancel holds the waiting prompt
- **WHEN** a turn is running with a prompt waiting, and the client cancels
- **THEN** the client is told the prompt is held because the turn was cancelled, with its text, before the turn ends, and the agent never receives it

#### Scenario: Cancel while logging in
- **WHEN** the agent is logging in and the client cancels
- **THEN** the agent receives `$/cancel_request` and no `session/cancel`, and the agent state is "login required"

## ADDED Requirements

### Requirement: The server offers form elicitation
In every agent session's `initialize` the server SHALL declare `clientCapabilities.elicitation` with `form` set to an empty object and no `url`. The rest of `initialize` SHALL be as without it.

#### Scenario: Initialize declares forms
- **WHEN** a client starts an agent session running the fake ACP agent
- **THEN** the agent receives `initialize` with `clientCapabilities.elicitation` equal to `{"form":{}}`

### Requirement: Form elicitations wait for the person's answer
A form elicitation for the agent's session SHALL be added to the log as a question and mark the turn blocked. The server SHALL answer it only with what an attached client sent (`accept` with the values for a submit, `decline` for a skip), or `cancel` as "A waiting form is cancelled when no one can answer it" says, never on its own or by a timeout. With no client attached it SHALL wait, however long.

#### Scenario: Submitted by the client
- **WHEN** the agent asks a form with a required text field `name`, and the attached client submits `name` = `Ada`
- **THEN** the agent receives the action `accept` with content `{"name":"Ada"}`, the question records it, and the turn is working again

#### Scenario: Skipped by the client
- **WHEN** the agent asks a form and the attached client skips it
- **THEN** the agent receives the action `decline` with no content, the question is recorded as skipped, and the turn is working again

#### Scenario: No client attached
- **WHEN** the agent asks a form in a detached session and no client attaches for a minute
- **THEN** the agent has received no answer, and the session is listed as blocked

#### Scenario: The same form twice
- **WHEN** the agent sends two identical form elicitations, as request ids 4 and 5
- **THEN** the log holds two questions, and answering one leaves the other waiting

### Requirement: A waiting form blocks the session
While a form waits, the session list SHALL show the session's activity as `blocked`, as for a pending permission request, and a turn running SHALL be blocked. Once no permission request or form waits, the turn SHALL work again, or be idle with no prompt out. When the agent answers the prompt while a form still waits, the turn SHALL end by the answer's stop reason and the form SHALL keep waiting.

#### Scenario: Blocked on a form
- **WHEN** an agent session waits on a form elicitation
- **THEN** the list shows it as `blocked`

#### Scenario: Answered, then working
- **WHEN** a form and a permission request wait, and the client answers the form
- **THEN** the session is still `blocked`, and it is `working` once the permission request is answered too

#### Scenario: Answered after attaching
- **WHEN** a client attaches a session whose agent waits on a form, and submits it
- **THEN** the replay showed the waiting form, and the agent receives the client's values

#### Scenario: A form that outlives its turn
- **WHEN** a form waits and the agent answers the prompt with `end_turn`
- **THEN** the turn has ended, the form still waits, the session is listed as `blocked`, and a prompt the client sends then goes to the agent at once

### Requirement: What a form can ask
A form SHALL be shown when each of its properties is one of ACP's known kinds: a text field (with an optional format of `email`, `uri`, `date` or `date-time`, and length bounds), a number or an integer (with bounds), a boolean, a single-select (`enum` or `oneOf`) or a multi-select (an array of `enum` or `anyOf` items, with item-count bounds). A property listed in `required` SHALL need an answer.

#### Scenario: Every kind
- **WHEN** the agent asks a form with a text field of format `email`, an integer between 1 and 10, a boolean, a single-select of `oneOf` options and a multi-select of `anyOf` items
- **THEN** the question records the five fields with their kinds, bounds, titles and options, and the client is shown the form

#### Scenario: A default
- **WHEN** a single-select field offers `small` and `large` with default `large`
- **THEN** the question records `large` as the field's starting value

#### Scenario: A default not among the options
- **WHEN** a single-select field offers `small` and `large` with default `huge`
- **THEN** the field records no starting value

### Requirement: A form Brindle can't show is declined whole
When a form holds a property of a kind Brindle doesn't know, or one whose bounds contradict each other (a minimum past its maximum), or two options of one field with the same value, the server SHALL answer `decline` at once and add a notice naming the field and why, and SHALL NOT add a question. No part of such a form SHALL be shown.

#### Scenario: An unknown property kind
- **WHEN** the agent asks a form with a text field `name` and a property `colour` of type `color`
- **THEN** the agent receives the action `decline`, the log holds a notice that the question couldn't be shown because field `colour` is of a kind Brindle doesn't know, and no question

#### Scenario: Contradictory bounds
- **WHEN** the agent asks a form with an integer field whose minimum is 10 and maximum 1
- **THEN** the agent receives the action `decline`, and the log holds a notice naming the field

### Requirement: Form elicitations are bounded
A form SHALL be declined whole, with a notice saying which bound it passed, when it has more than 32 fields, a field with more than 32 options, a property key or option value that is empty, longer than 1 KiB (256 bytes for a key) or holds a control character, a message over 16 KiB, a title or pattern over 1 KiB, a description or default text over 4 KiB, a preview over 16 KiB, or more than 192 KiB encoded in all.

#### Scenario: Too many fields
- **WHEN** the agent asks a form with 33 boolean fields
- **THEN** the agent receives the action `decline`, and the log holds a notice saying the form had more than 32 fields

#### Scenario: An option value too long to send back
- **WHEN** the agent asks a form whose single-select has an option whose value is 2 KiB long
- **THEN** the agent receives the action `decline`, and no question is added

### Requirement: A form answer is checked
The server SHALL check a client's submit against the form: every required field answered, each value of its field's kind and within its bounds, formats, patterns, and options, a text value at most 4 KiB, and no key the form doesn't hold. A submit that fails SHALL be refused with an error naming the first failing field, and the form SHALL stay waiting. An answer to a question already answered SHALL be refused with an error.

#### Scenario: A missing required field
- **WHEN** a client submits a form whose required field `name` it left out
- **THEN** the client gets an error naming `name`, the agent receives nothing, and the question still waits

#### Scenario: An integer out of bounds
- **WHEN** a client submits 11 for an integer field between 1 and 10
- **THEN** the client gets an error naming the field, and the question still waits

#### Scenario: An invalid date
- **WHEN** a client submits `2026-02-30` for a text field of format `date`
- **THEN** the client gets an error naming the field

#### Scenario: A text value that doesn't match the pattern
- **WHEN** a client submits `9lives` for a text field whose pattern is `^[a-z_][a-z0-9_]*$`
- **THEN** the client gets an error naming the field, and the question still waits

#### Scenario: A pattern Brindle can't compile
- **WHEN** the agent asks a form whose text field `name` has the pattern `^(?!admin).*$`
- **THEN** the form is shown, the log holds a notice that the pattern for `name` can't be checked, and any text within the field's other bounds is accepted

#### Scenario: Answered twice
- **WHEN** a client answers a question that was already answered
- **THEN** it gets an error naming the question, and the agent receives nothing more

### Requirement: A waiting form is cancelled when no one can answer it
The server SHALL answer a waiting form `cancel` and record it as cancelled when the turn is cancelled, when it would pass the cap of 16 requests waiting (permission requests and forms together), when its entry is trimmed, or when the session's ACP handling fails. When the agent withdraws it with `$/cancel_request`, it SHALL be recorded as withdrawn and answered `cancel`. When the agent process ends or is hung up to be started again, it SHALL be recorded as cancelled and answered to no one.

#### Scenario: Cancel while a form waits
- **WHEN** a turn is waiting on a form elicitation and the client cancels
- **THEN** the agent receives `session/cancel` and the action `cancel` for that request, the question is recorded as cancelled, and the turn ends with stop reason `cancelled` once the agent answers

#### Scenario: Withdrawn by the agent
- **WHEN** a form waits as request id 9 and the agent sends `$/cancel_request` for id 9
- **THEN** the question is recorded as withdrawn, the agent receives the action `cancel` for id 9, and the turn is working again

#### Scenario: Withdrawn after a cancel
- **WHEN** a form waits as request id 9, the client cancels the turn, and the agent then sends `$/cancel_request` for id 9
- **THEN** the agent receives the action `cancel` for id 9 once, and the question stays recorded as cancelled

#### Scenario: Past the cap
- **WHEN** 10 permission requests and 6 forms wait, and the agent asks another form
- **THEN** the new form is answered `cancel` at once and recorded as cancelled, and the log holds a notice saying more than 16 requests were waiting

#### Scenario: The agent exits
- **WHEN** a form waits and the agent process exits
- **THEN** the question is recorded as cancelled in the same step, and nothing is written to the agent

### Requirement: Unoffered elicitations are refused
An elicitation in URL mode or in a mode Brindle doesn't know SHALL get JSON-RPC error `-32602` with a message saying Brindle offers form elicitation only. An elicitation scoped to a request rather than a session SHALL get error `-32601`, as before forms were offered. An elicitation whose params don't read SHALL get error `-32602`, with a notice. None of them SHALL add a question.

#### Scenario: URL mode
- **WHEN** the agent sends `elicitation/create` with mode `url` for its session
- **THEN** it receives error `-32602` saying Brindle offers form elicitation only, and the log holds no question

#### Scenario: Request-scoped
- **WHEN** the agent sends `elicitation/create` in form mode scoped to a request id
- **THEN** it receives error `-32601`, and the log holds no question

### Requirement: The question record
A question entry SHALL hold the form's message, its fields with their kinds, bounds, options, option descriptions and previews, the tool call it names when the log holds that call, and once answered its outcome: answered with every value sent in full, skipped, cancelled or withdrawn. A replay and a page SHALL carry the entry as it stands, so a client attaching later sees the waiting form or its outcome.

#### Scenario: Another client sees the answer
- **WHEN** a client submits a form with a typed text answer, and another client attaches the session afterwards
- **THEN** the second client's replay holds the question with the typed text in full

#### Scenario: A tool call the log doesn't hold
- **WHEN** the agent asks a form naming tool call `call_9`, which the log doesn't hold
- **THEN** the question names no tool call

### Requirement: Custom answer fields
A text field that carries AIR's custom-answer mark (`_meta.jetbrains.air.customAnswer`, or the root `_askUserQuestionCustomAnswer`) naming a single-select or multi-select field of the same form SHALL be recorded as that select's "Other" answer, keeping its own key and title. A mark naming no select of the form SHALL leave the field an ordinary text field.

#### Scenario: A mark naming nothing
- **WHEN** a text field is marked as the custom answer of `question_5`, which the form doesn't hold
- **THEN** the question records it as an ordinary text field

### Requirement: An "Other" answer is sent under its own key
A submit SHALL send a select's "Other" answer as its typed text under the custom field's own key.

#### Scenario: Claude's "Other"
- **WHEN** the agent asks a form with single-select `question_0` and text field `question_0_custom` marked as `question_0`'s custom answer, and the client submits `Redis` as the "Other" answer
- **THEN** the agent receives content `{"question_0_custom":"Redis"}` with no `question_0`

### Requirement: A note beside a single-select's pick
A single-select's pick submitted with custom text SHALL be accepted, the text then a note beside the pick, and SHALL be sent under both keys.

#### Scenario: A note beside a pick
- **WHEN** the agent asks a form with single-select `question_0` offering `Postgres`, with `question_0_custom` marked as its custom answer, and the client submits `{"question_0":"Postgres","question_0_custom":"only for tests"}`
- **THEN** the submit is accepted, the agent receives that content, and the summary reads `Postgres (note: only for tests)`

### Requirement: Custom answer marks in either shape
A custom-answer mark that is an object SHALL name its select by its `questionId`. A mark that is `true` SHALL name the select given by the same field's `_meta.codex.questionId`. A `true` with no `_meta.codex.questionId`, and a mark of any other shape, SHALL name nothing.

#### Scenario: Codex's note
- **WHEN** the agent asks a form with single-select `question_0` and text field `question_0_note` titled `Additional answer or note`, marked `true` with `_meta.codex.questionId` `question_0`, and the client submits `Quinces` as the "Other" answer
- **THEN** the question records `question_0_note` as `question_0`'s "Other" answer with its title, and the agent receives content `{"question_0_note":"Quinces"}`

#### Scenario: A bare `true`
- **WHEN** a text field's mark is `true` and it carries no `_meta.codex.questionId`
- **THEN** the question records it as an ordinary text field

### Requirement: Option previews are kept
An option's preview, sent as `_meta["_claude/askUserQuestionOption"].preview` on a single-select or multi-select option, SHALL be kept with the option as text. A preview that isn't a string SHALL be left out.

#### Scenario: A preview
- **WHEN** the agent asks a single-select whose option `Grid` carries a preview holding a fenced code block
- **THEN** the question records the preview's text with option `Grid`

### Requirement: The agent's own turn
The server SHALL keep whether the agent runs a turn of its own: running, stopping or idle. A `session_info_update` whose `_meta.codex.threadStatus` has type `active`, while no prompt of Brindle's is out and the agent's own turn is idle, SHALL start it. A `threadStatus` of any other type SHALL end it. A `threadStatus` while a prompt of Brindle's is out SHALL change nothing. A replay and a page SHALL carry it.

#### Scenario: A late answer
- **WHEN** a form outlived its turn, the client then submits it, and the agent reports `threadStatus` `active`, then streams text, then reports `idle`
- **THEN** the agent's own turn runs from `active` to `idle`, the text is in the log, and the turn's state is unchanged

#### Scenario: Two late answers
- **WHEN** two forms outlived their turn and the client answers each, the agent reporting `active` and then `idle` after each answer
- **THEN** the agent's own turn runs twice

#### Scenario: During a prompt
- **WHEN** a prompt is out and the agent reports `threadStatus` `active` and then `idle` before answering it
- **THEN** the agent's own turn stays idle

### Requirement: The agent's own turn ends with its agent
The agent process ending or being hung up to start again, a handling fault, and a clear SHALL end the agent's own turn, in the same step as they record the waiting requests' outcomes.

#### Scenario: The agent exits
- **WHEN** the agent's own turn runs and the agent process exits
- **THEN** the agent's own turn ends in the same step

### Requirement: Cancelling the agent's own turn
A cancel while the agent's own turn runs SHALL hold a waiting prompt, send `session/cancel` with no prompt out, answer each pending permission request `cancelled` and each waiting form `cancel` and record those outcomes, and make the agent's own turn stopping until the agent reports itself idle. A cancel while it is stopping SHALL do nothing. A clear while it runs SHALL cancel it so, then send `session/new` without waiting.

#### Scenario: Cancel during the agent's own turn
- **WHEN** the agent runs a turn of its own, with no prompt out, and the client cancels
- **THEN** the agent receives `session/cancel`, the agent's own turn is stopping, and it ends when the agent reports itself idle, with no stop reason

### Requirement: A prompt during the agent's own turn
A prompt sent while the agent's own turn runs or stops SHALL wait in the session's queue slot, as during a turn, and SHALL be sent when the agent's own turn ends with the agent ready and no clear waiting, or, if a permission request or form with no prompt out still waits then, once it is answered. A cancel during the agent's own turn SHALL hold it, as a cancel during a turn does.

#### Scenario: Waits for the agent
- **WHEN** the agent runs a turn of its own and the client sends `what is 2 + 2?`
- **THEN** the client is told the prompt is waiting, and the agent receives it only after it reports itself idle
