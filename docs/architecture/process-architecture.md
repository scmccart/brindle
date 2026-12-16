# Process architecture

How Brindle splits into processes and threads, how they talk, and how they survive crashes, upgrades and version skew. It governs the terminal server (`remote-agent/`), its protocols (`remote-protocol/`), Brindle's client (`src/server/`), the relay to remote endpoints, the single-instance lock (`src/instance.rs`), the event path into GPUI (`src/terminal/`), and the config and state files. Code review enforces the **Rules** section; reviewers cite rules by number (`process R5`).

## Why

A terminal holds work the user can't get back: running programs and their screens. A Windows pseudoconsole can't move to another process, so whatever owns it must outlive every upgrade above it. Brindle, the server core and the holders are also built and upgraded separately, on this machine and on remote hosts, so an old and a new version meet on every upgrade. Each rule here exists because the opposite once lost sessions, froze a window or broke a mixed-version pair.

## The idea

- **State lives where it survives; risk lives where it can restart.** The holder owns PTYs and keeps bytes it doesn't interpret. The server core holds the parser, the protocol and the policy, and rebuilds itself from the holder's bytes.
- **Every boundary between versions is an explicit, negotiated protocol**, pinned byte for byte.
- **One thread per role on a readiness loop**, with bounded queues, and a UI thread that never waits.

```rust
// The holder keeps, per session, what it doesn't interpret: the core's last
// checkpoint and the raw output since. A new core feeds a fresh emulator both.
struct Held { meta: serde_json::Value, checkpoint: Vec<u8>, tail: Vec<u8> }
```

## Idioms

**Additive fields** keep existing encodings byte for byte:

```rust
#[derive(Serialize, Deserialize)]
pub struct Exit {
    pub session: u64,
    pub code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost: Option<LostReason>,
}
```

**Negotiation** picks the highest common version: `negotiate(offered, supported) -> Result<u32, NegotiationError>`. A new message type is a new version, sent only on connections that negotiated it (`PROCESS` on 2, `SET_LAYOUT` on 3).

**Chunking:** `CHECKPOINT_BEGIN`, 64 KiB `CHECKPOINT_CHUNK`s, `CHECKPOINT_END { covers }`. The receiver replaces its copy only on `END`, and drops only the `covers` tail bytes, since more output may be in flight.

**Ordering by counting, not acknowledging:** a replay waits until the session's last `SET_META` is in its holder's connection (`Session::storing`, a count of bytes written), instead of a new ack message that would need a version bump.

**Single instance:**

```rust
let Some(lock) = Lock::acquire(&dir.join("core.lock"))? else {
    return Ok(ExitCode::SUCCESS);       // lost the race: the starter connects to the winner
};
// …bind, then one ready byte; the starter counts the role ready only on exactly that byte.
```

**Graceful close:** flush the whole queue, shut down the write side, read to the peer's end within a bound, handling every frame already read.

**Threads to one UI task:** readers parse under the lock order and send events on a channel through the zone gate (`zone_feed/events.rs`), which merges wakeups and titles at the source and drops side events past its marks; the task paces bursts (`zone_feed/pace.rs`'s `step`) and drains for at most `pace::BUDGET`.

## How it applies here

| Process or thread | Owns | Rules that bind it most |
| --- | --- | --- |
| holder (`brindle-remote hold`) | PTYs and pseudoconsoles, pipe sessions (a program on plain pipes, with a 16 KiB ring of its stderr), records (`SPAWN_RECORD`: a meta and a checkpoint with no program, a shared agent process's members, which a draining holder still takes), programs, each session's meta, checkpoint (a whole one and the segments appended to it, bytes it doesn't read) and tail | R1, R9, R10 |
| server core (`brindle-remote serve`) | an `Emulator` per terminal session, an ACP client per agent session (`acp::reduce` and its log), the client protocol (`brindle-remote-protocol`) and the transcript events it carries (`brindle-transcript`), policy | R2, R3, R4–R8, R12, R19 |
| relay (`brindle-remote relay`; Linux only: built under `target_os = "linux"`, and refused with "relay runs only on Linux" on every other platform, macOS included) | one endpoint's link, copied by frame | R7, R18 |
| Brindle's connection threads (`src/server/client/`) | one reader and one writer per endpoint | R13, R14, R18 |
| Brindle's UI thread | entities, painting | R13, R14, R16 |
| the instance (`src/instance.rs`) | `session.lock`, the launch socket | R11 |
| the background indicator (`brindle --tray`, `src/tray/`; one per server directory, started detached by Brindle when a local zone opens; OpenSpec change `server-tray-indicator`) | `tray.lock` and `tray.log` in the server directory, the icon or Linux's fallback notification, one connect-only listing connection (`server::client::Lister`: `LIST`, `KILL`, `STOP`, no session of its own), its poll thread and one-slot mailbox | R11, R13, R16, R17 |

Protocols: client protocol versions 1–4 (4 adds agent sessions: `SPAWN_AGENT`, the `AGENT_*` commands, `TRANSCRIPT`, whose events are frozen per version, and the log's pages: `ATTACH.page`, `AGENT_FETCH` and `AGENT_PAGE`, and `SPAWN_AGENT`'s and `AGENT_RESTART`'s `alone`, which asks for an agent process no other session shares (OpenSpec change `agents-shared-process`); Brindle offers 1–4) and core↔holder H1 at versions 1–3 (3 adds pipe sessions: `SPAWN_PIPES`, `STDERR_TAIL`, `HeldSession.mode`, and `CHECKPOINT_APPEND`, which adds a segment to the stored checkpoint by length alone; and records, `SPAWN_RECORD` and `mode: record`, a session of a meta and a checkpoint with no program, which a shared agent process's members are, each meta's `share` naming the process or a member of it), both in `remote-protocol/src/{client,holder,wire,version}.rs`; the relay's frames in `relay.rs`. Files read across versions: `config.toml`, `session.toml`, the layout blob stored in a session's meta, and an agent session's checkpoint (`acp::checkpoint`, the `BACP` header with format 2, a base and segments; format 1 is still read; a format a core can't read is adopted as a conversation that could not be restored). What the core knows of a holder's stored checkpoint (`Stored`) and the events since (`unsaved`) live in its memory only: a new core starts from what the holder stores and writes whole first (R2).

## Rules

- **R1.** The holder MUST stay small and change rarely. It parses nothing and has no policy; what it stores (`meta`, checkpoint, tail) is opaque bytes the server core owns. A record (`SPAWN_RECORD`, OpenSpec change `agents-shared-process`) is that storage alone, with no program, no stream, and no policy: the holder refuses a record's program messages, forgets it on `HANGUP`, and takes it while draining only because it starts nothing (the drain rule refuses program spawns). Each feature added to it is one that can kill every session, and a holder is never replaced while it has sessions.
- **R2.** The server core MUST be restartable without losing a session. It checkpoints into the holders, sends `SET_META` on every owner or policy change, and a new core adopts what the holders have. A change that keeps session state only in the core's memory must say what a core restart does to it.
- **R3.** Faults MUST be confined to their unit. The core's per-session feed runs under `catch_unwind` and marks that emulator broken; the session keeps forwarding and the rest keep running. An agent session's `step` runs under it too, and a panic or a `FoldError` fails only that session's ACP handling (`AgentState::Failed`, prompts refused, the agent left running until the session is closed). The holder handles each message from its core under `catch_unwind` too, and answers a failure for that message's unit: `SPAWN_FAILED` for a `SPAWN`, an `ERROR` for its session (dropping a checkpoint it was assembling) or for the holder, while the sessions and the connection carry on. A new per-session, per-client or per-endpoint call that handles outside data gets the same guard or a reason it can't panic.
- **R4.** Every message format between processes or versions MUST be versioned and negotiated per connection (`HELLO` offers a range, `WELCOME` picks). A process speaks every version up to its own, so mixed fleets work during an upgrade.
- **R5.** Within a version, changes MUST be additive: new JSON fields are optional with defaults and omitted when unset, so existing encodings stay byte for byte. A new message type or a changed meaning is a new version, sent only on connections that negotiated it. A format that has shipped is frozen.
- **R6.** Every encoding MUST be pinned by a transcript test and every decoder fuzzed (`fuzz.rs`). Encodings are deterministic: sort the keys of free-form maps. The message modules (`client`, `holder`, `wire`, `version`, `relay`) are codecs only, with no IO, clock or thread.
- **R7.** Frames MUST be bounded and self-describing (type, big-endian length, payload), with a limit per kind (`MAX_LAYOUT`, 16 MiB of unread frames from a dead peer). Large payloads are chunked. On a stream that can carry noise first (a shell's output over SSH), the sender writes the frame marker and the reader skips up to a bound until it sees it.
- **R8.** Each server role MUST run one thread on a level-triggered readiness loop, and handlers MUST read and write through a source's owner, never through the handle the `Source` wraps, so the Windows loop can do the IO itself. The role's logic names no platform type (`ports R5`). One exception is stated here (OpenSpec change `agents-file-mentions`): the server core may run bounded worker threads for work that would block its loop on the file system, a client's file search of an agent session's directory, or a directory lookup (OpenSpec change `agents-directory-picker`: a client's check of paths and listing of one directory's folders, the same pure `core/dirs.rs` over `std::fs`) (`server/core/finder.rs`), or a read of an agent's own files beside it (OpenSpec change `agents-usage-codex`: Codex's rollout of the session, found by the pure `agent_files::codex` within `DIR_ENTRIES` names and `READ_TIME` and read at most 1 MiB from its end; and Copilot's event log, OpenSpec change `agents-usage-copilot`: the session's one `events.jsonl`, read forward from where the last read stopped in 1 MiB chunks, at most `MAX_READ` (64 MiB) and until `READ_TIME` after a chunk, a read that stops short going on as the session's next; and Claude's transcript, OpenSpec change `agents-usage-ledger`: the session's one `<id>.jsonl` in the folder its working directory names, else looked for in `projects/` within `DIR_ENTRIES` names and `READ_TIME`, read forward on the same cursor and bounds as Copilot's; `server/core/agent_files.rs`, on the same places, waiting for one when all are taken), or a save of the usage ledger (OpenSpec change `agents-usage-ledger`: the bytes encoded on the loop, at most `MAX_LEDGER` (16 MiB), written to a temporary file beside the ledger and renamed over it, one save at a time and at most one start per `SAVE_EVERY` (1 s); `server/core/usage.rs`, on the same places, waiting for one when all are taken; the exit's last save runs on the loop, waiting at most `SAVE_WAIT` (5 s) for a save still running). Each touches no source, takes values in, sends one value back on a channel and wakes the loop through its `Waker`; at most `MAX_SEARCHES` (4) run at once, lookups, searches, reads and saves together, each bounded in time (`SEARCH_TIME`, `LOOKUP_TIME`, `READ_TIME`; a save by its size alone, since a write isn't cut short) and work (`SEARCH_ENTRIES`, `DIR_ENTRIES`, `MAX_READ`, `MAX_LEDGER`), under `catch_unwind` (R3). A worker whose run schedules its own successor (Copilot's read that is behind) MUST make progress in each run or stop, so the chain is bounded too, not only each run. A reader of an agent's files MUST refuse a file that isn't a regular file before opening it: an open of a FIFO blocks until a writer comes, past any time bound. Each new kind of worker names its own time and work bounds here. The exception ends if the walk moves into the loop with non-blocking directory reads.
- **R9.** Every queue between a producer and a slower consumer MUST have a high and a low mark (a client's queue: `PAUSE` past 1 MiB, `RESUME` under 256 KiB, and the client's own requests left unread over the same marks, `policy::takes_frames`, handled in order once under them, a client that is gone excepted; the holder's queue to its core: no PTY read from `CORE_QUEUE_HIGH`, 8 MiB, until under `CORE_QUEUE_LOW`, 2 MiB; a pipe's writes: `WRITE_MARK`; a Brindle session's input: its `InputBudget`, 4 MiB / 1 MiB; a zone's events to the UI task: its `EventGate` (`src/zone_feed/events.rs`), 2048 / 512 waiting (for terminals, plus `agent::sink::Sink`'s `EventGate`, at most one merged `Changed` waiting, since the zone takes every change from the shared fold at once, and life events only, which the gate always queues and which are bounded by the session's one lifetime, its link's drops and replays, and one answer per request its zone sent). An agent session's queues have the same marks or a fixed bound: its stdout reaches the core through the holder's `CORE_QUEUE_HIGH`/`LOW`, so the agent blocks on its write, and its `TRANSCRIPT`s reach a client through the client's queue marks, past which the core `PAUSE`s that session's reads; prompts are one in flight and one in the queue slot (waiting or held), 256 KiB each, a third refused; pending permission requests at most 16 (`MAX_PENDING_PERMISSIONS`), one past it answered `cancelled`; the core's writes to the agent's stdin stay far under the holder's 4 MiB input cap (one prompt at a time and small answers); its stderr is a fixed 16 KiB ring; one line at most 8 MiB (`MAX_LINE`), dropped to its end with a notice past it; and the log 16 MiB encoded (`LOG_LIMIT`), its oldest entries trimmed. A program blocks on output rather than losing it, and memory stays bounded. A reaped pipe session is the one reader past its marks: once its program has exited, the holder reads its stdout past the core's pause and the queue marks, up to `DRAIN_PAST_HOLD` (1 MiB, the most an exited program can leave in its pipe), so an agent's last messages reach the core before its exit, and a process it left writing to the pipe adds at most that much. Input is the exception: the holder drops a session's input past its 4 MiB cap with an `ERROR`, lossy by design, because Brindle's own input budget in front of it is the same size and refuses first. That budget counts a session's input from when Brindle takes it (while the session starts, and while its link is down or slow) until the connection's writer has written or skipped it; a call is taken whole while less than 4 MiB waits, refused past it until less than 1 MiB waits, and the first refusal of each crossing puts one dim line in the tab. Resizes, closes, detaches and the other control messages are never refused. The event gate merges wakeups, titles, foreground reports and clipboard writes at the source, always queues life events, and drops side events (bells, notifications, status reports, query replies) past its high mark until under its low one, then says how many at `warn` and resets the status records if any were status reports.
- **R10.** Closes MUST be graceful: send the whole queue, shut down the write side, read to the peer's end within a bound. Everything already read is handled before a read or write error is acted on, so a `DETACH` sent just before a quit still counts.
- **R11.** A single instance MUST be an OS lock held for the process's life (`flock`, `LockFileEx`, taken without blocking), and a start race MUST leave both starters succeeding: the loser exits 0 and its starter connects to the winner. A role signals readiness with one byte once it is listening.
- **R12.** Upgrades MUST be decided by the client with the newer build. The running core only vets it (`check`) and steps down after checkpointing; holders of another build drain and exit when empty. A supervisor restarts a dead peer from its own image with backoff (3 s to 60 s). A wrong winner is tolerated when the next newer client steps it down again.
- **R13.** The UI thread MUST NOT block. `Terminal::spawn`, `Session::start` and `Session::attach` return at once and queue input; connecting, starting and upgrading happen on their own thread. Events reach GPUI on a channel, merged at the source and paced: on Windows a task that wakes without pause starves `WM_PAINT` and `WM_QUIT`.
- **R14.** Locks MUST be taken in the stated order, parser → term (`lock_unfair` while holding the parser) → marks. A zone's event gate (`EventGate`, `src/zone_feed/events.rs`) is a leaf: alacritty sends events mid-parse, so it is taken under the parser and term locks, and nothing is taken under it. `render` and `prepaint` MUST stay free of IO, heavy allocation and lock contention: GPUI 0.2.2 re-renders the whole window on any `cx.notify()`.
- **R15.** Files read by more than one version MUST load across them. Unknown config keys are rejected so typos fail loudly; a removed key stays as a field that is parsed, warned about and ignored; an old state-file variant maps to a skip variant; a bad config falls back to defaults and shows why. Writes go through a temporary file and a rename and change only the keys they concern.
- **R16.** What a quit must do MUST be done explicitly (`Workspace::quit` → `Terminal::quit_with`), never in a `Drop`. On Windows a dropped window's state outlives `App::shutdown` and its drops never run. Quit waits a bounded time (`QUIT_FLUSH`) for queued `DETACH`es and `CLOSE`s to be written.
- **R17.** There MUST be one path for a tab with a program: a session of a terminal server, local or remote. No in-process PTY fallback and no switch that turns the server off; a server problem is shown in the tab (`railway R6`), not hidden by a second backend.
- **R18.** Peer liveness MUST be stamped on the reader thread, which drops heartbeats itself. Never measure it where output is copied: a slow client blocks that path and healthy peers' frames go unread.
- **R19.** The server core MUST NOT answer a terminal's queries. Its emulator's listener drops every event but title changes; the attached client answers. Two answerers would reply twice. An agent session is the other way round: the core is the agent's only ACP client and clients never see ACP, but a permission, and an answer to the agent's form, is still a person's to give. The core matches responses to its `initialize`, `session/new` and `session/prompt` by id, reduces `session/update`s into transcript events, records a `$/cancel_request` for a waiting permission request as cancelled and answers it so (a waiting form as withdrawn, answered `cancel`), and runs the commands of the `terminal/*` requests when it offered `terminal` (OpenSpec change `agents-client-terminals`). Each command is a PTY session on the agent's own holder that no client sees, and the core answers each request from its reducer's state, a wait once the command exits. It offers form elicitation alone (OpenSpec change `agents-form-elicitation`): an `elicitation/create` in URL mode or a mode it doesn't know is answered `-32602`, one scoped to a request `-32601`, and one whose params don't read `-32602` with a notice. It answers every other request `-32601`, since it offered none: `fs/*`, `terminal/*` when not offered, and extensions. It ignores other notifications. It MUST NOT answer a `session/request_permission` or a session's form-mode `elicitation/create` on its own: the request waits, with no timeout and with no client attached, for the attached client's `AGENT_PERMISSION` or `AGENT_REPLY` (a form Brindle can't show whole is declined at once, with a notice), and is answered `cancelled` (a form `cancel`) only after a cancel, past the cap of 16 for both kinds together, when its entry is trimmed, when the agent offered no option Brindle can show, or when the session's ACP handling has failed and the agent runs on. When the agent's process ends, or is hung up to be started again (a continue, or a login's restart), a waiting permission or form is recorded cancelled in the same step and answered to no one, since no process is left to read the answer. The turn the agent runs on its own after a late answer, with no prompt out, is told by the agent's own status updates, never by a timer, and a stop during it sends `session/cancel`.
- **R20.** A test-only switch MUST be an environment variable named `BRINDLE_TEST_…`, and one that injects a fault MUST exist only in debug builds (`BRINDLE_TEST_FEED_PANIC`; `BRINDLE_TEST_ACP_PANIC` before an agent step, `BRINDLE_TEST_ACP_PANIC_LATE` after a step that applied events), and each binary lists the ones it honours with `--list-fault-switches`, so a test tells a missing switch from a broken feature.
- **R21.** The six workspace crates MUST share one version: Brindle matches its helper by version. Versions are moved by release-please alone.

## Anti-patterns

- **A feature added to the holder because the data is already there.** Instead: the core interprets; the holder stores bytes (R1).
- **A new required JSON field, or a reordered one.** Instead: optional, defaulted, omitted when unset; older transcripts must still pass unchanged (R5).
- **A new message sent to every peer.** Instead: a new version, sent only where negotiated (R4, R5).
- **An ack message to prove an ordering the transport already gives.** Instead: count bytes written and gate on the count.
- **Blocking reader and writer threads per session in the server.** Instead: the role's one readiness loop (R8), with R8's stated worker threads only for bounded file-system work.
- **A raw ring buffer as the only replay state.** Instead: a checkpoint rendered from the model, plus the tail since.
- **Connecting, or reading `/proc`, inside `render`.** Instead: a cached value refreshed by an event or the 1 s poll (R13, R14).
- **Cleanup in `impl Drop` that the next launch depends on.** Instead: do it in the quit path (R16).
- **Dropping a peer on a write error with its frames unread.** Instead: handle what it sent, within a bound, then drop (R10).
- **A migration error for a config key that can only be ignored.** Instead: warn and drop (R15).

## Enforcement

- `tests/architecture.rs`: `the_wire_modules_do_no_io` (R6's codec half) and `the_server_core_and_holder_name_no_platform_type` (R8).
- Transcript tests in `remote-protocol/tests/transcripts.rs` pin every message in both directions (R5, R6). `every_message_variant_and_form_appears_in_a_transcript` checks coverage per message variant and nested form (each enum's variants, `Exit.lost`, `ExitStatus.code`), and `BRINDLE_REGEN_FIXTURES=1` writes only missing fixtures, never rewriting an existing one (R5). `fuzz.rs` covers the decoders (R6, R7).
- `remote-agent/tests/{holder,core,agents,upgrade,manage,relay,launch}.rs` run the real roles: start races (R11), crash and adopt (R2), reconnect and replay, backpressure (R9), upgrade, drain and refused check (R12), fault injection (R3). `agents.rs` and the agent cases of the others play ACP agents with the test binary `brindle-fake-acp-agent`: pipe sessions, agent sessions across core kills and upgrades, the queue of one, permissions and forms answered only by a client and the agent's own turn (R19), and a handling fault confined (`BRINDLE_TEST_ACP_PANIC`), its log replayed whole after one (`BRINDLE_TEST_ACP_PANIC_LATE`).
- CI's `test` job checks R21 (`cargo metadata`), and both platforms compile the platform module sets.
- R1, R13, R14 and R16–R20 rely on review; the e2e `local-server-*` cases catch some regressions of R13, R16 and R17.

## PR checklist

- [ ] Nothing new in the holder interprets bytes or holds policy.
- [ ] Session state added to the server core survives a core restart, or the change says what happens.
- [ ] A new call on outside data is confined per unit.
- [ ] Wire changes are additive within a version, or a new negotiated version; transcripts added, older ones untouched; the decoder is fuzzed.
- [ ] Frames and stored blobs have a bound.
- [ ] New queues have marks; new closes are graceful.
- [ ] Nothing on the UI thread waits; nothing in `render` or `prepaint` does IO or takes a contended lock.
- [ ] The lock order is kept.
- [ ] Config and state changes load old files and are loaded by old versions as far as they must be.
- [ ] Quit-time effects are explicit, not in `Drop`.

## References

- The architecture plugin's `process-architecture` skill (its examples are this repo's).
- `docs/code-map.md`, "Terminal server", "Brindle's client", "Relay"; `docs/reference/windows.md`, "Pitfalls found on the way".
- `openspec/changes/archive/` for `terminal-server`, `terminal-server-windows`, `terminal-server-on-close`, `session-layout-in-server` and `agents-sessions`.
