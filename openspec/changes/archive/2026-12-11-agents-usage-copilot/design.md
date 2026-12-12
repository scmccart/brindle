# Design

## Context

See proposal.md for why. This change builds on `agents-usage-codex` (design and tasks in its change folder), which lands first and gives:
- **`brindle-remote-agent`'s `src/agent_files/`** (pure, Band 2 helper module): `enum Source { Codex }`, `Source::of(&forms::AgentInfo)`, `Source::key`, and Codex's decoder.
- **The reducer's read triggers** (`src/acp/reduce/files.rs`): `Output::read: Option<ReadRequest { source, session_id }>` when the session becomes ready and at each turn's end (its planned `SETTLE` re-read was dropped by its capture C2); one read in flight and one pending per session; `Input::Files { source, value }` replacing `details.files[source.key()]` whole when it differs, bounded by `MAX_FILES_ENTRY` (4 KiB), and sending the conversation through `Step::renamed`.
- **The core's read** (`src/server/core/agent_files.rs`): a worker on the finder's places (`files::MAX_SEARCHES`), under `catch_unwind`, returning `Read { path, outcome }`; only a found value steps the reducer, every other outcome is one log line naming the session.
- **The agent's home** (`platform::agent_home(env)`, both `server/platform/{unix,windows}/piped.rs`), and the checkpoint base's `files_home` (Codex's sessions folder, resolved at `SPAWN_AGENT` and each restart).
- **`SessionDetails.files`** (`transcript/src/event.rs`): a map by source, kept in the log and the checkpoint, sent in the conversation event over client protocol 4, ignored by older clients.
- **The dump's `files=`** on `--- session-info`.

What exists in Brindle today:
- **The cost** (`agents-session-info`): `SessionDetails.cost: Option<Cost { amount, currency }>` from ACP's `usage_update`, labelled by `cost_label` and shown by `context_of(usage, cost, limits, nearest)` in `src/agent/model/usage.rs` as the Context card's `Cost` row (G10 of `agents-ui-ai-elements`, approved), and on the button with no usage. The dump's `usage_line` (`src/agent/model/dump.rs`) prints `cost=` and `currency=`. Only Claude sends a cost.
- **Copilot over ACP** (fixtures `remote-agent/tests/fixtures/acp/copilot-1.0.115-*` to `copilot-1.0.122-*`): `agentInfo` `{"name":"Copilot","title":"Copilot","version":…}`, UUIDv4 session ids, `usage_update` with `used` and `size`, `loadSession` (a continue is `session/load`, which replays), and no cost. `copilot-1.0.117-usage-cost.log` shows three turns with no cost anywhere.
- **Copilot on disk:** the proposal's survey (1.0.116), keys and counts only. No `events.jsonl` fixture exists: capture P1 provides one.

## Goals / Non-Goals

**Goals:**
- Copilot as a second source of `agents-usage-codex`'s reader, with no second mechanism: a `Source` variant, a decoder, a home, and a forward read in the existing worker.
- The session's AI credits in the existing `Cost` row, with no new UI part.
- Sums that never count a record twice and never show part of a file.

**Non-Goals:**
- Limits or a premium-request allowance (decision 9).
- Per-model, per-turn or token detail, `request_multiplier`, and the `sessions` table (`agents-usage-ledger`).
- Reading `session-store.db`.
- Showing `cost` or `aiCreditsStatus` in the zone (Open Questions 1).
- Sessions Brindle didn't start.

## Decisions

### 1. Where each part goes

| Part | Kind | Crate and module |
| --- | --- | --- |
| `Source::Copilot`; Copilot's folder (`copilot_session_file`); the session id as a file name; the line scanner and sums (`Scanner`, `Sums`); where a read starts and the cursor it goes on from (`Cursor::start`, `Cursor::resume`); how a read ended (`Cursor::ending`, `Ending`) | pure | `brindle-remote-agent`, `src/agent_files/mod.rs` and a new `src/agent_files/copilot.rs` |
| Asking for reads (unchanged), and asking again at once while a read is behind | pure (the reducer) | `src/acp/reduce/files.rs` |
| Copilot's home kept across a core restart | pure (the checkpoint) | `src/acp/checkpoint/state.rs`: the `copilot` key of `agents-usage-codex`'s `files_home` map (no code change there) |
| Reading forward from the cursor on a worker; the cursor kept per session | shell | `src/server/core/agent_files.rs` |
| The credits label, `Spend`, and which spend shows | pure | `brindle`, `src/agent/model/usage.rs` |
| `credits=` in the dump | pure | `src/agent/model/dump.rs` |

No new module, band or crate dependency: `agent_files/` is already in Band 2 (`ports R15`) and in `PURE_MODULES` (`fcis R1`). The decoder needs only `serde_json`, already on the helper's list (`ports R3`).

### 2. Which agent: `Copilot` by its exact name (`types R1`)

`Source` gains `Copilot`, `key` `"copilot"`. `Source::of` returns it when `agentInfo.name` is exactly `Copilot` (every fixture from 1.0.115 to 1.0.122). Every `match` on `Source` must then handle it (`railway R3`).

Alternatives considered: the title or a case-insensitive match, which would also catch a third-party agent calling itself `copilot`; the spawn command's name, which `npx` and wrapper scripts hide (as `agents-usage-codex` decision 2).

### 3. Finding the file: one path from the session id

`copilot_session_file(home: &Path, session_id: &str) -> Option<PathBuf>`, pure: `<home>/session-state/<id>/events.jsonl`, or `None` when the id isn't a single file name: empty, `.` or `..`, or holding `/`, `\`, `:` or a NUL (`types R6`, parse at the boundary). The id comes from the agent, so this is the guard that keeps the read inside Copilot's folder. No directory walk is needed.

`<home>` is `copilot_home(env, agent_home) -> Option<PathBuf>`, pure: the folder named by `COPILOT_HOME` (capture P2) when it is set, not empty and absolute, else `.copilot` in the agent's home (`platform::agent_home`, `ports R7`). A relative `COPILOT_HOME` names no folder the server can know for certain, so it reads nothing, as a relative `CODEX_HOME` does; `XDG_CONFIG_HOME` and `XDG_STATE_HOME` don't move Copilot's home (`copilot help environment`, 1.0.124), so they aren't read. It is `Source::home(Copilot)`, so `agents-usage-codex`'s `files_homes` resolves it at `SPAWN_AGENT` and at each restart beside Codex's, for every agent (which agent it is is known only after `initialize`), keeps it on `AgentSession` and writes it in the checkpoint's `files_home` map under `copilot` (each path at most `MAX_PATH`; a source with no folder left out). **Amended at implementation:** this design first planned a `copilot_home` field of its own, written when `files_home` was thought shipped; `agents-usage-codex` landed it as a map by source for this change to join, unshipped, so Copilot adds a key, not a field, and no checkpoint code changes. A state with no `files_home` (written before `agents-usage-codex`) adopts with `.copilot` in the core's own home, as Codex's does.

Alternatives considered:
- **A `copilot_home` field of its own** (this design's first plan): a second field and restore path for what the map already holds.
- **Keeping the agent's whole environment in the checkpoint** to resolve homes later: it is kept only for sessions that offered terminals, for a reason of its own, and holds far more than a few paths.
- **`session-store.db`**: a SQLite reader is outside the helper's closed dependency list (`ports R3`).

### 4. Reading forward from a cursor, not a tail

Codex's limits are the newest record's, so its read takes the file's end. Copilot's spend is a sum over every record, so its read takes the whole file once and then only what was appended.

The core keeps, per session, in memory, `Cursor { path, offset, scanner: Scanner }`. `Cursor::start(&self, path: &Path, len: u64) -> Start`, pure, says where a read of the file at `path`, now `len` bytes long, begins:
- `Start::From(offset)` when the path is the same and `len >= offset`;
- `Start::Over` (offset 0, an empty `Scanner`) with another path, or a file shorter than the offset (replaced or truncated).

`Cursor::resume(kept: Option<Cursor>, path, len) -> Cursor`, pure, is the cursor the read goes on from: the kept one when `start` says `From`, else a new one at offset 0 (no cursor kept, or `Over`).

The worker refuses a session file that isn't a regular file before opening it (a FIFO would block the open with no writer, past `READ_TIME`; amended at review, and Codex's tail read gets the same check), opens the file, takes its length `len` once, reads from where the cursor stopped in 1 MiB chunks into `Scanner::feed`, and stops at `len`, after `MAX_READ` (64 MiB), or once `agents-usage-codex`'s `READ_TIME` (1 s) has passed after at least one chunk, so a slow home holds a worker place no longer than Codex's walk does (`process R8`; amended at implementation). A `read` that returns nothing before `len` is the end of what can be read (a file that shrank, or one that reports more than it holds, such as a link to a sysfs or FUSE file), not a bound. `Cursor::ending(&self, from, len, gave_out) -> Ending`, pure, decides how the read ended: `Behind` only when it stopped short of `len` at a bound and moved forward from `from`, else `Found` or `NoRecords` by the sums. So a read that goes on as the session's next always makes progress, and a file that reports more than it holds can't re-queue reads forever (amended at review). It returns the new cursor and an outcome: Codex's `Outcome` serves, its `Found(entry)` carrying `Sums::entry` for a read that reached the end, and gains `Behind` (a read that a bound stopped short), `NoRecords` (a file read whose sums hold no usage record yet: an ordinary answer logged once, stepping nothing, as Codex's `NoLimits`), `BadId` (decision 3's refused id) and `NotAFile` (a session file that isn't a regular file, logged and not opened; Codex's read returns it too), beside its `NoFile`, `NoHome`, `Failed(io::ErrorKind)` and `Panicked` (`railway R3`). When `Behind`, the core keeps the cursor and starts the next read at once as the session's pending read (decision 6), without stepping the reducer, so a sum of part of the file never reaches the conversation. A core restart loses the cursor, so the new core reads from the start and the sums come out the same; replacing the entry whole (decision 6) means nothing is counted twice.

Alternatives considered:
- **A tail read like Codex's**, keeping a running total in the conversation and adding each new tail: a record would be counted twice whenever two reads overlap, and every read after a core restart would need the old offset in the checkpoint.
- **Reading the whole file every time**: simple, but a long session's log, holding tool output, grows to many megabytes, read again at every turn.
- **The offset in the checkpoint**: saves one full read per core restart, at the price of a field that must stay consistent with the sums in the log.

### 5. The scanner and the record (`railway R5`, `types R6`)

`Scanner` is pure and holds the partial line between chunks (at most `MAX_LINE`, 64 KiB) and `Sums`. `feed(&mut self, bytes: &[u8])` splits on line feeds:
- A complete line holding the bytes `"session.usage_record"` is decoded as JSON; any other line is passed over undecoded.
- A line that grows past `MAX_LINE` is dropped and the scanner skips to its line feed (`skipping: bool`), so tool output is never buffered or decoded.
- A partial last line stays buffered and is finished by the next read's bytes, so a record being written is counted once, when complete.

A record is `{"type": "session.usage_record", "timestamp": T, "data": {"usage": U}}` (the survey's shape; capture P1 pins it and the task adjusts to it). From `U`:
- `copilotUsage.totalNanoAiu`, a non-negative integer, adds to `credits_nano` (saturating `u64`);
- `cost`, a finite number, adds to `cost` (`f64`);
- `aiCreditsStatus`, a string of at most 64 bytes, replaces `status`;
- `T`, a string of at most 64 bytes, replaces `timestamp`.

Each record adds one to `records`. A field missing or of another type adds nothing and counts the record once in `odd` (a record of the right type with any unreadable field). A line that isn't JSON, or whose `type` isn't `session.usage_record`, adds nothing. The scanner never panics, and has a fuzz test over random and cut bytes.

`Sums::entry(&self) -> serde_json::Map` is the kept value: `{"credits_nano": N, "cost": C, "records": R, "status": S, "timestamp": T, "odd": K}`, `status`, `timestamp` and `odd` left out when unset or 0, `cost` as a JSON number (`serde_json::Number::from_f64`, left out when not finite). Its size is bounded by construction, well under `MAX_FILES_ENTRY`.

### 6. Kept in the conversation's details

`files["copilot"]` holds `Sums::entry`, replaced whole when it differs (`agents-usage-codex` decision 6). Nothing changes on the wire, in the transcript or in the client protocol: the map, its version rules and its fixture are Codex's (`process R4`–`R6`). A transcript fixture with a `copilot` entry is added beside Codex's (`transcript/tests/fixtures/v4/conversation-files-copilot.json`) so the shape the client reads is pinned.

The reducer's part is unchanged, but for the read that is behind: the core handles it (decision 4) by keeping the read as its pending one, which `agents-usage-codex` decision 4 already allows. Copilot reads use the same triggers: ready (a `session/load` continue shows the sums before any prompt) and each turn's end. No `SETTLE` read: capture P3 found each turn's record on disk 823–959 ms before the prompt's answer, and `agents-usage-codex` dropped `SETTLE` for the same finding about Codex (its capture C2).

Through restarts and upgrades (`process R1`–`R3`, `R12`):
- **Core restart or upgrade:** the sums are in the log and adopted with the checkpoint; Copilot's home is in the state's `files_home` map; the cursor is memory only, so the next read starts over and replaces the entry with the same or larger sums.
- **Brindle crash:** nothing changes on the server; a client attaching again gets the conversation with its `files`.
- **Agent exit and continue:** the sums stay with the conversation. A continue loads the same ACP session, whose folder Copilot appends to (capture P1 found that a `session/load` in a new agent appends, and replays no usage record into the file, so the cursor needs no first-line hash).
- **A read in flight** when the core stops is lost with its worker and its cursor.
- **The holder** is untouched (`process R1`).

### 7. What isn't read

- **`request_multiplier`** is only in `session-store.db` (decision 3's SQLite reason). The premium-request weight it gives isn't shown.
- **Tokens, models, latencies, `finishReason` and `reasoningEffort`** are per-record detail for `agents-usage-ledger`.
- **`aiCreditsStatus`** is kept (newest) and dumped; P1 saw only `complete`, so what other values mean is still unknown. Not shown.
- **`cost`** is summed, kept and dumped, not shown: P1 found it equal to `request_multiplier` (1.0 a request on `auto`), so it is premium requests, not money (Open Questions 1).

### 8. The client: one spend, the agent's own first

`src/agent/model/usage.rs` gains a closed enum (`types R1`):

```rust
pub enum Spend { Cost(Cost), Credits { nano: u64 } }
```

`conversation_spend(details: &SessionDetails) -> Option<Spend>`, pure: `details.cost` when the agent sent one; else `files["copilot"]` when it is an object with `records` a whole number of at least 1 and `credits_nano` a whole number; else `None`. `spend_label(&Spend) -> String`: `cost_label` for a cost; for credits, `nano / 10^9` to two decimals and ` AI credits`, a positive amount under 0.005 as `<0.01 AI credits`, computed in integers (rounded half up on the hundredths) so no float drift shows. `context_of` takes `Option<&Spend>` in place of `Option<&Cost>`; its trigger and the `Cost` row read `spend_label`. The cost never changes the level, and neither do credits.

A Copilot entry with 0 records shows nothing: a file read with no usage record yet says nothing about spend. Credits of 0 from records (an included model) show `0.00 AI credits`.

Alternatives considered: showing `cost` as US dollars (its unit is unknown: the survey couldn't tell dollars from premium requests; Open Questions 1); a second row for credits beside the cost (a new part, for an agent that never sends both).

### 9. No limits, and the HTTP capture dropped

Nothing over ACP or on disk holds a quota or a remaining allowance (proposal). The only source the draft's HTTP capture could find is GitHub's entitlement endpoint, called with the token Copilot stores for its login: the same undocumented-endpoint-with-stored-credentials approach `agents-usage-codex` rejects for Codex, and unreachable for an agent on another host without carrying the token. So the capture is dropped and limits are out of this change. If Copilot later writes its quota to the event log, a decoder for it joins `Sums` with its own change.

### 10. The dump

- `--- usage` gains ` credits=NANO` after the cost's place when the shown spend is Copilot's credits, and the line is printed for credits alone (`command-line` delta, "Copilot's credits in the dump"). Its `label` is the button's text, as now.
- `--- session-info`'s `files=` (Codex's) prints the `copilot` entry as kept, `cost`, `status` and `odd` included.

### 11. Design system

The change shows a new value in a part that exists; it adds no part.

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| The card's `Cost` row reading `1.25 AI credits` | AI Elements' Context, https://ui.shadcn.com/docs/ai-elements (Context), as built in `brindle-ui`'s `ContextUsage` | The `Cost` row is a Brindle addition approved as G10 of `agents-ui-ai-elements`; only its value's unit changes | approved gap |
| The button reading `1.25 AI credits` with no usage | the same | as the cost with no usage today | approved gap |

No new gap to approve (`design R2`, `R3`, `R8`).

### 12. Tests in the layers `testing` names

- **Unit, `agent_files/copilot.rs`:** `Source::of` for `Copilot`, `copilot`, `GitHub Copilot`; `copilot_home` with the variable (after P2) set, empty and unset, and no home; `copilot_session_file` for a UUID, and refusing `""`, `.`, `..`, `a/b`, `a\b`, `c:x` and a NUL; `Cursor::start` and `Cursor::resume` for no cursor, the same path, another path and a shorter file; `Cursor::ending` for a read to the end, one stopped at a bound, one that gave out before its length, and one with no progress; `Scanner` over P1's fixture, over the same bytes fed in every split, a cut last line finished later, a long line mentioning `session.usage_record`, odd types, non-JSON, saturation; a fuzz test of random and truncated bytes asserting no panic and the same sums for any split.
- **Unit, checkpoint:** `files_home`'s `copilot` key round trip (the map's own tests, from `agents-usage-codex`, cover a state without it and an over-long path).
- **Unit, core:** `files_homes` with `COPILOT_HOME` set, relative and unset; the forward read from the cursor, a shorter file starting over, a read past `MAX_READ` or `READ_TIME` behind (a file over two chunks long); a FIFO or folder at the session's file, and at a Codex rollout, refused without opening it (Linux); the behind read kept as the pending one, the sums not stepped until caught up.
- **Transcript:** the `copilot` entry fixture.
- **Real-process, `remote-agent/tests/agents.rs`:** the fake ACP agent named `Copilot`, its environment's home (`HOME`, `USERPROFILE`) in the test's folder, the test writing `events.jsonl`: two turns, a cut line, no file then a file, a replaced shorter file, `../x` as the session id, `Fake Agent` with a matching folder, a log over `MAX_READ`, and the core killed and adopted.
- **Unit, client:** `conversation_spend`, `spend_label`, `context_of` with credits, the dump's `credits=`.
- **View on a real core, `src/agent/view/tests/real_core/usage.rs`:** the dump's `--- usage … credits=` from a written log, through the real core and client.
- **Manual:** a real Copilot zone's credits after a turn, on Linux, on Windows and over SSH.
- **No e2e case:** the composed path is the one `agents-usage-codex`'s view test and `agent-first-prompt` hold (`testing R19`); only the source of a value changes.

## Capture requests

These need a real Copilot CLI and its files. Each runs on A8 (Linux) or brindle-windows, by the user or the Windows session, never from a subagent. Each result is committed under `remote-agent/tests/fixtures/agent-files/copilot/` (Codex's are under `remote-agent/tests/fixtures/rollout/`; if that folder has been renamed by then, use its sibling) with a `README.md` line saying how it was made.

- **P1, the records, the folder and a continue** (blocks tasks 2.3 and 3.3). Run Copilot through Brindle in an agent zone: two prompts in a fresh conversation, the first with a premium model (multiplier 1) and the second with an included one (multiplier 0) if the plan has one, then quit the agent, continue the conversation, and send one more prompt. Record the Copilot CLI version and the session id from `--dump-screen-after`'s conversation line, and Copilot's own `/usage` (or its session summary) totals before quitting. Then copy that session's `~/.copilot/session-state/<id>/events.jsonl` and note: whether the folder is named by the ACP session id; the lines' `type` counts; whether the continue appended to the same file, rewrote it, or replayed earlier `session.usage_record` lines; and, from `session-store.db`, each `assistant_usage_events` row's `request_multiplier` beside the matching record's `cost` (numbers only). Keep only the `session.usage_record` lines and the first line's keys. **Redact** before anything leaves the machine: every string value except those of `type`, `provider`, `model`, `aiCreditsStatus`, `finishReason`, `reasoningEffort` and `timestamp` becomes `"<redacted>"`; numbers stay; ids become `00000000-0000-4000-8000-000000000001`. Never copy other lines, auth files or the database itself. Commit as `copilot-<version>-usage-records.jsonl`, with the `/usage` totals and the multiplier comparison in the README line: they name `cost`'s unit and confirm `totalNanoAiu`'s scale against Copilot's own display.
- **P2, Copilot's home** (task 2.2). On A8, with the same version: whether `COPILOT_HOME` (or `XDG_CONFIG_HOME`, or another variable Copilot's `--help` or docs name) moves `~/.copilot/session-state`; then the same on brindle-windows (`%USERPROFILE%\.copilot\…` or elsewhere). Paths only.
- **P3, when the record lands** (decides `SETTLE` for Copilot, task 3.3). During P1's prompts, run Copilot under `scripts/acp-log-wrapper.py --log FILE`, timestamp each logged line as it lands (`tail -F FILE | ts '%.s'`, moreutils), and log `events.jsonl`'s size with `date +%s.%N` every 20 ms. Afterwards find the byte offset where each turn's last `session.usage_record` line ends, and record per turn whether the file had reached it before the `session/prompt` answer was logged, and by how many milliseconds. Times and sizes only.


Captured 2026-12-11 on brindle-windows by `scripts/capture-copilot-usage.py` (Copilot CLI 1.0.124, Copilot Free, `copilot --acp --model auto`), in throwaway directories; the files are in `remote-agent/tests/fixtures/agent-files/copilot/`:

| Request | Finding |
| --- | --- |
| P1, the folder | `%USERPROFILE%\.copilot\session-state\<id>\events.jsonl`, `<id>` the ACP session id. |
| P1, the continue | `session/load` in a new agent **appended to the same file**: one `session.start`, a `session.resume`, two `session.shutdown`s. The earlier `session.usage_record` lines weren't replayed: 3 records for 3 turns. |
| P1, the records | One `session.usage_record` per turn: `{type, data: {apiCallIdFromUsageId, usage: {accounting {sourceSessionId, sequence, usageId}, model, modelDisplayName, provider {id, kind, label}, initiator, aiCreditsStatus ("complete"), copilotUsage {tokenDetails [{batchSize, costPerBatch, tokenCount, tokenType, model}], totalNanoAiu}, cost, duration, inputTokens, outputTokens, cacheReadTokens, cacheWriteTokens, reasoningTokens, timeToFirstTokenMs, …, reasoningEffort, finishReason}}, id, timestamp, parentId}`. |
| P1, units | `totalNanoAiu` is billionths of an AI Credit: turns 1 and 2 sum to 208,996,000 and Copilot's `/usage` said "0.21 AI Credits"; after the continue's turn (+21,290,000) it said 0.23, so `/usage` totals the whole conversation across the continue. `cost` (1.0 in each) equals `assistant_usage_events.request_multiplier` (1.0), and the rows' `total_nano_aiu` equal the records'. |
| P1, models | No premium/included pair on the Free plan: `session/new` with `--model claude-sonnet-5.5` failed (`-32603`, "Model \"claude-sonnet-5.5\" is not available."), and `/model gpt-6-luna` answered "only Auto mode is available on your plan". All three turns ran on `auto`, which picked `mai-code-2-flash`, multiplier 1.0. A multiplier-0 record still needs a paid plan. |
| P2, the home | On Windows, `COPILOT_HOME` set in the agent's environment moves everything (`config.json`, `logs`, `session-state\<id>\events.jsonl`, `session-store.db`); the default home got nothing, and the login still worked (it isn't kept in the home). Linux not run here; `copilot help environment` (1.0.124) says `COPILOT_HOME` (default `$HOME/.copilot`) holds settings and sessions and that `XDG_CONFIG_HOME` and `XDG_STATE_HOME` don't move them. |
| P3, when the record lands | In all 3 turns the file had reached the end of the turn's last `session.usage_record` line **before** the `session/prompt` answer arrived: 906, 823 and 959 ms before (sampled every 20 ms). |

## Risks / Trade-offs

- **[Copilot changes the record's shape or the folder]** → The scanner adds nothing for what it can't read and counts `odd`; the zone shows nothing new; the fixtures pin each version seen.
- **[A continue rewrites the log with the same length or longer]** → A shorter file starts over; a rewrite of equal or greater length would be read on from the old offset and miss or misplace records. P1 found that a continue appends (1.0.124), so the cursor keeps no first-line hash; a version that rewrites would need one (task 3.3).
- **[`totalNanoAiu` isn't nano AI credits]** → P1 compares the sum with Copilot's own display; the label's scale changes in task 4.1 before the change is archived, and the spec scenario with it.
- **[A long log on a slow or network home]** → Reads run on a bounded worker, at most `MAX_READ` each, and after the first only what was appended.
- **[Reading a file that holds whole conversations]** → Only lines naming `session.usage_record` are decoded, only sums are kept, nothing from the file is logged, and only the session's own file is opened.

## Migration Plan

None: no config key and no state file. Sessions adopted from a checkpoint written before this change read from `.copilot` in the core's own home. Rolling back leaves a `copilot` entry in conversations that older builds ignore.

## Open Questions

1. **Showing `cost`.** P1 named its unit: it equals `request_multiplier`, so it is premium requests (each record 1.0 on the Free plan's `auto`), and Copilot's own `/usage` shows AI credits, not requests. Recommendation: dump only; a follow-up may show it as `N premium requests` in the `Cost` row instead of credits only when the account bills by them, with its design system entry. A multiplier-0 record (an included model) still needs a paid plan to capture.
2. **`aiCreditsStatus` in the zone.** P1 saw only `complete`. Recommendation: dump only until a capture shows another value; a value meaning "credits exhausted" could later warn the `Cost` row, which would be a new look for the user to approve.
