# Tasks

These follow design.md's recommended answers to its open questions 1 to 3 (Brindle's `/exit` wins, a busy agent asks, a read-only input takes none). Confirm them with the user first: answer 1 the other way changes 1.2, 1.3 and 5.4; answer 2 changes 4.3 and 5.3.

## 1. Pure code: the zone commands (`src/agent/commands.rs`)

- [x] 1.1 Add `ZoneCommand { Exit }` with `ALL`, `name`, `long` and `description` (design decision 2), and `CommandBy { Agent, Option, Zone(ZoneCommand) }` on `Pick::Command`, every `match` on them exhaustive. Verify with `cargo test -p brindle agent::commands` and `cargo clippy -p brindle --all-targets -- -D warnings`.
- [x] 1.2 `local_command` checks the zone commands first: `/exit` and `/brindle:exit` alone on one line (whitespace before and after ignored) are `Local::Zone(Exit)` whatever the agent offers, text after the word on the same line is `Local::TakesNothing { command }`, a second line makes it no command; `option_commands` counts the zone commands' names as taken (`exit-2`). Unit tests for each case in design.md's Tests, the agent offering `exit` among them. Verify with `cargo test -p brindle agent::commands`.
- [x] 1.3 `completion` lists the zone commands after the option commands, ranked as all commands are, with their descriptions and `CommandBy::Zone`, under the long name when the word starts with `brindle:`, and leaves out an agent command whose name is a zone command's; `Completion::lines` ends each row of Brindle's (`CommandBy::Option`, `::Zone`) with `  (Brindle)`. Unit tests for `/e`, `/`, `brindle:`, an agent `exit` and an option `Exit`. Verify with `cargo test -p brindle agent::commands`.
- [x] 1.4 `completion_key(key, &Completion)` returns `CompletionAction::Run` for enter when the highlighted row is a zone command whose short or long name is the word typed, and `Accept` for a partial word or tab (design decision 8). Unit tests, and the existing `completion_key` tests moved to the new signature. Verify with `cargo test -p brindle agent::commands`.

## 2. The model (`src/agent/model/`)

- [x] 2.1 `Submit::Zone(ZoneCommand)` and `Why::TakesNothing`: `ChatModel::submit` returns `Zone` for `Local::Zone` (the refusal cleared) and `Nothing(TakesNothing)` with the reason "/exit takes nothing after it" for `Local::TakesNothing`, composing first as before. Unit tests while ready and while a turn streams, `/exit now`, composing, and a two-line `/exit` sent as a prompt (`model/prompt.rs`). Verify with `cargo test -p brindle agent::model`.
- [x] 2.2 `KeyOutcome::Zone(ZoneCommand)` for `CompletionAction::Run`, the list closed; a press on a zone command's row (`suggestion_pressed`) writes `/exit ` and runs nothing (`model/options.rs`). Unit tests. Verify with `cargo test -p brindle agent::model`.

## 3. `brindle-ui`: a suggestion's badge

- [x] 3.1 Add `Suggestion::badge: Option<SharedString>`, drawn after the description as the outline `Badge` in muted colours with the description cut before it; fill `None` at every existing construction. Show a badged row in the gallery's prompt input, and list the badge in `ui/README.md` as an addition to shadcn's command item. Verify with `cargo test -p brindle-ui`, and the gallery's `-- --check` (it opens a window: ask first, or run it under `scripts/with-xvfb`).

## 4. The shell: from the zone to its close

- [x] 4.1 `AgentAsk::Close`; `Agent::prompt` acts on `Submit::Zone(Exit)` and the key path on `KeyOutcome::Zone(Exit)` alike: `AgentUpdate::ClearDraft`, then `AgentAsk::Close`, no request made. An entity test in `src/agent/tests.rs`: `/exit` emits both and `take_calls` is empty; `/exit now` emits neither and keeps the reason. Verify with `cargo test -p brindle agent::tests`.
- [x] 4.2 `suggestions_of` (`src/agent/view.rs`) passes `Some("Brindle")` as the badge for `CommandBy::Option` and `::Zone`, `None` for `Agent`. A unit test beside it. Verify with `cargo test -p brindle agent::view`.
- [x] 4.3 `ZoneTreeView` subscribes to `AgentAsk` with the window (`subscribe_in`) and turns `AgentAsk::Close` into `request_close_zone(id, …)`; `close.rs`'s list of close paths names `/exit`. Tests beside `closing_a_busy_agent_zone_asks_and_an_idle_one_closes_at_once`: an idle zone's `/exit` closes it (`Call::Close`, the tab exited as its only zone; with a terminal zone beside it, that zone active and the tab kept), a working one's emits `CloseZoneAsk` naming it and closes nothing. Verify with `cargo test -p brindle zone_view`.
- [x] 4.4 Update `docs/code-map.md`'s commands entry (zone commands, `CommandBy`, `Run`, `AgentAsk::Close`) and README.md's "Commands and options" (`/exit`, its long name, the confirmation when busy, the `Brindle` badge). Verify by reading both against the code.

## 5. End to end

- [x] 5.1 Add `tests/e2e/cases/agent_exit.rs` and its cases to the list, each `needs_fake_agent()`, using `agent.rs`'s script helpers and keeping another tab or zone open so the run reaches its dump: `agent-exit-idle` (an idle agent tab and a shell tab: `/exit` and enter close the agent tab, the fake agent's `received.jsonl` has no `session/prompt` after the first, and only the shell's session is listed). Verify with `scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e -- agent-exit` (on Linux; ask before a run on a desktop).
- [x] 5.2 `agent-exit-split`: a shell zone beside an idle agent zone; `/exit` leaves the shell zone alone in the tab, with `--- focus terminal`. Verify as 5.1.
- [x] 5.3 `agent-exit-busy`: a turn held behind a gate; `/exit` opens `--- confirm close target=zone:1 busy=1:working` with Cancel focused and `--- prompt` empty; escape leaves the zone, the turn working and focus in the prompt input; tab and enter close it. Verify as 5.1.
- [x] 5.4 `agent-exit-completion`: `/e` lists `/exit    Close this zone and end its agent  (Brindle)`; with the fake agent offering `exit` and `compact`, `/ex` lists Brindle's `/exit` once, and `/exit` and one enter close the zone with no `session/prompt` sent; `/exit now` and enter show `refusal="/exit takes nothing after it"` with the text kept. Check `agent-command-completion` still passes (it reads the agent's rows whole and Brindle's by their start), and add a marked row to the harness self-test's completion rows. Verify with `BRINDLE_E2E=1 cargo test --test e2e -- --self-test` and as 5.1 with `-- agent-exit agent-command-completion`.
- [x] 5.5 Update CLAUDE.md's description of the dump's completion rows (a row of Brindle's ends with `  (Brindle)`). Verify by reading it against `Completion::lines`.

## 6. Integration checks

- [x] 6.1 Run `cargo test --locked --workspace`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, the `agent-` e2e cases under `scripts/with-xvfb` at `BRINDLE_E2E_SLOW=2`, and `scripts/lint-commits`; report the counts.
- [x] 6.2 List the manual checks in the PR body, for `scripts/run-throwaway.sh` and `scripts/run-throwaway.ps1`: a pointer press on the `/exit` row writes `/exit ` and closes nothing; the `Brindle` badge in brindle-light, brindle-dark and solarized-dark and at a large profile font size, on Linux and on Windows; a real Claude and Codex zone ended by `/exit`, no process of the agent left and its conversation still offered under Agent Conversations….
