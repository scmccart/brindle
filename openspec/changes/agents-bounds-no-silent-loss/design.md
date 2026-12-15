# Design

## Context

The proposal was written on 2026-12-08 from a review of `remote-agent/src/acp/limits.rs`. This design reads the code again on `main` at `388d51b6` (after background work, subagents, session management, option defaults and restore, form elicitation, and clear and rename landed) and checks every bound the remote agent's ACP reducer keeps for one question: can it lose something an agent sent, or leave a request unanswered, without the person being told?

**How a line from the agent is read today.**
- `acp/lines.rs`'s `Lines` splits stdout into `Piece::{Line, TooLong { len }, Lost { len }}`. A line past `MAX_LINE` (8 MiB) turns the partial into `Partial::TooLong { len }` and the bytes are dropped as they come (`Lines::extend`); at its newline the reducer gets `Piece::TooLong` and only writes the warning notice "a line of N bytes from the agent was over the 8 MiB limit and was dropped" (`reduce/mod.rs`, `Step::stdout`).
- `Piece::Lost` follows `cut_front`, which `Input::OutputLost` calls when a core adopts a holder whose 1 MiB tail was truncated (`checkpoint/adopt.rs`). `Step::output_lost` writes one notice and settles what Brindle itself waits on: a prompt (the turn `Failed`, a waiting prompt `Held { OutputLost }`), a rewind (`rewind_lost`), a clear's `session/new`, an `authenticate`, a starting value, and a start's `initialize`, `session/new`, `session/resume`, or `session/load`. Lists, sets, renames, forks, archives, task stops, and goal actions are never checkpointed, so a restarted core has none to settle.
- `envelope::decode` makes a line a `Message` or a `Malformed`. A request whose id is over `MAX_ID_LEN` or not a number or string is answered `-32600` with a null id; a response or error whose id parses but whose body doesn't (both `result` and `error`, neither, or an `error` that isn't `{ code, message }`) is `Malformed::BadShape`, which `bad_line` only counts.
- Each request kind already has an answer for params Brindle can't read, and says so: a permission is answered `cancelled` with a warning (`reduce/permission.rs`), a form elicitation `-32602` with a warning (`reduce/question.rs`), a form too large to show is declined with a warning, a terminal request is refused with its reason (`reduce/terminals.rs`), and an unoffered method gets `-32601`.
- `Step::response(purpose, Result<Value, &RpcError>)` routes an answer to its purpose's handler; each handler has a branch for an answer that doesn't decode ("the agent's answer to the prompt isn't one Brindle can read", `reduce/turn.rs`'s `prompted`) and one for an agent's error.

**How commands and options are bounded today** (`reduce/options.rs`).
- `bounded_commands` keeps typeable commands, at most `MAX_COMMANDS` (256), each description cut at `MAX_OPTION_DESCRIPTION` (1 KiB), hints at `MAX_OPTION_NAME`, within one `TEXT_CHUNK` (64 KiB) event: a command that would pass 64 KiB is skipped, and a later smaller one may still fit.
- `bounded_options` keeps at most `MAX_OPTIONS` (32), each with at most `MAX_CHOICES` (256) settable choices, within 64 KiB the same way; an option that doesn't fit is left out whole.
- `offer_commands` and `offer_options` add one notice when fewer are kept than were offered: "the agent offered N commands; K are kept", at weight `detail` (`agents-transcript-verbosity`), which the default `[agent] transcript = "normal"` hides. Choices left out (past 256, or with a value Brindle can't send back) are counted nowhere.
- The current choice of a select is kept only if it is among the first 256 settable choices.

## What moved since the proposal

1. **"Slash commands can go missing without a word" is half true.** There is a notice, but it is a `detail` one that the default verbosity hides, and it counts untypeable commands (which nobody can use) together with typeable ones left out for room (which the person could type but won't find). The fix stays: shorten first, and say what can still be typed in a notice the person sees.
2. **The same loss exists in options**, which the proposal didn't list: an agent with a long model list (each choice with a description) can pass 64 KiB, and its whole model option is then left out, so the model picker and `/model` lose it; and choices past 256 are dropped with no count at all. Added.
3. **"A line past 8 MiB can stall a turn" holds as written**, for requests (permission, form elicitation, terminal requests, an unoffered method) and for answers to Brindle's own requests (every `Purpose`, including the ones added since: `Starting`, `SetTitle`, `Close`, `Rewind`, `Fork`, `Archive`, `Rename`, `StopTask`, `Goal`). A subagent's permission request comes on the same stdout, so it stalls the same way. Kept.
4. **A readable id with an unreadable answer stalls too** (new): a response whose id Brindle awaits but whose body is `BadShape` is only counted as a bad line, and its request never settles. Same shape as case 3, smaller. Added.
5. **A request lost with a truncated tail stalls the agent** (new): `output_lost` settles Brindle's own requests, but a permission or form the agent asked in the lost bytes is never answered, and the agent waits on it while Brindle shows the turn failed, where a Stop does nothing. Added, with an open question (Q3).
6. **A listed page past 256 conversations skips the rest** (new, found, not in scope by recommendation): `list::page` keeps the first 256 of the agent's page and passes the agent's cursor on, so the client's next page starts after the agent's last row and the ones between are never listed, though the spec's scenario says the client "can ask for more". Left to a follow-up (Q5).
7. **The prompt bound is not a silent loss.** `MAX_PROMPT` refuses a prompt over 256 KiB with "the prompt is N bytes, over the limit of 256 KiB", and `agents-prompt-context` (archived 2026-11-28) put "a long paste becoming an attachment" in its non-goals. Dropped from this change (Q6).

**Checked and left as they are** (each says what it left out, or is a display bound that loses nothing the agent needs): permission options past 16 or with unsendable ids (a `detail` notice; the request is still answerable), forms past their bounds (declined with a warning), requests past `MAX_WAITING` (answered cancelled with a notice), subagents past `MAX_CHILDREN` and logs past `MAX_CHILD_LOGS` (a notice; a dropped log's requests answered cancelled), tasks past `MAX_TASKS` (a notice), plan items past `MAX_PLAN_ITEMS` (counted in `omitted`), citations past `MAX_CITATIONS` (kept as text), session details keys (counted), tool content (marked cut), the log trim (`Trimmed`), and open outputs past `MAX_OPEN_OUTPUTS` (the oldest output stops following; 64 terminals at once). A request id over 1 KiB is answered `-32600` with a null id as JSON-RPC says; an agent that sends one is broken, and no agent does.

## Goals / Non-Goals

**Goals:**
- No request from the agent is left unanswered because of a Brindle bound: an over-long request is answered as its kind answers one Brindle can't read, and one lost with a truncated tail is ended by a cancel.
- No request of Brindle's is left waiting because its answer was too long or unreadable: it settles through its purpose's handler, saying why.
- Every typeable command and settable option the agent offers is kept while the event's budget can hold it with shortened descriptions, and what is still left out is said in a notice the default verbosity shows.

**Non-Goals:**
- Raising `MAX_LINE`, the event budget or any other bound (Q1 keeps 64 KiB).
- Paging the `Commands` or `Options` event (a wire change).
- Showing an over-long permission request as an entry the person can see and answer: Brindle never read its title or options.
- Repairing a tool call whose over-long update was dropped (it keeps its last status until the agent sends another); the notice says a line was dropped.
- The list page (case 6) and the prompt bound (case 7).
- ACP v2 (`agents-acp-v2`): everything here is in the version-neutral envelope and reducer, and routes requests through `Dialect::request_kind`, so v2 inherits it.

## Decisions

### 1. An over-long line keeps a scan of its top level, not its bytes (`railway R5`, `types R1`)

`Partial::TooLong` gains the state of a byte-wise scanner of the line's top-level JSON object, `Scan`, in a new pure module `acp/scan.rs` (added to `PURE_MODULES`). When a collecting line passes `MAX_LINE`, the bytes collected so far are fed to a fresh `Scan` once, and every later byte of the line is fed to it as it is dropped. At the newline, `Piece::TooLong { len, head: Head }` carries what the scan found:

```rust
pub enum Head {
    /// A top-level `method` and a readable `id`: a request.
    Request { id: Id, method: String },
    /// A readable `id` and no `method`: a response or an error.
    Answer { id: Id },
    /// A `method` and no `id`: a notification.
    Notification { method: String },
    /// Anything else: not an object, no `"jsonrpc": "2.0"`, a repeated or
    /// unreadable `id` or `method`, or a key the scan can't read.
    Unknown,
}
```

The scan keeps only: the nesting depth (bounded by saturating at `u32::MAX`, since only depth 1 matters), whether it is inside a string and after a backslash, the current top-level key as at most 8 bytes (`id`, `method`, `jsonrpc`, or "other"; a key with an escape counts as other), and the `id` and `method` values captured at depth 1, each at most `MAX_ID_LEN` and `MAX_METHOD` (256 bytes; past it `Unknown`). It finds `id` and `method` wherever they sit at the top level, before or after the large `params` or `result`, so the proposal's question of how much prefix to keep is answered by keeping none: the order isn't promised, and one real agent writes the id last (below). A line that isn't an object at depth 0, or whose captured values don't parse as an `Id` or a string, is `Unknown`. It never allocates past those captures and never panics on any byte (`railway R5`); it has a fuzz test beside the envelope's.

Alternatives: keep a prefix (say 4 KiB) and parse it leniently. It would miss real agents: in `remote-agent/tests/fixtures/acp/`, Antigravity (`agy-*` and `antigravity-*`, 37 captures) writes its requests as `{"jsonrpc","method","params","id"}` (13 lines, its `session/request_permission` among them) and its responses as `{"jsonrpc","result","id"}` (149 lines), so the id comes after the large value; Claude, Codex, Copilot, and Gemini write `id` first. A prefix parser also needs the same string and depth handling as the scan. Rejected for a scanner that sees the whole line in bounded state.

`Piece::Lost` stays as it is: its line's start was lost, so its top level can't be found.

### 2. An over-long request is answered as an unreadable one of its kind

`Step::stdout` routes `Piece::TooLong { len, head }`:
- `Head::Request { id, method }` goes through `Dialect::request_kind(&method)`, as `Step::message` does, to a new `Step::oversized_request(kind, id, len)`:
  - `RequestKind::Permission`: answered `cancelled` (`Request::PermissionAnswer { option: None }`), as an unreadable permission is, with the warning "the agent asked for a permission in a message of N bytes, over the 8 MiB limit, which was answered cancelled".
  - `RequestKind::Elicitation`: declined (`Answer::Decline`), as a form too large to show is (`agents-form-elicitation` decision 4), with the warning "the agent asked a question in a message of N bytes, over the 8 MiB limit, which was declined".
  - `RequestKind::Terminal(_)`: refused with a new `Refusal::TooLarge` (`-32600`, "the request was over the 8 MiB limit"), with the warning "the agent's terminal request of N bytes was over the 8 MiB limit and was refused". With terminals off it stays `-32601`, as today.
  - `RequestKind::Unoffered`: `-32601`, as today, and the drop notice.
- `Head::Answer { id }` goes to decision 3.
- `Head::Notification { .. }` and `Head::Unknown` keep today's notice word for word.

Each answer marks `Moment::Answered`, as the existing answers do. The request is never held (`Rpc::hold`), so nothing is checkpointed for it but the answer's bytes. A subagent's request is answered the same way; its notice goes to the main log, since the child's session id was in the dropped `params`.

`Refusal::TooLarge` is one new variant of a closed enum (`railway R3`): `Refusal::code` and its message gain an arm, and every `match` on `Refusal` names it.

### 3. An answer Brindle can't take settles its request (`types R1`, `railway R8`)

`Step::response` takes a closed enum instead of `Result<Value, &RpcError>`:

```rust
pub(super) enum Answer<'a> {
    Result(Value),
    Error(&'a RpcError),
    /// An answer to this request arrived and couldn't be taken.
    Unread(Unread),
}

pub(super) enum Unread {
    /// Over `MAX_LINE`: its length.
    TooLong { len: u64 },
    /// An envelope with this id whose `result` and `error` don't read.
    BadShape,
}
```

`Head::Answer { id }` whose id `Rpc::answered` takes becomes `Answer::Unread(Unread::TooLong { len })`, with no drop notice (the purpose's handler says it). `envelope::decode` gains `Malformed::BadAnswer { id }` for a message with no method, a readable id and an unreadable body; when `Rpc::answered` takes that id it becomes `Answer::Unread(Unread::BadShape)`, else it is counted as a bad line as `BadShape` is today. An `id` Brindle isn't waiting on changes nothing.

Each handler treats `Unread` as its branch for an answer that doesn't decode does today, with the cause named after the action (`railway R8`): the prompt's turn ends `Failed("the agent's answer to the prompt was N bytes, over the 8 MiB limit")` or "… isn't one Brindle can read"; a start's request refuses the start ("the agent couldn't start: …"); a list, fork, archive, rename, task stop, or goal answers its client request with the error; a set of an option or a title adds its warning; a close changes nothing. **A rewind is the exception**: its answer may have cut the agent's conversation, so `Unread` is handled as `rewind_lost` handles a lost answer (the log stays, a waiting prompt goes out, the client request gets the error), with its own words, `REWIND_UNREAD`: "the rewind's answer couldn't be read (over the 8 MiB limit, or not a JSON-RPC answer); the agent may have rewound the conversation", since `REWIND_LOST` names a server restart. The request is already taken by `Rpc::answered`, so this is a shared helper both call, not `rewind_lost` itself.

`Unread` is never an `RpcError` dressed up as the agent's: a handler that says "the agent refused …" for an `Error` says "the agent's answer … couldn't be read" for `Unread`, so a size failure never reads as the agent's refusal (`railway R8`). `Purpose`'s handlers already match on the outcome; the change makes each name `Unread` (`railway R3`).

### 4. A truncated tail cancels a turn it failed (Q3)

When `output_lost` forgets a prompt (the turn ends `Failed`), it also sends `session/cancel` for the session and answers every request waiting on a person `cancelled` (permissions) or `cancel` (forms), main log and subagents alike, as Stop does after its `session/cancel` (`Step::cancel`'s agent half). The agent may have asked something in the lost bytes that it now waits on; a cancel is the one message that ends a turn whatever it waits on (ACP: the agent answers its prompt `cancelled` and drops its pending requests). Brindle shows the turn failed already, and a Stop then does nothing (`Step::cancel` returns early for a `Failed` turn unless the agent's own AIR turn runs), so without this an agent waiting on a lost request stays stuck until it is restarted. The prompt's late answer is to a forgotten id and changes nothing, as today.

Alternative: leave the agent as it is and let the person continue it. Rejected by recommendation: the person can't tell the agent is stuck.

### 5. Commands: descriptions shrink before a command is left out (Q1, Q2)

`bounded_commands` becomes two passes, still pure and within the same 64 KiB (`TEXT_CHUNK`) event:
1. Keep the typeable commands, at most `MAX_COMMANDS`, cleaned and with each description cut at `MAX_OPTION_DESCRIPTION`, as today.
2. If their encoded total passes the budget, find the largest description cap `c` (binary search over `0..=MAX_OPTION_DESCRIPTION`, measuring each command's encoding with its description cut at `c` at a character boundary with `…`) that fits, so the longest descriptions are shortened first and short ones keep their whole text. If even `c = 0` doesn't fit, commands are left out from the end until the rest fit at the largest cap that then does.

The outcome is a closed record, `Kept { commands, shortened: usize, left_out: usize, untypeable: usize }`. `offer_commands` then adds:
- when `left_out > 0`, a `warning` at weight `normal`: "the agent offered N commands; the last M aren't listed, and can still be typed" (wording Q2);
- when `untypeable > 0` (or unreadable entries were counted), today's `detail` notice "the agent offered N commands; K are kept".

Shortened descriptions add no notice: the command is still listed and works.

Why the budget stays 64 KiB (Q1): raising it to 256 KiB would keep more description text, but the commands and options are part of every checkpoint's state, and `LARGEST_CHECKPOINT` is already close to `MAX_CHECKPOINT_LEN` (64 MiB) with the subagent logs added by `agents-air-background-work`; at 64 KiB the lists stay inside `STATE_SLACK` as today. Paging the event would need a new negotiated version (`process R4`, `R5`). With 256 commands and 64 KiB each command gets about 250 bytes, which holds a name and a one-line description.

### 6. Options: the same, and choices are counted (Q2)

`bounded_options` gets the same second pass over every option's and choice's description (one shared cap), then leaves out whole options from the end. Choices past `MAX_CHOICES` or with a value Brindle can't send back are counted. **The current choice is always kept**: when it falls past the 256th settable choice, it takes the 256th place, so the picker never shows a current value it doesn't list.

`offer_options` adds a `warning` at weight `normal` when a settable option or choice was left out for room or count: "the agent offered N options; M aren't listed" and, per option, "Model: the last K of its choices aren't listed" (wording Q2). Unreadable or unknown-kind options keep today's `detail` count.

A model choice left out can't be picked from the picker or `/model`; this is the case where a hidden count loses something the person needs.

### 7. The checkpoint (`process R2`, `R12`; format 2 amended in place)

`Partial::TooLong` now carries `Scan`, so the checkpoint's `lines` object for `"partial": "too_long"` gains a `"scan"` object (depth, string state, current key, captured `id` and `method`, and whether the scan already gave up). It is bounded by the captures (`MAX_ID_LEN` + `MAX_METHOD` + 64), within `STATE_SLACK`; `LARGEST_CHECKPOINT`'s derivation names it beside `MAX_LINE`. Checkpoint format 2 is unreleased (`FORMAT = 2` in `acp/checkpoint/format.rs`), so it is amended in place with no reader for the earlier dev-build shape; a dev checkpoint without `"scan"` reads as `Unreadable::Field { name: "scan" }`, which `adopt` already turns into a session that says it couldn't be restored.

- **A core restart** in the middle of an over-long line: the new core restores the scan and feeds it the tail, so the request is still answered at its newline. A truncated tail cuts it (`cut_front` makes it `Resyncing`), and decision 4 covers the turn.
- **An upgrade**: the same as a restart; the stepping-down core checkpoints the scan.
- **A Brindle crash**: changes nothing here; all of it is in the core and the holder.

Nothing else is stored: commands and options keep their shapes (shortened text is ordinary text), the warnings are ordinary notices, and `Answer`, `Unread`, and `Head` live only within a step.

### 8. No wire change (`process R4`–`R6`)

No client message, holder message or transcript event changes: the warnings are `Added` notices, the commands and options events keep their shapes, and the new JSON-RPC answers to the agent are ones Brindle already writes (`cancelled`, `decline`, an error) plus one new error code use (`-32600`, already written for an unreadable request). The `Refusal::TooLarge` line is pinned by an encoding test beside the other refusals'.

### 9. Where the code goes (`fcis R1`–`R3`, `ports R14`)

| Part | Crate, module | Layer |
| --- | --- | --- |
| `Scan`, `Head` | `brindle-remote-agent`, `acp/scan.rs` (new, in `PURE_MODULES`) | pure |
| `Partial::TooLong { len, scan }`, `Piece::TooLong { len, head }` | `acp/lines.rs` | pure |
| `Malformed::BadAnswer { id }` | `acp/envelope.rs` | pure |
| `Refusal::TooLarge` | `acp/forms.rs` | pure |
| `Answer`, `Unread`, `oversized_request`, the handlers' `Unread` arms, the tail's cancel | `acp/reduce/{mod,turn,lifecycle,list,options,rename,rewind,fork,tasks,goal,…}.rs` | pure reducer |
| `bounded_commands`, `bounded_options`, their `Kept` records, the warnings | `acp/reduce/options.rs` | pure |
| the `"scan"` field | `acp/checkpoint/state.rs` | pure codec |
| `LARGEST_CHECKPOINT`, the derivation text | `acp/limits.rs` | pure |

The core's shell (`server/core/agents.rs`, `policy.rs`) only matches `Partial::TooLong { .. }` to measure the partial line; those arms keep their meaning. Nothing reaches a view, a thread or a seam. No crate reference changes.

### 10. Design system

Nothing new is drawn. The warnings are notices, drawn by the existing notice row at the verbosity rules of `agent-zones` ("Which notices a conversation draws"); a shortened description ends in `…` in the existing command palette and completion rows, as a description cut at 1 KiB does today. No component, variant or gap.

## Risks / Trade-offs

- **An agent that writes a request in parts** (not one JSON-RPC message a line) isn't ACP; nothing changes for it.
- **A scan's false `Request`** needs a top-level `method` string and a readable `id` in a line over 8 MiB that isn't a request; JSON doesn't allow that shape otherwise, and the worst outcome is an error answer to an id the agent didn't send, which JSON-RPC peers ignore.
- **Answering a permission `cancelled`** for a write the agent wanted makes it skip that write, as a person's Stop would; the warning says why. Answering it at all is what un-stalls the turn.
- **Shortened descriptions** read worse than whole ones; the alternative is a command the person can't find.
- **The tail's cancel** stops work the agent may still have been doing after the lost bytes; Brindle already showed that turn as failed.

## Migration Plan

None: format 2 and protocol 4 are unreleased, and nothing else is stored. A dev core's checkpoint written mid-over-long-line before this change reads as not restored (decision 7).

## Open Questions

In blocking order; each has a recommendation the specs and tasks follow.

1. **The commands and options budget.** Recommended: keep 64 KiB and shorten descriptions first (decisions 5, 6). Alternatives: raise it to 256 KiB (more description text; needs the checkpoint's headroom checked against 64 MiB and `STATE_SLACK` grown); page the events (a new negotiated version and a client change).
2. **What the person sees when commands or choices are left out.** Recommended: a `normal` warning, "the agent offered 300 commands; the last 44 aren't listed, and can still be typed", and for options "the agent offered 40 options; 8 aren't listed" and "Model: the last 12 of its choices aren't listed"; untypeable and unreadable counts stay `detail`; shortened descriptions say nothing. Alternatives: keep everything `detail` (today; hidden at the default verbosity); one `normal` notice for any shortfall, untypeable included.
3. **Cancel the turn a truncated tail failed.** Recommended: send `session/cancel` and answer every waiting request cancelled (decision 4). Alternative: leave it, and rely on the person continuing the agent once they notice it is stuck.
4. **An over-long permission request in the zone.** Recommended: a warning notice only (decision 2), since Brindle never read its title or options. Alternative: a permission entry recorded as refused for size, with whatever the scan could name (only the method).
5. **The list page past 256 conversations** (case 6). Recommended: a proposal-only follow-up change; it is the sessions palette's, not the transcript's, and needs either a count on the protocol 4 answer (amended in place) with a row in the palette, or no cap below what one answer frame holds. Alternative: fold it into this change.
6. **The prompt bound** (case 7). Recommended: out of scope; it refuses with a clear message, and a long paste becoming an attachment is a feature of its own. Alternative: a proposal-only follow-up for paste-as-attachment.
