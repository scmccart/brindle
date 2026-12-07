# Design

## Context

See proposal.md for why. This section is the diagnosis: what an agent zone waits on between opening and taking typing, today.

**The UI thread never blocks.** `Agent::spawn` (`src/agent/mod.rs:429`, through `spawned` at 487) returns at once. The work runs on the `server-spawn` thread that `Session::begin` starts (`src/remote/local/session.rs:229`). The delay is a gate. `PromptStatus::Disabled` (`src/agent/model/phase.rs:358`) holds while the zone is connecting, while the agent is `Live(Starting)`, and while it is ready but the session handle is still starting. brindle-ui turns `Disabled` into a read-only textarea (`ui/src/components/prompt_input.rs:365`–369). A launch's `-p` prompt waits in `FirstState` (`src/agent/model/prompt.rs:37`) until `settle_first` (87) sees the agent ready, the session running and the link up.

The serial waits, in order:

| # | Wait | Where | Whose | Typical |
|---|------|-------|-------|---------|
| 1 | Connect to the terminal server; start a core when none runs (limit 2 s), `HELLO`, upgrade offer | `local::shared_with` (`src/remote/local.rs:155`, `START_LIMIT` 79, `HELLO_LIMIT` 83) | Brindle | ~0 ms warm; 100–300 ms cold |
| 2 | `SPAWN_AGENT`, then placement on a holder, starting one when none fits, then `SpawnPipes`, then `SPAWNED` | `connection.rs:1633`; `core/agents.rs:641`; `core/holders.rs:670`, 739; `core/sessions.rs:907` | Brindle | 35–150 ms with a holder start, less without |
| 3 | Over SSH, the first link reads the login shell's environment (limit 10 s) | `server/login_env.rs:22` | Brindle and the remote shell | 0.1–2 s, once per link |
| 4 | The agent's process starts and answers `initialize` (sent at once on `Input::Spawned`, `sessions.rs:972`) | `lifecycle.rs:490` | **Agent** | see below |
| 5 | `session/new`, `resume` or `load` | `lifecycle.rs:575`, 679 | **Agent** | 1–3+ s for Claude Code (estimated) |
| 6 | Starting values, or kept values, set one at a time, one round trip each | `starting.rs:178`, `restore.rs:169` (`agents-option-defaults` decision 12) | Agent's answers, Brindle's order | ~10–100 ms each |
| 7 | `become_ready`, then `SessionRunning` and link up, then the input is enabled | `lifecycle.rs:888`; `session.rs:589` | Brindle | ms |

Measured on the user's Windows 11 machine, from process start to the answer to `initialize`, with no `session/new` sent (a throwaway PowerShell timer, nothing committed):

| Launch | Time to answer `initialize` |
|---|---|
| `cmd /c npx -y @agentclientprotocol/claude-agent-acp` (the profile as written) | 5147, 2333, 3577, 2671, 2597, 2929 ms |
| the same with `--prefer-offline` | 2570, 2573 ms |
| `node` on the installed adapter's entry point | 1057, 967 ms |

`npx --version` alone took 636 ms, and `node -e 0` took 183 ms. So npx resolving the package costs 1.5–4 s, and the adapter's own start about 0.8 s. `session/new` was not timed, because it would have run the user's Claude Code session hooks. It starts Claude Code, its MCP servers and its hooks, which are seconds of their own.

**The diagnosis.** Steps 4 and 5 are the agent's, and they dominate. Brindle's own share (1, 2, 7) is tens of milliseconds warm and a few hundred cold, plus step 3 on a cold SSH link. But Brindle makes the user wait through all of it before a key is taken. Several things already work before the agent is ready, and are only hidden behind the read-only input:
- attaching (`ChatModel::attach`, `model/attach.rs:643`) and dropping files;
- uploads (`core/kept.rs`, which needs only the session);
- `@` searches (`core/finder.rs:63`, which needs no ACP).

The server's one-prompt queue slot exists already. Its `prompt` (`reduce/turn.rs:98`) refuses with `NotReady` only because `readiness()` (`reduce/mod.rs:1036`) says so for every start phase, and prompt parts are built when the prompt is sent (`turn.rs` `send_prompt`), not when it is queued.

Existing measurement covers none of this. `src/latency.rs` times keystrokes to paint. `tests/perf` times streaming, attaching and keystroke latency beside an agent, never the start. The archived `agents-client-state-fixes` made the first prompt wait for both the session handle and readiness, and `agents-login` showed it read-only through a login. This change replaces both waits with the server's queue.

## Goals / Non-Goals

**Goals:**
- Typing, attaching and `@` searches from the first frame. A prompt typed or given with `-p` is queued by the server while the agent starts.
- The start's progress shown as steps that name what is slow. The start times are logged and measured.
- No change to what the agent receives or in what order: the first `session/prompt` still goes after `session/new` and the starting values (`agents-option-defaults` decision 4).

**Non-Goals:**
- Making the agent start faster. npx, node and Claude Code are the agent's (see open question 2).
- Prewarming agents or holders (decision 12).
- Typing while choosing a conversation or during a login (open question 4).
- A new spinner on the tab face or zone header while starting.
- A placeholder for commands not yet loaded.

## Layer map

| Part | Layer | Crate and module |
|---|---|---|
| `StartStage` and the `stage` field | shared contract | `transcript/src/event.rs` |
| Queueing while starting, sending at ready, emitting the stage | pure reducer | `remote-agent/src/acp/reduce/{turn,lifecycle,login,starting,restore,mod}.rs` |
| Checkpointing the stage and the waiting slot | pure (serde) | `remote-agent/src/acp/checkpoint/` (no shell change) |
| Pending footer items; `Marker` when not yet added (decision 14) | component | `ui/src/components/{prompt_input,marker}.rs` |
| `Early`, `PromptStatus::Starting`, step rows, start times, pending options, dump lines | pure model | `src/agent/model/{prompt,phase,startup,options,dump}.rs`; `startup.rs` is a new whole pure module |
| Recording `opened`, the typable frame, the log line, the indicator block | shell | `src/agent/{mod,view}.rs` |

No platform seam changes. No crate reference changes (`ports R2`, `R3`).

## Decisions

### 1. The server queues prompts while the agent starts
A pure `queues_early(&Phase) -> bool` is true for `Spawning`, `Initializing`, `Creating`, `Resuming`, `Loading`, `Applying`, `Choosing` and `Restarting`, matched without a `_ =>` arm (`types R2`). In those phases `prompt` puts the prompt in the slot:
- an empty slot becomes `Slot::Waiting`, checkpointed with `Moment::QueueChanged` as a queue during a turn is;
- a waiting or held slot refuses with `AlreadyQueued`, as during a turn.

The bounds are checked first, as today, so nothing of a refused prompt is kept. `LoginRequired` and `LoggingIn` still refuse (`agents-login`). `Refused`, `Broken`, `Exited` and `Lost` refuse as today. `resend` and option sets still need `Ready`.

*Rejected:* the client holding the prompt until ready. It would be lost on a quit, invisible to a second client, and one round trip later. The server's slot already does all of this and survives restarts (`process R2`).

### 2. Every move to ready goes through `become_ready`, which sends a waiting prompt
`become_ready` (`lifecycle.rs:888`) sends a `Slot::Waiting` prompt as `end_turn` does: the slot empties, then `send_prompt` runs. A `Slot::Held` prompt stays held (`agent-sessions`' "Nothing is sent again on its own"). `authenticated`'s `AfterLogin::Ready` (`login.rs:92`) sets `Phase::Ready` directly today. It calls `become_ready` instead, so no path to ready skips the slot. That path can't have a waiting prompt yet, because a prompt's own login demand holds it, but one door is easier to keep right.

A start's login demand keeps a waiting prompt waiting, so it is sent after the login's `session/new`. A start that ends holds it with `HoldReason::AgentStopped`, through the existing `hold_waiting` calls in `refuse` and `exited` (`lifecycle.rs:422`, 257). Lost works the same way.

### 3. The transcript's starting state carries a stage
```rust
#[serde(tag = "agent", rename_all = "snake_case")]
enum AgentState { Starting { #[serde(default, skip_serializing_if = "StartStage::is_launching")] stage: StartStage }, … }
#[serde(rename_all = "snake_case")]
enum StartStage { #[default] Launching, Opening, Continuing, Applying }
```
The reducer emits the stage at these points:
- `Launching` at spawn, at a continue's spawn and at a restart;
- `Opening` when `start` sends `session/new`, including a new conversation chosen and the `session/new` after a login;
- `Continuing` when `start` sends `session/resume` or `session/load`;
- `Applying` when the first starting or kept value is sent.

`authenticated` no longer emits a bare `Starting`, because `start` emits the stage. `Choosing` stays its own state.

The type rules out a stage outside a start (`types R1`). A launching state encodes as `{"agent":"starting"}`, byte for byte as before. An unknown stage is a `DecodeError`, never a panic (`railway R5`). About 80 `AgentState::Starting` matches become `Starting { .. }`.

*Rejected:* a separate `StartProgress` event. It would be a new event kind for one field, and a state the replay must order against the agent state.

### 4. Versions
- **Wire.** Client protocol 4 is unreleased (the last release, v0.3.0, predates it), so the optional `stage` is added in place. That is additive: serde's internally tagged unit variant ignores extra keys, so an older protocol 4 client reads `Starting` (`process R4`, `R5`). `AGENT_PROMPT`'s form is unchanged; the server accepts it in more phases.
- **New client against an older dev core.** The older core refuses an early prompt with `NotReady`. The client then keeps holding a launch's prompt and hands it over again at ready (decision 6). A typed one stays in the input with the refusal shown.
- **Transcript tests (`process R6`):**
  - `agent-starting.json` is unchanged;
  - new fixtures `agent-starting-opening`, `-continuing` and `-applying`;
  - each stage in `transcript/tests/events.rs`' `fixtures()` and `expected_forms()`, drawn by the replay property test and `transcript/src/fuzz.rs`, and an unknown stage rejected as a decode error;
  - an old-form decode: a test-local enum with the unit `Starting` reads `{"agent":"starting","stage":"opening"}`.
- **Checkpoint.** It stores the transcript state through serde. Format 2 stays, the field is additive, and the pinned older base decodes as `Launching` (`process R12`).
- **Config.** None.

### 5. Core restart, Brindle crash, upgrade
- **Core restart or upgrade during a start.** The waiting slot and the stage are in the checkpoint. The adopting core reads the agent's later answers as before (`agents-option-defaults` decision 13), and its `become_ready` sends the prompt once. A lost `session/new` answer fails the start as it does today, holding the prompt with `AgentStopped` (`process R1`–`R3`, `R12`).
- **Brindle crash or quit.** Agent sessions use `Policy::Detach`, so a prompt the server holds is sent at ready with no client attached. Attaching later replays it as a user entry. A prompt the client still held, because it was typed before the session ran, is lost like an unsent draft. The spec says so.
- **Holder crash.** Unchanged: the session is lost, the prompt held.

### 6. The client's early prompt replaces `FirstState`
`model/prompt.rs` gets:
```rust
enum Early { None, Launch(Pending), Typed, Handed(Origin) }
struct Pending { text: String }
enum Origin { Launch, Typed }
```
- `Launch` is a `-p` prompt the client holds.
- `Typed` is an enter pressed before the session runs. Its text stays in the input as `Submitted`.
- `Handed` is a prompt sent to the server and not yet answered.

A pure `hand_early(&Early, Handover) -> Option<Hand>` hands it over once three things hold:
- the handle is `Running`;
- the link is `Up` and the session is open;
- the agent state is one the server queues or sends in: starting, choosing or ready.

During a login it keeps holding, as `FirstState::Waiting` does today.

When the server answers:
- `Ok` clears it.
- `NotReady`, from an older core, returns it to holding.
- Any other refusal makes a launch's prompt a draft, or shows the reason beside a typed one.
- A session that never runs makes a launch's prompt a draft.

A handed prompt is never handed again, even across a reconnect, so it is sent at most once. The replay shows where it went. `First::Show`, `SendIfUnchanged` and the dump's `first=` go.

While `Launch` waits, the queue row shows the text as waiting, from the model. That is the same row, and the same `--- queued waiting` line, the server's slot gives once it is handed.

*Rejected:* keeping the `-p` prompt in the read-only input until ready. That is what the change removes.

### 7. `PromptStatus::Starting`
The model's `PromptStatus` gains `Starting` (dump word `starting`). It covers `Connecting`, `Live(Starting)`, and ready with the handle still starting, with the link up or reconnecting. The view maps it to brindle-ui's `Ready`: editable, with the arrow. Enter submits through the slot's rules: with a waiting prompt queued, the refusal is `AlreadyQueued`, shown beside the input.

`Choosing`, `LoginRequired` and `LoggingIn` stay `Disabled`, and so does ready while reconnecting. `DisabledWhy::Connecting` and `Starting` go. The status function stays one exhaustive match (`types R2`, `fcis R1`).

### 8. The startup steps, shaped after AI Elements
A new whole pure module `src/agent/model/startup.rs` joins `PURE_MODULES` and `fcis`'s table (`fcis R7`). It provides `rows(&Start, now) -> Vec<StepRow>`:
```rust
enum Step { Connecting, Launching, Opening, Continuing, Applying }
enum StepState { Done, Running }
struct StepRow { step: Step, state: StepState, label: String, elapsed: Option<u64> /* whole seconds, from 1 s */ }
```
Steps show only once reached. The labels:
- Connecting: `Connecting to the terminal server`, then `Connected to the terminal server`. A remote endpoint is named: `Connected to A8`.
- Launching: `Starting {profile}`, then `Started {profile}`.
- Opening: `Opening a new conversation`, then `Opened a new conversation`.
- Continuing: `Continuing the conversation`, then `Continued the conversation`.
- Applying: `Setting the starting options` after Opening, `Setting the conversation's options back` after Continuing.

The block shows where the working row goes, at the conversation's end, only while the zone is connecting or its agent is starting. A failure is shown by the zone's existing alert, so the steps go.

The shape follows shadcn's AI Elements (https://ui.shadcn.com/docs/ai-elements):
- Its Task element (https://ui.shadcn.com/docs/ai-elements/base/task) shows steps in the present tense while running and the past tense once done, and lists no pending steps.
- Its shimmer pattern puts a `Spinner` (https://ui.shadcn.com/docs/components/base/spinner, lucide's loader icon) in a `Marker` icon slot, beside `MarkerContent` given the `shimmer` utility (https://ui.shadcn.com/docs/utils/shimmer). The pattern's source is `apps/v4/examples/base/shimmer-marker.tsx` in https://github.com/shadcn-ui/ui.
- AI Elements no longer has a separate Loader page. Its loader is that Spinner, which brindle-ui's `Loader` already is.

The steps are drawn with brindle-ui's `Marker`, after `apps/v4/registry/bases/base/ui/marker.tsx`: a row with an icon slot (no shrink) and content that wraps (`min-w-0`), no focus and no frames of its own (decision 14). A done step is a muted `check` icon with muted text. The running step is `Loader` at `motion::loader_step` plus `Shimmer` at `motion::shimmer_position`, then ` · N s`, muted. `Motion::want` (`view.rs:658`) also wants the clock while the block shows. Both components already step from the owner's clock (`agents-zone-attention`).

*Rejected:*
- One line, "the agent is starting", with a spinner. It names nothing slow, and the user can't tell npx from Brindle.
- Pending steps drawn ahead of time. Task doesn't draw them, and which steps come depends on the agent's answers.

### 9. Pending starting options
`spawn::starting_options(profile)` (`src/agent/spawn.rs:237`) is already pure. It becomes `pub(crate)`, and its output seeds `ChatModel`'s pending options at `spawn` and `spawn_choosing`, but not at a continue or an attach. Until the first `Event::Options`, the footer shows each as a pending item: its value as the profile writes it, at half opacity, pressing nothing (brindle-ui's new pending item, after shadcn's `disabled:opacity-50`). The dump gives `--- pending-option key="K" value="V"`.

*Rejected:* guessing the agent's option names from the profile. Matching names to options is the server's job (`agents-option-defaults` decisions 2 and 5).

### 10. Uploads and searches from `SessionRunning`
Neither needs the agent. A prompt with attachments sent while starting uploads them with the existing pieces (`agents-prompt-images`) and is queued when the last one lands. Queued attachments are already kept with the slot (`agent-sessions`' "Attachments stay with a queued or held prompt").

### 11. Start times
The entity stamps `opened` (`cx.background_executor().now()`) in `spawned`. The view's first render with an editable input calls `window.on_next_frame` to stamp `typable`. Session running, each stage's arrival and ready are stamped as their events are applied. `startup.rs` holds the times as `Duration`s since `opened`. At ready, or at the start's end, it formats one debug line:

`agent start zone=ID typable=MS running=MS launching=MS opening=MS|- continuing=MS|- applying=MS|- ready=MS|never`

The entity logs it once (`fcis R2`: pure code is given the times, never reads the clock). An attached or restored zone logs nothing.

### 12. The perf case `agent-start`
In `tests/perf/agent.rs`, the fake agent's script is:
1. `record`;
2. `expect initialize`, `wait-file init`, `respond`;
3. `expect session/new`, `wait-file new`, `respond`;
4. `expect session/prompt`, a chunk `Started.`, `end_turn`.

Brindle runs:
`agent Fake --no-restore --step-interval 0.1 --send early --key enter --wait-for Started. --action quit`
with `RUST_LOG=brindle=debug,warn`.

There are two runs:
- `instant` has its gates made beforehand, which gives Brindle's floor.
- `held` opens each gate 1 s after the record shows the request, which stands in for a slow agent.

The case parses the `agent start` line with a pure parser covered by the self-test. It checks that the record has `session/prompt` `early` after `session/new`. `summary.toml` gets a `[start]` table: `instant_typable_ms`, `instant_running_ms`, `instant_ready_ms`, `held_typable_ms`, `held_ready_ms` and `hold_ms`. It reports and never fails (`testing R14`). It runs on Linux, and Windows runs the self-test. Before this change, typable equals ready by construction, which is the baseline to quote.

*Rejected:* timing a real agent in the suite. It isn't hermetic (`testing R7`), so it is a manual check.

### 13. Other alternatives rejected
- **Prewarming an agent on a menu hover or at launch.** It spends seconds of CPU and an agent's quota on guesses, and its environment and directory aren't known until the profile opens.
- **Starting holders ahead of time.** A holder with no session exits by design (`process R1`), and starting one costs tens of milliseconds, not seconds.
- **Setting the starting values in parallel.** ACP answers each set with the whole option list, which the next set depends on (`agents-option-defaults` decision 12).

### 14. Sharing components with `agents-ui-ai-elements`
`agents-ui-ai-elements`, written in parallel, adds `Marker` (default and separator variants) and renames `Loader` to `Spinner`. Its "Markers" requirement in `ui-components` is the component's spec. It also makes footer items outline buttons. This change therefore adds no "Markers" requirement, and its footer rule is a separately named requirement ("Pending prompt input footer items"), so the two deltas archive in either order.

Whichever change is implemented first adds `Marker` as that change's spec says. If it is this one, it adds the default variant, with a `role="status"` difference listed in `ui/README.md` (GPUI has no accessibility tree), and the other adds the separator variant. The pending item is "drawn as a disabled control is", which holds for today's text labels and for its outline buttons alike.

`agents-directory-picker` rewrites "Opening an agent zone". This change leaves that requirement alone: its ADDED requirements say the zone takes typing and shows its steps.

*Rejected:* a second, startup-only line component. It would be two components for one AI Elements part.

### 15. A disabled input looks disabled, and its reason sits above the text (user feedback, 2026-12-06)
The user saw "Connecting to the terminal server" on the reason line, which `prompt_input.rs` draws beside the submit button in the bottom row. It pushed the add button to the middle, and the read-only text area looked like it took typing. Decisions 7 and 8 already remove the startup case: the input takes typing, and the steps show in the conversation. This decision covers the states that stay `Disabled` (choosing, login required, logging in, ready while reconnecting).

The reference is shadcn's Input Group (`apps/v4/registry/bases/base/ui/input-group.tsx`) and Textarea. A disabled control there is `data-disabled`, `opacity-50` and `cursor-not-allowed`, and an `InputGroupAddon align="block-start"` holds `InputGroupText` above the control. So:
- `PromptStatus::Disabled` draws the frame, the text area and the bottom row's controls at half opacity, with no caret and no hover.
- The reason and its action buttons move from the bottom row into the `block-start` addon, ahead of the attachments. They stay at full opacity, since they are what the user can act on.
- The bottom row no longer holds a reason line. The add button stays at the start and the options follow it, whatever the status.

*Rejected:*
- An overlay over the prompt area. No shadcn component overlays an input. It would hide a draft the user wants to see, and a modal layer in GPUI also needs its own focus handling.
- Keeping the reason in the bottom row, right-aligned. It still competes with the options for width, and a long reason still moves them.

## Risks / Trade-offs

- [A user types a prompt meant for a conversation they will then choose] → Choosing keeps the input disabled. Only a `-p` prompt can wait through a choice, and that is what `-p` with `-c`/`-r` asks for.
- [A queued prompt goes out after starting values the user didn't see] → The values' notices come first in the log, and the pending options show what will be set.
- [A slow-to-start agent's queued prompt runs while the user has walked away] → The same holds for a prompt queued during a turn. The remove button stays.
- [The `-p` prompt now survives a quit, where it was dropped] → Stated in the spec. It is the queue's existing rule.
- [Around 80 match sites change for the struct variant] → Mechanical. The exhaustive matches (`types R2`) find every one.
- [The first frame mark is a frame after layout, not the moment pixels reach the screen] → The perf case compares runs of the same mark.

## Migration Plan

None for users. Dev cores built before this change refuse early prompts as not ready, and the client falls back (decision 4). The per-build server copies upgrade the core on the next launch. Rollback is a revert: the transcript stays decodable both ways, because a launching state encodes as before and other stages are ignored as unknown keys.

## Open Questions

1. **Prewarm an agent when its profile is likely next** (menu hover, the palette's highlighted row)? Recommendation: no, for the cost reasons in decision 13. Revisit if the logged times show `session/new` dominating for every user.
2. **Hint about npx.** When `Starting {profile}` runs past about 3 s and the command runs `npx`, show a muted line under the step: installing the adapter globally, or naming it directly, starts it 1.5–4 s faster. Recommendation: yes, as a follow-up. It needs a pure check of the command, and it is advice, so it should be dismissible.
3. **Keep a "Started in N s" line after ready?** Recommendation: no. Keep it in the debug log; the conversation stays clean.
4. **Typing while choosing a conversation or during a login?** Recommendation: not in this change. Both screens take the zone, and the server's rules for a prompt across a login demand are settled (`agents-login`).
