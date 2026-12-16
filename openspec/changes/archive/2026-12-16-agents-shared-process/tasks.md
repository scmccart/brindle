# Tasks

Written to the user's answers of 2026-12-15 (design.md, "Questions for the user", 1–13). Tasks marked "(C*n*)" build on the real `*-shared-*.log` captures of Claude, Codex, Antigravity, and Copilot (design.md, "Capture results"); no fixture is hand-written. Never run `cargo fmt`: the repository isn't rustfmt-formatted.

## 1. Captures and the shared contracts

- [x] 1.1 Add the C1–C8 harness: `scripts/capture_shared.py`, run through `scripts/capture-clear-rename.py --mode shared --label NAME --only SCENARIO` (done by the brindle-windows session, 2026-12-15, with design.md's "Capture results" recording the findings and settling decisions 4 and 8)
- [x] 1.2 Merge the 42 scrubbed logs `remote-agent/tests/fixtures/acp/*-shared-*.log` (34 from Claude, Codex, and Antigravity, and 8 from Copilot CLI 1.0.127) and the harness from branch `capture/agents-shared-process` (pushed after 18:00), with a line each in the fixtures README; verify each log exists and holds no user name or email
- [x] 1.3 Add `SpawnAgent.alone` and `AgentRestart.alone` (`bool`, omitted when false) to client protocol 4 in place, with fixtures `spawn-agent-alone` and `agent-restart-alone` and fuzz cases; verify `cargo test -p brindle-remote-protocol` passes with every existing fixture unchanged and `every_message_variant_and_form_appears_in_a_transcript` covering both
- [x] 1.4 Add H1 3's `SPAWN_RECORD` (17), `HeldSession.mode` `record`, and `SessionMeta.share` (`Share::{Process, Member { process }}`, omitted when none) in place, with holder fixtures and fuzz cases, and `SessionMeta::from_value` tests for a malformed `share`; verify `cargo test -p brindle-remote-protocol` passes with existing fixtures unchanged
- [x] 1.5 Document the messages in `remote-protocol/src/{client,holder}.rs`'s module tables and `docs/architecture/process-architecture.md`'s "Protocols" paragraph (H1 3's records, client 4's `alone`); verify `cargo test --workspace --doc -p brindle-remote-protocol` passes and the doc names both
## 2. The connection model and the reducer (pure)

- [x] 2.1 Add `acp/share.rs` to `PURE_MODULES`: `Connection` with its `Lines`, absolute stdout offset, `Greeting::{Unsent, Sent, Greeted, Failed}` with `Greeted` (the decoded `initialize` answer), and `Slot` (from 1, never reused, under 2^21) with the id arithmetic; verify unit tests of the greeting's success and each failure, slot bounds, and ids at `slot × 2^32 + n`
- [x] 2.2 Add `Connection::route` with `RouteKey::{Response, Session, Cancel, Everyone, Nobody}` and `share::target` over members' `owns`, through the `Dialect` alone (`ports R14`); verify unit tests for every row of design.md decision 4's table, subagent and muted-replay ids, a line split across reads, a line past `MAX_LINE`, and a `Session` key no member owns being dropped
- [x] 2.3 Add the fork records (at most 16, oldest dropped, removed on a join or with the process; none for an `Alone` process); verify unit tests of the bound, the join, and no record for `Alone`
- [x] 2.4 Add the input room (`written`, `confirmed` from answered requests and from a prompted session's later update, room `PIPE_INPUT_QUEUE_LIMIT − (written − confirmed) − 1 MiB`); verify unit tests of confirmation by a later request's answer, by a session update after a prompt, and the room never negative
- [x] 2.5 Add the connection checkpoint (`BACN`, format 1, whole: greeting, slots, forks, `written`, `confirmed`, `retired`, `base`) with bounds in `acp/limits.rs`; verify round-trip, refusal, and fuzz tests, and a const assertion that it stays far under `MAX_CHECKPOINT_LEN`
- [x] 2.6 Change the reducer: `Input::Joined { greeted }` in place of `Input::Spawned` and `Phase::Initializing`, `Rpc::rebase(slot)`, `AgentSession::owns`, `Output::release: Option<Release>` (`End` from `refuse`, `Restart` from the login restart and the clear's fallback) in place of `hang_up`, `Input::Authenticated`, and a prompt waiting in its slot for `room`; verify every existing reducer test passes when moved to `Joined`, plus new unit tests for each, with no `_ =>` arm on `Release` (`railway R3`)
- [x] 2.7 Add a member's `slot` and `stream` to checkpoint format 2 in place; verify `acp::checkpoint` round trips with them, and that a checkpoint without them is refused as unreadable
- [x] 2.8 Add the core's pure decisions to `server/core/policy.rs`: `ProcessKey`, `Sharing::{Shared, Alone}`, `process_for` (no cap; a fork with `Alone` starting its own process; adopted processes taking forks only), `leave` with `Leave::{Close, Forget, Warm { until }, EndProcess}` and `WARM` (60 s), the warm process's end at `until` taking `now` (`fcis R2`), no warmth for exclusive, retired, adopted, or draining processes or after a last member left mid-turn or with a cancel unanswered (question 13), the unused core's exit ending warm processes (question 12), `process_end` with the crash notice only for an end the core didn't cause, `process_paused`, and joinability; verify unit tests over every row of design.md decisions 2, 6, 7, and 11, two keys differing only in environment included
- [x] 2.9 Replay every `*-shared-*.log` (Claude, Codex, Antigravity, and Copilot) through a connection and two reducers in a test-only module beside `reduce/manage_captures.rs` (C1–C8); verify every capture replays with no fault and each session's log holds only its own entries, and that a Copilot continue sends `session/load`, never the `session/resume` it doesn't offer
- [x] 2.10 Document the connection model and the reducer's changes in `docs/code-map.md`'s ACP client entry; verify the entry names `acp/share.rs`, `Input::Joined`, `Release`, and the room

## 3. The holder's record sessions

- [x] 3.1 Add record sessions to the holder: `SPAWN_RECORD` stores a meta and checkpoint with no program; `INPUT`, `RESIZE`, `REPARENT`, `PAUSE`, and `RESUME` get an `ERROR`; `HANGUP` forgets it and answers `EXITED { code: None }`; adoption returns it with `mode: record`; a draining holder takes it and still refuses program spawns; records keep the holder from exiting; verify new `remote-agent/tests/holder.rs` cases (`a_record_*`) on Linux, and on Windows through the brindle-windows session (Windows run by the brindle-windows session at d53fdb81, 2026-12-16)
- [x] 3.2 Document records in `docs/code-map.md`'s holder entry and `docs/architecture/process-architecture.md`'s holder row and R1 (storage only, no program, no policy); verify both name `SPAWN_RECORD` and the drain rule

## 4. The core's agent processes (shell)

- [x] 4.1 Add multi-session steps to the fake ACP agent (`remote-agent/src/fake_acp/script.rs`): `expect-in <session> <method>`, which keeps lines it skips for later expects, and `respond-in <session>`, answering that session's last matched request; verify the parser's unit tests and `cargo test -p brindle-remote-agent --bin brindle-fake-acp-agent`
- [x] 4.2 Add `AgentProcess` and `Core.processes` (`server/core/processes.rs`): a start joins or starts a process by `process_for`; a process spawns as an unlisted `SPAWN_PIPES` with `share: process` meta; each member's record is spawned on the process's holder; `SPAWNED` sends the greeting and `Input::Joined` steps waiting members; verify a real-role test that two sessions of one key list one pid and the agent receives one `initialize` and two `session/new`s, and that different profiles or `alone` list two pids
- [x] 4.3 Route the process's stdout to members as whole lines with their `stream`, write members' stdin through the connection's counts, set each member's `room` before its steps, and step `Tick` on waiting members when the room grows; verify real-role tests of overlapping turns, a permission in one session, a cancel in one, and two 12 MiB image prompts both reaching the agent whole
- [x] 4.4 Make leaving follow `policy::leave`: `CLOSE`, `KILL`, a gone `kill` client, and `Release::End` send `session/close` when the agent offers it and hang up the member's record. The last member's leaving makes a joinable process `Warm` for `WARM` or hangs it up at once, per design.md decision 7. Add `BRINDLE_TEST_AGENT_WARM_MS` (debug builds, listed by `--list-fault-switches`, `process R20`). Verify real-role tests:
  - closing one of two leaves the other's pid and turn;
  - an agent without `close` receives nothing;
  - the last close leaves the process warm, a session started within `WARM` joins it with no second `initialize`, and it ends at `WARM`;
  - an `alone` process and a process closed mid-turn end within the hang-up grace;
  - the core's unused exit (no session, no client) hangs a warm process up
- [x] 4.5 Make a process's end step every member `Exited` or `Lost` with the same code and stderr, each kept or ended by `end_fate`, with the notice "N other zones used this agent process and stopped with it" only when the process crashed or was killed, not hung up by the core; let each zone's Continue join a running process. Verify real-role tests of a crash under two sessions (the notice in both, then Continue in one starting a process and in the other joining it) and of a SIGKILL from outside with three sessions
- [x] 4.6 Record forks on `AGENT_FORKED` for shared processes and join a continue that names one to its source's process, running or warm, loading it there (decision 8 as C4 settled it); a fork's continue with `alone` starts its own process. Verify real-role tests:
  - a shared fork's continue lists its source's pid;
  - one continued 10 s after its source closed joins the warm process;
  - one with `alone` lists a pid of its own;
  - with the fake agent refusing that load as Codex does (`-32600`, `thread_active_writer`), the fork's session fails its start with "the agent couldn't continue the conversation: Invalid request: This Codex session is in use by another Codex client" while the source keeps running
- [x] 4.7 Step `Input::Authenticated` to members waiting for a login when one logs in, and make a terminal login's restart move the member and those waiting for a login to a new process and retire the old; verify real-role tests in `terminal_login.rs` and `login.rs` with two sessions
- [x] 4.8 Retry a joiner the agent refuses (not `-32000`) once in an exclusive process with the notice; verify a real-role test where the fake agent refuses the second `session/new`
- [x] 4.9 Pause a shared process by `process_paused`, count `CHECKPOINT_AFTER` from the lowest member offset, and drop the process's tail only to the lowest `stream`; verify real-role backpressure tests with one slow client and both logs whole after it reads again
- [x] 4.10 Adopt and step down shared processes: rebuild connections and members, feed the tail by `stream`, step `OutputLost` and `Lost` as design.md decision 14 says, retire adopted processes, hang up a process with no records (a warm one included, its fork records too), hang up warm processes at step-down, and hang up a dev-build agent session (no `share`) with a log line. Add `BRINDLE_TEST_SHARE_PANIC` (debug builds, listed by `--list-fault-switches`). Verify real-role tests:
  - a SIGKILLed core with two sessions mid-turn;
  - an upgrade with two members, then a new session and a fork;
  - a core SIGKILLed while a process is warm, and an upgrade while warm, each ending it so the next session starts a new process;
  - the routing fault reaching every member
- [x] 4.11 List members with their process's pid, leave the process unlisted, make `kill` of a member leave, and count members in `STATUS`; verify `remote-agent/tests/manage.rs` cases
- [x] 4.12 Audit `remote-agent/tests/agents/` for tests that start two agent sessions of one key and assumed two processes, setting `alone` where a test needs two; verify `cargo test -p brindle-remote-agent` passes on Linux, and on Windows through the brindle-windows session (Windows run by the brindle-windows session at d53fdb81, 2026-12-16)
- [x] 4.13 Document agent processes in `docs/code-map.md`'s core, checkpoints, and upgrade entries, and in `docs/architecture/process-architecture.md` (the core's row, R3's routing fault, R9's shared pause and input room, R20's new switches); verify each entry names `AgentProcess`, the records, `stream`, the room, and the warm minute with its ends

## 5. Brindle: config, requests, and the settings switch

- [x] 5.1 Add `share_process` to agent profiles (`true` by default), a config error naming a terminal profile that sets it; verify `src/config.rs` unit tests for the default, `false`, and the terminal profile's finding
- [x] 5.2 Carry `alone` from `share_process` in `agent_spawn_request` and the restart request (`src/agent/spawn.rs`, `src/server/agent.rs`); verify unit tests for both values and that a fork's continue sends the profile's value
- [x] 5.3 Add the "Share agent process" switch with its note to the agent profile editor beside "Run commands", built with `brindle-ui`'s `Switch` (shadcn/ui Switch, design R1), `Values.share_process` writing `share_process = false` or removing the key; verify `src/settings_dialog/profiles.rs` model tests and a GPUI test-window test that toggles and saves it, and that a terminal profile's editor shows no switch
- [x] 5.4 Document `share_process` and sharing in README.md (agent profiles, what a crash does, the warm minute, the opt-out and what it does to a Codex fork) and `docs/code-map.md`'s settings entry; verify both name the key and its default

## 6. End-to-end and manual checks

- [x] 6.1 Update `agent-fork-message` and `agent-fork-whole` (`tests/e2e/cases/agent_air_sessions.rs`) so the fork's zone runs in the source's fake agent process and its script serves both sessions with the multi-session steps; verify `BRINDLE_E2E=1 cargo test --test e2e -- agent-fork` under `scripts/with-xvfb` in a `systemd-run --user --scope`
- [x] 6.2 Add `agent-shared-process`: two zones of one profile list one pid in `brindle-remote list --json` (the case's own server directory), a prompt in each is answered, `/exit` in one leaves the other answering, and the last close leaves no agent; record it in `docs/reference/e2e-audit-ledger.md`; verify the case passes under `scripts/with-xvfb`
- [x] 6.3 Audit the e2e cases that open two agent zones of one profile for scripts that assumed two processes, setting `share_process = false` in their configs where they need two, and the cases that expect an agent gone soon after its zone closes (`agent-exit-*` among them), passing `BRINDLE_TEST_AGENT_WARM_MS` to their core or expecting the warm minute; verify the whole e2e suite passes under `scripts/with-xvfb`
- [x] 6.4 Add the manual checks to `docs/manual-checks/README.md`: real Claude and Codex with two zones and overlapping turns, a Codex fork continued in a split, the same fork with `share_process = false` showing Codex's refusal in the new zone, a zone opened within a minute of closing the last one joining the warm process, and two zones of a killed adapter each continuing; verify the entries name the steps and the expected result

## 7. Integration

- [x] 7.1 Run `cargo test --workspace`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, and `cargo test -p brindle --test architecture`; verify all pass on Linux
- [x] 7.2 Have the brindle-windows session run the agents and holder real-role tests and the Windows agent e2e cases (`windows-agent-prompt-stdin`, `windows-agent-attach`) on Windows; verify its report, labelled as its own (`testing R11`, `R17`) (Windows run by the brindle-windows session at d53fdb81, 2026-12-16)
- [x] 7.3 Run `openspec validate agents-shared-process --strict`; verify it reports the change valid

## Workflow follow-up

- Archive the change in the implementation PR, syncing its delta specs, once the PR's checks pass.