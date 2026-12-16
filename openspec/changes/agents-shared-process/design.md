# Design

## Context

See proposal.md for why. Written 2026-12-15 against `main` at `4c10b5d8`. The user answered all eleven questions the same day ("Questions for the user"): eight as recommended, and three otherwise. Question 3: a fork obeys the opt-out. Question 6: a process stays warm about 60 s after its last zone. Question 10: no upstream report. The decisions, specs, and tasks follow the answers. The answers raised two more questions (12 and 13), which the user answered as recommended.

Vocabulary: "the core" is the `serve` role, "the holder" the `hold` role, "the reducer" `acp::reduce::step`. A **zone's session** is a terminal-server session of kind agent (what `LIST` shows, what a zone attaches). An **ACP session** is the agent's `sessionId`. An **agent process** is one running ACP adapter. A **member** is a zone's session served by an agent process.

**Brindle today is one-to-one** (from the code at `4c10b5d8`):

- **One pipe session is one process and one zone's session.** `SPAWN_AGENT` queues `SpawnRequest::Agent`, placed with `SpawnMode::Pipes` as one `SPAWN_PIPES` on an H1 3 holder of the core's build (`core/policy.rs`, `placement`). The holder keys stdin, stdout, the stderr ring, the meta, the checkpoint, and the tail by that one session id (`holder.rs`). The core's `Session { holder, life, meta, owner, content: Content::Agent(Agent), .. }` (`core/sessions.rs`) holds one `Agent`, whose `acp: AgentSession` is one reducer state.
- **The reducer owns the whole connection.** `AgentSession` (`acp/reduce/mod.rs`) holds the JSON-RPC ids and their purposes (`rpc: Rpc { next_id, outgoing, waiting, children, dialect }`), the stdout's line in progress (`process: Process { lines, run, bad, book, .. }`), what `initialize` answered (`methods`, `lists`, `air`, `forks`, `prompts`, `directories`, `closes`), and the conversation (`phase`, `transcript`, slot, options). `Phase::{Spawning, Initializing}` are the process's start; `Creating`, `Resuming`, `Loading`, `Applying`, `Ready` the ACP session's.
- **The reducer already filters by ACP session id.** `Step::update` takes an update as the log's own only when its `sessionId` is the conversation's (`conversation_id`), sends an announced subagent's to its thread (`child_of`), and drops the rest. So a fork's own updates (Claude sends the new session `available_commands_update`, `session_info_update`, and a chunk before its answer) never reach the source's log.
- **Requests from the agent carry their ACP session:** `session/request_permission`, `terminal/*`, and `elicitation/create` name a `sessionId`; `$/cancel_request` names the agent's own request id. Connection-wide notifications (`_auth/status_update`, `auth/status_update`, `quota/status_update`) are `NotificationKind::Other` and ignored.
- **`initialize` depends only on the process:** Brindle's version and `terminals` (`acp/v1/encode.rs`). Suggestions travel per ACP session (`session/new`'s `_meta.claudeCode`).
- **Three reducer steps hang the process up:** `refuse` (a failed start), the login restart (`Phase::Restarting`, `agents-login` decision 8), and a clear's restart fallback (`agents-clear-rename` decision 3), each through `Output::hang_up: bool`. The core hangs a session up on `CLOSE`, `KILL`, `STOP`, and a `kill` client gone (`Core::hang_up`).
- **A checkpoint is one zone's.** `acp::checkpoint` encodes the `AgentSession` (format 2, `BACP`, base and segments) into the pipe session's holder entry, with `covers` from `Lines::covers`; adoption feeds the entry's tail back through `checkpoint::adopt` and the reducer.
- **Bounds that assume one zone per process:** the holder queues a pipe session's stdin up to `PIPE_INPUT_QUEUE_LIMIT` (16 MiB) and drops input past it with an `ERROR`; one `session/prompt` line is at most `LARGEST_PROMPT_LINE` (under 13 MiB), so one zone can't pass it. A client's queue past 1 MiB `PAUSE`s that session's reads at the holder.
- **The terminal server is unreleased.** v0.3.0 shipped no `remote-protocol/src/{client,holder}.rs` and no core: client protocols 1–4, H1 1–3, and checkpoint format 2 are dev-build formats, amended in place (the user's rule for unshipped formats). Pipe and record spawns go only to holders of the core's own build, so no other build's holder meets an amended H1 3 message.

**What the captures show** (`remote-agent/tests/fixtures/acp/`):

- **Sessions one after the other on one connection, every captured agent.** `*-two-sessions.log` (claude-agent-acp 0.117.0, codex-acp 2.13.0, Copilot 1.0.123, Antigravity 1.5.27; `scripts/capture-clear-rename.py --mode two-sessions`): `session/new` (A), a prompt in A, a second `session/new` (B) on the same connection, a prompt in B, `session/close` of A (`{}`), and `session/list`. Every update names its session, and A's stop after its close.
- **A fork beside its source on one connection:** `*-air-fork.log` (Claude 0.117.1, Codex 2.14.0, Antigravity 1.5.27; `scripts/capture-air.py --declare session fork`): `session/fork` answers a new `sessionId` with its `modes` and `configOptions`, `session/close` of it answers `{}`, and Claude's updates for the fork carry the fork's id.
- **Subagents report under their own session ids** on their parent's connection (`claude-agent-acp-0.117.1-air-forked-skill.log`, `agents-air-background-work`).
- **Codex loads a fork in a new process only once the forking process has ended.** `codex-acp-2.14.0-air-fork-load-1.log` loads the fork after `run.finish()` ended the forking agent, and succeeds; with the forking process still running (Brindle's zones, the Windows checks of 2026-12-14 at `79c2fa53`) the load is refused `-32600` `thread_active_writer`. That log isn't in the repo; the proposal quotes it.
- **Several sessions at once on one connection** (captures C1–C8, 2026-12-15, by the brindle-windows session; `*-shared-*.log`, "Capture results"): Claude 0.117.1, Codex 2.14.0, and Antigravity 1.5.27 passed every scenario:
  - overlapping turns;
  - a permission request or a cancel in one session while another streams;
  - a load or resume beside an open session;
  - a fork loaded in the process that made it, closed or open, with no `thread_active_writer`;
  - each session following its own directory;
  - ids past 2^32 echoed exactly;
  - a close while another session is busy.
- **Copilot CLI 1.0.127** (`copilot --acp --model auto`) was captured afterwards, for C1, C3, and C5–C7:
  - overlapping turns, with a permission request naming its session;
  - a cancel beside a streaming session;
  - each session working in its own directory;
  - ids past 2^32 kept;
  - a load beside an open session.
  It offers no `session/resume`.
- **Still missing:** every agent beyond these four.

**Zed** (GPL-3.0, read only for the approach; no code taken) runs one process per agent server and opens every conversation over it, routing by `sessionId` (`crates/agent_servers/src/acp/v2.rs`, per the proposal).

## Goals / Non-Goals

**Goals:**
- Zones whose agents would start the same way on the same host run as ACP sessions of one agent process: one spawn and one `initialize` for all of them.
- A fork's zone of a sharing profile continues the fork in the process that made it, so Codex's writer never moves. With sharing off the fork's zone runs its own process, as today (question 3).
- A process stays warm about 60 s after its last zone, so a zone opened soon after joins it (question 6).
- Each zone keeps everything it has today per session: its log, entry ids, turn, slot, permissions, forms, options, checkpoint, close policy, owner, and replay.
- A core restart, a Brindle crash, and an upgrade keep every member as they keep an agent session today (`process R2`, `R12`).
- An agent that copes badly with several sessions can be kept to one process per zone.
- Every decision is a pure function or a GPUI-free model with unit tests (`fcis R1`–`R3`, `R8`).

**Non-Goals:**
- Sharing across hosts, across terminal-server directories (each core shares its own), or across profiles.
- Keeping an ended member across a core restart (it stays memory-only, as `Life::AgentEnded` is today, `agents-session-recovery` decision 6).
- Detecting a hung agent process. A hung process reaches its zones as a hung agent does today; closing them ends it.
- Restarting zones on their own after a crash (`agents-session-recovery` decision 1 stands).
- ACP v2 (`agents-acp-v2`): the connection model names no ACP method; v2's dialect plugs into it as v1's does.
- Showing on screen that an agent is shared, beyond the exit notice (question 7).

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `alone` on `SpawnAgent` and `AgentRestart`; transcripts, fuzz | codec, shared contract | `brindle-remote-protocol` (`client.rs`) |
| `SPAWN_RECORD`, `HeldSession.mode` `record`, `SessionMeta.share` (`Share::{Process, Member}`); transcripts, fuzz | codec, shared contract | `brindle-remote-protocol` (`holder.rs`) |
| The connection: greeting once, splitting stdout into lines, routing a line (`RouteKey`), request id ranges (`Slot`), fork records, the input room, its checkpoint (`BACN`) | pure, GPUI-free model | `brindle-remote-agent` `acp/share.rs` (new, in `PURE_MODULES`), `acp/checkpoint/` |
| The reducer joining a greeted process (`Input::Joined`), `Rpc::rebase`, `AgentSession::owns`, `Output::release: Option<Release>`, the room a prompt waits for, a member's `slot` and `stream` in its checkpoint | pure (the reducer) | `acp/reduce/` (`lifecycle.rs`, `mod.rs`), `acp/rpc.rs`, `acp/checkpoint/state.rs` |
| Which process a start joins (`process_for`), what a member's leaving does (`leave`), a process's end (`process_end`), pausing a shared process, when a process is joinable | pure | `server/core/policy.rs` |
| `AgentProcess` and `Core.processes`; record spawns; routing stdout to members; leaving; adoption and step-down of processes | shell (core loop handlers) | `server/core/processes.rs` (new), `core/agents.rs`, `core/sessions.rs`, `core/holders.rs` |
| Record sessions: store meta and checkpoint, no program | holder (storage only) | `server/holder.rs`, `server/holder/policy.rs` |
| The fake agent's multi-session steps | test support | `remote-agent/src/fake_acp/script.rs` |
| `share_process` in an agent profile; `alone` in the spawn and restart requests | pure (config, request) | `brindle`: `src/config.rs`, `src/agent/spawn.rs` |
| The "Share agent process" switch | shell (view), model | `src/settings_dialog/profiles.rs` with `brindle-ui`'s `Switch` |

No crate reference changes (`ports R1`–`R3`). ACP names stay in `acp/v1/` behind `Dialect` (`ports R14`): `acp/share.rs` asks the dialect to encode `initialize` and `session/close` and to read an envelope's routing fields. Wire envelopes stay in `src/server/client` (`types R9`). No platform code (`ports R4`, `R5`).

## Decisions

### 1. One path: every agent session is a member of an agent process

Every zone's session becomes a member of an `AgentProcess`. A process shared by nobody is the same machinery with one member (`Sharing::Alone`), not a second code path.

*Rejected:* keeping today's one-to-one form beside a shared form. Two storage forms, two adoptions, and two checkpoint layouts would each need every test twice, and the form a session takes would depend on whether a second zone ever came.

### 2. Which process a start joins (`policy::process_for`, pure)

A start (`SPAWN_AGENT`, `AGENT_RESTART`, a login restart, a joiner's retry) is given a `ProcessKey`:
- the profile name;
- the command and arguments;
- the whole environment;
- `terminals`.

These are everything that reaches the spawn or `initialize`. The directory is not in the key: ACP gives each session its own `cwd`, and capture C5 shows each session following its own directory's `AGENTS.md` or `CLAUDE.md`, and running tools there. The host is implicit: each core shares only its own processes. `process_for(key, sharing, fork, processes) -> Placement::{Join(ProcessId), Start}`:

| The start | Joins |
| --- | --- |
| `Sharing::Alone` (the profile's `share_process = false`), a fork's continue included | nothing: a new exclusive process, which nothing else joins (question 3: a fork obeys the opt-out) |
| `Sharing::Shared`, the continue of a fork the core recorded (decision 8) | the fork's source process while it runs or is warm, even when retired or adopted |
| `Sharing::Shared` | the oldest joinable process with an equal key, else a new one |

A process is **joinable** while it is `Starting`, `Greeting`, `Ready`, or `Warm` (decision 7), isn't retired, and its holder isn't draining. A process is **retired** when:
- a login restart moved a member away (decision 9);
- a core adopted it (decision 14);
- its greeting failed.

A retired process keeps its members and still takes forks of them. `ProcessKey` is compared whole in memory and never stored: no environment reaches a meta or a checkpoint (`agents-session-recovery` decision 3).

`ProcessId` is a newtype over the process's holder session id (`types R3`, `R4`). `Sharing::{Shared, Alone}` is one closed enum (`types R1`).

### 3. The holder: the process is a pipe session, each member a record

- **The process** is an ordinary H1 3 pipe session (`SPAWN_PIPES`) under an id from the core's session space, which nothing lists, attaches, or kills, as the agent's commands aren't (`Core.commands`). Its meta is `SessionMeta { share: Some(Share::Process), key, command, cwd, profile, started, .. }` with policy `detach` and no owner. It holds the stdout tail, the stderr ring, and the connection's checkpoint (decision 4).
- **Each member** is a **record session**: H1 3's new `SPAWN_RECORD { session, meta }` makes a holder entry with a meta and a checkpoint and no program, on the process's holder. Its meta is the zone's session meta (key, owner, policy, profile, layout) with `share: Some(Share::Member { process: KEY })`, `KEY` the process's meta key. It takes `SET_META`, `CHECKPOINT_*`, and `HANGUP`, which forgets it and answers `EXITED { code: None }` at once. It refuses `INPUT`, `RESIZE`, `REPARENT`, `PAUSE`, and `RESUME` with an `ERROR` naming it a record. It counts as a session for the holder's exit when empty. A draining holder still takes a record (it refuses only program spawns), so a fork's zone can join a process on a holder of an older build.
- **No answer to `SPAWN_RECORD`:** the core counts the record made once the message is in the holder's connection, as it counts `SET_META` (`Session::storing`), and a refusal (an id in use) is an `ERROR` for that session.
- **`process R1`:** a record is storage the holder already does for every session (opaque meta and checkpoint bytes), with no program, no stream, and no policy. The holder parses nothing new.

*Rejected:*
- **Every member's checkpoint inside the process's checkpoint.** Members' metas would change only with a checkpoint rewrite. A whole checkpoint for one member would rewrite all of them. The sum would pass `MAX_CHECKPOINT_LEN` (64 MiB) at about four busy zones.
- **A placeholder program per member** (a tiny helper, so a pipe session stores its checkpoint): one process per zone again, which this change exists to remove.
- **H1 4:** H1 3 is unreleased, and record spawns go only to holders of the core's build.

### 4. The connection model (`acp/share.rs`, pure)

`Connection` holds what belongs to the process, not a zone:
- `lines: Lines` and the absolute stdout offset;
- `greeting: Greeting::{Unsent, Sent { id }, Greeted(Greeted), Failed { message }}`, `Greeted` the decoded `initialize` answer, which is everything `AgentSession` reads from it today: the dialect, agent info, `methods`, `lists`, `air`, `forks`, `prompts`, `directories`, `closes`;
- `slots: BTreeMap<Slot, SessionId>` and `next_slot`;
- `forks` (decision 8);
- `written` and `confirmed` (decision 12).

**Greeting once.** The connection sends `initialize` itself, under slot 0, when the holder reports the process (`SPAWNED`). Its answer is decoded once. Every member waiting for it, and every later joiner, is stepped `Input::Joined { greeted: &Greeted }` (decision 5). A failed greeting (an error, another ACP version, an unreadable answer) steps every waiting member into today's failed start with today's words (`refuse`), and the process ends as decision 6 says.

**Request ids by slot.** Each member gets a `Slot` (a newtype, from 1, never reused in a process's life) when it joins. Its `Rpc` draws ids `slot × 2^32 + n`, and slot 0 is the connection's own. A response's id names its member: `id >> 32`. The slots stay under 2^21, so every id is an exact JavaScript number. Capture C6 settled this: Claude, Codex, Antigravity, and Copilot echo 4294967297 and 4294967298 exactly, so ids stay numeric. No id is rewritten, and no id table needs a checkpoint: each member's `Rpc` already checkpoints its `next_id` and `outgoing`.

*Rejected:* one id counter for the connection with a table back to members. It parses and rewrites every line a member writes, and the table becomes connection state that a core restart must restore exactly.

**Routing a line** (`Connection::route(bytes) -> Vec<Routed>`, `Routed { offset, line, key: RouteKey }`):

| The line | `RouteKey` | Goes to |
| --- | --- | --- |
| a response or error with a numeric id | `Response(slot)` | that slot's member; slot 0 is the connection's; an unknown slot is dropped |
| an error with no id | `Nobody` | dropped (the reducer ignores one today) |
| `session/update`, a permission request, `terminal/*`, or `elicitation/create` naming `sessionId` | `Session(id)` | the member that owns the id |
| `$/cancel_request` naming id X | `Cancel(X)` | the member whose `Rpc` waits on X |
| a connection-wide notification | `Nobody` | dropped (ignored today) |
| a line that isn't a JSON-RPC message, or is past `MAX_LINE` | `Everyone` | every member, which counts it as today |

The shell resolves a key against its members with the pure `share::target(&RouteKey, members)`. Each member answers through `AgentSession::owns(&RouteKey) -> bool`: `Session(id)` when the id is its conversation's, an announced subagent's, or a muted replay's subagent's; `Cancel(X)` when its `Rpc` waits on X. A `Session` key that no member owns is dropped, except while a member waits for its `session/new` answer: Copilot sends a new session's `available_commands_update` before the answer, so such lines are kept by the connection (`Connection::hold`, at most `HELD_BYTES`, 1 MiB, each line costing its bytes and 256, the oldest going first) and given to the member whose answer then names the session (`take_held`), or let go once no member waits (`drop_held`). They are memory only: a core restart in that window loses them, which costs the new zone its first commands list until the agent sends another. Claude's updates to a fork before any zone holds the fork are dropped, as today.

**A member's lines are whole.** The shell feeds each routed line to its member as `Input::Stdout(line + b"\n")`, so a member's own `Lines` never holds a partial line. The member records the offset just past it (`AgentSession::stream`).

### 5. The reducer (`acp/reduce/`)

- **`Input::Joined { greeted }`** takes a member from `Phase::Spawning` straight to what `initialize`'s answer leads to today (`session/new`, a continue's choice, `Choosing`). A continue's choice stays today's rule, read from the shared greeting's capabilities. A new zone continuing a conversation sends `session/load` when offered, else `session/resume`. A restart's continue sends `session/resume` when offered, else `session/load`. Neither sends a method the greeting didn't offer. So Copilot, whose `sessionCapabilities` are only `{close, list}` and which answers `session/resume` with `-32601` (capture C7), is always continued with `session/load`. `Input::Spawned` and `Phase::Initializing` go: no member sends `initialize`.
- **`Rpc::rebase(slot)`** moves `next_id` into the slot's range when a member joins a process. It runs on a continue into a new process too. The old process's requests were forgotten at its end, as they are today (`Rpc::forget_managed`).
- **`Output::release: Option<Release>`** replaces `hang_up: bool`, and says why the member lets its process go. `Release::End` comes from a refused start. `Release::Restart` comes from a login restart or a clear's restart fallback. The core decides what each does to the process (decisions 6, 9, 10).
- **`AgentSession::owns`** is decision 4's question.
- **The input room** (decision 12): the shell sets `AgentSession::room` before each step, as it sets `texts` and `images`. A prompt whose line wouldn't fit waits in the slot (`Slot::Waiting`, the turn not running) until a later step has room.
- **The checkpoint** (format 2, amended in place) adds `slot` and `stream`. `Process::lines` stays in it, always empty for a member, so the decoder is unchanged.

### 6. Leaving, and a process's end (`policy::leave`, `policy::process_end`, pure)

**A member leaves** when its session would end its agent today:
- `CLOSE` (Close Zone, `/exit`);
- `KILL`;
- a `kill` client gone past its grace;
- a `Release::End`.

`leave(process, member) -> Leave`:
- **`Close { session }`**: other members remain, and the member holds an ACP session on an agent that offers `close`. The connection sends `session/close` under slot 0, and its answer is ignored.
- **`Forget`**: other members remain, and there is nothing to close.
- **`Warm { until }`**: it was the last member of a joinable shared process. The member's ACP session is closed as for `Close`, and the process stays for `WARM` (decision 7).
- **`EndProcess`**: it was the last member of an exclusive, retired, or adopted process, or of one on a draining holder. The process is hung up as an agent is today (stdin closed, then the group or job ended after the grace).

Then the record is hung up and the session ends as it does today (`EXIT`, unlisted). **Closing a zone, by Close Zone, `/exit`, or closing its tab, ends only that zone's session** (the user's confirmation, 2026-12-15): the other zones on the process keep their agent, conversation, and turn. Stop (`AGENT_CANCEL`, `session/cancel`) is per ACP session and unchanged. `STOP` hangs up every process.

**The process ends** (`EXITED`, or its holder lost). Every member is stepped with `Input::Exited { code, stderr }` or `Input::Lost`, the same code and the same 16 KiB of stderr for each. `end_fate` then keeps or ends each member exactly as today (`EndFate::{Keep, KeepForOwner, Report}`). A continuable member shows Continue conversation. The first Continue starts a new process, and the others' Continues join it (question 4). Only an end Brindle didn't cause (a crash, or the process killed from outside) adds to each member's exit notice "N other zones used this agent process and stopped with it", N the other members at the end (question 7). Nothing shows the sharing while the process runs.

### 7. The process's life

`ProcessLife` is one closed enum: `Starting { spawn }`, `Greeting`, `Ready`, `Warm { until }`, `HungUp`, `Ended`. `retired` is a separate fact, since a retired process is still `Ready`. A member's `Life` stays today's enum. Its `Running { pid }` carries the process's pid, so `LIST` shows every member of a process with the same pid. A member waiting for its process's spawn or greeting is `Starting`, and is hung up as a starting session is.

**Keeping warm (question 6, one rule with the fork's wait).** When the last member leaves a joinable shared process, the process becomes `Warm { until: now + WARM }`, `WARM` 60 s. Any start that would join it by key (decision 2) or by a fork record (decision 8) joins it while warm, and the process becomes `Ready` again. At `until` (a `tick`, `fcis R2`) it is hung up. There is no separate fork wait: a fork's zone opened within the minute joins the warm process like any zone. These processes end at once instead of warming, since nothing could join them:
- an exclusive process (`Alone`): question 3 sends even its forks elsewhere;
- a retired process;
- a process on a draining holder;
- a process whose last member left with a request to it unanswered: a turn running, or a cancel not answered. It may be hung, and a zone opened next should get a fresh process (question 13).

What happens to a warm process at each event:
- **A core restart while warm:** the new core adopts the process entry with no records. An adopted process takes no new zones (question 9), so it has nothing to fork from. A pending fork record alone doesn't keep it, so the core hangs it up at once. A fork continued afterwards starts a new process, and Codex accepts that load because the forking process has ended (`codex-acp-2.14.0-air-fork-load-1.log`).
- **An upgrade while warm:** step-down hangs up warm processes before `GOODBYE` rather than checkpointing them. The new build would adopt them only to end them.
- **A quit while warm,** or a quit that makes processes warm (its zones' `kill` sessions closing): the warm process doesn't count as a session. It doesn't keep the core alive: when the core would exit as unused (`UNUSED_LIMIT`, 5 s with no session or client), it hangs up its warm processes first and exits. It also doesn't show in `LIST`, `STATUS`, or the tray. So after a quit the next launch starts a new process (question 12).
- **`STOP` or `brindle-remote stop`** hangs up warm processes with the rest.

`BRINDLE_TEST_AGENT_WARM_MS` (debug builds, `process R20`) shortens `WARM` for real-role and e2e tests. A case passes it to the core it starts, so no test sets a process-wide variable (`testing R7`).

### 8. Forks continue in their source's process

The fork stays as `agents-air-session-management` decision 5 built it:
1. `session/fork` in the source member.
2. `session/close` of the new ACP session.
3. `AGENT_FORKED` to the asking client.
4. The open-in question.
5. The new zone continues the fork with `SPAWN_AGENT { conversation }`.

What changes: on `AGENT_FORKED` the connection records the fork (`forks: (conversation id, cwd)`, at most 16 a process, oldest dropped, checkpointed with the connection). A shared continuing start that names a recorded conversation joins that process (decision 2) and loads the fork there, so Codex's writer never leaves the process that made it. The record goes once a member joins with it, or with the process. The source closed before the fork's zone opens is decision 7's warm process. Escape at the open-in question costs nothing beyond it.

**With sharing off (question 3, answered: obey the opt-out)** the fork's zone starts its own process, as today, and records no fork. Codex then refuses the load with `-32600` `thread_active_writer` while the source's process runs. The zone shows that refusal exactly as today, through `error_words` on the zone's failed start: "the agent couldn't continue the conversation: Invalid request: This Codex session is in use by another Codex client …", the zone's agent state failed with those words, as a refused continue is today. Nothing new is built for it. The fork stays under Agent Conversations…, and opening it after the source's zone has closed and its process has ended works, since Codex then loads it (the capture above). The behaviour is pinned by a real-role test with the fake agent refusing so, and by the agent-sessions spec.

**Why close and load, not keep the fork open:** the proposal asked for the fork to stay open in the process. Closing it and loading it again in the same process keeps today's tested flow, gives the zone the agent's replay as any continue does, and leaks no open ACP session when Escape opens nothing. **Settled by capture C4:** Claude, Codex, and Antigravity each load a fork in the process that made it, closed first or still open. Fork, close (`{}`), and load all answer with a result. The load replays the history, a prompt in the fork answers, and the source keeps working. Codex gave no `thread_active_writer`, which happens only across processes. Close-then-load is the design. Keeping the fork open also works, so it stays a tested fallback, not a needed one.

### 9. Logins

- **A login demand is per ACP session**, as today: `session/new`'s `-32000` makes that member `LoginRequired`. `authenticate` goes out under the member's slot. When it succeeds, every other member of the process that is `LoginRequired` is stepped `Input::Authenticated`, which starts its session as its own login's success would: one account per process.
- **A terminal login's restart** (`AGENT_RESTART` while a login is needed) retires the process. The member moves to a new process with `Release::Restart`. Members still `LoginRequired` move with it. Members that work stay on the retired process until they leave (question 5).

### 10. A joiner the agent refuses runs alone

When a member's `session/new` (or continue) is refused with anything but `-32000` while other members are on the process, the member is retried once in a new exclusive process, with the notice "the agent couldn't start another conversation in its shared process; it was started on its own". A refusal there fails the start as today. This is the clear's fallback (`agents-clear-rename` decision 3) applied to a join. It keeps a zone working on an agent that serves one session per process, and the notice tells the user to turn sharing off for that profile.

### 11. Backpressure and checkpoints on a shared stream (`process R9`)

- **Pausing:** a shared process's stdout is one stream. `policy::process_paused(members)` pauses it at the holder while any attached member's client is past its high mark, and resumes it once all are under their low marks. Memory stays bounded by the holder's `CORE_QUEUE_HIGH`, as today. A local Brindle attaches every local zone over one connection, so this costs nothing that one slow connection doesn't already cost.
- **Checkpoints:** `CHECKPOINT_AFTER` (512 KiB) counts the process's stream from the lowest offset any member's checkpoint holds. The members holding that offset back are checkpointed, and the process's tail is dropped only up to it (`covers`, decision 14).

### 12. Input to a shared process is bounded (`process R9`, `R1`)

The holder drops stdin past 16 MiB, and two zones' largest prompts (13 MiB each) together pass that. A drop would cut a JSON line in the middle and break the stream for every member. So the connection counts what the core has written to the process (`written`). It also counts what the agent has shown it read (`confirmed`): the end of the line of any request the agent answered, or of a `session/prompt` whose session the agent has since updated. The agent reads its stdin in order, so either proves everything before that line was read.

The room is `PIPE_INPUT_QUEUE_LIMIT − (written − confirmed) − 1 MiB`. A prompt larger than the room waits in its slot (decision 5), and every waiting member is stepped `Tick` when the room grows. Every other line a member writes (answers, cancels, sets) stays far under 1 MiB, which the margin holds. Nothing is held outside a reducer, so a checkpoint never misses bytes the core kept back.

### 13. Faults stay with their unit (`process R3`)

- **A member's step** runs under `catch_unwind` as today. A fault makes that member `Broken`: its lines are dropped from then on, its waiting requests are answered `cancelled`, and the process runs on for the others.
- **A routing fault** (`Connection::route` panicking on a line) is the process's. Every member is stepped `Input::Fault` with "the terminal server's handling of the shared agent process failed". The process is left running until its last member leaves, as a broken agent is today.
- `BRINDLE_TEST_ACP_PANIC` keeps its meaning per member. `BRINDLE_TEST_SHARE_PANIC` (debug builds, `process R20`) injects a routing fault.

### 14. A core restart, a Brindle crash, an upgrade (`process R2`, `R12`)

**What the holder keeps:**
- The process's entry: its stdout tail, stderr ring, and the connection's checkpoint (`BACN`, format 1, always whole). That checkpoint holds the greeting, slots, forks, `written`, `confirmed`, `retired`, `base`, the absolute offset of the tail's first byte, and the line in progress when `base` is past that line's start.
- Each member's record: its own checkpoint, with `slot` and `stream`.

The process's `covers` drops up to the lowest `stream` among its members, always a line's end. Once every member's stored stream reaches the line in progress, the connection checkpoint holds that line (its collected bytes, or an over-long line's length and scan) and `base` moves to the connection's offset, so the tail drops the line's bytes too. While a line in progress grows the tail past `CHECKPOINT_AFTER` since the last connection checkpoint, the members short of the line's start are checkpointed and then the connection with the line. So a line longer than the holder's 1 MiB tail survives a core kill, as it did when each agent was one zone's (amended overnight, 2026-12-15: "Decisions made overnight" 1).

**A core restart** adopts each process entry and the records naming its key:
1. The connection and each member are rebuilt from their checkpoints.
2. The process's tail is fed through `route`. A line goes to a member only when its offset is at or past that member's `stream`. So a turn in flight, waiting permissions, forms, and slots carry over as today.
3. A tail truncated before a member's `stream` steps that member `OutputLost`, as today.
4. A record whose process entry is gone is stepped `Lost`.
5. A process entry with no records is hung up.

The adopted process is retired: new zones start a new process, and forks still join it (question 9). The fork records come back with the connection checkpoint.

**A Brindle crash** changes nothing here: members are ordinary listed sessions, reattached and replayed as today.

**An upgrade** checkpoints every member and connection whole before `GOODBYE`, and hangs up warm processes (decision 7). Holders of the old build drain, so their processes are retired by decision 2, and new zones start on the new build. Every zone open at the upgrade keeps its process until it closes; forks of those zones join that process on the draining holder (decision 3).

**From a pre-change dev build:** an agent pipe session whose meta has no `share` is a dev-build form with no reader (the user's rule). The new core hangs it up with a log line. Its zone shows the session lost and offers to continue the conversation in a new session from the zone's kept conversation (`agents-session-recovery`).

### 15. The opt-out on the wire and in config

- **Config:** an agent profile's `share_process`, a boolean, `true` by default (question 1). It is a config error on a terminal profile, as `terminals` is.
- **Wire** (client protocol 4, amended in place): `SpawnAgent.alone` and `AgentRestart.alone`, `bool`, omitted when false, from `!share_process`. A client of an older build sends neither and shares by default. A core of an older build ignores the field and never shares.
- **Settings:** the agent profile editor gets a "Share agent process" switch beside "Run commands" (question 11).
- **Profile edits:** an edit of command, arguments, environment, `terminals`, or `share_process` reaches agents started afterwards: their key differs, so they start or join another process, and running zones keep theirs (profiles' "Which agents an agent profile's edit reaches").

### 16. Listing and management

Members are listed as agent sessions are today, each with its process's pid. The process entry isn't listed, and `STATUS` counts members, not processes. `brindle-remote kill N` of a member makes it leave (decision 6). `brindle-remote stop` ends everything. The agent's commands (`terminal/create`) stay keyed by member: each is a PTY on the process's holder whose meta names the member's key.

### 17. The remote helper

A remote endpoint's core is the same core: sharing happens on each host by these rules, and the profile's `share_process` travels in the request (question 8). Nothing in the relay changes.

### 18. Wire and state (`process R4`–`R6`, `R15`)

| Format | Change | Versions that meet | Pinned by |
| --- | --- | --- | --- |
| client protocol 4 | `SpawnAgent.alone`, `AgentRestart.alone`, omitted when false | amended in place (unreleased); an older build's core ignores them | new fixtures `spawn-agent-alone`, `agent-restart-alone`; existing fixtures unchanged; fuzz |
| H1 3 | `SPAWN_RECORD` (17, core → holder) `{session, meta}`; `HeldSession.mode` `record`; a record's `ERROR`s | amended in place (unreleased); placed only on holders of the core's build | new holder fixtures for each; `every_message_variant_and_form_appears_in_a_transcript`; fuzz |
| `SessionMeta` | `share: Share::{Process, Member { process }}`, omitted when none | additive; a meta without it reads as today's (and is hung up as a dev-build agent, decision 14) | meta fixtures; `SessionMeta::from_value` tests |
| checkpoint format 2 | a member's `slot` and `stream` | amended in place; a checkpoint without them doesn't restore (no dev-build reader) | `acp::checkpoint` round trips and the restore refusals |
| connection checkpoint | new, `BACN` format 1 | new | its encode, decode, and fuzz tests |
| transcript | no new event; a new notice text | unchanged | — |

### 19. Tests (`testing R1`–`R13`)

- **Unit (pure):**
  - `process_for` over every row of decision 2, including a retired process, a draining holder, a fork record with `Alone`, and two keys differing only in environment;
  - `leave`, `process_end`, `process_paused`;
  - `Connection::route` over each `RouteKey` row, subagent ids, a muted replay's, lines split across reads, and `MAX_LINE`;
  - slot arithmetic at its bounds;
  - the greeting's success and each failure;
  - the room after writes, responses, and session updates;
  - fork records (bound, join) and none for `Alone`;
  - warmth: `Warm { until }` from `leave`, a join while warm, the end at `until`, no warmth for exclusive, retired, adopted, or draining processes, and the core's unused exit hanging warm processes up;
  - `Input::Joined`, `Rpc::rebase`, `Release` from each reducer site, `owns`, `Input::Authenticated`, a prompt waiting for room;
  - the `BACN` codec and the member fields' round trip;
  - the core's adoption plan: which lines reach which member by `stream`.
- **Captures:** each `*-shared-*.log` of "Capture results" replays through a connection and two reducers with no fault (`acp/share.rs`'s test-only replay, beside `reduce/manage_captures.rs`).
- **Protocol:** decision 18's fixtures and fuzz cases.
- **Holder (`remote-agent/tests/holder.rs`):** a record is stored, adopted, hung up, and refused input; a draining holder takes a record and refuses a pipe spawn; the holder stays while only records remain.
- **Real roles (`remote-agent/tests/agents/shared_process.rs`, the fake ACP agent's multi-session steps):**
  - two zones of one key run under one pid, with one `initialize`;
  - different profiles, or `alone`, run apart;
  - overlapping turns, a permission in one, and a cancel in one, each reaching only its zone;
  - closing one sends `session/close` and leaves the other running, and the last close ends the process;
  - a crash: both zones get the exit and stderr, Continue in one starts a process, and Continue in the other joins it;
  - a fork's continue joins its source's process when shared; with `alone` it starts its own, and a fake agent refusing the load as Codex does fails the start with Codex's words;
  - the last close leaves the process warm, a new session within `WARM` joins it, and it ends at `WARM` (shortened by `BRINDLE_TEST_AGENT_WARM_MS`); a core SIGKILLed while warm, an upgrade while warm, and the core's unused exit each end it;
  - a joiner refused runs alone with the notice;
  - a login restart moves the member, and the retired process keeps the other;
  - a core SIGKILLed mid-turn in both zones: the replays hold both whole turns;
  - an upgrade with two members: a new zone starts a new process, and a fork joins the old one;
  - two large prompts at once: both reach the agent whole, one waiting for room;
  - a slow client pauses the process and both resume;
  - `BRINDLE_TEST_ACP_PANIC` in one member leaves the other working;
  - `BRINDLE_TEST_SHARE_PANIC` faults every member.
- **Brindle's models:** `agent_spawn_request` and the restart request carry `alone` from `share_process`; config parsing and the terminal-profile error; the settings editor's `Values.share_process` and its write.
- **Entity (GPUI test window):** the settings switch toggles and saves (beside the "Run commands" tests).
- **E2E:** the fork cases (`agent-fork-message`, `agent-fork-whole`) now run their fork's zone in the source's fake agent process, and their scripts serve both sessions. A new `agent-shared-process` case opens two zones of one profile and checks one pid in `brindle-remote list --json` (a hermetic server directory) and that `/exit` in one leaves the other answering. No lower test runs two zones through `main`, the window, the client, and a real core (`testing R13`, `R19`). Every e2e case that opens two agent zones of one profile is audited for a script that assumed two processes.
- **Manual (`docs/manual-checks/README.md`):** real Claude and Codex with two zones, overlapping turns, and a fork that Codex continues; a real crash (killing the adapter) with two zones.

## Design system

| Part | Follows (pinned reference, `ui/README.md` "Reference") | Differences |
| --- | --- | --- |
| "Share agent process" switch with its note, in the agent profile editor | Switch, https://ui.shadcn.com/docs/components/switch, laid out as the "Run commands" row (`settings-agent-profiles` decision) | the note is the switch's label, as "Run commands"' is: an existing constraint (no `Field`), nothing new |
| The exit notice naming the other zones | a conversation Marker, https://ui.shadcn.com/docs/ai-elements/radix/chat (`Marker::icon`, approved gap G4) | none: an existing notice with new words |

No gap to approve. The switch's words are question 11's answer.

## Capture requests

Real agents can't run here. The brindle-windows session ran these on 2026-12-15 (results below) with `scripts/capture_shared.py`, through `scripts/capture-clear-rename.py --mode shared --label NAME --only SCENARIO` (task 1.1), in throwaway directories. Each log goes to `remote-agent/tests/fixtures/acp/<agent>-<version>-shared-<name>.log`, scrubbed as the existing logs are (the user's name `user`, emails `user@example.com`, Claude's Remote Control links `session_REDACTED`). No subagent runs a real agent. The agents are claude-agent-acp ≥ 0.117, codex-acp ≥ 2.14, Copilot ≥ 1.0.124, and Antigravity ≥ 1.5.27 unless noted.

1. **C1 `overlap`** (all four): `session/new` A and B in two directories, then a prompt in A that runs about 20 s ("Run `ping -n 20 127.0.0.1`"), and a short prompt in B while A runs. Record the interleaving, that every update names its session, and both `stopReason`s.
2. **C2 `permission`** (Claude, Codex): as C1, with A's prompt asking for a file write in default mode. Answer A's permission request while B streams. Record that the request names A and that B is unaffected.
3. **C3 `cancel`** (all four): as C1, then `session/cancel` of A mid-turn. Record that A ends `cancelled` and B finishes normally.
4. **C4 `fork-here`** (Claude, Codex, Antigravity): a prompt in A, `session/fork` of A, `session/close` of the fork, then `session/load` of the fork on the same connection and a prompt in it. Repeat without the close (`-open`), loading the open fork. Record each answer (Codex's `thread_active_writer` or none), the replay, and the prompt's answer. Decision 8 depends on this.
5. **C5 `cwd`** (all four): start the process in directory P, `session/new` in directory Q, and ask "Run `cd` and print the current directory" (Windows `cd`). Put an `AGENTS.md` or `CLAUDE.md` in Q saying "Answer in French" and check the answer follows it. Record the tool call's cwd. The directory is left out of the process key on this evidence.
6. **C6 `ids`** (all four): `initialize` with id 1, then `session/new` with id 4294967297 (2^32 + 1) and a prompt with id 4294967298. Record the answers' ids exactly. If an agent mangles them, decision 4 moves to string ids `"S:N"`, which C6 then repeats.
7. **C7 `continue-here`** (all four): end a conversation X's process, start a new one with `session/new` A, then `session/load` X (and `session/resume` X, `-resume`) on the same connection, and a prompt in each. Record that both work side by side.
8. **C8 `close-busy`** (Claude, Codex): as C1, then `session/close` of A while B's turn runs. Record that B finishes and A's updates stop.

### Capture results (2026-12-15)

The brindle-windows session ran these against claude-agent-acp 0.117.1, codex-acp 2.14.0, Antigravity 1.5.27, and Copilot CLI 1.0.127 (`copilot --acp --model auto`). These are its reports; they were not rerun here. There are 42 logs, `remote-agent/tests/fixtures/acp/*-shared-*.log` (34 from the first three agents and 8 from Copilot), arriving on branch `capture/agents-shared-process` after 18:00. Every agent passed every scenario it was asked for. The one exception is Copilot's `session/resume`, which it doesn't offer.

- **C1 `overlap`:** the turns interleave, every update names its session, and both turns end `end_turn`.
- **C2 `permission`** (Claude, Codex): the request names A and is answered while B streams; B is unaffected.
- **C3 `cancel`:** A ends `cancelled`, and B finishes normally.
- **C4 `fork-here`:** all three load a fork in the process that made it, closed first or open. Fork, close (`{}`), and load all answer with a result, the load replays the history, a prompt in the fork answers, and A still works. No `thread_active_writer`. This settles decision 8: close, then load.
- **C5 `cwd`:**
  - All three answered in French, following Q's `AGENTS.md` or `CLAUDE.md`.
  - Antigravity printed Q.
  - Claude's bare `cd` went home (its shell is bash), and it reports no cwd on its tool calls.
  - Codex reports `_meta.terminal_info.cwd`, and Guardian reports `rawInput.action.cwd`, each the session's own directory.
  - The directory stays out of the key (decision 2).
- **C6 `ids`:** 4294967297 and 4294967298 are echoed exactly by all three, so ids stay `slot × 2^32 + n` numbers (decision 4).
- **C7 `continue-here`:** `session/load` and `session/resume` of X beside a new A both work, and each answers its prompt.
- **C8 `close-busy`** (Claude, Codex): the close answers `{}`, A's prompt ends `cancelled`, B finishes, and A sends no updates after the close.
- **Copilot CLI 1.0.127** was asked C1, C3, and C5–C7. It wasn't asked C2, C4, or C8. Its results:
  - **C1:** the turns interleave, every update names its session, both end `end_turn`, and the permission request (id 0) names A.
  - **C3:** A ends `cancelled`, and B ends `end_turn`.
  - **C5:** the tool call reports `rawOutput.contents.cwd` = Q. In C1, each session reports its own directory. The French check couldn't be judged, because pwsh's bare `cd` went home.
  - **C6:** ids 1, 4294967297, and 4294967298 are preserved.
  - **C7:** `session/load` of X works beside a new A. `session/resume` (`-resume`) is answered `-32601` Method not found, since its `sessionCapabilities` are only `{close, list}`, and A is unaffected. Brindle never sends it to Copilot: a continue sends only a method the greeting offered (decision 5, `Input::Joined`).

## Risks / Trade-offs

- [A crash of the shared process takes every zone on it down] → each zone keeps its log and shows Continue. The exit notice says how many zones the process served. `share_process = false` runs a profile alone. No cap (question 2, answered).
- [An agent mishandles concurrent sessions] → C1–C3 and C8 show Claude, Codex, and Antigravity handling them. C1 and C3 show Copilot handling them; its C2 and C8 weren't captured. Other agents are untested. For those, a joiner the agent refuses runs alone (decision 10), and the opt-out is per profile.
- [An agent reads project settings from its process's directory, not the session's `cwd`] → C5 shows all four working in the session's directory. Copilot reports `rawOutput.contents.cwd` = Q, but its French check went unjudged. Should a later agent not, its key gains the directory (a one-line change in `ProcessKey`), and zones in different directories stop sharing for it.
- [One slow client stalls every member's output] → a local Brindle uses one connection for every zone, so this costs no more than today. A remote zone and a local zone never share a process (different hosts).
- [A prompt waits for room with no turn running] → only when two very large prompts (images) meet. It is shown as waiting in the slot and goes once the agent reads the other.
- [A hung process hangs every zone on it, and a new zone of the profile joins it] → no hang detection (non-goal). Closing its zones ends it after the warm minute (or `brindle-remote stop` at once), and a stuck profile can be opened with sharing off. The user chose no "Restart Agent Process" action (question 7). Keeping warm would let a new zone join a hung process after its zones were closed to escape it; so such a process isn't kept warm (question 13).
- [Several zones share one account] → inherent in one process. A profile per account keeps them apart, since the profile name is in the key.
- [Adopted processes take no new zones, so a core restart or upgrade means one more process for a while] → the old ones end as their zones close (question 9).
- [Codex's writer guard breaks a fork for a profile with sharing turned off (question 3, the user's answer)] → the zone shows Codex's refusal in its words, as today. Turning sharing on for the profile fixes it, and so does opening the fork once the source's zone has closed and its process has ended. No upstream report (question 10).
- [A warm process holds an idle adapter's memory for a minute after the last zone] → the user's choice (question 6). It ends at once wherever no zone could join it, and a quit doesn't keep it.
- [A dev-build agent session from before this change is hung up at the upgrade] → its zone offers to continue in a new session. The user's rule for unshipped formats.
- [The e2e and real-role tests that open two agent zones of one profile change meaning] → tasks 4.12 and 6.3 audit them, and a test that needs two processes sets `alone` (or `share_process = false`).

## Migration Plan

1. The captures are done (2026-12-15): C1–C8 for Claude, Codex, and Antigravity, and C1, C3, and C5–C7 for Copilot. Their 42 logs merge from branch `capture/agents-shared-process` before task group 2 replays them.
2. Task groups 1 to 7 build in order, each with its tests and docs.
3. Installing the build hangs up dev-build agent sessions at the core's upgrade (decision 14), and their zones offer to continue.
4. Rollback is a revert. An older build's core meeting a holder with records can't decode `mode: record`. That is the unshipped-format risk the user accepted for dev builds, and holders of another build drain.

## Questions for the user

Asked in blocking order; the user answered all eleven on 2026-12-15. **UX** marks a user-facing call.

1. **Scope: who shares by default** (decisions 2, 15). *Recommended:* every agent profile shares, with the per-profile opt-out `share_process = false`. *Alternatives:* opt-in per profile; or a built-in list of agents known to cope. **Answered (2026-12-15): as recommended.**
2. **Blast radius: a cap on sessions per process** (decision 2). *Recommended:* no cap. *Alternative:* a cap (say 8). **Answered (2026-12-15): as recommended, no cap.**
3. **A fork when sharing is off** (decisions 2, 8). *Recommended:* a fork's zone always joins its source's process while it runs, since only that works with Codex. *Alternative:* obey `share_process = false`. **Answered (2026-12-15): the alternative.** With sharing off a fork's zone gets its own process as today, and a Codex fork then fails in that profile, its refusal shown in the zone as today (decision 8).
4. **UX: restart after a crash** (decision 6). *Recommended:* each zone continues on demand, the first starting a new process and the rest joining it. *Alternatives:* one Continue continues every zone; or all restart on their own. **Answered (2026-12-15): as recommended.**
5. **UX: a login's restart** (decision 9). *Recommended:* the logging-in zone, and others waiting for a login, move to a new process; working zones keep the old one. *Alternative:* restart the whole process. **Answered (2026-12-15): as recommended.**
6. **Process lifetime** (decision 7). *Recommended:* end the process when its last zone closes. *Alternative:* keep it warm about 60 s. **Answered (2026-12-15): the alternative.** The process stays about 60 s after its last zone closes, so a zone opened soon after joins it; one rule with the fork's wait (decision 7), with a core restart, an upgrade, and a quit while warm covered there.
7. **UX: what shows that an agent is shared** (decision 6). *Recommended:* nothing while it runs; at a crash each zone's exit notice adds "N other zones used this agent process and stopped with it". **Answered (2026-12-15): as recommended**, the notice only when the process itself crashes or is killed. The user confirmed that closing a zone or `/exit` ends only that zone's session.
8. **The remote helper** (decision 17). *Recommended:* the same rules on its host. **Answered (2026-12-15): as recommended.**
9. **Processes a core adopted** (decisions 2, 14). *Recommended:* they take forks of their zones but no new zones, so no key digest is stored. **Answered (2026-12-15): as recommended.** Meeting answer 6: an adopted warm process has no zones to fork from, so the new core hangs it up at once (decision 7).
10. **Codex upstream** (proposal). *Recommended:* report the writer issue to codex-acp. **Answered (2026-12-15): don't report.** It is dropped.
11. **UX: the settings switch** (decision 15). *Recommended:* a "Share agent process" switch beside "Run commands", with the note "Zones of this profile use one agent process; a crash stops them all". **Answered (2026-12-15): as recommended.**

The answers raised two more questions, which the user also answered on 2026-12-15:

12. **A quit while a process is warm** (decision 7). *Recommended:* a warm process doesn't keep the core alive. The core still exits 5 s after its last session and client, hanging warm processes up, so a launch after a quit starts a new process. *Alternative:* the core waits out the warm minute before exiting. **Answered (2026-12-15): as recommended.** A warm process ends with the quit.
13. **A hung process going warm** (decisions 6, 7). *Recommended:* a process whose last member left with a request to it unanswered (a turn running, or a cancel unanswered) ends at once instead of warming. *Alternative:* every joinable process warms. **Answered (2026-12-15): as recommended.**

## Decisions made overnight (2026-12-15 to 16)

The user was away and asked for decisions by best judgement, logged for review.

1. **The line in progress goes in the connection checkpoint** (decision 14). Decision 14 first kept no partial line in `BACN`, so a line longer than the holder's 1 MiB tail that a core kill cut was lost, and two tests from `agents-bounds-no-silent-loss` and `agents-checkpoint-deltas` failed. Chosen: `BACN` (format 1, unreleased, amended in place) gains a state length after its header, `lines` in its state, and the collected bytes after the state, held only when `base` is the connection's offset. Rejected: accepting `OutputLost` for such a line and rewriting the tests, since no silent loss was a priority the user set in `agents-bounds-no-silent-loss`. The checkpoint stays whole, so each one during a long line writes the line again (about 4 MiB on average for an 8 MiB line, every 512 KiB); `agents-checkpoint-partial-line` may append those bytes instead. `CONNECTION_CHECKPOINT` grows by `MAX_LINE` + 1 and the scan, to about 25 MiB, and its assertion becomes a third of `MAX_CHECKPOINT_LEN` (a quarter no longer holds). The two tests now find the line's bytes in the process's checkpoint, not the member's.
2. **Members are checkpointed with a delta while a long line arrives.** For the connection's `base` to pass a line still arriving, each member whose checkpoint is behind the line's start is checkpointed first, with `AgentCheckpoint::Stepped(None)` (an appended segment), not `StepDown` (whole). Rejected: a whole checkpoint per member every 512 KiB of a long line, which `agents-checkpoint-deltas` exists to avoid.
3. **Each zone's agent is its own in the e2e cases about one zone.** A case that launches Brindle several times in one server directory, or splits an agent zone, with a one-session fake agent script sets `share_process = false`, so a later launch within the warm minute doesn't join the earlier fake agent whose script is spent. The fork cases instead serve the fork in the source's process (`expect-in`, `respond-in`, and a replayed `Forked here` marker), and `agent-shared-process` runs two zones on one process. Rejected: shortening the warm minute in each case, which would leave the cases depending on timing.
4. **The settings dump gains `share=on|off|-`** after a profile row's options, `-` for a terminal profile, so the e2e and window tests read the switch's value.

After the architecture review (2026-12-16):

5. **Early lines for a new session are bounded in bytes** (decision 4, `process R9`): `HELD_BYTES`, 1 MiB, each line costing its bytes and 256, the oldest going first, in place of 64 lines of up to 8 MiB each. Memory only: keeping them across a core restart would add up to 1 MiB to every connection checkpoint for a window of a fraction of a second, and losing them costs a new zone its first commands list.
6. **An unreadable connection checkpoint stops the process** (`railway R1`): each member is stepped `Input::Lost` saying the process's checkpoint couldn't be read, and the process is hung up, not fed, written to, or greeted. Rejected: each member's own unreadable-checkpoint outcome (`Broken`, `NOT_RESTORED`), since the members' own checkpoints read and their conversations may still be continued.
7. **A process with no slot left retires itself** (`Connection::join`), and the joiner starts a process of its own. Rejected: a placement fallback in `process_for`, which would need the slot count in every view for a case past 2^21 joins.
8. **A record whose process is gone is lost before adoption** (`types R7`): its record is hung up with a log line, and it never becomes a session, so no pid is made up. Its owner isn't told it was lost, as it was through `session_lost` before; its next reattach finds it gone.
9. **One `Restart::{Login, Clear, Alone}`** carried by `Phase::Restarting` (checkpointed as `restart`; a state with none reads as its start says) and `Release::Restart`, mapped by `policy::processes::restart_plan`. A login's restart whose start was a clear is `Clear`, as the shell treated it before. The `alone_retry` flag goes: the retry's process is exclusive, so no other session shares it and a second refusal fails the start.
10. **The "first member answers" rule is `share::answering`**, which the shell calls for `Target::Everyone` after filtering an adopted tail's members, rather than part of `share::target`, so that filter applies first.
11. **A member that leaves before its own adoption finishes** leaves closing nothing, counted as having a request unanswered, so a process it leaves last ends rather than warming.
12. **The settings dialog's two switch rows** ("Run commands", "Share agent process") are brindle-ui's horizontal `Field` with a `FieldDescription`; a click on the note no longer toggles the switch. The rest of `src/settings_dialog/profiles.rs` still sets its own styling (28 calls), so the view stays on `design R5`'s exception list.

## Open Questions

None.
