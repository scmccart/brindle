# Tasks

At the end of each group, run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Run e2e under `scripts/with-xvfb` on Linux, and run the Windows cases on a Windows desktop only once the user agrees. Design open question 2 (the npx hint) is a follow-up, not built here. The other open questions are built as recommended: no prewarming, no lasting "Started" line, and no typing while choosing or logging in.

## 1. Shared contracts (design decisions 3, 4, 8, 9)

- [x] 1.1 In `transcript/src/event.rs`, make `AgentState::Starting` a struct variant with `stage: StartStage`, defaulted and left out while `Launching`, and add `StartStage { Launching, Opening, Continuing, Applying }` (snake_case). Then:
  - change the match sites to `Starting { .. }` across the workspace;
  - add the stages to `fixtures()`, `expected_forms()`, the replay property test and `src/fuzz.rs`;
  - write `agent-starting-opening.json`, `-continuing.json` and `-applying.json` with `BRINDLE_REGEN_FIXTURES=1`;
  - add a test that an unknown stage is a decode error;
  - add a test that a test-local copy of the old unit form reads `{"agent":"starting","stage":"opening"}` as starting.

  Verify with `cargo test -p brindle-transcript`, and check that `git status` shows `agent-starting.json` unchanged.
- [x] 1.2 If `agents-ui-ai-elements` hasn't added it yet, add brindle-ui's `Marker` (`ui/src/components/marker.rs`) as that change's "Markers" requirement specifies it (design decision 14): the default variant, an icon slot that doesn't shrink and content that wraps, after shadcn's `apps/v4/registry/bases/base/ui/marker.tsx`, with no focus and no frames of its own. Add it to `ui/README.md`, with dropping `role="status"` among the differences, and add a gallery section with `--check` scenarios: a loader and a shimmer, a wrapping text, and no frames. Verify with `cargo test -p brindle-ui`; the gallery check opens a window, so ask first. If `Marker` exists already, check that it takes a `Loader`/`Spinner` and a `Shimmer`, and tick this task.
- [x] 1.3 Add a pending state to `FooterItem` in `ui/src/components/prompt_input.rs`: drawn as a disabled control is (half opacity, no hover or pointer), asking the owner nothing on a press, and keeping its place. It applies to today's labels or to `agents-ui-ai-elements`' outline buttons, whichever is there. Unit test it beside `footer_items_ask_the_owner_and_are_no_stops`, add a gallery `--check` scenario for "Pending prompt input footer items", and note it in `ui/README.md`. Verify with `cargo test -p brindle-ui`.

- [x] 1.4 Change `ui/src/components/prompt_input.rs` so that a disabled input looks disabled (design decision 15): the frame, the text area and the bottom row at half opacity, with no caret and no hover. Move the reason and its actions into the `block-start` addon at full opacity, so the bottom row holds no reason line. Add `TestAppContext` tests: the add button's bounds are equal when ready and when disabled, and the reason is above the text area. Update the gallery entry and `ui/README.md`.

## 2. The server's ACP client (decisions 1, 2, 3, 5)

- [x] 2.1 Add a pure `queues_early(&Phase) -> bool` in `remote-agent/src/acp/reduce/mod.rs`, exhaustive with no `_ =>` arm. In `turn.rs` `prompt`, queue into `Slot::Waiting` in those phases (`AlreadyQueued` when the slot is taken), after the bounds checks. `readiness()` stays as it is for resend and option sets. Reducer unit tests:
  - a prompt in each start phase is queued;
  - a second one is refused `AlreadyQueued`;
  - a held slot refuses;
  - an oversized or nine-attachment prompt keeps nothing;
  - `LoginRequired` and `LoggingIn` still refuse.
- [x] 2.2 Make `become_ready` send a `Slot::Waiting` prompt (the slot emptied, then `send_prompt`), and route `authenticated`'s `AfterLogin::Ready` through `become_ready`. Unit tests:
  - a prompt queued at `Initializing` is sent after `session/new`'s answer;
  - with starting values, it is sent after the last set's answer, and with kept values, after the last value set back;
  - a choosing session sends it after the chosen conversation's `session/new` or `session/resume`;
  - a start's login demand keeps it waiting, and the login's `session/new` sends it once;
  - a held slot is not sent at ready.
- [x] 2.3 Emit the stage: `Opening` or `Continuing` from `start`, `Applying` when the first starting or kept value is sent, and `Launching` at spawn, continue and restart. Drop `authenticated`'s bare `Starting`. Unit tests check the order of agent states for a new conversation, a continue by resume, a continue by load, a choice and a login at start.
- [x] 2.4 A start that ends holds the waiting prompt with `AgentStopped`: an exit before `initialize`'s answer, a refused version and a lost holder each get a unit test. Check that the existing `hold_waiting` calls in `refuse`, `exited` and the lost path cover them.
- [x] 2.5 Checkpoint: add a round-trip test of a session checkpointed at `Creating` with a waiting prompt and the `Opening` stage, adopted, then answered (sent once). Add a test that the pinned older base decodes as `Launching`. Verify with `cargo test -p brindle-remote-agent acp::`.
- [x] 2.6 Update `docs/code-map.md`'s ACP client entry (the queue while starting, the stages, `become_ready` as the one door).

## 3. The server's real-role tests (decisions 1, 2, 5)

- [x] 3.1 In `remote-agent/tests/agents.rs`, add a test where the fake agent waits on a file before answering `initialize`, and a client sends `AGENT_PROMPT` right after `SPAWNED`. The client gets `Queue Waiting`. Once the file is made, the record shows `session/prompt` after `session/new`, and the slot is empty. Verify with `cargo test -p brindle-remote-agent --test agents`.
- [x] 3.2 Add a real-role test that SIGKILLs the core while the agent holds `session/new` with a prompt waiting. A new core adopts the session, and the agent answers. The prompt is sent once, and a client attaching then sees the stage and the user entry. Unix only, like the other SIGKILL cases.
- [x] 3.3 Add a real-role test of a detached client: the client's connection ends while the agent starts with a prompt waiting, and the prompt is sent at ready. A later attach replays it once.

## 4. Brindle's pure model (decisions 6, 7, 8, 9, 11)

- [x] 4.1 Add `PromptStatus::Starting` in `src/agent/model/phase.rs` for connecting, starting, and ready with the handle starting. Choosing, login and ready-while-reconnecting stay `Disabled`, and `DisabledWhy::Connecting` and `Starting` are removed. Unit tests cover the status for every phase, link and handle combination the match has.
- [x] 4.2 Replace `FirstState`/`First` in `src/agent/model/prompt.rs` with `Early { None, Launch(Pending), Typed, Handed(Origin) }` and a pure `hand_early`. Unit tests:
  - it is handed only when running, up, open and starting, choosing or ready;
  - it keeps holding during a login;
  - it is never handed twice, a reconnect included;
  - `NotReady` holds it again;
  - another refusal makes a launch's prompt a draft and leaves a typed one in the input with the reason;
  - a session that never runs makes a launch's prompt a draft;
  - a held `Launch` shows as the queue row's waiting text.
- [x] 4.3 Add `src/agent/model/startup.rs`: `Step`, `StepState`, `StepRow`, `rows(&Start, now)` with the labels in decision 8, and the start times with `log_line()` from decision 11. Add it to `PURE_MODULES` in `tests/architecture.rs` and to `fcis`'s first table. Unit tests:
  - steps show only once reached;
  - past and present tense;
  - elapsed seconds from 1 s, whole seconds;
  - the remote endpoint's name;
  - the Applying label after Opening and after Continuing;
  - no rows when ready or failed;
  - the log line with missing stages as `-` and `ready=never`.
- [x] 4.4 Pending options in the model: seeded from `spawn::starting_options` (made `pub(crate)`) for spawned and choosing zones, cleared by the first `Event::Options`, and none for continue or attach. Unit tests.
- [x] 4.5 Dump: `--- startup step=… state=… "LABEL"` after the `--- agent` line, `--- pending-option key=… value=…`, and `status=starting` on the `--- prompt` line, with `first=` removed. Make the e2e harness's agent-line reader take them, with a self-test row. Unit tests in `model/dump.rs`.

## 5. Brindle's shell (decisions 6, 8, 10, 11)

- [x] 5.1 In `src/agent/mod.rs`, stamp `opened` with `cx.background_executor().now()` in `spawned`. Apply `hand_early`'s outcome by sending the existing prompt request, and stamp running, the stages and ready as their events land. Log `log_line()` once at debug level. Entity tests in `src/agent/tests.rs`:
  - a typed prompt before `SessionRunning` is sent once after it;
  - a `-p` prompt is handed at `SessionRunning` while the agent starts;
  - a refusal from an older core is handed again at ready.
- [x] 5.2 In `src/agent/view.rs`, map `Starting` to brindle-ui's `Ready`. Draw the startup block as `Marker`s where the working row goes: a muted check and text for done steps, and `Loader` plus `Shimmer` plus ` · N s` for the running step. Have `Motion::want` want the clock while the block shows. Call `window.on_next_frame` on the first render with an editable input to stamp `typable`. Pass pending options as pending footer items.
- [x] 5.3 Check that attaching, dropping, uploads and `@` searches aren't gated on readiness anywhere in the view or model, only on the session running for uploads and searches. Add an entity test that a prompt with an attachment sent while starting uploads and is queued.
- [x] 5.4 Update `docs/code-map.md`'s `agent/` entry (`Early`, the startup block, start times) and CLAUDE.md's dump paragraph (`--- startup`, `--- pending-option`, `status=starting`, `first=` removed, the queue row for a `-p` prompt).

## 6. End to end (agent-zones, agent-sessions, command-line)

- [x] 6.1 Add e2e case `agent-type-while-starting`. The fake agent waits on a gate before answering `initialize`; Brindle runs `--send early --key enter` and `--wait-for 'queued waiting "early"'`. The dump shows `status=starting` and a `step=launching state=running` startup line. The case opens the gate, then waits for `entry 1 user "early"`, and the record shows `session/prompt` after `session/new`. Verify with `cargo test --test e2e -- agent-type-while-starting`.
- [x] 6.2 Add e2e case `agent-start-stages`. A profile with `options = { mode = "plan" }` and an agent gated at `session/new` and at the mode set shows, in turn:
  - `step=opening state=running` with `--- pending-option key="mode" value="plan"`;
  - `step=applying state=running`;
  - no startup lines and `--- motion stopped` once ready.
- [x] 6.3 Update the existing cases:
  - the login first-prompt cases (`tests/e2e/cases/agent.rs` near 3283, `remote.rs` near 465, `win.rs` near 1461) now expect `--- queued waiting "hi"` in place of `prompt status=disabled first="hi"`;
  - the `prompt status=disabled` waits at `agent.rs` near 1624, 1678, 1712 and 3464 and `win.rs` near 1254 and 1519 expect `starting` where the agent starts;
  - the option-defaults case (`agent_options.rs` near 631) checks the pending option and the applying step.

  Run `cargo test --test e2e -- agent remote-agent terminal-to-agent` and check that everything passes.
- [ ] 6.4 Add Windows case `windows-agent-type-while-starting` (`tests/e2e/cases/win.rs`): the fake agent runs through `cmd /c`, gated at `initialize`. The case types `early` and enter, and checks `--- queued waiting "early"`, then the user entry once the gate opens. Run it on a Windows desktop with the user's go-ahead.

## 7. The perf case (decision 12)

- [x] 7.1 Add `agent-start` to `tests/perf/agent.rs` and `cases()`: the gated script, the `instant` and `held` runs, a pure parser for the `agent start` line (with a self-test row), the record check, and `summary.toml`'s `[start]` table. Verify with `BRINDLE_PERF=1 cargo test --test perf -- --self-test`, then `scripts/with-xvfb env BRINDLE_PERF=1 cargo test --test perf -- agent-start` on a release build. Note the numbers in the implementation PR, beside a baseline run from before the change (typable equals ready).
- [x] 7.2 Add `agent-start` to CLAUDE.md's performance suite paragraph.

## 8. Integration

- [x] 8.1 Run the `architecture-review` skill on the whole diff, and fix what it finds against `fcis R1`–`R3` and `R7`, `types R1`–`R2`, `railway R5`, `process R2`, `R4`–`R6`, `R12` and `R13`, and `testing R7` and `R14`.
- [x] 8.2 Run `cargo test --workspace`, clippy and the whole e2e suite under `scripts/with-xvfb`, and check they pass. Ask the Linux machine's session for the Linux runs when working from Windows.

## 9. Manual checks

These need real keys, a real pointer or a real agent. Add them to CLAUDE.md's manual checks list, and hand them to the user with `scripts/run-throwaway.sh` or `.ps1` (`--log`/`-Log` to read the `agent start` line).

- [x] 9.1 A real Claude profile through `cmd /c npx …` on Windows, and Codex and Claude on Linux. Type and press enter during the start: the prompt is queued and sent once ready, the steps read right, and the `agent start` line's times match what was seen.
- [x] 9.2 IME during the start, with IBus on Linux and the Windows IME: ctrl-shift-u `e9` space gives `é` in the prompt input while the agent starts.
- [x] 9.3 The startup block in brindle-light, brindle-dark and solarized-dark and at a large profile font size: the check, the spinner, the shimmer and the seconds legible, and nothing moving when a step finishes.
- [x] 9.4 Pending options at half opacity under the input, a pointer press on one doing nothing, and the agent's own options taking their place.
- [x] 9.5 A real login with a queued first prompt (`brindle agent … -p hi` against an agent that needs a login): the prompt stays queued through the login and is sent once after it.
- [x] 9.6 Quit while a real agent starts with a prompt queued, then relaunch: the conversation shows the prompt once, answered.

## Workflow follow-up

- Design open question 2 (a hint for npx commands) as its own change, if the user wants it.
- Archive the change in the implementation PR once its checks pass.
