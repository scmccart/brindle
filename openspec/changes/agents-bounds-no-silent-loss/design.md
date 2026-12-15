# Design

## Context

The proposal was written on 2026-12-08 from a review of `remote-agent/src/acp/limits.rs`. This design reads the code again on `main` at `388d51b6` (after background work, subagents, session management, option defaults and restore, form elicitation, and clear and rename landed) and checks every bound the remote agent's ACP reducer keeps for one question: can it lose something an agent sent, or leave a request unanswered, without the person being told? The user answered its open questions on 2026-12-15; the decisions below follow those answers, and the questions their answers raised are at the end.

**How a line from the agent is read today.**
- `acp/lines.rs`'s `Lines` splits stdout into `Piece::{Line, TooLong { len }, Lost { len }}`. A line past `MAX_LINE` (8 MiB) turns the partial into `Partial::TooLong { len }` and the bytes are dropped as they come (`Lines::extend`); at its newline the reducer gets `Piece::TooLong` and only writes the warning notice "a line of N bytes from the agent was over the 8 MiB limit and was dropped" (`reduce/mod.rs`, `Step::stdout`).
- `Piece::Lost` follows `cut_front`, which `Input::OutputLost` calls when a core adopts a holder whose 1 MiB tail was truncated (`checkpoint/adopt.rs`). `Step::output_lost` writes one notice and settles what Brindle itself waits on: a prompt (the turn `Failed`, a waiting prompt `Held { OutputLost }`), a rewind (`rewind_lost`), a clear's `session/new`, an `authenticate`, a starting value, and a start's `initialize`, `session/new`, `session/resume`, or `session/load`. Lists, sets, renames, forks, archives, task stops, and goal actions are never checkpointed, so a restarted core has none to settle.
- `envelope::decode` makes a line a `Message` or a `Malformed`. A request whose id is over `MAX_ID_LEN` or not a number or string is answered `-32600` with a null id; a response or error whose id parses but whose body doesn't (both `result` and `error`, neither, or an `error` that isn't `{ code, message }`) is `Malformed::BadShape`, which `bad_line` only counts.
- Each request kind already has an answer for params Brindle can't read, and says so: a permission is answered `cancelled` with a warning (`reduce/permission.rs`), a form elicitation `-32602` with a warning (`reduce/question.rs`), a form too large to show is declined with a warning, a terminal request is refused with its reason (`reduce/terminals.rs`), and an unoffered method gets `-32601`.
- `Step::response(purpose, Result<Value, &RpcError>)` routes an answer to its purpose's handler; each handler has a branch for an answer that doesn't decode ("the agent's answer to the prompt isn't one Brindle can read", `reduce/turn.rs`'s `prompted`) and one for an agent's error.

**How commands and options are bounded today** (`reduce/options.rs`).
- `bounded_commands` keeps typeable commands, at most `MAX_COMMANDS` (256), each description cut at `MAX_OPTION_DESCRIPTION` (1 KiB), hints at `MAX_OPTION_NAME`, within one `TEXT_CHUNK` (64 KiB) event: a command that would pass 64 KiB is skipped, and a later smaller one may still fit.
- `bounded_options` keeps at most `MAX_OPTIONS` (32), each with at most `MAX_CHOICES` (256) settable choices, within 64 KiB the same way; an option that doesn't fit is left out whole. A choice's efforts (`bounded_efforts`) keep at most `MAX_CHOICES` values of `FIELD_LIMIT` (64 KiB) each, so one choice alone can pass 64 KiB and leave its option out.
- `offer_commands` and `offer_options` add one notice when fewer are kept than were offered: "the agent offered N commands; K are kept", at weight `detail` (`agents-transcript-verbosity`), which the default `[agent] transcript = "normal"` hides. Choices left out (past 256, or with a value Brindle can't send back) are counted nowhere.
- The current choice of a select is kept only if it is among the first 256 settable choices.

**How the lists travel and are stored today.**
- Each list is one transcript event, `Event::Commands { commands }` or `Event::Options { options }` (`brindle-transcript`, `event.rs`), "the whole list, replacing the last". The reducer emits it (`offer_commands`, `replace_options`, `clear_lists`), the server's `Transcript` folds it (`fold.rs`: `clone_from`), and it goes to attached clients in `TRANSCRIPT` frames (protocol 4).
- A replay (`Transcript::replay`, `page`; `page.rs`) sends `Commands` and `Options` after the agent's state when each isn't empty, so an attach and every `AGENT_PAGE` replay carry them; a fetch carries entries only.
- Brindle's client folds the same events with the same `Transcript` (`src/agent/shared.rs`), and sets `lists_changed` on either, which redraws the command palette, the `/` completion, and the option pickers.
- A checkpoint's base stores the log as its replay, so each list is one event in the base's `log`, and a segment stores the events applied since the record before it. The lists are counted inside `STATE_SLACK` (3 MiB, "the state events"), at most 2 × (T + F) = 131,328 bytes for both (`T` = `TEXT_CHUNK`, `F` = 128 for an event's fields). `LARGEST_CHECKPOINT` is 67,008,641 bytes, 100,223 under `MAX_CHECKPOINT_LEN` (64 MiB), pinned by `the_children_fit_the_checkpoint_headroom_the_design_states`.

**How a listed page is made today** (`reduce/list.rs`). `AGENT_LIST { cursor }` sends `session/list` with the client's cursor; `list::page` keeps the conversations of the session's directory with usable ids, at most `MAX_LISTED` (256), and passes the agent's own `nextCursor` on as `AGENT_CONVERSATIONS`' `next`. The server keeps no list. `MAX_LISTED` keeps one reply within a frame (`MAX_FRAME_PAYLOAD_SIZE`, 1 MiB). The conversations palette (`src/agent/conversations.rs`) shows a last row, `More…`, while `next` is set, and adds the next page below the rows shown, up to `HELD_LIMIT` (1,024).

## What moved since the proposal

1. **"Slash commands can go missing without a word" is half true.** There is a notice, but it is a `detail` one that the default verbosity hides, and it counts untypeable commands (which nobody can use) together with typeable ones left out for room (which the person could type but won't find). The fix stays: keep them (decision 5), and say what is still left out in a notice the person sees (decision 8).
2. **The same loss exists in options**, which the proposal didn't list: an agent with a long model list (each choice with a description) can pass 64 KiB, and its whole model option is then left out, so the model picker and `/model` lose it; and choices past 256 are dropped with no count at all. Added.
3. **"A line past 8 MiB can stall a turn" holds as written**, for requests (permission, form elicitation, terminal requests, an unoffered method) and for answers to Brindle's own requests (every `Purpose`, including the ones added since: `Starting`, `SetTitle`, `Close`, `Rewind`, `Fork`, `Archive`, `Rename`, `StopTask`, `Goal`). A subagent's permission request comes on the same stdout, so it stalls the same way. Kept.
4. **A readable id with an unreadable answer stalls too** (new): a response whose id Brindle awaits but whose body is `BadShape` is only counted as a bad line, and its request never settles. Same shape as case 3, smaller. Added.
5. **A request lost with a truncated tail stalls the agent** (new): `output_lost` settles Brindle's own requests, but a permission or form the agent asked in the lost bytes is never answered, and the agent waits on it while Brindle shows the turn failed, where a Stop does nothing. Added (decision 4).
6. **A listed page past 256 conversations skips the rest** (new): `list::page` keeps the first 256 of the agent's page and passes the agent's cursor on, so the client's next page starts after the agent's last row and the ones between are never listed, though the spec's scenario says the client "can ask for more". Folded in by the user's answer of 2026-12-15 (decision 10).
7. **The prompt bound is not a silent loss.** `MAX_PROMPT` refuses a prompt over 256 KiB with "the prompt is N bytes, over the limit of 256 KiB", and `agents-prompt-context` (archived 2026-11-28) put "a long paste becoming an attachment" in its non-goals. Dropped from this change; the user chose a follow-up on 2026-12-15, the proposal-only change `agents-prompt-paste-attachment`.
8. **A real agent's commands already pass 64 KiB** (found 2026-12-15): Claude (claude-agent-acp 0.115.1, `remote-agent/tests/fixtures/acp/claude-agent-acp-0.115.1-air-mcp-skill.log`) offers 145 commands with its skills and MCP prompts, 98,976 bytes as it writes them and about 77,000 bytes as Brindle's `SlashCommand`s with descriptions cut at 1 KiB. Today about 20 of them are left out behind the hidden notice (22 by an estimate of `bounded_commands`' pass over the capture). Paged within the list budget (decisions 5, 6), all 145 are kept whole.

**Checked and left as they are** (each says what it left out, or is a display bound that loses nothing the agent needs): permission options past 16 or with unsendable ids (a `detail` notice; the request is still answerable), forms past their bounds (declined with a warning), requests past `MAX_WAITING` (answered cancelled with a notice), subagents past `MAX_CHILDREN` and logs past `MAX_CHILD_LOGS` (a notice; a dropped log's requests answered cancelled), tasks past `MAX_TASKS` (a notice), plan items past `MAX_PLAN_ITEMS` (counted in `omitted`), citations past `MAX_CITATIONS` (kept as text), session details keys (counted), tool content (marked cut), the log trim (`Trimmed`), and open outputs past `MAX_OPEN_OUTPUTS` (the oldest output stops following; 64 terminals at once). A request id over 1 KiB is answered `-32600` with a null id as JSON-RPC says; an agent that sends one is broken, and no agent does.

## Goals / Non-Goals

**Goals:**
- No request from the agent is left unanswered because of a Brindle bound: an over-long request is answered as its kind answers one Brindle can't read, and one lost with a truncated tail is ended by a cancel.
- No request of Brindle's is left waiting because its answer was too long or unreadable: it settles through its purpose's handler, saying why.
- The size of one event never leaves out a command, an option, or a choice: a list goes out in as many pages as it needs, and a long model list is never dropped whole.
- What the bounds still leave out (count caps, and a list whose entries alone pass the list budget) is said in a notice the default verbosity shows, naming the counts.
- Asking for more conversations lists every conversation of the agent's page, past 256 included.

**Non-Goals:**
- Raising `MAX_LINE`, `MAX_COMMANDS`, `MAX_OPTIONS`, `MAX_CHOICES`, `MAX_LISTED`, or a description's 1 KiB cut.
- Showing an over-long permission request as an entry the person can see and answer: Brindle never read its title or options (the user's answer to Q4, 2026-12-15).
- Repairing a tool call whose over-long update was dropped (it keeps its last status until the agent sends another); the notice says a line was dropped.
- The prompt bound (case 7), which goes to `agents-prompt-paste-attachment`.
- A new protocol version: protocol 4 is unreleased (the 0.4.0 release PR #25 isn't merged), so the paging and the listed cursor amend it in place (decision 11).
- ACP v2 (`agents-acp-v2`): everything here is in the version-neutral envelope, reducer, and transcript, and routes requests through `Dialect::request_kind`, so v2 inherits it.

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

### 2. An over-long request is answered as an unreadable one of its kind (Q4 answered)

`Step::stdout` routes `Piece::TooLong { len, head }`:
- `Head::Request { id, method }` goes through `Dialect::request_kind(&method)`, as `Step::message` does, to a new `Step::oversized_request(kind, id, len)`:
  - `RequestKind::Permission`: answered `cancelled` (`Request::PermissionAnswer { option: None }`), as an unreadable permission is, with the warning "the agent asked for a permission in a message of N bytes, over the 8 MiB limit, which was answered cancelled".
  - `RequestKind::Elicitation`: declined (`Answer::Decline`), as a form too large to show is (`agents-form-elicitation` decision 4), with the warning "the agent asked a question in a message of N bytes, over the 8 MiB limit, which was declined".
  - `RequestKind::Terminal(_)`: refused with a new `Refusal::TooLarge` (`-32600`, "the request was over the 8 MiB limit"), with the warning "the agent's terminal request of N bytes was over the 8 MiB limit and was refused". With terminals off it stays `-32601`, as today.
  - `RequestKind::Unoffered`: `-32601`, as today, and the drop notice.
- `Head::Answer { id }` goes to decision 3.
- `Head::Notification { .. }` and `Head::Unknown` keep today's notice word for word.

Each answer marks `Moment::Answered`, as the existing answers do. The request is never held (`Rpc::hold`), so nothing is checkpointed for it but the answer's bytes. A subagent's request is answered the same way; its notice goes to the main log, since the child's session id was in the dropped `params`.

The zone shows the warning notice alone, at weight `normal`; no permission entry is recorded (the user's answer to Q4, 2026-12-15).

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

### 4. A truncated tail cancels a turn it failed (Q3 answered)

When `output_lost` forgets a prompt (the turn ends `Failed`), it also sends `session/cancel` for the session and answers every request waiting on a person `cancelled` (permissions) or `cancel` (forms), main log and subagents alike, as Stop does after its `session/cancel` (`Step::cancel`'s agent half). The agent may have asked something in the lost bytes that it now waits on; a cancel is the one message that ends a turn whatever it waits on (ACP: the agent answers its prompt `cancelled` and drops its pending requests). Brindle shows the turn failed already, and a Stop then does nothing (`Step::cancel` returns early for a `Failed` turn unless the agent's own AIR turn runs), so without this an agent waiting on a lost request stays stuck until it is restarted. The prompt's late answer is to a forgotten id and changes nothing, as today.

Alternative: leave the agent as it is and let the person continue it. Rejected by the user's answer of 2026-12-15: the person can't tell the agent is stuck.

### 5. The lists go out in pages (Q1 answered: page the events; `process R5`, `types R1`)

A list keeps its meaning, "the whole list, replacing the last", but travels as one or more page events, each within one `TEXT_CHUNK`, so the size of one event never leaves out an entry.

**The events** (`brindle-transcript`, `event.rs`; protocol 4 amended in place, decision 11):

```rust
/// Where a page stands in a list sent in several (absent: the whole list).
pub struct ListPage {
    /// This page's place, from 0.
    pub index: u16,
    /// How many pages the list has: at least 1, at most `MAX_LIST_PAGES`.
    pub count: u16,
}

Commands {
    commands: Vec<SlashCommand>,
    /// Left out for a list of one page.
    page: ListPage,
},
Options {
    /// The rest of the choices of the previous page's last option, which
    /// is a select with this id; left out when the page starts with whole
    /// options.
    more: Option<MoreChoices>,
    options: Vec<SessionOption>,
    page: ListPage,
},

pub struct MoreChoices {
    pub option: String,
    pub choices: Vec<OptionChoice>,
}
```

`page` is left out when it is `{ index: 0, count: 1 }`, and `more` when it is `None`, so a list of one page encodes byte for byte as today. A page carries a place and a count rather than a last flag, so a reader can tell a list whose middle went missing from a whole one, and bound its pending pages before it has them.

**The split** is one pure function per list in `brindle-transcript` (`list_pages.rs`, new), `command_pages(&[SlashCommand]) -> Vec<Event>` and `option_pages(&[SessionOption]) -> Vec<Event>`, which the reducer's emit and `Transcript::replay_from` both call, as `chunks` and `item_pieces` are shared, so a live list and a replayed one page the same way. It fills each page in order while the page's encoding stays within `TEXT_CHUNK`:
- A command is never split: one command at every bound encodes to at most about 15 KiB (a name and a hint of `MAX_OPTION_NAME`, a description of `MAX_OPTION_DESCRIPTION`, a skill path of `MAX_PATH`, and three option ids of `MAX_OPTION_ID`, escaped), well within a page.
- An option that doesn't fit the rest of a page starts the next one; one that doesn't fit an empty page is split between choices: the page holds the option with its first choices, and each following page starts with `more` holding the next run of its choices. A choice is never split. One choice with its option's fields fits an empty page once a choice's efforts are bounded (decision 7): the option's fields at their bounds are about 13 KiB and one choice about 39 KiB.
- A const assertion pins that the largest command, and the largest option's fields beside its largest choice, each fit one page with the page's own fields (`LIST_EVENT_ROOM`).

**The fold** (`fold.rs`). A `Transcript` holds at most one pending list of each kind beside the held one. Page 0 starts a pending list (dropping one still pending, so a list replaced mid-paging never mixes with the next); page `k` must follow page `k − 1` of the same count, and `more` must name the select its previous page ended with, else the event is a `FoldError` (a client's session is then `Broken`, as for any event that doesn't fold, and the zone is left as it was shown: `src/agent/shared.rs`, `apply`). The page `index == count − 1` makes the pending list the held one, in one step. A `count` of 0 or past `MAX_LIST_PAGES`, or an `index` not below `count`, is a `FoldError`. A one-page list replaces the held one at once, as today. So a list held by any transcript, the server's or a client's, is always a whole list.

**A list replaced mid-paging.** The reducer emits all of a list's pages in the one step that offers it (`offer_commands`, `replace_options`, and `clear_lists`, whose empty list is one page), so the server's log never holds a pending list after a step, and pages of two lists never interleave in what it sends. Pages can't be split by a checkpoint either: a record is written after a step. The fold's rule for page 0 only guards a reader against a broken sender.

**What a client shows before the last page**: the list it held before, whole, or none. `src/agent/shared.rs` sets `lists_changed` only when a fold made a pending list the held one (the fold says so), so the command palette, the `/` completion, and the option pickers redraw once, with the whole new list. The pages of a list at the budget (decision 6) are at most about 520 KiB, one frame or two sent together, so the old list shows for no longer than they take to arrive. A link that drops between pages drops the pending list with the copy: the reattach's replay rebuilds it whole.

**A replay** (`replay_from`, so attach, `page`, and the checkpoint's base) writes each held list's pages after the agent's state, as it writes the one event today; a fetch carries no lists, as today.

Alternatives: split the list's JSON text into string chunks the reader joins (untyped, and every quote escapes again); raise the list's event to `MAX_EVENT` (1 MiB) in one event (the budget, not the event, is what the checkpoint pays for, and one model option at its bounds still passes 1 MiB); a last flag in place of a count (a reader can't bound or check what it holds pending). Rejected.

### 6. The list budget: descriptions shrink before a command is left out (Q1, Q2, and the budget answered; open question 1)

Each list is kept within a budget, `LIST_LIMIT` (512 KiB, answered 2026-12-15; where the checkpoint finds its room is open question 1), the sum of its pages' encodings, and at most `MAX_LIST_PAGES` (16) pages. The budget, not the page, is what the checkpoint pays for (decision 9). `bounded_commands` becomes two passes, still pure:
1. Keep the typeable commands, at most `MAX_COMMANDS`, cleaned and with each description cut at `MAX_OPTION_DESCRIPTION`, as today.
2. If their pages pass the budget, find the largest description cap `c` (binary search over `0..=MAX_OPTION_DESCRIPTION`, measuring the pages with each description cut at `c` at a character boundary with `…`) that fits, so the longest descriptions are shortened first and short ones keep their whole text. If even `c = 0` doesn't fit, commands are left out from the end until the rest fit at the largest cap that then does.

The outcome is a closed record, `Kept { commands, shortened: usize, left_out: usize, untypeable: usize }`, where `left_out` counts typeable commands past `MAX_COMMANDS` and those left out for the budget.

With 256 commands in 512 KiB each command has about 2 KiB, which holds a name, a hint, and a whole 1 KiB description escaped; every captured agent's list, Claude's 145 commands of about 77,000 bytes included, is kept whole with whole descriptions, and 256 commands are shortened only when their descriptions are long and escape heavily. A command is left out for size only when the list with every description empty still passes the budget, that is when the names, hints, skill paths, and option ids alone average over 2 KiB a command; no captured agent comes near it, and the warning says it when one does. Keeping every list at every entry bound instead would need about 3.9 MiB for commands (256 × about 15 KiB) and far more for options (32 options of 256 choices of about 39 KiB), which no checkpoint holds; the budget question (answered) records this.

### 7. Options: the same, choices counted, efforts bounded (Q2 and the efforts answered)

`bounded_options` gets the same second pass over every option's and choice's description (one shared cap), then leaves out whole options from the end, never part of one: an option's choices are left out only past `MAX_CHOICES` or when unsettable. Choices past `MAX_CHOICES` or with a value Brindle can't send back are counted. **The current choice is always kept**: when it falls past the 256th settable choice, it takes the 256th place, so the picker never shows a current value it doesn't list.

**A choice's efforts are bounded** so a choice fits one page (decision 5): at most `MAX_EFFORTS` (16, answered 2026-12-15) values, each a value Brindle could send back (within `MAX_OPTION_ID`, with no control character) and kept whole, since the recommendation and the thought level's `default` are matched by value (`resolve_defaults`). An effort past them is left out, and the efforts kept only when the recommendation is among them, as today. Today one choice can carry 256 efforts of 64 KiB, which passes any page; no captured agent sends more than five, each a short word (`low`, `medium`, `high`, `xhigh`, `max`).

A model choice left out can't be picked from the picker or `/model`; paging keeps it unless the counts or the budget leave it out, and the warning says when they do.

### 8. What is still left out is said (Q2 answered)

`offer_commands` adds:
- when `left_out > 0`, a `warning` at weight `normal`: "the agent offered N commands; the last M aren't listed, and can still be typed";
- when `untypeable > 0` (or unreadable entries were counted), today's `detail` notice "the agent offered N commands; K are kept".

`offer_options` adds a `warning` at weight `normal` when a settable option or choice was left out for a count or the budget: "the agent offered N options; M aren't listed" and, per option, "Model: the last K of its choices aren't listed" (the option's name). Efforts left out add "Model: some choices' efforts aren't listed" to the same warning. Unreadable or unknown-kind options keep today's `detail` count.

Shortened descriptions add no notice: the entry is still listed and works. A list the same as the held one adds nothing, as today.

### 9. The checkpoint (`process R2`, `R12`; format 2 amended in place)

**The scan.** `Partial::TooLong` now carries `Scan`, so the checkpoint's `lines` object for `"partial": "too_long"` gains a `"scan"` object (depth, string state, current key, captured `id` and `method`, and whether the scan already gave up). It is bounded by the captures (`MAX_ID_LEN` + `MAX_METHOD` + 64), within `STATE_SLACK`; `LARGEST_CHECKPOINT`'s derivation names it beside `MAX_LINE`. Checkpoint format 2 is unreleased (`FORMAT = 2` in `acp/checkpoint/format.rs`), so it is amended in place with no reader for the earlier dev-build shape; a dev checkpoint without `"scan"` reads as `Unreadable::Field { name: "scan" }`, which `adopt` already turns into a session that says it couldn't be restored.

- **A core restart** in the middle of an over-long line: the new core restores the scan and feeds it the tail, so the request is still answered at its newline. A truncated tail cuts it (`cut_front` makes it `Resyncing`), and decision 4 covers the turn.
- **An upgrade**: the same as a restart; the stepping-down core checkpoints the scan.
- **A Brindle crash**: changes nothing here; all of it is in the core and the holder.

**The lists.** The base's `log` holds each held list as its pages (decision 5's replay), and a segment the pages it applied, all of one list in one segment. A pending list is never stored: a record follows a step, and a step ends with none. A dev checkpoint written before the paging holds one-page lists, which read as they are. The lists leave `STATE_SLACK` for a term of their own, `LISTS_STATE` = 2 × (`LIST_LIMIT` + `MAX_LIST_PAGES`) = 2 × (524,288 + 16) = 1,048,608 at the answered 512 KiB (each list once, with a separator a page).

**What `STATE_SLACK` holds, counted** (2026-12-15, on `02dbd19a`, from `write_state` and `replay_each`). `STATE_SLACK` is a round 3 MiB that no test checks against its parts: the derivation test's largest session fills the log, the outputs, the plans, the anchors, the terminals, and the children, and leaves the slack's fields small (a scratch run on `2722e0c1` encoded it to 43,580,205 bytes). Every field of the base record that no other term of `LARGEST_CHECKPOINT` counts, at its bound, each string escaped to twice its bytes (`T` = 65,536, `F` = 128):

| Part | Bound | Bytes |
| --- | --- | --- |
| The log's state events: `Queue` | `QUEUE_EVENT` | 725,632 |
| `Conversation` | `CONVERSATION_EVENT` | 250,336 |
| `Turn` | 2T + F | 131,200 |
| `Agent` | 2T + `MAX_LOGIN_METHODS_LEN` + F (a `LoginRequired` carries the methods again; the `methods` field is the term `LARGEST_CHECKPOINT` already has) | 393,344 |
| `Suggested` | `SUGGESTED_EVENT` | 8,320 |
| `Cleared`, `Trimmed`, `Window`, `AgentTurn` | F each | 512 |
| `phase` | the largest is `logging_in` after a clear's restart: a greeting's name and version (each `bound`, T, escaped), the login message (T), the clear's old session (`MAX_SESSION_ID`), its 32 kept values, its notice (about T), and the method (`MAX_LOGIN_ID`) | 697,088 |
| `kept`, `restoring` | `MAX_OPTIONS` values each, a value 5,248 (id and value of `MAX_OPTION_ID`, name and shown of `MAX_OPTION_NAME`, escaped, its fields) | 335,872 |
| `starting` | `MAX_STARTING_OPTIONS` × (two `MAX_STARTING_TEXT` texts escaped + 64) | 133,120 |
| `option_keys` | `MAX_OPTIONS` × (an id and `{"config": id}` of `MAX_OPTION_ID`, escaped, + 32) | 132,096 |
| `modes` | `MAX_OPTIONS` × (an id and a value of `MAX_OPTION_ID`, escaped, + 8); **not bounded today** (below) | 131,328 |
| `cwd` | 96 KiB escaped, measured | 196,610 |
| `rpc` | `MAX_WAITING` waiting ids of `MAX_ID_LEN`, escaped, with their entries (34,048 with `next_id`); Brindle's own checkpointed requests, one of each of eight purposes (512) | 34,112 |
| `store`, `files_home` | three `MAX_PATH` paths each, escaped, with their fields | 49,376 |
| `brought`, `usage`, `version`, `task_ends`, `prompts` | a session id; two `usage::MAX_TEXT` names; a short version; `MAX_TASKS` places | 3,432 |
| Keys, flags, numbers, the `lines` object, separators, the record's header | | 2,224 |
| **Sum** | | **3,224,602** |
| The scan (decision 9, `MAX_ID_LEN` + `MAX_METHOD` escaped, + 64) | | 2,624 |
| **Sum with this change** | | **3,227,226** |

Two findings. **Today's 3 MiB doesn't hold its parts at their bounds**: with today's lists (2 × (T + F) = 131,328) they sum to 3,355,930, 210,202 over `STATE_SLACK` and 109,979 past the 100,223 of headroom. I2 holds today only if some parts can't be full at once; the likeliest is that a clear's restart (the 697,088 phase) comes after the first ready, so `starting` is empty, and after the agent stopped, so `restoring` is too, which brings the sum with today's lists to 3,054,874, within 3 MiB by 90,854. Nothing checks that, and the derivation test can't see it. **`modes` has no bound**: `replace_options` extends it with each list's mode options (`options.rs`, `self.s.modes.extend(mode_values(..))`) and nothing removes an id, so an agent that renames its mode option at each list grows it without end; the table counts it at `MAX_OPTIONS`, which task 3.6 makes true.

**512 KiB lists with `STATE_SLACK` at 2 MiB don't fit** (open question 1). 2 MiB is 1,130,074 short of the 3,227,226 the slack holds with this change. Counting the slack as its parts rather than a round figure:

| | Today, as written | Today, counted | 512 KiB, `STATE_SLACK` 2 MiB as asked | 512 KiB, counted |
| --- | --- | --- | --- | --- |
| The rest of `LARGEST_CHECKPOINT` | 63,862,913 | 63,862,913 | 63,862,913 | 63,862,913 |
| `STATE_SLACK` | 3,145,728 (lists inside) | 3,355,930 (lists inside) | 2,097,152 | 3,227,226 |
| `LISTS_STATE` | — | — | 1,048,608 | 1,048,608 |
| `LARGEST_CHECKPOINT` | 67,008,641 | 67,218,843 | 67,008,673 | 68,138,747 |
| Under 64 MiB (67,108,864) | 100,223 | 109,979 over | 100,191, but the slack holds 1,130,074 less than its parts | **1,029,883 over** |

The old recommendation (256 KiB, 2.5 MiB) didn't fit either: counted, it is 67,614,459, 505,595 over. The recommendation of open question 1, which the tasks follow until the user answers: keep 512 KiB, take the room from the log, `LOG_LIMIT` 16 MiB → 15 MiB (`LOG_TRIM_TO` stays 12 MiB, so a trim leaves as much as today, and only comes sooner), and make `STATE_SLACK` the named sum of its parts (`STATE_PARTS`, 3,227,226) with a `const` assertion, `modes` bounded to `MAX_OPTIONS`:

| | 512 KiB, `LOG_LIMIT` 15 MiB, the slack counted |
| --- | --- |
| The rest of `LARGEST_CHECKPOINT` | 63,862,913 − 2 × 1,048,576 = 61,765,761 |
| `STATE_PARTS` | 3,227,226 |
| `LISTS_STATE` | 1,048,608 |
| `LARGEST_CHECKPOINT` | 66,041,595 |
| Under 64 MiB | 1,067,269 |

The test `the_children_fit_the_checkpoint_headroom_the_design_states` pins the answer's two figures (66,041,595 and 1,067,269 by the recommendation), and the derivation test adds both lists at their budget (each page full, quotes escaping to twice their bytes) and the slack's parts at their bounds (a clear's restart in `logging_in`, full `kept`, `restoring`, `starting`, `option_keys`, and `modes`) to its largest session, so the parts are measured, not only summed.

Nothing else is stored: commands and options keep their shapes (shortened text is ordinary text), the warnings are ordinary notices, and `Answer`, `Unread`, and `Head` live only within a step.

### 10. Asking for more lists the rest of a long page (Q5 answered: fold in)

The client's cursor becomes Brindle's own, `ListCursor`, wrapping the agent's: `{ agent: Option<String>, skip: u32 }`, the agent's cursor that produced the page (none for the first) and how many of the agent's rows were already served from it. `list::page` reads the agent's rows from `skip` on, keeps at most `MAX_LISTED` as today, and sets `next`:
- rows of the agent's page remain past the last one read: `{ agent: <the cursor this page was asked with>, skip: <rows read> }`;
- none remain and the agent gave a `nextCursor`: `{ agent: <it>, skip: 0 }`;
- neither: no `next`.

`AGENT_LIST`'s cursor is parsed at the boundary into a `ListCursor` (`types R6`): the agent receives `session/list` with `agent` (none for the first page), and the page skips `skip` rows. The core keeps no list, as the spec says: a long page is asked for again with the same agent cursor, and its first `skip` rows are passed over. A row counts whether or not it was kept (another directory, an unreadable id), so `skip` counts the agent's rows, never Brindle's; the unreadable count covers only the rows from `skip` on, so a re-read page doesn't count them twice.

`ListCursor` encodes as a string the client passes back unread, `b1:<skip>:<agent cursor>` (the agent's cursor is non-empty whenever it is kept, so an empty rest is none). A cursor that doesn't parse is refused with a new `Refused::BadCursor`, "the cursor isn't one this session gave"; the bound on a client's cursor grows from `MAX_CURSOR` to `MAX_LIST_CURSOR` (`MAX_CURSOR` + 32), and the agent's cursor kept inside stays within `MAX_CURSOR`.

**What the palette shows**: nothing new. It already shows `More…` while `next` is set and adds the next page below; with a long page, choosing `More…` now adds the rows the agent's page held past the first 256, then its next page. If the agent's list changed between the two asks (a conversation started or removed), a row can come twice or one can be passed over; `src/agent/conversations.rs`'s `page` skips a row whose id it already holds, so nothing shows twice. A removed row is gone from the agent anyway.

Alternative: hold the rest of the agent's page in the core for the next ask. The core would keep up to an 8 MiB page per session, lose it on a restart or upgrade, and need a rule for a list the client never finishes; the spec says the server keeps no list. Rejected for asking again: an agent that answers thousands of rows unpaged is asked once per 256, which costs it a re-read and Brindle nothing it keeps.

### 11. Protocol 4, amended in place (`process R4`–`R6`)

Protocol 4 is unreleased (the 0.4.0 release PR #25 isn't merged), so these amend it in place, with no new version and no reader for an earlier dev build's shape:
- **`Commands` and `Options`** gain `page` (and `Options` gains `more`), each left out when unset, so every existing encoding stays byte for byte (`process R5`). A client folds pages as decision 5 says.
- **`AGENT_CONVERSATIONS`' `next`** is Brindle's `ListCursor`, and `AGENT_LIST`'s `cursor` one it gave; the frames keep their shapes, and the doc comments in `remote-protocol/src/client.rs` say so. A dev client holding an agent's raw cursor across a core upgrade gets `Refused::BadCursor` once, and lists again from the start.
- **The JSON-RPC answers to the agent** are ones Brindle already writes (`cancelled`, `decline`, an error) plus one new use of `-32600`. The `Refusal::TooLarge` line is pinned by an encoding test beside the other refusals'.

Transcript tests (`remote-protocol/tests/transcripts.rs`, `process R6`): a new fixture `client-agent-commands-paged.hex` pins a `TRANSCRIPT` frame carrying a commands list in two pages and an options list whose model option continues on a second page with `more`; and `client-agent-list-long-page.hex` pins an `AGENT_LIST` with a `ListCursor`, its `AGENT_CONVERSATIONS` with the next one, and a `BadCursor` `ERROR`. The existing fixtures don't change. `every_message_variant_and_form_appears_in_a_transcript` names `ListPage` and `MoreChoices` among the forms it checks. The transcript fuzz test (`brindle-transcript`, `fuzz.rs`) generates paged lists, pages out of order, and `more` naming no select, and the client fuzz the new cursor.

### 12. Where the code goes (`fcis R1`–`R3`, `ports R14`)

| Part | Crate, module | Layer |
| --- | --- | --- |
| `Scan`, `Head` | `brindle-remote-agent`, `acp/scan.rs` (new, in `PURE_MODULES`) | pure |
| `Partial::TooLong { len, scan }`, `Piece::TooLong { len, head }` | `acp/lines.rs` | pure |
| `Malformed::BadAnswer { id }` | `acp/envelope.rs` | pure |
| `Refusal::TooLarge` | `acp/forms.rs` | pure |
| `Answer`, `Unread`, `oversized_request`, the handlers' `Unread` arms, the tail's cancel | `acp/reduce/{mod,turn,lifecycle,list,options,rename,rewind,fork,tasks,goal,…}.rs` | pure reducer |
| `bounded_commands`, `bounded_options`, `bounded_efforts`, their `Kept` records, the warnings | `acp/reduce/options.rs` | pure |
| `ListCursor`, `Refused::BadCursor`, `list::page`'s skip | `acp/reduce/list.rs`, `acp/reduce/mod.rs` | pure |
| `ListPage`, `MoreChoices`, the `page` and `more` fields | `brindle-transcript`, `event.rs` | pure codec |
| `command_pages`, `option_pages` | `brindle-transcript`, `list_pages.rs` (new) | pure |
| the pending lists and their fold, the replay's pages | `brindle-transcript`, `fold.rs`, `page.rs` | pure |
| the `"scan"` field | `acp/checkpoint/state.rs` | pure codec |
| `LIST_LIMIT`, `MAX_LIST_PAGES`, `MAX_EFFORTS`, `LISTS_STATE`, `STATE_SLACK` (`STATE_PARTS` by open question 1's recommendation), `LOG_LIMIT`, `LARGEST_CHECKPOINT`, the derivation text; the `modes` bound in `acp/reduce/options.rs` | `acp/limits.rs` (`LIST_LIMIT` and `MAX_LIST_PAGES` in `brindle-transcript`, beside `MAX_COMMANDS`) | pure |
| `lists_changed` on a whole list | `src/agent/shared.rs` | client model |
| skipping a row already held | `src/agent/conversations.rs` | client model |
| the doc comments of `Commands`, `Options`, `AGENT_LIST`, `AGENT_CONVERSATIONS` | `brindle-transcript`, `brindle-remote-protocol` (`client.rs`) | codec |

The core's shell (`server/core/agents.rs`, `policy.rs`) only matches `Partial::TooLong { .. }` to measure the partial line; those arms keep their meaning, and it parses no cursor (the reducer does). Nothing reaches a view, a thread or a seam. No crate reference changes: `brindle-transcript` stays below both binaries.

### 13. Design system

Nothing new is drawn. The warnings are notices, drawn by the existing notice row at the verbosity rules of `agent-zones` ("Which notices a conversation draws"); a shortened description ends in `…` in the existing command palette and completion rows, as a description cut at 1 KiB does today; the conversations palette's `More…` row is the one it has. No component, variant or gap.

## Risks / Trade-offs

- **An agent that writes a request in parts** (not one JSON-RPC message a line) isn't ACP; nothing changes for it.
- **A scan's false `Request`** needs a top-level `method` string and a readable `id` in a line over 8 MiB that isn't a request; JSON doesn't allow that shape otherwise, and the worst outcome is an error answer to an id the agent didn't send, which JSON-RPC peers ignore.
- **Answering a permission `cancelled`** for a write the agent wanted makes it skip that write, as a person's Stop would; the warning says why. Answering it at all is what un-stalls the turn.
- **Shortened descriptions** read worse than whole ones; the alternative is a command the person can't find. With the 512 KiB budget they are shortened only for lists far longer than any captured.
- **The tail's cancel** stops work the agent may still have been doing after the lost bytes; Brindle already showed that turn as failed.
- **`STATE_SLACK` counted** (decision 9) shows today's round 3 MiB short of its parts at their bounds, within it only if a clear's restart never meets full `starting` and `restoring`; task 3.6 replaces it with the named sum and a derivation test that fills each part, so a later change can't overrun it unseen. **A smaller `LOG_LIMIT`** (open question 1's recommendation) trims the log sooner; the trim still leaves 12 MiB.
- **A long page asked for again** shows a row twice (skipped by the palette) or passes one over when the agent's list changed in between; a cursor-paged agent never sends a page over 256 rows from Brindle's directory, so only an unpaged agent with many conversations meets it.
- **A client's pending list** lives for the frames of one list; a broken sender's pages out of order break the client's session, as any event that doesn't fold does, rather than show part of a list.

## Migration Plan

None: format 2 and protocol 4 are unreleased, and nothing else is stored. A dev core's checkpoint written mid-over-long-line before this change reads as not restored (decision 9); a dev checkpoint's one-page lists read as they are; a dev client's raw agent cursor is refused once (decision 11).

## Open Questions

### Answered (2026-12-15)

1. **The commands and options budget.** Answered (2026-12-15): page the events, not the recommendation (keep 64 KiB and shorten). Long command and option lists go out in several events, so size alone never drops an entry and a long model list is never dropped whole; protocol 4 is unreleased, so this amends it in place with transcript tests, with no new version (decisions 5, 6, 9, 11). The budget the paging needs raised question 7, and a choice's efforts question 8.
2. **What the person sees when commands or choices are left out.** Answered (2026-12-15): as recommended, a `normal` warning for whatever the count caps still leave out (choices past 256, commands past 256, options past 32), naming the counts; untypeable and unreadable entries stay `detail`; shortening says nothing (decision 8).
3. **Cancel the turn a truncated tail failed.** Answered (2026-12-15): as recommended, send `session/cancel` and answer the waiting requests cancelled (decision 4).
4. **An over-long permission request in the zone.** Answered (2026-12-15): as recommended, a warning notice naming its size, no entry (decision 2).
5. **The list page past 256 conversations** (case 6). Answered (2026-12-15): fold it in, not the recommendation (a follow-up); protocol 4 is unreleased, so it is amended in place (decision 10).
6. **The prompt bound** (case 7). Answered (2026-12-15): a proposal-only follow-up, `agents-prompt-paste-attachment`, not the recommendation (out of scope); this change leaves the bound as it is.
7. **How large a list may be.** Answered (2026-12-15): 512 KiB a list, not the recommendation (256 KiB), with `STATE_SLACK` 3 MiB → 2 MiB once the slack was counted exactly (decisions 6, 9). The count (decision 9) shows 2 MiB can't hold the slack's parts, so where the room comes from is new open question 1; the 512 KiB budget stands in the specs and tasks.
8. **A choice's efforts.** Answered (2026-12-15): as recommended, at most 16 efforts a choice, each kept whole within `MAX_OPTION_ID`, so a choice always fits one page and is never split; the warning says when any are left out (decisions 7, 8).

### Open

1. **Where a checkpoint finds the room for 512 KiB lists.** The answer to question 7 took `STATE_SLACK` to 2 MiB on the condition that the slack be counted first. Counted (decision 9), it holds 3,227,226 bytes at its parts' bounds with this change, 1,130,074 more than 2 MiB, and today's 3 MiB is itself 210,202 short of its parts with today's lists. With the lists' 1,048,608 and the slack counted, `LARGEST_CHECKPOINT` is 68,138,747, **1,029,883 over** `MAX_CHECKPOINT_LEN`, so the build's `const` assertion fails unless something gives. Recommended: keep 512 KiB and lower `LOG_LIMIT` from 16 MiB to 15 MiB, which frees 2,097,152 (the log is stored at twice its measure); `LOG_TRIM_TO` stays 12 MiB, so a trim leaves as much log as today and only comes sooner. `STATE_SLACK` becomes `STATE_PARTS`, the named sum of decision 9's table (3,227,226), with `modes` bounded to `MAX_OPTIONS`; `LARGEST_CHECKPOINT` is then 66,041,595, 1,067,269 under 64 MiB. Alternatives: `ANCHORS_LIMIT` 1 MiB → 512 KiB or `PLANS_LIMIT` 4 MiB → 3 MiB (each frees 1,048,576, leaving 18,693 of headroom: too little for the next field); 256 KiB lists (still 505,595 over, so a log or plans cut is needed anyway); proving that a clear's restart never meets full `starting` and `restoring` and counting the slack's largest reachable state instead of its sum (saves 301,056, not enough alone); tighter bounds on the greeting's name and version (each a `bound` T today; at `usage::MAX_TEXT`, 256 bytes, the phase saves about 260 KB); raising `MAX_CHECKPOINT_LEN` (the holder's store, `brindle-remote-protocol`; out of this change's scope).
