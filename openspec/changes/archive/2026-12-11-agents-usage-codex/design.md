# Design

## Context

See proposal.md for why. What exists today:
- **The client's limits model** (`src/agent/model/limits.rs`, `agents-usage-claude`): `Limits { windows, nearest_kind, overage }`, `LimitWindow { name: WindowName, used: Option<Share>, resets_at: Option<EpochSeconds>, status: WindowStatus }`, `limits_note`, `limit_sections`, and `claude_limits`, which reads `details.usage["_meta"]["_claude/rateLimit"]`. `ChatModel::limits` and the dump's `limits_lines` (`src/agent/model/dump.rs`) both call `claude_limits` directly. Since `agents-ui-ai-elements` the windows show as limit sections of the Context card (`brindle-ui`'s `ContextUsage`, `ContextLimit`), the nearest one on the trigger when there is neither usage nor cost.
- **The conversation's details** (`transcript/src/event.rs`, `SessionDetails { updated_at, cost, info, usage, omitted }`): the reducer merges `session_info_update` and `usage_update` keys into them (`remote-agent/src/acp/reduce/info.rs`, `merge`, bounded by `DETAILS_LIMIT`, 16 KiB, in `acp/limits.rs`) and sends the conversation again when it changes (`Step::renamed`). They travel in the conversation event over client protocol 4, are kept in the log and so in the checkpoint, and survive core restarts, upgrades and continues. `from_value` ignores fields it doesn't know (no `deny_unknown_fields` in the crate).
- **The reducer** (`acp/reduce/`, pure: `step(session, Input, now) -> Output`) knows the agent's `initialize` answer (`forms::AgentInfo`, kept in the checkpoint's phase), the ACP session id, and when a turn ends (`reduce/turn.rs`, `end_turn`). Its `Output::wake` asks to be stepped with `Input::Tick`.
- **The core's workers** (`server/core/finder.rs`, `process R8`'s stated exception): bounded threads for file-system work, at most `files::MAX_SEARCHES` (4) at once, each under `catch_unwind`, sending one value back on a channel and waking the loop.
- **The agent's environment:** `SPAWN_AGENT.env` is the agent's whole environment. `server/platform/{unix,windows}/piped.rs` already resolve the agent's home from it (`home_dir(env)`, `request_home(env)`) for `agent_directory`. The checkpoint keeps the environment only when the session offered terminals (`terminal_env`).
- **Fixtures:** `remote-agent/tests/fixtures/acp/codex-*` (codex-acp 2.12.0–2.13.0) hold ACP traffic only: `agentInfo.name` `@agentclientprotocol/codex-acp`, UUIDv7 session ids, `usage_update` with `used` and `size`. There is no rollout fixture: capture C1 provides one.

## Goals / Non-Goals

**Goals:**
- One reader beside the agent, in the terminal server, that `agents-usage-copilot` extends with a decoder and a source, not a second mechanism.
- Codex's windows in the existing limit sections, with no new UI part.
- Read as little as possible of a file that holds whole conversations.

**Non-Goals:**
- Token totals, turn totals, thread titles or goals from the rollouts or `state_5.sqlite` (`agents-usage-ledger`).
- Polling a provider's endpoint, or reading Codex's stored login.
- Watching the files (inotify, `ReadDirectoryChangesW`): the reads follow the session's own events.
- Credits and the plan in the zone (Open Questions).
- Notifications when a limit nears or is reached.

## Decisions

### 1. Where each part goes

| Part | Kind | Crate and module |
| --- | --- | --- |
| Which agent has files to read (`Source`), where its files are (`codex_sessions_dir`), which day folders to look in, the rollout tail decoder | pure | `brindle-remote-agent`, new `src/agent_files/` (`mod.rs`, `codex.rs`) |
| When to read, applying what was read to the conversation | pure (the reducer) | `src/acp/reduce/files.rs` (new), `reduce/mod.rs` (`Input`, `Output`), `reduce/turn.rs`, `reduce/lifecycle.rs` |
| The Codex home kept across a core restart | pure (the checkpoint) | `src/acp/checkpoint/state.rs` |
| The agent's home from its environment | seam | `server/platform/{unix,windows}/piped.rs`: `agent_home(env)` |
| Finding the file and reading its end on a worker | shell | `src/server/core/agent_files.rs` (new), started from `core/agents.rs` |
| `SessionDetails.files` | shared contract | `brindle-transcript`, `transcript/src/event.rs` |
| Codex's windows into `Limits`; labels by length; the dump | pure | `brindle`, `src/agent/model/limits.rs`, `src/agent/model/dump.rs` |

`agent_files` is a new helper module in Band 2 beside `acp` (`ports R15`): the reducer (`acp`, Band 2) and the core (`server`, Band 1) name it, and it names neither. It joins `HELPER_BANDS` in `tests/architecture.rs`, `ports R15`'s band list, `PURE_MODULES` and `fcis`'s first table, in the same change.

Alternatives considered: putting the decoder under `acp/` keeps the bands as they are, but the rollout isn't ACP, and `ports R14` keeps `acp/` to ACP's forms and versions. Putting it in `server/core/` would put a decision in the shell (`fcis R1`).

### 2. Which agent: `Source`, from the `initialize` answer (`types R1`)

`enum Source { Codex }`, closed. `Source::of(name: &str) -> Option<Source>`, given `forms::AgentInfo::name` by the reducer so that `agent_files` names nothing of `acp`: `Codex` when the name, after its last `/`, is `codex-acp` (`@agentclientprotocol/codex-acp`, and the older unscoped `codex-acp`). Any other agent reads nothing. The reducer keeps no `AgentInfo` beyond the readable name it shows (the title, `Codex`), so the source is kept on the session (`files_source`), set again by each agent's `initialize`, and checkpointed as `files_source` (`"codex"`; one this build doesn't know reads as none). `agents-usage-copilot` adds a variant, and every `match` on `Source` fails to compile until it is handled (`railway R3`).

Alternatives considered: looking for a rollout for every agent, which costs a directory walk per turn for agents that never write one; and matching the spawn command's name, which a wrapper script or `npx` hides.

### 3. Finding the rollout: by the session id in the file name

The file is `<home>/sessions/YYYY/MM/DD/rollout-<time>-<id>.jsonl`, `<id>` being the ACP session id and `<time>` the session's start in **local** time (capture C1). Which day the folder follows, local or UTC, C1 didn't show (both were the same day), so the walk never computes the exact folder: it matches the id suffix within a few candidate days, below. `<home>` is the agent's `CODEX_HOME` when set and not empty, else `.codex` in the agent's home: `codex_sessions_dir(env, agent_home) -> Option<PathBuf>`, pure, with `agent_home` from the new seam item `platform::agent_home(env)`, which returns what `agent_directory` already uses for `~` on each platform (`ports R7`).

Which day folders, `rollout_days(session_id, …) -> Vec<Day>`, pure:
- When the id is a UUIDv7, its time's day in UTC and the days before and after, which covers any local offset (UTC−12 to UTC+14) whether Codex names the folder by local or UTC day.
- Otherwise, or when none of those holds the file, the newest 31 day folders by name.
- A folder holds the file when an entry's name starts with `rollout-` and ends with `-<id>.jsonl`. When several do (C1 saw a `session/resume` in a new agent append to the same file, but another version might start one), the greatest name wins, which is the newest by Codex's time prefix.

The walk is bounded by `dirs::DIR_ENTRIES` entries in all, and in time by `READ_TIME` (1 s, `server/core/agent_files.rs`; `process R8`): once it has passed, no folder more is listed and the tail isn't read, and the outcome is `TimedOut`, logged, with the path found if any kept for next time. It is longer than the searches' `SEARCH_TIME` (250 ms) for a cold or network home; a syscall that blocks isn't cut short, as with the searches. The path found is kept on the core's `Agent` (memory only), and next time its folder is listed first (one listing, within the same bound), so a newer rollout of the session beside it wins as "the greatest name" says; when none is there the walk runs again.

Alternatives considered: `state_5.sqlite`'s `threads` table, which would need a SQLite reader, outside the helper's closed dependency list (`ports R3`), for one path; and a walk of every folder, unbounded on a long-used machine.

### 4. When to read: ready, each turn's end, and once after it

The reducer asks for a read (`Output::read: Option<ReadRequest { source, session_id }>`) when:
- the session becomes ready (`session/new`, resume or load answered), so a continued conversation shows its limits before the first prompt;
- a turn ends, by any ending (`end_turn`);
- No delayed read after the turn's end. The plan had a `SETTLE` (2 s) re-read for a record written just after the prompt's answer; capture C2 found the record on disk 394–468 ms *before* the answer in every turn, so `SETTLE` and its reducer state are dropped. Should a later Codex write it late, the next trigger reads it: the zone is at most one turn behind, which a new capture would show and a follow-up could fix.

At most one read is in flight per session: a request while one runs is kept as one pending request and started when the first returns. A read that finds every worker place taken waits, and starts when a read, a file search or a directory lookup frees one. Nothing is read while the session's ACP handling has failed, or after the agent ended.

Alternatives considered: reading on each Codex `usage_update` (several per turn, each a file read); a timer while the zone is idle (the limits change only when Codex works, and the reset already counts down in the client); and a file watcher, a platform seam per OS for no fresher value than a turn's end gives.

### 5. Reading the end of the file, and the decoder (`railway R5`, `types R6`)

The worker opens the file, reads at most `TAIL` (1 MiB) from its end, and calls the pure `codex::newest_limits(tail: &[u8], from_start: bool) -> Scan`:
- It walks the lines from the end. The last line counts only when it ends in a line feed (a record still being written is skipped), and the first only when `from_start` (the read began at offset 0), since it may be cut.
- A line longer than 64 KiB is skipped unread. Only a line that holds the bytes `"token_count"` is decoded as JSON.
- A record is `{"timestamp": T, "type": "event_msg", "payload": {"type": "token_count", "rate_limits": R, …}}` (the shape the survey saw; capture C1 pins it). The first one from the end whose `R` is an object wins: `Scan::Found { rate_limits: Map, timestamp: Option<String> }`. A `null` `R`, a record of another shape and a line that isn't JSON are skipped.
- None in the tail: `Scan::NotFound`.

It never panics, keeps nothing but `R` and `T`, and has a fuzz test over random and cut bytes. `R` is kept as read, every key (the user's rule for what agents send, applied to what is read beside them): the client parses what it shows (decision 8), as it does Claude's.

The worker's outcome is `enum Outcome { Found(…), NoLimits, NoFile, NoHome, TimedOut, Failed(io::ErrorKind), Panicked }` with the path found. Only `Limits` steps the reducer (`Input::Files { source, value }`). The others are a line in the core's log naming the session and the outcome, never the file's content, and nothing in the zone: the limits are an annotation, and "no rollout" is an ordinary answer (`railway R7`), retried at the next trigger (`railway R6`).

### 6. Kept in the conversation's details, not a new message (`process R4`–`R6`)

`SessionDetails` gains `files: serde_json::Map<String, Value>`, defaulted and left out when empty: what the server read of the session from the agent's own files, by source. Codex's entry is `"codex": {"rate_limits": R, "timestamp": T}`. The reducer replaces the source's entry whole and sends the conversation again only when it changed (`Step::renamed`, as `usage` does). An entry that encodes past `MAX_FILES_ENTRY` (4 KiB) is left out and counted in `omitted`, once: the reducer keeps a hash of the last one left out per source (`AgentSession::files_omitted`, memory only), and the same one read again at the next trigger is nothing new, so it is neither counted nor sent nor checkpointed. A new core counts it once more.

Which versions meet:
- **New server, old client:** the client's `from_value` ignores `files`. It shows nothing for Codex, as today.
- **Old server, new client:** no `files`, nothing shown.
- **Old core adopting a new checkpoint** (a downgrade): the log's events decode with `files` ignored, and the base's `files_home` (decision 7) is an unknown field it skips.

Client protocol 4 is unshipped, so this is also within the transcript crate's rule that agents changes amend it in place; the field is optional either way (`process R5`). It is pinned by a new fixture, `transcript/tests/fixtures/v4/conversation-files.json`, and `fuzz.rs`'s `details` generator gains the map (`process R6`). `acp/limits.rs`'s `Conversation` row and `CONVERSATION_EVENT` grow by one map of at most `DETAILS_LIMIT`, with its derivation test (I1).

Alternatives considered:
- **A new server message (the draft's plan):** a new client protocol version and a new frame for a value that belongs to one conversation, which the conversation event already carries, keeps and replays.
- **Typed limits in the transcript** (`AccountLimits { windows, credits, … }`): a closed enum or field set frozen into protocol 4, so every new Codex field or a Copilot source would need a protocol version, and the server would drop what it doesn't type.
- **Merging into `usage["_meta"]`** under a Brindle namespace: mixes what the agent sent with what the server read, and the dump's `usage=` would no longer be the agent's words.

### 7. Through restarts and upgrades (`process R1`–`R3`, `R12`)

- **Core restart or upgrade:** the limits are in the log, so the new core adopts them with the checkpoint. The Codex home is resolved at `SPAWN_AGENT` and at each restart (`AGENT_RESTART` carries the environment again), kept on the `AgentSession` and written in the checkpoint's state as `files_home`, a map by source (`{"codex": "<sessions folder>"}`, each path at most `MAX_PATH`; written once resolved, `{}` included, and left out only by a session from before this change), so a new core reads the same folder. A source with no folder (a relative `CODEX_HOME`, which the server can't resolve for certain, or no home) or whose path isn't UTF-8 or is past `MAX_PATH` (those two logged) is left out of the map, and its files aren't read (`NoHome`): never the core's own home instead. It is a map so that `agents-usage-copilot` adds its home as a key rather than a field of its own (`copilot_home` in its design, written when `files_home` was thought shipped; it isn't). A key this build doesn't know is skipped, so a downgrade adopts. The read that changes the conversation marks a checkpoint (`Moment::Read`), so a core killed after it keeps the value. Only a checkpoint without `files_home` (written before this change) falls back to `.codex` in the core's own home. The path found (decision 3) is memory only: a new core walks again.
- **Brindle crash:** nothing changes on the server. A client that attaches again gets the conversation with its `files`.
- **Agent exit and continue:** the details stay with the conversation. A continue of the same ACP session reads the same file; a new ACP session starts with an empty `files`, as with usage.
- **A read in flight** when the core stops is lost with its worker, and the next trigger reads again.
- **The holder** is untouched (`process R1`).

### 8. The client reads Codex's entry into the same model

`codex_limits(files: &Map) -> Option<Limits>` in `limits.rs`, tolerant per field:
- `files["codex"]["rate_limits"]` not an object: `None`.
- `primary` then `secondary`, each read on its own when it is an object: `name` `primary` or `secondary`, `used` from `used_percent` / 100 (`Share::from_fraction`), `resets_at` from `resets_at` when it is a whole number of seconds, the new `minutes` from `window_minutes`.
- `status`: `Rejected` when the share is 100% or more, else `Allowed`. Codex sends no per-window status; what `rate_limit_reached_type` names is unknown until a capture shows one (capture C4), so it isn't read yet.
- `nearest_kind: None`, `overage: None`.

`LimitWindow` gains `minutes: Option<u64>`, and the short label moves from `WindowName::short` to `LimitWindow::short`: by `minutes` first (300 `5h`, 10080 `Week`, whole hours under a day `Nh`, whole days `Nd`), then by name as today, so Claude's windows read as before.

`conversation_limits(details: &SessionDetails) -> Option<Limits>`: Claude's when present, else Codex's. `ChatModel::limits` and the dump's `limits_lines` both call it, so the two can't disagree.

### 9. The dump

- `--- limit` gains ` minutes=M` after `window=NAME` when the window says its length. Claude's lines are unchanged.
- `--- session-info` gains ` files=JSON` after `usage=`, compact with sorted keys, as `info` and `usage` are printed. Credits, the plan and the other keys are there as read.

### 10. Design system

The change shows new values in parts that exist; it adds no part.

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| A Codex limit section in the Context card (`5h 42% · resets 3h` over a bar) | AI Elements' Context, https://ui.shadcn.com/docs/ai-elements (Context), as built in `brindle-ui`'s `ContextUsage` | The limit sections are Brindle additions already approved as G10 of `agents-ui-ai-elements`; only the label's source changes | approved gap |
| The trigger's nearest limit with neither usage nor cost (`5h 42%`) | the same | none | — |

No new gap to approve (`design R2`, `R3`, `R8`).

### 11. Tests in the layers `testing` names, and the HTTP capture dropped

- **Unit, `agent_files/`:** `Source::of` for each name form; `codex_sessions_dir` with `CODEX_HOME` set, empty and unset, and no home; `rollout_days` for a UUIDv7, a non-UUID and a day boundary; the file-name match; `newest_limits` over capture C1's records and over cut first and last lines, an oversized line, a `null` `rate_limits`, wrong types and non-JSON; a fuzz test of random and truncated bytes.
- **Unit, reducer:** a read asked at ready and at each turn ending; one in flight and one pending; none for another agent, after a failure or after the exit; `Input::Files` changing the conversation once, nothing for the same value, the 4 KiB bound counted.
- **Unit, checkpoint:** `files_home` round trip; a base without it adopted with none.
- **Transcript:** the fixture and the fuzz generator.
- **Real-process, `remote-agent/tests/agents.rs`:** a fake agent named `@agentclientprotocol/codex-acp` with `CODEX_HOME` in a temporary folder whose rollout the test writes, across two turns, a cut last line, a missing file, another agent with a matching file, and a core killed and adopted.
- **Unit, client:** `codex_limits`, `LimitWindow::short` by length, `conversation_limits`, the dump's two lines.
- **View on a real core, `src/agent/view/tests/real_core/usage.rs`:** the Codex dump lines from a written rollout, through the real core and client.
- **Manual:** a real Codex zone's limits after a turn, locally on Linux and Windows and over SSH.
- **No e2e case:** the composed path (core, client, zone) is the one `agent-first-prompt` and the real-core view tests already hold (`testing R19`), and only the source of a value changes.

The draft's HTTP capture of Codex is dropped: it was to look for a fresher source than the rollouts, and the only one known is the undocumented endpoint Orca polls with the user's stored login, which the proposal already rejects. The freshness the reads give is a turn's end (capture C2 measures it).

## Capture requests

These need a real Codex and its files. Each runs on A8 (Linux) or brindle-windows, by the user or the Windows session, never from a subagent. Each result is committed under `remote-agent/tests/fixtures/rollout/` with a `README.md` line saying how it was made.

- **C1, the records and the file name** (blocks task 2.3). Run Codex through Brindle in an agent zone, logged in with ChatGPT: two prompts in a fresh conversation, then a continue (`AGENT_RESTART` after quitting the agent) and one more prompt. Record the codex-acp and codex-cli versions, and the conversation's session id from `--dump-screen-after`'s conversation line. Then copy every `rollout-*.jsonl` under `~/.codex/sessions/` whose name holds that id, and note: the folder's day against the session's start in UTC and local time; whether the continue appended to the same file or started another; the lines' `type` and `payload.type` counts. Keep only the `token_count` lines and the first line's keys. **Redact** before anything leaves the machine: every string value except those of `type`, `payload.type`, `limit_id`, `limit_name`, `plan_type`, `rate_limit_reached_type` and `timestamp` becomes `"<redacted>"`; `balance` keeps its JSON type with the value zeroed; ids in the file name become `00000000-0000-7000-8000-000000000001`. Never copy other lines, auth files or `state_5.sqlite`. Also run one prompt logged in with an API key and record whether `rate_limits` is `null` or absent. Commit as `codex-<cli version>-token-count.jsonl` (ChatGPT) and `codex-<cli version>-api-key.jsonl`.
- **C2, when the record lands** (decides task 3.3's `SETTLE`). During C1's prompts, run codex-acp under `scripts/acp-log-wrapper.py --log FILE` and timestamp each logged line as it lands (`tail -F FILE | ts '%.s'`, moreutils), while a loop logs the rollout file's size with `date +%s.%N` every 20 ms. Afterwards, find the byte offset where each turn's last `token_count` line ends. Record, per turn, whether the file had reached that size before the `session/prompt` answer was logged, and by how many milliseconds. Keep only the times and sizes; no content is copied.
- **C3, Windows** (tasks 3.2 and 5.3). On brindle-windows, repeat C1's first prompt and record the folder Codex used (`%USERPROFILE%\.codex\sessions\…`), and whether `CODEX_HOME` set in the profile's environment moves it. Paths only.
- **C4, a reached limit** (opportunistic; doesn't block). Whenever a Codex limit is reached in ordinary use, copy that `token_count` line redacted as C1's. It shows `rate_limit_reached_type`'s values, for a follow-up that reads it.

Captured 2026-12-11 on brindle-windows by `scripts/capture-codex-usage.py` (codex-acp 2.13.0, codex-cli 0.172.0, ChatGPT free plan), in throwaway directories; the files are in `remote-agent/tests/fixtures/rollout/`:

| Request | Finding |
| --- | --- |
| C1, the file | One file for the conversation: `sessions/2026/12/11/rollout-2026-12-11T09-22-39-<id>.jsonl`, `<id>` the ACP session id. Its time prefix is **local** time (the session started 14:22:39 UTC, 09:22:39 local, UTC−5); the day was the same in both, so which day the folder follows isn't shown yet (a run near local midnight would tell). |
| C1, the continue | `session/resume` in a new agent, then a prompt, **appended to the same file**: no second file. |
| C1, the records | Each turn ends with one `{"timestamp","ordinal","type":"event_msg","payload":{"type":"token_count","info":{…},"rate_limits":{…}}}` (3 in 3 turns). `rate_limits`: `limit_id` `codex`, `limit_name` null, `primary` `{used_percent, window_minutes: 43200, resets_at}` (epoch seconds), `secondary` null, `credits` `{has_credits, unlimited, balance: null}`, `individual_limit` null, `spend_control_reached` null, `plan_type` `free`, `rate_limit_reached_type` null. Lines carry an `ordinal` beside `timestamp`. The file also has `token_usage_record` lines (3, one per turn) with no `payload.type`. |
| C1, the first line | `session_meta`, keys `ordinal`, `payload`, `timestamp`, `type`; the payload holds `cli_version` (`0.172.0`), `originator` (`brindle`), `session_id`, `id`, `cwd` among others. |
| C1, API key | Not captured: only the existing ChatGPT login was used. |
| C2, when the record lands | In all 3 turns the file had reached the end of the turn's last `token_count` line **before** the `session/prompt` answer arrived: 468, 446 and 394 ms before (sizes sampled every 20 ms, 1935 samples). A read at the turn's end finds it; `SETTLE` isn't needed for this version. |
| C3, Windows | The default home is `%USERPROFILE%\.codex` (`sessions\YYYY\MM\DD\…`). `CODEX_HOME` set in the agent's environment moves the whole home: an empty one got codex-acp's databases and `installation_id`, and `session/new` answered `-32000 Authentication required` (the login is the home's), so no session folder was made there and none under the default home. |
| C4, a reached limit | Not captured: the account wasn't at a limit (`used_percent` 8–9). |

## Risks / Trade-offs

- **[Codex changes the rollout format or its folders]** → The decoder skips what it can't read and the zone shows nothing; the fixtures pin each version seen; the walk falls back to the newest folders.
- **[The limits are only as fresh as the last turn]** → A turn's end is when Codex last asked the provider; the reset still counts down in the client, and a window drops out at its reset.
- **[The ACP session id isn't the rollout's id in some version]** → Nothing is found and nothing shows; C1 checks it, and the core's log names the session for which no file was found.
- **[Reading a file that holds whole conversations]** → Only the end is read, only `token_count` lines are decoded, only `rate_limits` and the time are kept, nothing is logged from the file, and only the session's own file is opened (Open Questions, 1).
- **[A slow or network home folder]** → The read runs on a bounded worker, never on the core's loop, within the walk's entry bound, `READ_TIME` and `TAIL`, so it holds a place shared with the searches for at most about a second plus one tail read.
- **[The workers are busy with file searches]** → A read that finds no free place waits as the pending request and starts when a place frees, whether a read, a search or a lookup freed it; the next trigger reads again in any case.

## Migration Plan

None: no config key and no state file. Sessions adopted from a checkpoint written before this change read from the core's own home (decision 7). Rolling back leaves `files` in conversations that older builds ignore.

## Open Questions

1. **A per-profile opt-in for reading the rollouts.** The rollouts hold whole conversations, though only `rate_limits` is kept. Recommendation: no opt-in. The server reads only the files of sessions it started, as the same user, on the agent's own host, and keeps a few numbers; a profile key to turn it off can be added later without a protocol change.
2. **Credits and the plan in the Context card.** Recommendation: the dump only, until a capture shows credits in use (a balance, or `has_credits` true on a reached limit); then a follow-up adds a row, with its design system entry for the user to approve.
