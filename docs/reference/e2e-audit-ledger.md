# e2e audit ledger

One verdict per e2e case, kept by the `e2e-audit` skill (`.agents/skills/e2e-audit/`), which says what each verdict claims and how the ledger is refreshed. A case is fluff only if a lower-tier test would fail for the same regressions it catches. Each entry's hash is of its case's text: `check_ledger.py --stale` lists the cases whose text has changed since.

Last full audit: 2026-12-05, on Opus at high effort. Every case was judged twice, the 175 cases the judges differed on were settled by a third reader (`Judges: A …, B …` in `Why`), and every `PARTS` and `SPLIT` then went to a refuting pass (`Refuted` and `Orchestrator` in `Why` mark what changed after it). A `MOVE` case stays until its lower test is written, and its `Harness` says what that test needs. A `PARTS` case can go only while the case in `Join held by` stays.

## Batch: agent

### agent-first-prompt
- Asserts: `brindle agent Fake -p hi` sends `hi` once the agent is ready and shows the answer in a single `Fake` tab; a relaunch restores the tab on the same session (`session=open`) with the turn shown and nothing sent again.
- Verdict: KEEP
- Why: More than one launch. The relaunch run restores the tab from the saved state and reattaches its session; the assertion that the restored conversation shows with the first prompt sent once needs the second launch, the state file and the reattach that only the composed app wires.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: d48d65749d64

### agent-launch-kinds
- Asserts: four refusals (unknown profile, `agent Shell`, `terminal Fake`, `agent` with no agent profile) exit 2 with their words before any window when run alone, and the same handed to a running Brindle, whose window gains no tab.
- Verdict: MOVE
- Why: Judges: A SPLIT, B KEEP. Neither. The alone runs happen before any window: `usage_refusal` checks the exit status and stderr of a Brindle refused in `main` before GPUI starts, which is exactly what the `cli-process` harness is for, so they move there rather than stay. The handed runs need a second process, but every link is tested or held: the refusal decisions and their `usage:` answer lines for a forwarded agent launch are `src/main.rs::a_forwarded_agent_launchs_refusals_are_usage_answers` (all three of this case's handed refusals plus the no-agent-profile one), the alone decisions `src/main.rs::a_launch_that_opens_its_own_tab_checks_its_profile`; a launcher forwarding an `agent` request to a running Brindle is `agent-handoff` (KEEP), and a forwarded launch answered `usage` making the launcher exit 2 with no tab opened is `instance-unknown-profile` (KEEP, `instance.rs::unknown_profile`, `terminal wrk` refused, then the window has only the tab it later asked for). Nothing must stay.
- Lower tier: the alone runs: a `cli-process` test running the built `brindle` with the case's two configs and the four argument lists, asserting status 2 and each refusal's words. The handed runs: parts, `src/main.rs::a_forwarded_agent_launchs_refusals_are_usage_answers`, `src/main.rs::forwarded_agent_requests_open_agent_tabs`.
- Harness: cli-process
- Join held by: the handed runs: instance-unknown-profile (a forwarded launch refused with a `usage` answer, the launcher exiting 2, no tab), agent-handoff (a launcher forwarding an `agent` request to a running Brindle)
- Confidence: medium
- Hash: 9005d1ca1470

### agent-handoff
- Asserts: `brindle agent Fake -p hi` run from another directory beside a running Brindle is handed to it: a second, active agent tab whose `session/new` carries the launching command's directory, answered.
- Verdict: KEEP
- Why: More than one Brindle process: a second launch forwarding its request and launch directory to the running instance, and the agent started in that directory (`cwd` in the recorded `session/new`).
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 077b60bb6cfa

### agent-turn
- Asserts: launch focus on the new agent tab's prompt; `--send` makes a draft and sends nothing; enter sends it once ready; a reply streamed in three chunks reads as one agent entry; the turn ends `end_turn`, `status=done`, the input empties and keeps focus; one `session/prompt`.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. Not needed for the composed path: `agent-first-prompt` and `agent-plan-dismiss` (both KEEP) run a prompt and its reply through the launched app, the latter typed into an idle agent's input, which also needs the launch focus on the prompt. What only this case carries is the three-chunk reply: the server sends `Hel` as `Added` and `lo`, `!` as `Appended`, and no staying case sends a second chunk of one message. That is a missing `client-real-core` harness, not an e2e need: the sink-to-zone half of `Appended` is `src/agent/tests.rs::an_update_emits_its_statuses_in_order_and_its_splices_once_after_them` (a real sink, `Appended` folded into `Hi there`, the draft cleared on the prompt's reply), the typed prompt clearing its draft is `src/agent/tests.rs::prompts_go_through_the_model_and_their_answers_come_back`, and the client sending a prompt and folding its turn is `src/server/client/session.rs::an_agent_session_starts_and_runs_a_turn` (a scripted core).
- Lower tier: a client-real-core test beside the ignored `src/server/client/session.rs::a_real_core_runs_an_agent_session_and_a_broken_one_stays_listed`, playing the case's three-chunk script, its sink feeding an `Agent` under the `src/agent/view/tests.rs` `Fixture`: type `hi`, enter, assert one agent entry `Hello!`, `done`, the emptied focused input, one prompt recorded.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 58e0671038f0

### agent-prompt-stdin
- Asserts: `brindle agent Fake -p -` sends a prompt read from a file and from a pipe (CRLF), one line ending dropped, and the reply shows; stdin over 256 KiB, empty, or not UTF-8 exits 2 with its words before any window.
- Verdict: SPLIT
- Why: Judges: A SPLIT, B KEEP. Neither. Stay: the `file` and `pipe` runs. `read_stdin_prompt` (`src/main.rs`) reads the process's own standard input, then `main` puts the text in place of `-` (`*prompt = PromptArg::Text(text)`) before the window opens: the OS and `main`'s wiring to a window, which only a launch with a window shows. Move: the `long`, `empty` and `not-utf8` refusals, all three before any window, to `cli-process`, which runs the real binary with a real file on stdin, so `take` on a real descriptor (A's reason to keep `long`) is run there too. The decisions and words are `src/main.rs::a_prompt_from_standard_input_is_checked` and `src/main.rs::a_prompt_from_standard_input_is_at_most_256_kib`.
- Lower tier: a `cli-process` test running `brindle agent Fake -p -` with each refusal's bytes as its standard input, asserting status 2 and the words; the decisions as cited.
- Harness: cli-process
- Join held by: n/a
- Confidence: medium
- Hash: 49d32256e164

### agent-seen
- Asserts: after a normal turn the agent tab's face shows the green dot (from a Shell tab in front); with a key typed into the prompt first, no dot.
- Verdict: KEEP
- Why: Pixels: the green dot on the tab face is measured in a capture. The seen rule is unit-tested (`src/agent/view/tests.rs::typing_marks_done_as_seen`), but the dot drawn on the strip is not.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: d24fa11c73a1

### agent-palette-commands
- Asserts: the command palette in an agent zone lists the agent's commands, Split Agent Right, Split Terminal Right and Close Tab, and no terminal command; a terminal's palette lists none of the agent's.
- Verdict: MOVE
- Why: The agent-zone filter is unit-tested (`src/actions.rs::an_agent_zone_lists_no_terminal_commands`, `src/actions.rs::palette_lists_only_available_actions`), but the terminal half depends on which actions the focused zone makes available, which the workspace composes. A `Workspace` test with an agent zone and a terminal zone opening the palette in each would assert the same lists; no server event matters beyond the agent being ready.
- Lower tier: view integration in `src/workspace.rs`'s tests: open the palette with focus in an agent zone and in a terminal zone, assert the listed labels.
- Harness: workspace-agent, workspace-terminal
- Join held by: n/a
- Confidence: medium
- Hash: 267392584ceb

### agent-close-confirm
- Asserts: Close Zone on a working agent opens the confirmation naming it, Cancel focused, turn going on; enter and escape cancel and return focus to the prompt; Close Tab on a tab of a working and an idle zone names only the working one; tab then enter closes the tab and ends both agents (one session left listed).
- Verdict: MOVE
- Why: The decision is pure (`src/agent/close.rs::a_busy_agent_among_the_zones_asks_naming_only_the_busy_ones`, `src/agent/close.rs::the_dialog_names_each_busy_agent`); the confirmation's keys and focus are a workspace dialog; the close reaching the server is `src/agent/tests.rs::life_events_and_leaving_the_session` (the zone sends `Close`) and `remote-agent/tests/agents.rs::closing_ends_an_agent_that_ignores_the_end_of_its_input`. No staying case closes an agent zone through Brindle's client against a real core. A workspace test with agent zones over client-real-core would make every assertion.
- Lower tier: view integration in `src/workspace.rs`'s tests with two agent zones (one fed `Working`), dispatching `CloseZone`/`CloseTab` and keys to the dialog; the session count from a real core.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: f86a9d3dea13

### agent-close-idle
- Asserts: Close Zone on an agent whose turn ended asks nothing; the zone and its tab close; the server lists one session (the agent ended, not detached).
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. A's reason is that no staying case closes an agent zone through the client to a real core, which is a missing harness, not an e2e need. The client's half (`close` sends `ToCore::Close`) is `src/server/client/session.rs::an_agent_session_starts_and_runs_a_turn`, the core ending the agent on a close is `remote-agent/tests/agents.rs::closing_ends_an_agent_that_ignores_the_end_of_its_input` (the agent gone, the session no longer listed). The zone tree's close is the same action a terminal zone takes.
- Lower tier: a test of an idle agent zone over client-real-core: Close Zone, no dialog, the zone gone, the session unlisted.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: ec6bf7b19942

### agent-multiline
- Asserts: shift-enter adds a line to the prompt and enter sends both lines as one prompt; the user entry and the agent's answer keep their line breaks; the input empties.
- Verdict: MOVE
- Why: The only part without a lower test is shift-enter in the agent's prompt area followed by enter sending one prompt with the line break (`ui/src/actions.rs` binds shift-enter to `TextAreaNewline`, but no agent view test types it). A typed prompt and a one-chunk message through the client are carried by staying cases (`agent-quit-restore`, `agent-first-prompt`); their text with a line break is content only. A view-fixture test typing `line one`, shift-enter, `line two`, enter, asserting `Call::Prompt("line one\nline two")` and the emptied input after the reply, covers the rest.
- Lower tier: view integration in `src/agent/view/tests.rs`: `simulate_input`, `simulate_keystrokes("shift-enter")`, `simulate_input`, `enter`; assert the call and the draft.
- Harness: view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 1e23982cb687

### agent-cancel
- Asserts: escape during a turn sends `session/cancel`, the turn ends `cancelled`, status `idle`, and the prompt input keeps its draft.
- Verdict: MOVE
- Why: Escape sending `Cancel` is `src/agent/view/tests.rs::escape_cancels_the_turn`; the cancel through the client to a real core and the `cancelled` end are carried by `agent-queue`'s staying restore runs (escape mid-turn). Nothing below asserts the draft survives escape. A view-fixture test with a draft typed before escape covers it.
- Lower tier: view integration in `src/agent/view/tests.rs`: type `draft`, escape while `Working`, feed `Ended { Cancelled }`; assert `Call::Cancel`, the draft and status `None` (idle).
- Harness: view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 6d7fa5546905

### agent-permission-keys
- Asserts: a permission request blocks the turn; tab from the prompt reaches reject first though the agent listed allow first; tab, enter answers reject and the agent receives `reject-once`, the turn going on to its end; the dump's entry line keeps the agent's option order; the never-sent call's tool entry is entry 2.
- Verdict: PARTS
- Why: Judges: A PARTS, B MOVE. A. B's gap, the dump keeping an allow-first order, is tested: `src/agent/model/attention.rs::a_permissions_rejects_come_first` feeds options allow first and asserts the buttons reject first and `entry_line` in the agent's order. Tab from the prompt reaching reject first for an allow-first request is `src/agent/view/tests.rs::tab_walks_the_prompt_the_row_the_permissions_and_stop` (`permission_allow_first`), the focus line's words `src/agent/view/tests.rs::the_focus_line_names_each_stop`, enter on a permission button answering it `src/agent/view/tests.rs::escape_cancels_the_turn`, the answer leaving the client and folding `src/server/client/session.rs::a_permission_answer_goes_out_and_is_folded`, the core answering the agent with the chosen option `remote-agent/src/acp/reduce/permission.rs::the_attached_clients_choice_answers_it_and_the_turn_works_again`. The joins are run by staying cases with the same kinds: `agent-permission-style` sends the same `ask` and answers by tab, tab, enter (allow-once, the second stop, a non-default one); `status=blocked` through the client is asserted by `agent-sessions-palette`; the never-sent call's tool entry before the request is asserted by `agent-quit-restore` for the same request. Reject against allow is only the option's id.
- Lower tier: `src/agent/model/attention.rs::a_permissions_rejects_come_first`, `src/agent/view/tests.rs::tab_walks_the_prompt_the_row_the_permissions_and_stop`, `src/agent/view/tests.rs::the_focus_line_names_each_stop`, `src/agent/view/tests.rs::escape_cancels_the_turn`, `src/server/client/session.rs::a_permission_answer_goes_out_and_is_folded`, `remote-agent/src/acp/reduce/permission.rs::the_attached_clients_choice_answers_it_and_the_turn_works_again`
- Harness: n/a
- Join held by: agent-permission-style (a permission request reaching the zone and a keyboard answer reaching the agent through a real core); agent-sessions-palette (`status=blocked`); agent-quit-restore (a never-sent call's tool entry before its request)
- Confidence: medium
- Hash: c3f31ce6663b

### agent-permission-style
- Asserts: a pending permission's row has the zone set's destructive tint and the allow button's red fill; once allowed (tab, tab, enter) neither the tint nor the card colour remains.
- Verdict: KEEP
- Why: Pixels: tint, fill and card colours counted in captures.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: f4460f10c3d4

### agent-ai-elements
- Asserts: the person's bubble on `muted`, the reply on no card, no border round tool lines, the failed line in red; dump tool lines for an in-progress and a failed call.
- Verdict: KEEP
- Why: Pixels: the bubble, card, border and red counts in a capture. The dump lines ride along.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 5210cc2fa630

### agent-working
- Asserts: while a tool call runs the zone's last line is the working row `Read main.rs`, the tab face spins and the motion clock runs; split, the working zone's header spins too; once the turn ends no working row, no spinner, the clock stopped.
- Verdict: MOVE
- Why: Dump state, no pixels. The working row and the clock are `src/agent/view/tests.rs::the_working_row_ends_the_conversation_while_the_turn_works`; the spinners are the tab strip's and zone header's reading of the zone's status, a workspace composition no lower test runs with an agent zone; and the turn's end here comes after a `tool_call_update`, an event kind no staying case carries through the client.
- Lower tier: view integration in `src/workspace.rs`'s tests with an agent zone fed a running tool call (spinner on tab and, after `SplitAgentRight`, on the zone header; `Motion::running`), then the end; the `tool_call_update` path over client-real-core.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 93bdcfd70108

### agent-tool-diff
- Asserts: a running call's open row (`tool_details = "open"`) dumps its diff item, hunk and summary and draws the added and removed lines in the zone set's diff colours; completed, the row closes; Toggle Tool Details opens it again.
- Verdict: SPLIT
- Why: The `open` run stays: Pixels, the added and removed line colours counted in a capture (its dump lines ride along). The `closed` and `toggled` runs are state: the row closing on completion is `src/agent/model/blocks.rs::a_tool_row_opens_while_its_call_runs_and_closes_when_it_finishes` and the toggle opening a closed finished row is `src/agent/view/tests.rs::the_zones_actions_act_on_the_agent`, but the completion arrives as a `tool_call_update`, which no staying case carries through the client. They move to client-real-core.
- Lower tier: the `closed` and `toggled` runs: a client-real-core fixture playing the case's script, asserting the row `open=no` after completion and `open=yes` after `ToggleAgentToolDetails`.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 02f927dabbc5

### agent-tool-output
- Asserts: Codex `_meta` command output streams into the open row as one output item (command, cwd, `exit=none`, the text so far) with the conversation at its end; at the exit the whole text, `exit=1`, `status=failed open=no summary="exit 1"`.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. A names `agent-tool-diff` as the join, but tool-diff's script sends a `tool_call` with a diff and a status update: `ToolItems` and `ToolChanged`, never `ToolOutput`, the event kind this case's assertions rest on (the server emits it in `remote-agent/src/acp/reduce/tools.rs`). No staying case carries `ToolOutput` through the client, so the join is unheld and a lower test composing it can be written.
- Lower tier: a client-real-core test playing the case's script, its sink feeding an `Agent`, asserting the output item while it runs and at its exit, and the row's line.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 91592ab3d328

### agent-client-terminal
- Asserts: the agent is offered terminals; its `terminal/create` runs `sh -c` in the case's directory and wait, output and release are answered (`exitCode 2`, `one\ntwo\n`); the tool row naming the terminal shows an output item with the command line, cwd, `exit=2` and the text.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. The server's half is a real-process test (A's and B's citation agree), but Brindle's part, the output item reaching the zone, is a terminal's output shown in a tool call, which the server streams as `ToolOutput` with its exit (`remote-agent/src/acp/reduce/terminals.rs`), a kind no staying case carries through the client (`agent-tool-diff` sends a diff). The offer of terminals rides every spawn request at its default, which the staying cases send.
- Lower tier: a client-real-core test playing the case's script, asserting the tool entry's output item in the zone.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: d94485be2f33

### agent-client-terminal-off
- Asserts: with `terminals = false` on the profile the agent's `initialize` offers no terminal, and its `terminal/create` is answered `-32601`.
- Verdict: MOVE
- Why: Refuted (PARTS to MOVE): no client test sends `terminals: false` in the spawn request (every `src/server/client/session.rs` test uses `true`), and the named holder, agent-first-prompt, sends the default, so a client that sent `true` for every profile would pass everything else. Before: The profile's `terminals = false` reaching the spawn request, and the core offering nothing and refusing the method, are each tested; the request travelling through Brindle's client to a real core is the ordinary spawn every staying agent case makes, differing here only in that field's value.
- Lower tier: `src/agent/spawn.rs::a_restart_takes_a_new_zones_command_arguments_and_environment`, `remote-agent/tests/agents.rs::an_agent_not_offered_terminals_is_refused_them`
- Harness: unit
- Join held by: n/a
- Confidence: medium
- Hash: 31ee9ef28562

### agent-tool-raw
- Asserts: a call with only a raw input shows it (`which=input "*** Begin Patch"`, `open=no items=0`); a call with content shows its text item and no raw value.
- Verdict: PARTS
- Why: The decoder reading a string `rawInput` as text, the detail rule (raw values only without items), the row state for a call with only a raw value, and the dump's `--- raw` and item lines are each tested; the `tool_call` event through the client into the zone is carried by `agent-ai-elements`, which differs only in the call's fields.
- Lower tier: `remote-agent/src/acp/v1/decode.rs::raw_values_read_as_text_and_locations_by_their_path`, `src/agent/tool.rs::a_detail_is_items_then_locations_then_raw_values_only_without_items`, `src/agent/tool.rs::anything_but_content_also_has_a_detail`, `src/agent/tool.rs::a_row_state_follows_the_permission_the_hand_then_the_policy`, `src/agent/model/blocks.rs::the_dump_lists_a_tool_calls_content`
- Harness: n/a
- Join held by: agent-ai-elements (`tool_call` updates from the real core reaching the zone through Brindle's client)
- Confidence: medium
- Hash: c0823ce7211b

### agent-tool-review
- Asserts: Codex's captured Guardian review reads `review=in_progress` while it runs and `approved · risk low` once done; a several-line command title with no content reads `open=no items=0`; a review aborted by escape reads `status=failed summary="aborted" review=aborted`.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. The reading is pure, but A's joins don't stand: escape's `session/cancel` through a real core rests on `agent-queue`, which this ledger settles as MOVE, and `agent-cancel` is MOVE in the agreed table, so no staying case sends `AGENT_CANCEL`; and the review completes through `tool_call_update`s (`ToolChanged` carrying raw input and result), which only `agent-tool-diff`'s `closed` run carries, and I couldn't tell from the agreed table that this share of that SPLIT stays.
- Lower tier: a client-real-core test replaying the two captures' updates, asserting the tool lines; escape through the view fixture for the abort.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: ad6b9cdc6ea4

### agent-tool-settings
- Asserts: `[agent]` keys: by default running and finished rows closed; `tool_details = "closed"` with `tool_details_when_done = "open"` opens the finished one only; the config rewritten while Brindle runs opens both on `reload_config`; a bad value shows on the config line.
- Verdict: MOVE
- Why: The row rule is `src/agent/tool.rs::a_row_state_follows_the_permission_the_hand_then_the_policy` and the config keys are `src/config.rs`'s `agent_tool_details_*` tests (`a_bad_tool_details_value_names_the_key_and_its_values` for the bad value, by name, not read). What no lower test composes: a reload from the config file reaching an open zone's policy (`reload_config` reads `Config::path()`), and the first call's completion arriving as a `tool_call_update`, which no staying case carries through the client.
- Lower tier: view integration with the config path passed in: an agent fixture fed a completed and a running call, the file rewritten and `ReloadConfig` dispatched, asserting both rows open; the completion through client-real-core.
- Harness: config-path, view-fixture, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 0158feb55d3d

### agent-tool-bounds
- Asserts: 200 KiB of streamed output keeps its newest whole lines within 64 KiB, counting what it dropped, `summary="exit 0"`; a call with 40 items keeps 32 and reads `more=8`.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. The bounds are the server's and the transcript's, tested below, but the output arrives as `ToolOutput` pieces, a kind no staying case carries through the client (`agent-tool-diff` sends one diff), so A's join is unheld.
- Lower tier: a client-real-core test playing the case's script, asserting the kept item, `omitted=` and `more=8`.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: d69fd2c8cc39

### agent-tool-restore
- Asserts: quit mid-turn with a running call's diff and a pending permission about it; the next launch restores the zone with the call's line (`open=permission`, its counts), item and hunk, and the permission `outcome=pending detail=1`.
- Verdict: PARTS
- Why: Judges: A PARTS, B KEEP. A. The second launch is a chain whose links are tested or held: a diff reaching an attached client as `ToolItems` and the same content in a detached session's replay is `remote-agent/tests/agents.rs::a_diff_reaches_an_attached_client_as_tool_items_and_a_detached_ones_replay`; the zone showing a pending permission's call detail under both `tool_details`, with the dump words this case checks, is `src/agent/model/blocks.rs::a_pending_permission_shows_its_calls_detail`. The relaunch restoring a zone mid-turn with a pending permission about a tool call is `agent-quit-restore` (the same quit, the same `ask`); a diff's `ToolItems` reaching the zone through the client is `agent-tool-diff`'s pixel run, which must stay. The diff is content in the replay, folded by the same sink.
- Lower tier: `remote-agent/tests/agents.rs::a_diff_reaches_an_attached_client_as_tool_items_and_a_detached_ones_replay`, `src/agent/model/blocks.rs::a_pending_permission_shows_its_calls_detail`
- Harness: n/a
- Join held by: agent-quit-restore (a quit with a pending permission, a relaunch restoring the zone from the replay); agent-tool-diff (a diff's `ToolItems` reaching the zone through a real core, its `open` run)
- Confidence: medium
- Hash: 944e213d6369

### agent-tool-page
- Asserts: a session waiting on a permission whose call is more than a page back, restored by a relaunch, starts its zone at that call (entry 2, `earlier=1`), with the diff and `outcome=pending detail=1`; the live zone held the whole conversation.
- Verdict: PARTS
- Why: Judges: A PARTS, B KEEP. A. Where the page starts is the server's, tested with a real core: `remote-agent/tests/agents.rs::a_paged_attach_waiting_on_a_permission_holds_its_tool_call_from_pages_back` (the window starts at the tool entry, the diff in it, the permission answerable). The zone's half, a page starting at the permission's call showing its detail, is `src/agent/model/blocks.rs::a_restored_page_starting_at_the_permissions_call_shows_its_detail`. The relaunch restoring a paged conversation through the client, with `earlier=` driving the fetch, is `agent-earlier-scroll`; a pending permission's restore is `agent-quit-restore`; the diff's `ToolItems` reaching the zone is `agent-tool-diff`'s pixel run. Where the window starts is a value the server decides.
- Lower tier: `remote-agent/tests/agents.rs::a_paged_attach_waiting_on_a_permission_holds_its_tool_call_from_pages_back`, `src/agent/model/blocks.rs::a_restored_page_starting_at_the_permissions_call_shows_its_detail`
- Harness: n/a
- Join held by: agent-earlier-scroll (a relaunch restoring a paged conversation); agent-quit-restore (a relaunch restoring a pending permission); agent-tool-diff (a diff's `ToolItems` reaching the zone)
- Confidence: medium
- Hash: 81cf7259d3d9

### agent-tool-theme
- Asserts: an agent profile with the dark `e2e` theme in a `brindle-light` window draws a diff's added and removed lines in the `e2e` zone set's colours.
- Verdict: KEEP
- Why: Pixels: the diff line colours counted in a capture.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: f696db162c17

### agent-permission-detail
- Asserts: a pending permission about a running call shows its diff (`detail=1`) while the row reads `open=permission`, under either `tool_details`; allowed by tab, tab, enter, the row is `open=yes` or `open=no`; content sent only in the request, for a call never sent, makes a tool entry `open=permission items=1`.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. The first two runs' parts are tested (`src/agent/model/blocks.rs::a_pending_permission_shows_its_calls_detail`, both policies, pending and answered, the dump's words) and their joins held (a permission and its keyboard answer by `agent-permission-style`, a diff's `ToolItems` by `agent-tool-diff`). The `request-only` run isn't: `remote-agent/src/acp/reduce/tools.rs::a_permissions_tool_call_brings_its_content_but_never_its_title` gives content for a call already sent (`tool_call("c1")` first), and I found no reducer or real-process test of a request whose content names a call the log doesn't have. So a test must be written first.
- Lower tier: unit in `remote-agent/src/acp/reduce/tools.rs`: a permission request naming an unsent call with a diff in its `content` adds a tool entry holding that diff before the request. The other runs are parts as cited.
- Harness: unit
- Join held by: the first two runs: agent-permission-style (a permission and its keyboard answer), agent-tool-diff (a diff's `ToolItems`)
- Confidence: medium
- Hash: 84e736741ce0

### agent-thoughts
- Asserts: a thought before the agent's message shows closed (`thought open=false "pondering"`); Toggle Agent Thoughts opens it.
- Verdict: MOVE
- Why: Orchestrator: PARTS to MOVE, because its named holder, agent-earlier-page, does not stay, and no staying case was shown to carry a thought chunk live through the client. Before: A thought followed by a message starting closed and `ToggleAgentThoughts` opening it are asserted by the view test; the dump's thought line by the dump test. The thought chunk through the client into the zone, live, is carried by `agent-earlier-page`'s live run (thoughts then messages, content differing).
- Lower tier: `src/agent/view/tests.rs::the_zones_actions_act_on_the_agent`, `src/agent/model/dump.rs::the_dump_shows_each_part_and_link`
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 9c3490755b4d

### agent-scroll
- Asserts: a conversation longer than the zone is at its end; shift-pageup leaves it (`at=away`); Scroll Agent to Bottom returns (`at=end`).
- Verdict: MOVE
- Why: Scroll state with no pixels. `src/agent/view/tests.rs::the_zones_actions_act_on_the_agent` dispatches `AgentScrollToBottom` only from the end (the default), and no view test presses shift-pageup through the keymap. A view-fixture test pressing shift-pageup on a long conversation, then dispatching `AgentScrollToBottom`, asserting `Follow`, covers it. (The reply's two chunks are an `Appended` join, which `agent-turn`'s move covers.)
- Lower tier: view integration in `src/agent/view/tests.rs`: `simulate_keystrokes("shift-pageup")` on a long fed conversation, assert away; dispatch `AgentScrollToBottom`, assert `Follow::AtEnd`.
- Harness: view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 27cdf13f388d

### agent-earlier-page
- Asserts: after a 400-entry turn left detached, a relaunch restores the zone with only the newest page (its first entry past 1, through the last), `earlier=` counting the entries before it, and the tab titled with the conversation's title.
- Verdict: MOVE
- Why: Judges: A PARTS, B KEEP. Neither. The page's share is parts: the server's newest page with its title and its count is `remote-agent/tests/agents.rs::a_long_session_attaches_with_its_newest_page_and_fetches_the_rest_back`, and the relaunch restoring this same session from its newest page is `agent-earlier-scroll` (KEEP), whose fetch to `earlier=none` needs the `Window` count to arrive. The tab title isn't held: A names `agent-session-title`, which this ledger settles as MOVE, and `agent-earlier-scroll` carries the title in its pages but never asserts the tab, so no staying case checks a conversation title reaching the tab strip. That is the `Workspace` with an agent zone, a missing harness.
- Lower tier: the title: a `Workspace` test holding an agent zone fed a conversation title in a replay, asserting the tab's title. The page: parts, `remote-agent/tests/agents.rs::a_long_session_attaches_with_its_newest_page_and_fetches_the_rest_back`.
- Harness: workspace-agent
- Join held by: the page share: agent-earlier-scroll (a relaunch restoring the paged 400-entry conversation)
- Confidence: medium
- Hash: cb1227d992a6

### agent-earlier-scroll
- Asserts: on a relaunch's attach, shift-pageup reaches the Earlier row, each page goes in front until the zone holds all 401 entries with their parts, away from the end, the motion clock stopped and no notification.
- Verdict: KEEP
- Why: More than one launch: the fetches page a session attached by a relaunch. Parts are below (`src/agent/view/tests.rs::the_earlier_row_fetches_in_view_and_spins_until_the_page_comes`, the core's fetch tests), but the restore and the fetch round trips through Brindle's client against the real core are the composed app's.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: 67eae0dbc50a

### agent-earlier-reattach
- Asserts: the long conversation attached again after it was fetched to its start starts each time from the newest page, with as many earlier entries as the first attach, and scrolling up fetches it all again (twice).
- Verdict: PARTS
- Why: Judges: A PARTS, B KEEP. A. The server keeps no fetch state for a later attach: `remote-agent/tests/agents.rs::a_long_session_attaches_with_its_newest_page_and_fetches_the_rest_back` fetches to the start from one client, then attaches from another and gets a page again. A fresh Brindle process carries no client state. Each run here is the relaunch, restore and 60 shift-pageups to `earlier=none` that `agent-earlier-scroll` runs on the same session; repeating it adds launches, not a link.
- Lower tier: `remote-agent/tests/agents.rs::a_long_session_attaches_with_its_newest_page_and_fetches_the_rest_back`
- Harness: n/a
- Join held by: agent-earlier-scroll (a relaunch restoring the paged conversation and fetching it to its start through a real core)
- Confidence: medium
- Hash: 9e70a1b46fd5

### agent-copy
- Asserts: Copy Last Agent Message puts `Hello!` on the clipboard, and a paste into the prompt input shows it.
- Verdict: PARTS
- Why: The copy writing the last agent message to the clipboard and a text paste typing into the prompt are each asserted in the view fixture's (test) clipboard; the message reaching the zone through the client is carried by `agent-first-prompt`. The platform clipboard round trip is GPUI's, not the agent zone's.
- Lower tier: `src/agent/view/tests.rs::the_zones_actions_act_on_the_agent`, `src/agent/view/tests.rs::a_pasted_image_is_attached_and_pasted_text_is_typed`
- Harness: n/a
- Join held by: agent-first-prompt (a one-chunk agent message from a real core reaching the zone through Brindle's client)
- Confidence: medium
- Hash: 5eb6df3b47f0

### agent-markdown-render
- Asserts: an agent message using every block kind dumps one `--- block` line per part in order with its kind and shown text (styles dropped, HTML as written, an image as its text and link), a closed thought's parts, the entry lines keeping the source, and no parts for a user's `**hi**`.
- Verdict: MOVE
- Why: Orchestrator: PARTS to MOVE, because its named holder, agent-earlier-page, does not stay, and no staying case was shown to carry thought and message chunks of this shape live through the client. Before: Every kind's part and shown text is unit-tested in the renderer, and the dump's block and link lines, the thought's parts while closed and the user entry's lack of parts in the dump test; the message and thought chunks through the client are carried by `agent-earlier-page`, differing only in their text.
- Lower tier: `src/agent/markdown.rs::headings_atx_and_setext`, `src/agent/markdown.rs::emphasis_strong_strikethrough_and_inline_code`, `src/agent/markdown.rs::lists_bulleted_numbered_tasks_and_nested`, `src/agent/markdown.rs::quotes_hold_their_blocks`, `src/agent/markdown.rs::rules`, `src/agent/markdown.rs::tables_with_their_alignments`, `src/agent/markdown.rs::html_is_text_as_written`, `src/agent/markdown.rs::images_are_muted_text_linked_to_their_whole_target`, `src/agent/markdown.rs::code_blocks_keep_their_text_and_take_the_info_strings_first_word`, `src/agent/markdown.rs::the_dumps_shown_text`, `src/agent/model/dump.rs::the_dump_shows_each_part_and_link`
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 16a95161dca5

### agent-markdown-stream
- Asserts: while the agent holds the rest of its reply, an unclosed fence is already a `code:rust` part; the closing fence keeps it one part and the paragraph after it is the next; a reference link shows as written until its definition arrives, then as a link.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. The reply's later chunks arrive as `Appended`, and A's join holder, `agent-turn`, is settled MOVE here; no staying case sends a second chunk of one message. The streaming rules themselves are the model's.
- Lower tier: a client-real-core test playing the case's gated script, asserting the parts at each gate.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 5306ad5a0042

### agent-markdown-copy
- Asserts: Copy Last Code Block pastes `echo two\n`, the last message's last block as written; Copy Last Agent Message pastes the message's Markdown source.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. The code-block half is tested (`src/agent/view/tests.rs::code_blocks_copy_from_their_button_and_the_palette`, `src/agent/model/blocks.rs::the_last_code_block`), but Copy Last Agent Message is tested only with `Hello!` (`src/agent/view/tests.rs::the_zones_actions_act_on_the_agent`, `src/agent/model/blocks.rs::the_copy_actions_read_the_zones_copy`), where source and rendered text are the same: a copy of the rendered text would pass them and fail this case. A view test can make the assertion.
- Lower tier: view integration in `src/agent/view/tests.rs`: feed the case's Markdown answer, dispatch `CopyLastAgentMessage`, assert the clipboard holds the source with its fences.
- Harness: view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: c48ee228c247

### agent-markdown-links
- Asserts: the dump's link lines (target, text, action) for an inline, a reference, a bare, a `mailto:`, a `javascript:`, another host's `file:`, a local `file:` and an image's link; a URL in a code span is no link.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. The actions for both `file:` targets are `src/agent/markdown.rs::link_actions_follow_the_terminals_plan`, but here both are bare text in a list, and `src/agent/markdown.rs::bare_urls_link_in_plain_text_only` only finds bare `https://` URLs; no test finds a bare `file://` URL as a link (A's citations don't either). A's join holder for the message, `agent-turn`, also moves, though a single-chunk message's `Added` is carried by `agent-first-prompt`.
- Lower tier: unit in `src/agent/model/dump.rs` (or `markdown.rs`): the case's answer, asserting its eight link lines.
- Harness: unit
- Join held by: n/a
- Confidence: medium
- Hash: 0ba7099e4b9e

### agent-markdown-layout
- Asserts: a message's parts fill the row; in the capture the code block's right border is one column on every row, `px_3` inside the card, nothing of the border colour right of it, and its code starts less than a two-line label's header below its top border.
- Verdict: KEEP
- Why: Pixels: borders and the header measured in a capture.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: ebbc2de74a7c

### agent-markdown-long-table
- Asserts: a 120-row table, streamed with the agent holding the rest after row 70, and a 120-item list in one reply are one dump block line each, the head once and every row, the list numbered 1 to 120, the paragraph after them `part=3`.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. The reply is two chunks of one message across a gate, so its second half arrives as `Appended`, which no staying case carries through the client (A's holder, `agent-turn`, moves).
- Lower tier: a client-real-core test playing the case's gated script, asserting the four block lines.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 57aa3fcaf28f

### agent-zone-theme
- Asserts: an agent zone whose profile theme isn't the window's draws its card, muted and accent in that theme's zone set and none of the window set's, the strip keeping the window's background; split with the zone menu open, the window set's popover is in neither zone and the zone set's is in the active one.
- Verdict: KEEP
- Why: Pixels: token colours counted in captures.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: f389cd13bc18

### agent-split
- Asserts: Split Agent Right in an agent tab opens a second agent zone on the same profile, active, ready and focused on its prompt; the agent was sent two `session/new`.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. A keeps it because `ZoneTreeView`'s split can't start an agent in a test (no injectable connection) and nothing composes the client with a real core: both missing harnesses. `agent-zone-theme` (KEEP) also splits an agent zone but only waits for the new zone's `conversation entries=0` and checks the zones and a menu's pixels, not a second session started, ready and focused, so it doesn't hold this.
- Lower tier: a `Workspace` (or `ZoneTreeView`) test with an agent zone whose connection is passed in: dispatch `SplitAgentRight`, assert two zones, the second active with its prompt focused and a second spawn sent; over client-real-core for ready.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 4e08956ca98a

### agent-no-command
- Asserts: an agent profile whose command doesn't exist: `state=not-started` with the message naming it, the prompt disabled, the first prompt as the draft, and no session left on the server.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. A's reason, no staying case runs a spawn refusal through the client, is a missing harness; a client-real-core test spawning a missing command makes the same assertions.
- Lower tier: a client-real-core test spawning a missing command with a first prompt, its sink feeding an `Agent`: the not-started phase, the draft, and an empty listing.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 45f9db809d24

### agent-first-prompt-login
- Asserts: an agent whose `session/new` needs a login and offers no method: `state=login-required`, the first prompt never sent and left as the draft, no login row, no waiting first prompt.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. A's join holder, `agent-login-terminal-env`, is settled MOVE here, and no staying local case carries a login state through the client. (`remote-agent-login-terminal` carries one over SSH, a remote endpoint that skips without Docker; I don't count it for the local path.)
- Lower tier: a client-real-core test with the case's script and a first prompt, asserting the phase, the draft and no prompt recorded.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 8a6c45de1524

### agent-login
- Asserts: run 1: a login demanded by `session/new` shows the agent's message, a disabled prompt, no login row. Run 2: a prompt answered `-32000` while another waits: the turn fails, the waiting prompt is held `login-required resend=no`, Remove Queued Prompt discards it, the prompt stays disabled, the first turn kept, only `one` and `two` sent.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. A's three join holders (`agent-login-terminal-env`, `agent-login-prompt`, `agent-queue`) are all settled MOVE here, so no staying case carries a login state or an `AGENT_UNQUEUE` through the client.
- Lower tier: a client-real-core test with the view fixture, playing the case's two scripts.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: a09b7efcc9f0

### agent-login-methods
- Asserts: an agent needing a login at the start offers two methods, nothing chosen; tab, space, tab, enter chooses the first and the zone shows it logging in until `authenticate` is answered; then ready, a typed prompt answered, one `authenticate` for `oauth-personal`.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. A's reason is that no staying case sends `AGENT_LOGIN` through the client to a real core: true, and a missing harness. The client's half is `src/server/client/session.rs::a_login_goes_out_as_agent_login_and_its_answers_come_back` (a scripted core).
- Lower tier: a client-real-core test with the view fixture, playing the case's script and keys.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 756f0496fb42

### agent-login-fails
- Asserts: a failed `authenticate` offers the methods again with the agent's words; tab, down, tab, enter chooses the other and logs in; `authenticate` sent for both in order.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. Not inherently e2e: the failure's crossing through the client to the zone is a missing client-real-core harness, as for `agent-login-methods`, which moves too.
- Lower tier: a client-real-core test with the view fixture, playing the case's script.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: ed659aaa4349

### agent-login-cancel
- Asserts: while logging in, Cancel login is the one stop; enter sends `$/cancel_request`, the methods come back, the late answer starts nothing, and choosing again logs in (two `authenticate`, two `session/new`).
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. The cancel request's crossing to a real core is a missing client-real-core harness, not an e2e need.
- Lower tier: a client-real-core test with the view fixture, playing the case's script.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 14131030654c

### agent-login-prompt
- Asserts: a prompt answered `-32000` while another waits: the turn fails and the waiting prompt is held; shift-tab, space, tab, enter logs in; the held prompt turns `resend=yes` and Send Again sends it in the same session; the failed turn kept.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. A login and a resend through the client to a real core are a missing client-real-core harness; nothing here is inherently e2e.
- Lower tier: a client-real-core test with the view fixture, playing the case's script with shift-tab.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 170315640dbe

### agent-first-prompt-after-login
- Asserts: `-p hi` to an agent needing a login shows `hi` read-only (`first="hi"`) through the login, and `hi` is sent once when ready.
- Verdict: MOVE
- Why: The zone's rule is `src/agent/tests.rs::a_first_prompt_after_a_login_is_sent_if_unchanged`; the login join is carried by no staying case.
- Lower tier: client-real-core fixture with the view fixture, a first prompt and the case's script.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 0382523e17fd

### agent-login-close
- Asserts: Close Zone on an agent that is logging in asks nothing; the tab closes and the agent ends on the server.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. A's join holders, `agent-close-idle` and `agent-login-methods`, are both settled MOVE here, so no staying case closes an agent zone or runs a login through the client.
- Lower tier: a test of an agent zone in `LoggingIn` over client-real-core: Close Zone, no dialog, the tab gone, the session unlisted.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 68a808eb3e24

### agent-login-terminal
- Asserts: after a prompt's login demand, the terminal method's choice shows its args, env and what it drops; choosing it opens a terminal zone beside the agent running the profile's command with `login`; its exit 0 restarts the agent (the core's notice), which resumes the same conversation; a new prompt is answered, the login zone gone, the earlier turn kept.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. The login program is the fake agent in a session whose output isn't checked; what crosses is its exit status, which the terminal server reports for any session (tested with real processes), into the zone tree's routing of a login zone's end to its agent, then a restart through the client. Those are a `workspace-session` test starting the login zone's session and a client-real-core restart: missing harnesses, not another program's behaviour.
- Lower tier: a `Workspace` test whose agent zone opens its login zone: the session started beside it with the plan, its exit 0 routed to the agent, and the restart over client-real-core.
- Harness: workspace-session, workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 660d4460f044

### agent-login-terminal-fails
- Asserts: a terminal login whose program exits 1: its zone closes, the methods show again with `the login program exited with status 1`, the agent still needs a login, no `authenticate` sent.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. A's join holder, `agent-login-terminal`, is settled MOVE here.
- Lower tier: as for `agent-login-terminal`: a `Workspace` test whose login zone's session exits 1.
- Harness: workspace-session, workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: a01fa082f376

### agent-login-terminal-env
- Asserts: a running terminal login's zone sits right of the agent zone, the agent zone shows it running with its prompt disabled, and the login program got `LOGIN_MODE=device` and not `PATH=/nowhere`.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. A session's program getting exactly the request's environment is the terminal server's, tested with real processes (`remote-agent/tests/core.rs` and `holder.rs` each have `a_session_gets_exactly_the_requests_environment`, read by name only). What only this case composes is the plan's variables going into the login zone's spawn request, beside the agent zone: a `workspace-session` test can assert that request.
- Lower tier: a `Workspace` test: the login zone's spawn request carries `LOGIN_MODE=device` and no `PATH`, in a zone right of the agent's.
- Harness: workspace-session, workspace-agent
- Join held by: n/a
- Confidence: medium
- Hash: 3035cb95d906

### agent-acp-version
- Asserts: an agent refusing ACP 1 and one answering version 2 each end `state=failed session=ended` with the version message and a notice holding the agent's stderr, no exit status; neither is sent `session/new`.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. A failed agent and an ended session from a real core through the client is a missing client-real-core harness; no staying case ends a session (the `EXIT` life event) under an agent zone, but a lower test can.
- Lower tier: a client-real-core test with each script, asserting the phase, the message and the stderr notice.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: d746d2599400

### agent-exit
- Asserts: an agent exiting with status 3 mid-turn with a prompt waiting: `state=exited:3`, the prompt held `agent-stopped resend=no`, Remove Queued Prompt clears the row, `status=error`, only `one` sent.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. The zone's half is `src/agent/view/tests.rs::after_an_exit_send_again_is_unavailable_and_discard_clears_the_row` (send again unavailable after an exit, discard clearing the row and sending nothing). The agent here offers no continue, so its exit ends the session (`EXIT`); `agent-continue-not-restored`'s resume-capable agent keeps its session, so no staying case carries that event, nor a slot held at an exit. A missing client-real-core harness, not an e2e need.
- Lower tier: a client-real-core test with the view fixture, playing the case's script.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 260f45a87fe3

### agent-queue
- Asserts: `queue`: a prompt during a turn waits, Remove takes it back, the next waits, a third stays in the input, `end_turn` sends the waiting one. `held`: `max_tokens` holds it `resend=yes`, a new prompt goes beside it, Send Again queues it. `stop`: escape holds it `cancelled`, the row's send again from the keyboard sends it, a failed turn holds the next and discard clears it. `restore`: a held prompt survives quit and relaunch, nothing sent again.
- Verdict: MOVE
- Why: Judges: A KEEP, B SPLIT. Neither. The `queue`, `held` and `stop` runs carry `AGENT_UNQUEUE`, `AGENT_RESEND` and `AGENT_CANCEL` through the client to a real core, which no staying case does; the client's halves are `src/server/client/session.rs::a_queued_prompt_is_removed_and_a_third_refused` and `src/server/client/session.rs::a_cancel_holds_the_queued_prompt_which_is_resent_or_discarded` (a scripted core), the view's `src/agent/view/tests.rs::enter_during_a_turn_queues_and_with_the_slot_taken_keeps_the_text`, so a client-real-core test composes them (A's KEEP rests on the missing harness). B keeps `restore` for its second launch, but that link is held: `agent-quit-restore` quits with a prompt in the slot and asserts it restored by the relaunch, sending nothing again; held against waiting is the slot's content, folded by the same sink. Nothing must stay.
- Lower tier: the `queue`, `held` and `stop` runs: a client-real-core test with the view fixture, playing each script and its keys. The `restore` run: parts, its relaunch held by `agent-quit-restore`.
- Harness: client-real-core, view-fixture
- Join held by: the `restore` run: agent-quit-restore (a slot restored by a relaunch, nothing sent again)
- Confidence: low
- Hash: 2aece35207d7

### agent-quit-restore
- Asserts: quitting with an agent waiting on a permission and a prompt waiting asks nothing; the next launch restores the tab with the tool entry, the pending permission and the waiting prompt, and the first prompt isn't sent again.
- Verdict: KEEP
- Why: More than one launch: quit, relaunch, restore and reattach.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 4052300fe0dc

### agent-sweep
- Asserts: an agent session left detached and recorded nowhere (a later run's quit replaced the state file) is swept into an agent tab at the next launch, its conversation shown and nothing sent again.
- Verdict: KEEP
- Why: More than one launch: three runs, the sweep at the third reading the server's listing against the state file.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 07a557e36629

### agent-sessions-palette
- Asserts: the sessions palette of a later launch lists a detached agent session as `agent · blocked` with its command; enter attaches it as an agent tab showing the pending permission; `picker_kill` ends it.
- Verdict: KEEP
- Why: More than one launch: the session was started and left detached by an earlier run and is listed, attached and killed from later ones.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: ddfb81c76c3d

### agent-notify
- Asserts: in a background tab a permission request notifies `Fake needs permission` with the command and options, a normal end notifies `Done`, answering in front raises nothing; with `when = "always"` the active tab notifies both, with `agent = false` nothing; a replay after quit and relaunch notifies nothing though it shows the pending permission.
- Verdict: SPLIT
- Why: The `live`/`replayed` runs stay: more than one launch (quit, relaunch, replay notifying nothing). The `background`, `always` and `off` runs are a single launch: the words are `src/agent/model/attention.rs::notification_words` and `src/agent/model/attention.rs::a_permission_notice_gives_the_context` (by name), the zone's done notice `src/agent/tests.rs::events_through_the_sink_reach_the_model_and_the_first_prompt_goes_once`; the `when` and per-source policy and the background-tab routing are the workspace's, which `workspace-terminal` tests compose only for terminals. The permission event's join is held by this case's own staying `live` run, which notifies it.
- Lower tier: the `background`, `always` and `off` runs: view integration in `src/workspace.rs`'s tests with an agent zone fed a permission and a turn's end, in a background and in the active tab, under each `[notifications]` setting, asserting the notify log.
- Harness: workspace-agent
- Join held by: n/a
- Confidence: medium
- Hash: 7fdc5c2f441b

### agent-session-title
- Asserts: the tab reads the profile's name and the dump the agent's readable name; the agent's two-line title becomes the tab title on one line and names the `Done` notice; a cleared title restores `Fake`; a renamed tab keeps `Build` and the notice adds it.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. A keeps it because the `Workspace`'s half needs an agent zone in a `Workspace` test, which no seam allows: that is the `workspace-agent` harness, missing, not an e2e need. No staying case asserts a conversation title on the tab (`agent-earlier-scroll` carries one in its pages but checks no tab), so it isn't parts either.
- Lower tier: a `Workspace` test holding an agent zone fed a title, a cleared title and a turn's end, with `rename_tab`, asserting the tab titles and the notify log under `when = "always"`; the title's crossing over client-real-core.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 61d69b13ef30

### agent-usage
- Asserts: usage of 29,754 of 400,000 at $0.25 reads `7% context` at `level=normal`; a session-info update and a fuller usage with no cost turn it `85%`, `level=high`, keeping the cost, and the `--- session-info` line merges both updates; a relaunch shows the same lines, the agent not started again.
- Verdict: MOVE
- Why: Judges: A PARTS, B KEEP. Neither. A's join holders don't carry the value: `agent-turn` moves, and no staying case sends a `usage_update` or a session-info update, so the conversation's usage and details reach the zone through the client only at their defaults. B's second launch is a restore whose wiring `agent-quit-restore` and `agent-first-prompt`'s relaunch hold (a detached agent session attached again, nothing sent again); the usage in the replay is the server's, tested below by A's citations. A client-real-core test sending the updates and attaching again from a second client makes every assertion.
- Lower tier: a client-real-core test playing the case's gated script, asserting the usage and session-info lines live and after an attach from another client.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 31b95bed9c91

### agent-limits
- Asserts: Claude's `_claude/rateLimit` with two windows, resets from the wall clock, dumps `Week 81% · resets 2d` at `level=high` with the overage and a `--- limit` line per window; a second update shows `5h 92% · resets 3h`; the order usage, limits, session-info.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. A's join holder, `agent-turn`, moves, and no staying case carries a usage update. The view passing the wall clock to the dump is what a view-fixture test fed resets relative to the clock checks (B's point); the update's crossing needs client-real-core as well, since `agent-usage`, which B named for it, moves here too.
- Lower tier: view integration in `src/agent/view/tests.rs`: feed the rate-limit update with resets from the wall clock, read the view's dump, assert the lines; then the second; the crossing over client-real-core.
- Harness: view-fixture, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 4d6cc934099d

### agent-session-rename
- Asserts: renaming the tab `Build` sends one `session/set_title` with `Build` to an agent offering titles, and a later launch's sessions palette lists `agent · done · Build · updated 1970-01-01`; an agent not offering titles is sent nothing and its tab still reads `Build`.
- Verdict: MOVE
- Why: Judges: A KEEP, B SPLIT. Neither. The rename reaching the client (`Workspace::rename_tab` to the agent zone) is a `workspace-agent` test, and `AGENT_SET_TITLE` to a real core a client-real-core one: missing harnesses, so A's KEEP doesn't stand. B keeps the `list` run for its second launch, but every link of that chain is tested: the core titling the conversation and the listing carrying it is `remote-agent/tests/agents.rs::a_rename_reaches_the_agent_and_its_answer_titles_the_conversation` (it asserts the listed agent title), the palette row's words `src/picker/sessions.rs::an_agent_row_reads_its_conversations_title`, and a later launch listing a detached agent session in the palette is `agent-sessions-palette`. Nothing must stay.
- Lower tier: a `Workspace` test with an agent zone: `rename_tab` to `Build`, a set-title request only when the capability is offered; over client-real-core, the listing's title after it.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: low
- Hash: 3c708b1e1293

### agent-settings-profiles
- Asserts: the settings dialog's Profiles list shows an agent profile last and marked, refuses Edit and Duplicate with the config-file note writing nothing; saving another profile leaves the agent's table byte for byte; alt-up moves it above `Shell`, whole.
- Verdict: MOVE
- Why: No agent zone and no server: the settings dialog's state and the config file it writes. A `SettingsDialog` test hosted in a test window with its config path passed in would make every assertion (the dialog line from its model, the file contents after each action).
- Lower tier: view integration with the settings dialog: open on a config holding the case's agent table, dispatch the same actions, assert the dialog state and the written file.
- Harness: settings-dialog, config-path
- Join held by: n/a
- Confidence: high
- Hash: ff0a02345412

### agent-broken
- Asserts: with the sink-panic fault switch, the zone reads `state=broken`, its tab kept, and the session stays running on the server, listed detached.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. `src/server/client/session.rs::a_real_core_runs_an_agent_session_and_a_broken_one_stays_listed` makes the server half's assertions against a real core (the sink's panic breaks the session, which stays listed, detached), but it is `#[ignore]`d, so it covers nothing today; enabling it is the move, not a reason to keep the case.
- Lower tier: that test, enabled in CI, its sink feeding an `Agent` to assert the broken state.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 60a357ec26ec

### agent-first-prompt-before-the-session-runs
- Asserts: with the session start delayed after the core's answer, a launch's first prompt waits for the session to run, then goes once with no refusal.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. A's join for the start delay in a real run is `agent-prompt-before-the-attached-session-runs`, settled MOVE here, and `agent-first-prompt` runs the first prompt without the delay, the default the race needs widened. The race is in Brindle's client, which a client-real-core test with the delay passed in reaches.
- Lower tier: a client-real-core test with the start delay passed in (not a process variable), an `Agent` with a first prompt: one prompt sent, no refusal.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 8bd674c060a5

### agent-prompt-before-the-attached-session-runs
- Asserts: a relaunch attaching the detached session with its start delayed: the input isn't ready while the replay shows the agent ready; once the session runs, enter sends `hi` once with no refusal.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. The relaunch restoring and attaching a detached agent session is held by `agent-first-prompt` and `agent-quit-restore`; what this case adds is the client's set-up window after an attach, widened by the fault switch, which a client-real-core test attaching from a second client reaches.
- Lower tier: a client-real-core test: start the session from one client, attach from another with the start delay passed in, enter through the view fixture; one `hi` sent, no refusal.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: low
- Hash: ef74c490f9c6

### agent-continue-resume
- Asserts: an agent offering `session/resume` exits after a turn: `state=exited:1`, Continue one Tab from the prompt, nothing restarted on its own; enter restarts it with `session/resume` of `s1`, the earlier turn shown once with the restart notice, the session open, and a new prompt reaches the new agent only.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. The restart through the client to a real core is held by no staying case (`agent-continue-not-restored` only exits), but that is a missing harness: the client's half is `src/server/client/session.rs::a_restart_goes_out_as_agent_restart_and_its_answers_come_back` (a scripted core). Nothing here needs a window or a second launch.
- Lower tier: a client-real-core test with the view fixture: the case's two scripts, tab enter, a second prompt.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 3e445aca8e2f

### agent-continue-load
- Asserts: an agent offering `session/load` alone is continued by a load whose replay isn't shown: the earlier turn once, then the notice that the replay of 2 updates wasn't shown.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. A's join holders, `agent-continue-holder-lost` and `agent-continue-resume`, are both settled MOVE here, so no staying case restarts an agent through the client.
- Lower tier: a client-real-core test playing the case's scripts, asserting the entries and the notice.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 8c5a5275d7bb

### agent-continue-held
- Asserts: the agent exits mid-turn with a prompt waiting: held `agent-stopped resend=no`; continued, it turns `resend=yes` once ready and Send Again sends it to the new agent; the turn in flight is never sent again.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. A's three join holders, `agent-exit`, `agent-continue-resume` and `agent-queue`, are all settled MOVE here.
- Lower tier: a client-real-core test with the view fixture playing the case's scripts.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 7f2eb0eb25ae

### agent-continue-palette
- Asserts: `Continue This Conversation` typed into the command palette and confirmed closes the palette and continues as the button does (`session/resume` sent, restart notice).
- Verdict: MOVE
- Why: The palette listing and dispatching the agent action is the workspace's (`src/actions.rs::palette_lists_only_available_actions` lists by availability); the restart join is carried by no staying case.
- Lower tier: view integration in `src/workspace.rs`'s tests: an exited agent zone, palette query and confirm, assert a restart requested; the restart over client-real-core.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 18acbe117296

### agent-continue-holder-lost
- Asserts: the holder running a load-offering agent is killed: `state=holder-lost`, `continue=restart`; `agent_continue` continues on the same session with a muted load and its notice.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. Killing a holder by its pid needs no window: a test with real processes does it (the case finds the holder through `brindle-remote list --json` and the agent's parent), and the zone's state and the restart through the client are a client-real-core test's. A's reason, no other staying case kills a holder under an agent session, is a missing harness.
- Lower tier: a client-real-core test: start the session, kill its holder, assert the zone's state, `agent_continue`, assert the load and the notice.
- Harness: client-real-core, real-process
- Join held by: n/a
- Confidence: medium
- Hash: 823651bbbdad

### agent-continue-lost
- Asserts: the core killed after the agent exited loses the session: `state=lost`, `continue=respawn`; continuing starts a new session whose log is the notice that it continues an earlier conversation, then the agent's replayed turn.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. Brindle's client noticing its core died and the zone respawning the conversation in a new session through a new core is client wiring against real processes, with no window in it; a client-real-core test killing the core makes the assertions.
- Lower tier: a client-real-core test: kill the core under an exited agent session, assert `lost`, continue, assert the new session's entries.
- Harness: client-real-core, real-process
- Join held by: n/a
- Confidence: low
- Hash: 30407a4c7c46

### agent-continue-none
- Asserts: an agent that offered neither load nor resume exits: `continue=none:not-offered`, tab reaches Conversations…, the prompt's actions are `conversations,new`, `agent_continue` starts nothing.
- Verdict: PARTS
- Why: The offer's decoding, the dump word and the view (no button, Tab to Conversations…, `AgentContinue` sends nothing) are each tested; the exit with its conversation's offer through Brindle's client is carried by `agent-continue-not-restored`, whose agent offers resume (a different value of the same field, the non-default one).
- Lower tier: `remote-agent/src/acp/v1/decode.rs::initialize_reads_load_and_resume_and_a_malformed_one_as_not_offered`, `src/agent/model/recovery.rs::the_offers_words`, `src/agent/view/tests.rs::no_continue_button_when_it_isnt_offered`
- Harness: n/a
- Join held by: agent-continue-not-restored (an agent exit with its conversation's offer from a real core reaching the zone through Brindle's client)
- Confidence: medium
- Hash: cdead42c19c6

### agent-continue-profile-gone
- Asserts: the zone's profile removed from the config file after its agent exited, and the config reloaded: `continue=none:profile-gone`, no button to Tab to, the conversation kept, `agent_continue` starts nothing.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. The zone's half is tested: `src/agent/view/tests.rs::no_continue_button_when_it_isnt_offered` (a config without the profile takes the button away, says why, focus back to the prompt) and `src/agent/tests.rs::nothing_is_continued_without_an_offer` (`ProfileGone`, nothing continued), and the exit with its offer through a real core is `agent-continue-not-restored`. But both tests set the config in memory, and no staying case rewrites the config file and dispatches `reload_config`: the cases that do are this one, `agent-tool-settings` (MOVE in the agreed table) and `clipboard-right-click-reload` (not in it). `reload-theme-attached` switches the theme through the harness's timeline, which I didn't follow. So the file-to-zone link is unheld.
- Lower tier: view integration with the config path passed in: rewrite the file, dispatch `ReloadConfig`, assert the zone's offer and focus.
- Harness: config-path, view-fixture
- Join held by: n/a
- Confidence: low
- Hash: 63a24cfba024

### agent-continue-refused
- Asserts: a continue whose `session/resume` is answered `no such session` leaves `state=failed`, the agent's message, `session=ended`, `continue=none:not-ended`, the earlier turn kept.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. A refused restart and the session's end through the client are a missing client-real-core harness; nothing is inherently e2e.
- Lower tier: a client-real-core test playing the case's scripts.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 1d035f1d809b

### agent-continue-not-restored
- Asserts: quitting with an exited, continuable agent leaves no session in the server, and the next launch brings back no agent zone or `Fake` tab.
- Verdict: KEEP
- Why: More than one launch: the quit's handling of an ended session and the relaunch's restore that must not bring it back.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 5046923565ff

### windows-agent-turn
- Asserts: on Windows, as `agent-turn`: launch focus on the prompt, a draft not sent, enter sending once ready, three chunks as one entry, `done`, the input emptied and focused, one `session/prompt`.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. The Windows composed path (client, named pipe, Windows core and holder, events back to the zone) stays in `windows-agent-attach` (a typed prompt and its reply) and `windows-agent-prompt-stdin` (a first prompt and its reply), both KEEP. What this case alone carries on Windows is `Appended`, a kind whose handling is platform-neutral code; a client-real-core test run in the Windows `cargo test` job covers it.
- Lower tier: the client-real-core test of `agent-turn`, run in the Windows job too (the helpers built there).
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 58e0671038f0

### windows-agent-close-confirm
- Asserts: on Windows, as `agent-close-confirm`: the busy agent's close asks, Cancel focused, enter and escape cancel; Close Tab names only the working agent; tab, enter closes the tab and both agents end, only the shell listed.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. B. A keeps the agents ending on the Windows server, but the core ending an agent on a close is `remote-agent/tests/agents.rs::closing_ends_an_agent_that_ignores_the_end_of_its_input`, which runs on Windows too (its spawn and its child check are paired by platform), and the client's `Close` is platform-neutral. What is left is the close through the Windows client to the Windows core, a client-real-core test in the Windows job; `agent-close-confirm` is MOVE in the agreed table.
- Lower tier: the workspace test of `agent-close-confirm` over client-real-core, run in the Windows job.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: f86a9d3dea13

### windows-agent-tool-diff
- Asserts: on Windows, `agent-permission-detail`'s runs: a pending permission shows its call's diff under either `tool_details`; allowed by tab, tab, enter, the row's state; content sent only in the request makes a tool entry.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. A is right that no staying Windows case carries a permission and its answer, but that join is platform-neutral events over the Windows transport, which `windows-agent-attach` holds; a client-real-core test in the Windows job carries the permission. The `request-only` run needs the reducer test named for `agent-permission-detail` first.
- Lower tier: the unit test named for `agent-permission-detail`, and a client-real-core test playing the case's scripts in the Windows job.
- Harness: unit, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 84e736741ce0

### windows-agent-login-terminal
- Asserts: on Windows, as `agent-login-terminal`: a prompt's login demand, the terminal method run in a ConPTY terminal zone beside the agent, its exit 0 restarting the agent, which resumes and answers a prompt.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. B. As `agent-login-terminal`: the login program's output isn't checked, only its exit status, which the Windows terminal server reports for any ConPTY session; the login zone's start and routing and the restart are missing `workspace-session` and client-real-core harnesses, run in the Windows job.
- Lower tier: the workspace test of `agent-login-terminal`, run in the Windows job.
- Harness: workspace-session, workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 660d4460f044

### windows-agent-login-terminal-fails
- Asserts: on Windows, as `agent-login-terminal-fails`: the login program exiting 1 closes its zone, the methods show again with the status, no `authenticate` sent.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. B. A's join holder, `windows-agent-login-terminal`, is settled MOVE here.
- Lower tier: the workspace test of `agent-login-terminal-fails`, run in the Windows job.
- Harness: workspace-session, workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: a01fa082f376


## Batch: agent-features

### zones-split-kinds
- Asserts: from a shell zone and from an agent zone, ctrl-shift-e/o and ctrl-shift-alt-e/o split as their kind (default `Shell`, the only agent profile), the zone tree's rects and the new zone active, and two then three `session/new`; `split_zone_right` from an agent zone splits a terminal running `echo` and starts no agent.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A's staying share rests on "no lower test makes a split that starts a zone", which is the missing `workspace-session`/`workspace-agent` harness, not anything inherent. `ZoneTreeView::split_zone` (src/zone_view.rs, around line 1430) calls `split_target` then `Terminal::spawn` or `Agent::spawn` inline, so a zone-tree test with an injectable session starter can press each key from both zone kinds and assert the tree lines and the starts. With the staying share gone, A's `old-name` part has no join holder either.
- Lower tier: view integration in `src/zone_view.rs`'s tests: a `ZoneTreeView` with a message terminal zone and a fake-sink agent zone, the split keys bound; press each key from each zone, assert `describe_zone_tree`'s lines and one terminal or agent start per split with the expected profile (and none for `split_zone_right` from an agent zone). `split_zone` must take an injectable session starter first.
- Harness: zone-tree, workspace-session, workspace-agent
- Join held by: n/a
- Confidence: medium
- Hash: 6b7028cb7327

### zones-split-ask
- Asserts: with two agent profiles, Split Agent Right asks with a palette of both (config order, focus in the palette, no split yet); list down and confirm splits with `Fake2` and starts it; escape splits nothing and refocuses the terminal; Split Right With Profile… lists every profile default first and `Work` chosen splits a `Work` terminal; with no agent profile the config line says `no agent profile to split with`.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A keeps `choose` and `with-work` because they start a real agent and a real shell after the palette's choice, which is the same missing session-starting harness, not an e2e-only need. The other runs are `Workspace` wiring both judges agree can move. Nothing asserted is inherent.
- Lower tier: view integration in `src/workspace.rs`'s tests, on the harness of `notify_outcomes_activate_matching_tabs_and_route_reports` with a config holding `Fake`, `Fake2` and `Work`: dispatch `SplitAgentRight` and `SplitRightWithProfile`, assert the palette rows and focus, confirm (assert the started split's profile through an injected starter) and escape, and the notice line with no agent profile.
- Harness: workspace-terminal, workspace-session, workspace-agent
- Join held by: n/a
- Confidence: medium
- Hash: e0a68de12480

### zones-split-directory
- Asserts: an agent split of a shell that ran `cd` starts its session (`session/new`'s `cwd`) in the shell's directory though the profile sets `cwd`; a terminal split of an agent zone starts a shell whose `pwd -P` is the agent session's (the profile's) directory.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The directory choice is `split_target` (pure); the inputs are `ZoneContent::working_directory`, which for a local Linux terminal is `PtyProcess::working_directory` reading `/proc/<pid>/cwd` of the session's pid (`src/terminal/mod.rs` `working_directory`, `LOCAL_DIRECTORY = Process`), and for an agent zone its conversation's cwd. A is right that a message terminal can't stand in for a real shell's `cd`, so B's zone-tree test alone is not the same assertion; but a Brindle client against a real core can run `cd` in a real shell and read `Terminal::working_directory`, which is a buildable `client-real-core` test, not an inherent e2e need. The rest is B's zone-tree test with an injected starter.
- Lower tier: view integration in `src/zone_view.rs`: a terminal zone with a known directory and a fake-sink agent zone fed a conversation cwd; split each by its key and assert the cwd each injected start got. Plus a `client-real-core` test: a `Terminal` on a real local session runs `cd DIR` and `working_directory()` returns `DIR`.
- Harness: zone-tree, workspace-session, workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 24f9c6f0a089

### zones-mixed-restore
- Asserts: a tab with a shell zone and an agent zone (one turn), quit and relaunched, comes back as one tab of the same two zones, with the shell's screen kept, the conversation shown, no second agent start and nothing sent again; after a `--no-restore` launch replaced the state file, the next launch sweeps the detached sessions back as one tab.
- Verdict: KEEP
- Why: more than one Brindle launch. The restored zone lines, `sessions_started == 1` and `prompts_sent == ["hi"]` after a relaunch and after a sweep need `session.toml` written by one process and read by the next, with both zones reattached to sessions the server kept.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 962c31e4f916

### zones-mixed-themes
- Asserts: in a shell zone beside an agent zone whose profile theme is `e2e-agent`, each zone's card and header are dominated by its own theme's background in a window capture, and the tab's face takes the active zone's background, before and after `focus_zone_left`.
- Verdict: KEEP
- Why: pixels. Every assertion is `expect_dominant` on a capture's card, header and tab-face regions. The state half (each zone's card colours and scope, the face following the active zone) is `a_mixed_tabs_zones_each_keep_their_own_profile`, but that doesn't measure what was drawn.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: d4c66f081a00

### zones-login-no-split
- Asserts: in a terminal login's zone (the agent asks for a terminal login, the user chooses it, the login program runs), the four split keys and Split Right With Profile… split nothing and open no palette; two zones remain, the login zone a terminal, focus on it.
- Verdict: MOVE
- Why: the rule is `ZoneTreeView::splittable` (a zone with `login_for` set), checked in `split_zone` and `ask_split_profile`. No lower test asserts that a login zone refuses splits: `a_login_zone_goes_beside_and_is_never_recorded` covers only the axis and recording. No staying case presses split keys in a login zone. Nothing is inherent.
- Lower tier: view integration in `src/zone_view.rs`: a ZoneTreeView over a fake-sink agent zone fed a terminal-login request, which opens the login zone. Press the split keys and dispatch SplitRightWithProfile in it, then assert two zones and no `SplitAsk`. The login zone starts a program, so its start must be injectable.
- Harness: zone-tree, workspace-session
- Join held by: n/a
- Confidence: medium
- Hash: ea1bfff3810e

### zones-agent-beside-shell
- Asserts: ctrl-shift-alt-e in a shell tab splits an agent zone of the only agent profile beside the shell, active, with these zone lines (`kind=terminal profile="Shell"`, `kind=agent profile="Fake" active`); a turn there gives entries `user "hi"`, `agent "Hello!"`, and the agent received `["hi"]`.
- Verdict: PARTS
- Why: each part is tested below: the split's choice of the only agent profile, the zone lines' format, the turn through the core, and the zone folding the turn's events. The composed path (key, split from a shell, agent spawn through the client to the real core, a turn) is run step for step by zones-mixed-restore's record run, which also asserts the same zone lines (restored) and `prompts_sent == ["hi"]`.
- Lower tier: `src/zone_view.rs::a_split_runs_the_first_profile_its_rules_give`, `src/zone_view.rs::zone_lines_name_each_zones_kind_profile_and_host`, `remote-agent/tests/agents.rs::an_agent_session_runs_a_turn_through_the_core`, `src/agent/tests.rs::events_through_the_sink_reach_the_model_and_the_first_prompt_goes_once`
- Harness: n/a
- Join held by: zones-mixed-restore. Its `record` run presses ctrl-shift-alt-e in a shell tab, waits for the agent to be ready, sends `hi` and waits for `Hello!` through Brindle's client and the real core.
- Confidence: high
- Hash: b4f2f0094b5d

### windows-agent-split
- Asserts: on Windows, ctrl-shift-alt-e from a PowerShell zone opens an agent zone of the only agent profile, active; a prompt there is answered in that zone and sent once.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The Windows agent path (Brindle's client, the pipe and the Windows core running a turn) is already held by agreed `KEEP`s `windows-agent-prompt-stdin` and `windows-agent-attach`, so this case isn't needed for a composed path. What it alone adds is the split key starting an agent from a ConPTY zone, which is `split_zone` (platform-neutral) and testable by the zone-tree test of `zones-split-kinds` run in the Windows `cargo test` job. Nothing asserted is Windows-inherent.
- Lower tier: the zone-tree split test described for `zones-split-kinds`, run by the Windows test job; a `client-real-core` test of an agent spawn and turn through the Windows pipe if the agreed Windows agent cases ever go.
- Harness: zone-tree, workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: b4f2f0094b5d

### agent-conversations-list
- Asserts: from a ready zone its own agent lists (one `initialize`): titled and untitled rows, More… appending the next page, the line naming profile and directory; from a shell, a chooser started for the list says the directory is empty and starts no conversation; with two agent profiles the palette asks which and lists nothing.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A keeps `zone` and `empty` because the palette and a real core are "never composed", which is the brief's example of a missing harness. Read the case body (`tests/e2e/cases/conversations.rs::list`): every check is a palette line, its rows or a recorded method count, none pixels, a second launch or another program. No staying case runs a listing.
- Lower tier: a `Workspace` test with fake-sink agent zones: dispatch `AgentConversations` and `AgentContinueConversation`, assert `Call::List`, the palette's lines and the profile question, and feed pages; plus a `client-real-core` test of a listing with a next page.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 5565b6f265e0

### agent-conversations-open
- Asserts: from a shell a chosen conversation asks Split Right/Split Down/New Tab (Split Right highlighted), escape goes back to the list, a split or new tab opens it ready through the lister (one `initialize`, `session/resume` of `c1`, no `session/new`); a shown conversation is marked `open` and choosing it shows that zone's tab with focus; from a running zone, the question.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A's staying runs are kept for "`Workspace` composed with real agent zones, which no lower test holds", a missing `workspace-agent` harness. A's `ask` part names its own `split` run as the join, which goes with it. Nothing inherent in the body.
- Lower tier: a `Workspace` test with fake-sink agent zones: answer a list, confirm a row, assert the question's rows, the split or tab holding the lister's agent, `Call::Choose(Some("c1"))`, and the shown zone's tab activated with focus; the resume through a real core in a `client-real-core` test.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 942a6887cad2

### agent-conversations-stopped
- Asserts: an exited agent's prompt line offers continue, conversations and new (two Tabs reach Conversations…); Conversations… and a choice continue `c1` in place through the lister; New conversation starts a new session and drops the old entries; with the profile removed from the config file, no buttons.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A's parts (`buttons`, `gone`) name `agent-continue-resume` as their join, which is in neither the agreed table nor this list, so it can't hold a join here; A's staying runs (`here`, `new`) are kept for the missing `workspace-agent`/`client-real-core` harnesses. The config-file rewrite reaching `Settings` is the generic reload held by `reload-theme-attached`.
- Lower tier: a `Workspace` or zone-tree test with a fake-sink agent zone fed an exit with continuation offers: Tab to the buttons, press each, answer the list, assert the replaced agent (`ZoneTreeView::replace_agent`) and `Call::Choose`/`Call::Restart`; a `client-real-core` test of a restart with a new session.
- Harness: workspace-agent, view-fixture, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: d10e39d813f6

### agent-conversations-cli
- Asserts: `brindle agent Fake -c` continues the first listed conversation with one start; with none listed, the choosing screen with its reason, `actions=conversations,new` and New conversation starting one; `-r` opens the list, a choice taken in the tab, escape leaving the choosing screen's reason; `-c -r` is a usage error; a quit while choosing leaves nothing detached.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. Read `main.rs`: the parsed `choose` goes into the opening `LaunchRequest` by the pure `Args::opening` (`LaunchWith::Agent { …, choose: launch.choose }`), and `Workspace::launch` turns `LaunchPlan::Agent { choose: Some(_) }` into a chooser; so `main`'s share is one field copy a unit test of `opening` reaches, and the rest is `Workspace`/`Agent` wiring plus the client with a real core, missing harnesses. A's `both` part leans on `agent-launch-kinds`, which isn't staying; the usage error is a process exit a `cli-process` test makes. The quit check (`brindle-remote list` after one launch's quit) is the quit path closing a choosing session, `workspace-agent` plus `client-real-core`.
- Lower tier: a unit test of `Args::opening` carrying `-c`/`-r`; a `Workspace` test opened with a `LaunchRequest` carrying `choose` and a fake-sink chooser (assert `Call::List`, the choosing screen, the palette, quit's close); a `client-real-core` test of `-c`'s list and resume; `-c -r`'s exit 2 in a `cli-process` test.
- Harness: unit, workspace-agent, client-real-core, cli-process
- Join held by: n/a
- Confidence: medium
- Hash: f360dd43181d

### agent-conversations-failures
- Asserts: an agent without `session/list` puts the palette in `failed` with `the agent can't list conversations`; a `session/list` error shows the agent's words; a `-c` whose resume is refused returns the zone to choosing with the agent's words and its buttons.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A keeps `unlisted` and `refused` as failure joins "never composed": true, but only for want of `workspace-agent` and `client-real-core`. A failure join no staying case runs is a `MOVE` when a composing lower test can be written, which it can here.
- Lower tier: a `Workspace` test with a fake-sink agent zone answering `Call::List` with each refusal (assert the palette line) and a `Call::Choose` with an error (assert the choosing screen); a `client-real-core` test of a list error and a refused resume reaching the zone.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 4d397550bfd3

### windows-agent-continue-latest
- Asserts: on Windows, `brindle agent Fake -d DIR -c` continues the first listed conversation (`session/resume` of `c1`), ready, one start, no new conversation.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. As for `agent-conversations-cli`, `main`'s share is the pure `Args::opening`; the list and resume through the pipe and the Windows core are Brindle's client against a real core, which the Windows `cargo test` job could run. No staying Windows case lists, but that makes it a `MOVE`, not a `KEEP`.
- Lower tier: a `client-real-core` test in the Windows `cargo test` job (a chooser spawn lists, then resumes the first), plus the `workspace-agent` launch test described for `agent-conversations-cli`.
- Harness: client-real-core, workspace-agent
- Join held by: n/a
- Confidence: medium
- Hash: 922d97716499

### agent-command-completion
- Asserts: `/` lists the agent's two commands first, then Brindle's; `/co` and down narrow to the two with the second highlighted; down and enter take `/context `, and enter after `now` sends `/context now` with the list gone. During a turn with a queued prompt, escape closes the list without a `session/cancel`, the turn goes on, and tab then focuses the queue row's remove button.
- Verdict: MOVE
- Why: the list's logic is unit-tested in `src/agent/commands.rs` (`a_slash_alone_lists_every_command_the_agents_first`, `each_key_does_its_action`, `accepting_writes_the_name_and_a_space`). Commands reaching a zone through the real core is held by agent-option-restore, and an ordinary prompt by zones-mixed-restore. No lower test drives the list through AgentView's prompt input: suggestion keys mapped to `CompletionKey`, escape closing the list instead of cancelling the turn, tab with no list going to the queue row. The view fixture reaches all of it.
- Lower tier: view-fixture in `src/agent/view/tests.rs`. Feed a Commands event, `simulate_input("/co")`, press down and enter, type `now`, enter, and assert `Call::Prompt("/context now")`. Then feed Working and a waiting slot, type `/co`, press escape and assert no `Call::Cancel`, then tab and assert focus on the queue row's remove stop.
- Harness: view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 2f2b2c4f5f09

### windows-agent-command-completion
- Asserts: the same completion steps as agent-command-completion, on Windows, the commands arriving through the holder's pipe and the Windows core.
- Verdict: MOVE
- Why: the view half is platform-neutral and moves to the view fixture, which the Windows test job also runs. The Windows half, an `available_commands_update` and a prompt through the named pipe and the Windows core, is held by no staying Windows case in this batch. It is Brindle's client against a real core, run on Windows.
- Lower tier: the view-fixture test described for agent-command-completion, plus a client-real-core test in the Windows job that a commands update and a prompt cross the pipe.
- Harness: view-fixture, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 2f2b2c4f5f09

### agent-option-command
- Asserts: `/mo` lists `/mode` and `/model`; `/mode ` lists the choices with the current one highlighted; `/model gpt` keeps its text with a `has no choice` refusal. `/model so` and ` /mode plan` send one `set_config_option` (sonnet) and one `set_mode` (plan) with no entry and an emptied input, and ` /compact` reaches the agent as a prompt. During a turn `/mode plan` sets at once and queues nothing. An agent command named `model` shadows Brindle's, which is listed and reached as `/brindle:model` and `/brindle:mode`.
- Verdict: MOVE
- Why: the command parsing and lists are unit-tested (`src/agent/commands.rs`: `naming_options_commands`, `an_agent_command_shadows_the_short_name_and_the_long_one_shows`, `the_second_stage_lists_the_options_choices`; `src/agent/model/options.rs`: `an_option_command_is_brindles_and_the_rest_go_to_the_agent`). The set round trip is real-process (`a_set_reaches_the_agent_and_its_answer_every_client_that_attaches`), and the client's request is tested against a fake core (`a_set_option_goes_out_and_its_answer_comes_back`). No staying case sends a set through Brindle's client to a real core, so the join isn't held. Typed commands becoming `Call::SetOption` are tested only in the model, not through the Agent entity or the view.
- Lower tier: view-fixture: feed Options and Commands, type each command and press enter, then assert `Call::SetOption`, `Call::Prompt("/compact")`, the refusal and the input text, and during a turn no queued slot. Add a client-real-core test that a set reaches the agent and its answer comes back as Options.
- Harness: view-fixture, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: ff4c35c06359

### agent-option-set
- Asserts: the three option dump lines; `agent_options` lists `Mode: Default`, `Model: Opus`, `Fast: off`; choosing Sonnet sends one `set_config_option` and closes the palette, the value Opus until the agent answers; then Sonnet, and the agent's own `config_option_update` turns Fast on.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. A's reason is the composition (`OptionsAsk` with an agent zone in a `Workspace`, a set through the client to a real core), which is the missing `workspace-agent`/`client-real-core` pair. Read `tests/e2e/cases/agent_options.rs::option_set`: dump lines, palette rows and recorded sets only.
- Lower tier: a `Workspace` test with a fake-sink agent zone fed Options: dispatch `AgentOptions`, assert the rows, confirm down twice, assert `Call::SetOption("model", sonnet)`, the palette closed and the value unchanged until an Options event; a `client-real-core` test of a held set and the agent's own update.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: c5863dbe306f

### agent-option-modes
- Asserts: an agent offering modes alone shows one option, the mode; `agent_next_mode` twice sends `set_mode` plan then default, wrapping, with a `Mode: Plan` and a `Mode: Default` notice.
- Verdict: MOVE
- Why: the wrap is unit-tested (`src/agent/commands.rs::next_mode_wraps_and_needs_two_choices`). The mode notice and set are the server's (real-process option tests), and the dump line is unit-tested. No test dispatches AgentNextMode to the view and checks the request, and no staying case sends `set_mode` through Brindle's client to a real core. Not inherent.
- Lower tier: view-fixture: feed a modes-only Options event, dispatch AgentNextMode twice, and assert the two `Call::SetOption("mode", …)`. Add a client-real-core test of `set_mode` and its notice.
- Harness: view-fixture, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 6c725d9fd9db

### agent-option-refused
- Asserts: a second set while one is unanswered is refused by the server, its reason on the config line, never reaching the agent; the agent's own refusal is a `didn't change Model … model unavailable` notice, the model still Opus.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A's `agent` part names `agent-option-set` as its join, which settles as `MOVE` above, and A's staying `second` run is kept for the missing harness. Both refusals are a reply or an event crossing the client to the zone and, for the first, to the notice line: buildable lower.
- Lower tier: a `Workspace` test with a fake-sink agent zone whose `SetOption` is answered with an error reply (assert the notice line); a `client-real-core` test of both refusals.
- Harness: workspace-agent, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 0671f17f03f6

### agent-option-restore
- Asserts: quit and relaunch: the restored zone shows the same commands and option lines as before, and the agent was initialized once.
- Verdict: MOVE
- Why: Orchestrator: PARTS to MOVE, because the join is the option and command lists replayed to a relaunched zone; agent-quit-restore replays entries, a permission, and a queued prompt, never a list, so it does not hold this event kind. A second client attached to a real core, reading the folded lists after the replay, composes it below. Before: Judges: A PARTS, B KEEP. More than one launch, but the brief's exception applies: every link handling the lists is tested below and nothing between them is wired only by the composed app. The server's attach carries both lists (`an_attach_…_gets_both_lists` asserts the later client's `options()`/`commands()` equal the live ones); the client's fold takes them from a replay with `reset && lists_changed` (`the_commands_and_the_options_fold_and_replay`); the zone copies lists whenever `reset || lists_changed` (`ChatModel::take`/`absorb`, src/agent/model/change.rs), the same branch a live update takes, which `a_set_options_answer` drives through the zone. What remains, a quit leaving the session detached and a relaunch reattaching the zone from the core's replay with no second start, is the kind-agnostic transport `agent-quit-restore` (agreed `KEEP`) runs.
- Lower tier: `remote-agent/tests/agents.rs::an_attach_to_a_conversation_longer_than_a_page_gets_both_lists`, `src/agent/shared.rs::the_commands_and_the_options_fold_and_replay`, `src/agent/model/options.rs::a_set_options_answer`
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 4c3f76a16a3f

### agent-option-continue
- Asserts: an exited zone shows no options, no commands and no list on `/`; `agent_continue` resumes with an agent starting in Plan, the options come back, the server sets the mode back to Default (one `set_mode`, `session/resume` once) with the set-back notice and no `Mode:` notice.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. A's join holder is `agent-continue-resume`, which is in neither the agreed table nor this list, so the parts have no staying join. A restart through Brindle's client to a real core with the lists emptied and refilled is buildable lower.
- Lower tier: a `client-real-core` test: exit, `agent_continue`, a resume in another mode, then assert the zone's options and notices; a `view-fixture` test that an exited zone shows no completion on `/`.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 82770d95a3e2

### agent-option-set-back
- Asserts: the user sets Sonnet in the palette and steps the mode to Plan; the agent exits; Continue starts one answering `session/resume` with its defaults; the server sets the model, then the mode, back before ready (methods in order), the zone shows Sonnet and Plan, both set-back notices and only the user's `Mode:` notice.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. A's `KEEP` is the adjudicated "no staying case dispatches `agent_next_mode`", which is a missing test, so a `MOVE` by the brief's definition; its other joins (`agent-option-set`, `agent-continue-resume`) are not staying. The server's set-back order is real-process tested; the rest is the client and zone against a real core.
- Lower tier: a `client-real-core` test: a set and a mode step, the exit, a continue, then assert the set-backs and notices reaching the zone; the palette's half is the `workspace-agent` test of `agent-option-set`.
- Harness: client-real-core, workspace-agent
- Join held by: n/a
- Confidence: medium
- Hash: c3d2b897b8f7

### agent-option-defaults
- Asserts: with a profile `options` table, the zone says `state=starting` (lists shown) while a starting set is held and `-p`'s prompt isn't sent. With model, fast and mode set, the agent is sent `initialize`, `session/new`, set model, set fast, set mode, then the prompt; the zone shows sonnet, plan and on, a `Mode: Plan` notice, and the turn.
- Verdict: MOVE
- Why: Orchestrator: PARTS to MOVE, because its named holders, agent-option-restore and agent-plan-restore, do not stay, and no staying case sends starting values through the client to a real core. Before: each part is tested below. The profile's table becomes the spawn request's starting values in table order. The server sets the model first, then the rest in order, before Ready, refusing prompts meanwhile, with the notices. The client sends the first prompt only on the first live Ready. The option lines are dumped. The composed path (an agent launched from a profile, its spawn request through Brindle's client to the real core, Options and notice entries reaching the zone) is run by agent-option-restore, whose spawn differs only in content (no starting values). `-p`'s first prompt is also run by agent-plan-restore.
- Lower tier: `src/agent/spawn.rs::a_new_start_carries_the_starting_values_and_a_continue_none`, `remote-agent/tests/agents.rs::starting_values_are_set_in_order_before_the_agent_is_ready_and_then_the_prompt_goes`, `src/agent/tests.rs::events_through_the_sink_reach_the_model_and_the_first_prompt_goes_once`, `src/agent/model/dump.rs::the_dump_shows_the_commands_the_options_and_the_completion`
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: db78cf4f78f7

### agent-option-defaults-refused
- Asserts: a starting option the agent doesn't offer (`speed`) and a mode it refuses are warning notices (`isn't one the agent offers`; `the agent didn't change Mode to Plan: plan mode is off`) ahead of `-p`'s prompt, which is still sent and answered; the mode stays default.
- Verdict: MOVE
- Why: Orchestrator: PARTS to MOVE, because its named holders, agent-option-restore and agent-plan-restore, do not stay, and no staying case sends a refused starting value through the client to a real core. Before: the server's notices for an unoffered option and a refused `set_mode`, the mode unchanged, and readiness after them are unit-tested in the reducer. The same flow through a real core, with the prompt going after the notices, is real-process. The client and dump parts are as for agent-option-defaults. The composed path is the same one agent-option-restore runs, differing in the spawn request's content.
- Lower tier: `remote-agent/src/acp/reduce/starting.rs::values_that_cant_be_set_are_notices_and_the_agent_becomes_ready`, `remote-agent/tests/agents.rs::starting_values_are_set_in_order_before_the_agent_is_ready_and_then_the_prompt_goes`, `src/agent/spawn.rs::a_new_start_carries_the_starting_values_and_a_continue_none`, `src/agent/tests.rs::events_through_the_sink_reach_the_model_and_the_first_prompt_goes_once`
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: a7a01aceb8fe

### agent-plan-progress
- Asserts: the unnamed plan's line follows three updates, each behind a gate (`done=0 … current="Read the test"`, `done=1 … "Fix it"`), and after a reply longer than the zone it reads `done=2 total=3 open=no current="Run the tests"`, with three item lines (statuses completed, completed, in-progress; priority high then medium).
- Verdict: MOVE
- Why: Orchestrator: PARTS to MOVE, because its named holder, agent-plan-restore, does not stay, and no staying case carries a plan update through the client. Before: each part is tested below: the reducer replaces the plan with each update, real-process carries each update to the client, the zone takes plans from live events, the summary counts and names the current step, and the dump prints the plan and item lines with every status and priority word. The dump is the model's, so the long reply's length changes nothing the case reads. The composed path (v1 `plan` updates through Brindle's client and the real core into the zone's dump) is run by agent-plan-restore, which differs only in the plan's content.
- Lower tier: `remote-agent/src/acp/reduce/plans.rs::a_plan_is_kept_and_its_next_state_replaces_it`, `remote-agent/tests/agents.rs::a_plan_reaches_the_client_each_update_replacing_it_and_a_later_attach_gets_it`, `src/agent/model/plan.rs::the_zone_takes_the_plans_from_a_live_event_and_a_replay`, `src/agent/model/plan.rs::a_checklists_summary_counts_the_completed_and_names_the_current_step`, `src/agent/model/dump.rs::the_dump_has_a_line_per_plan_and_per_item_after_the_lists`, `src/agent/model/dump.rs::plan_lines_name_every_status_and_priority_and_say_what_was_left_out`
- Harness: client-real-core
- Join held by: n/a
- Confidence: high
- Hash: 44cda17af803

### agent-plan-markdown
- Asserts: a named Markdown plan with a path, opened by `toggle_agent_plan`, has the line `id="design" kind=markdown open=yes title="Migration" path="/p/PLAN.md" "…"` and no items; after the agent's `plan_removed` in the next turn, no plan line.
- Verdict: PARTS
- Why: each part is tested below: the reducer keeps a Markdown plan with its path and turns a removal into `PlanRemoved`, the real core carries a named plan and its removal to the client, the title is the first heading, the dump's Markdown line shows `open=yes` after a toggle and goes on removal, and the view takes ToggleAgentPlan dispatched to the focused prompt. The composed path (`plan` and `plan removed` events through Brindle's client and the real core to the zone) is run by agent-plan-dismiss, whose dismissal comes back as `plan removed`. It differs only in the plan's content, a checklist instead of text.
- Lower tier: `remote-agent/src/acp/reduce/plans.rs::named_plans_are_kept_in_the_order_set_and_removed_by_id`, `remote-agent/tests/agents.rs::a_plan_reaches_the_client_each_update_replacing_it_and_a_later_attach_gets_it`, `src/agent/model/plan.rs::a_markdown_plans_summary_is_its_first_heading_else_its_first_line`, `src/agent/model/dump.rs::the_dump_has_a_line_per_plan_and_per_item_after_the_lists`, `src/agent/view/tests.rs::the_plan_shows_above_the_prompt_and_a_press_opens_it`
- Harness: n/a
- Join held by: agent-plan-dismiss. It sends plans through the real core into the zone and dispatches `agent_dismiss_plan`, whose `plan removed` event clears the zone's plan line, all through Brindle's client.
- Confidence: medium
- Hash: d71be883eab9

### agent-plan-dismiss
- Asserts: a finished plan stays after the turn and the next prompt; `agent_dismiss_plan` removes it and the agent sending it unchanged doesn't bring it back; it stays dismissed across a quit and relaunch; sent with a status changed after the relaunch, it shows again (`done=2 total=3 open=no`).
- Verdict: KEEP
- Why: more than one Brindle launch. "Still dismissed after a relaunch" and "shown again once changed" need the dismissal to outlive the first process and the zone to be restored and reattached by the next. The first run's single-launch check (parts in `a_dismissed_plan_stays_away_until_the_agent_changes_it` and `the_dismiss_mark_and_the_action_ask_the_server`) is the setup the relaunch needs.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 9879dc27459a

### agent-plan-restore
- Asserts: quit mid-plan and mid-turn, relaunch: the restored zone shows the same plan line and items, the turn still working.
- Verdict: MOVE
- Why: Orchestrator: PARTS to MOVE, because the join is a plan replayed to a relaunched zone mid-turn; agent-quit-restore carries no plan event, so it does not hold this event kind. A second client attached to a real core mid-plan composes it below. Before: Judges: A PARTS, B KEEP. More than one launch, under the brief's exception: the core replays the plans to a later attach (`a_plan_reaches_the_client_…_a_later_attach_gets_it` asserts the later transcript equals the live one and one plan event), the client folds a replay holding a plan with `reset && plans_changed` (`plans_fold_and_replay`), and the zone takes plans from a replay (`the_zone_takes_the_plans_from_a_live_event_and_a_replay` feeds `zone.replay(&[ready(), Plan])`). The quit mid-turn and relaunch restoring the zone, still working, from the core's replay is what `agent-quit-restore` (agreed `KEEP`) runs; the dump lines are compared before and after, so their format adds nothing.
- Lower tier: `remote-agent/tests/agents.rs::a_plan_reaches_the_client_each_update_replacing_it_and_a_later_attach_gets_it`, `src/agent/shared.rs::plans_fold_and_replay`, `src/agent/model/plan.rs::the_zone_takes_the_plans_from_a_live_event_and_a_replay`
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: e8aa2438235c

### agent-plan-settings
- Asserts: with `[agent] plan_details = "open"` the plan shows open at once; `toggle_agent_plan` closes it and it stays closed across the agent's next update; a bad value (`"wide"`) shows a config line naming `agent.plan_details` and `` `open` or `closed` ``.
- Verdict: MOVE
- Why: the config value and its error words are unit-tested (`src/config.rs`'s `agent_plan_details_default_closed_and_take_open_and_closed`), and so is the policy (`src/agent/model/plan.rs`: `an_untouched_zone_follows_the_policy`, `plans_start_closed_and_a_toggle_outlives_an_update_and_a_policy_change`). A config error on the config line is generic and held by the settings cases. Plan events reaching a zone are held by agent-plan-restore. Untested: the Agent reading `plan_details` from Settings (`src/agent/mod.rs`, at creation and on reload) into the model. The view fixture's config reaches it.
- Lower tier: view-fixture: `Fixture::with_config("[agent]\nplan_details = \"open\"")`, feed a plan and assert it open, dispatch ToggleAgentPlan, feed an update, assert it closed.
- Harness: view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 9a2e039d0fc8

### windows-agent-plan
- Asserts: on Windows, a named Markdown plan shows as one plan line with title and path, opened by `toggle_agent_plan`; after `plan_removed`, no line.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. A's join holder `windows-agent-turn` is in neither the agreed table nor this list, and no agreed Windows case (`windows-agent-prompt-stdin`, `windows-agent-attach`) sends a plan event, a different event kind from a turn's messages. A Windows join must be held on Windows, so with no holder it is a `MOVE` to a test the Windows job can run.
- Lower tier: a `client-real-core` test in the Windows `cargo test` job: a plan and its removal reach the client's fold; the platform-neutral parts A cites stay as they are.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: d71be883eab9

### terminal-to-agent-output
- Asserts: in a bash tab with Brindle's integration, Send Last Command Output to Agent drafts `out-42` named by its command line in the only agent tab, shows it with its prompt focused, sends nothing; sent, the user entry has the attachment closed, the draft empties, the agent receives the text embedded with a URI to the kept file.
- Verdict: PARTS
- Why: Judges: A KEEP, B PARTS. Read `tests/e2e/cases/attach.rs::restore` (agreed `KEEP` `agent-attach-restore`): its `live` run loads the same `--shell-integration bash` script, runs a command, sends its output to the only agent tab (`send_output` with `first = true`), then types `one` and enter, which only reaches a prompt if that tab is shown with its prompt focused, and waits for `turn=working`; its restored run asserts the attached line named by the command line and the kept texts. So the real script's marks, the `Target::One` join, focus and the upload-and-prompt through the client to a real core are held, with a non-default value. The rest is below: the marks to output text, the name, the single target, the agent uploading only at prompt time, and the core embedding a small text with a URI naming its kept file.
- Lower tier: `src/terminal/mod.rs::the_output_to_send_says_why_there_is_none`, `src/workspace/targets.rs::output_is_named_by_its_command_line_else_by_its_tab`, `src/workspace/targets.rs::none_one_or_a_list_most_recently_focused_first_across_tabs`, `src/agent/tests.rs::a_prompt_uploads_its_attachments_in_turn_and_names_them`, `remote-agent/tests/agents.rs::an_attached_text_is_embedded_when_small_and_linked_to_its_kept_file_when_large`
- Harness: n/a
- Join held by: agent-attach-restore (integrated bash output sent to the only agent tab, typed into the focused prompt and prompted with, uploading through Brindle's client to the real core)
- Confidence: medium
- Hash: 483a5fda114e

### terminal-to-agent-choose
- Asserts: with two agent tabs the output asks which (most recently focused first), the shell tab staying active; down and enter put the draft in Alpha's tab, shown with its prompt focused; with no agent zone, the config line says `no agent zone is open` and the terminal keeps focus.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A keeps `list`/`choose` because agent zones can't be held in a `Workspace` test today: the missing `workspace-agent` harness. `agent-attach-restore` takes only `Target::One`, so the `Ask` palette and its confirm into another tab are held by no staying case, and are buildable lower.
- Lower tier: a `Workspace` test with two fake-sink agent tabs and a terminal fed marked output: dispatch `SendLastOutputToAgent`, assert the palette rows and active tab, confirm the second, assert the draft, shown tab and focus; with only a terminal, the notice line and focus.
- Harness: workspace-terminal, workspace-agent, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: ad36fde51666

### terminal-to-agent-nothing
- Asserts: under 50 lines of scrollback a 200-line output in one write gives the `left the scrollback` notice with the terminal focused; a shell without integration gives the `no prompt marks` notice and the agent tab has no draft.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A keeps `scrolled` for "whether a real PTY delivers it so", but the assertion doesn't depend on chunking: 200 lines past 50 of scrollback forget the `C` mark however they arrive, and `the_output_to_send_says_why_there_is_none` feeds exactly that flood (300 lines past 100) to a real `Term` and gets `NotInScrollback`. The script's marks are held by `agent-attach-restore`. What no staying case runs is `SendOutput::Nothing` reaching the notice line with focus kept and no draft: a `Workspace` test with a fed terminal.
- Lower tier: a `Workspace` test with a terminal fed the flood (and one fed unmarked output) and a fake-sink agent zone: dispatch `SendLastOutputToAgent`, assert the notice line, focus and an empty draft.
- Harness: workspace-terminal, terminal-feed, workspace-agent
- Join held by: n/a
- Confidence: medium
- Hash: eca68423a754

### agent-attach-file
- Asserts: Attach File… drafts `a.rs` and `b.rs`; backspace at the start removes the last; Clear Attachments removes all; `sub/d.rs` is named `d.rs`; escape attaches nothing; sent, the agent gets a `resource_link` resolved against its session directory.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. A's reason is that `Workspace::ask_attach_file` needs an agent zone in a `Workspace`, the missing `workspace-agent` harness. A link is not uploaded; it goes in the prompt and the core resolves it (`an_attached_text_is_embedded_…` checks a relative link only by its tail, so B's extra real-process assertion is fair).
- Lower tier: a `Workspace` test with a fake-sink agent zone: dispatch `AgentAttachFile`, type a path, confirm or escape, dispatch `AgentClearAttachments`, assert the drafts and the `PromptWith` link; a real-process assertion that a relative link resolves to exactly the session's cwd.
- Harness: workspace-agent, real-process
- Join held by: n/a
- Confidence: medium
- Hash: 4897c4bf0552

### agent-file-mention
- Asserts: `read @ma` lists the session directory's matches best first; down and enter attach the second as a link and leave `read `; the prompt sends `read now` and a `resource_link` to `…/work/docs/main.md`; `@` alone lists every file shortest first, hidden entries and `.git` left out.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. A's reason, that the client's file search has no test composed with either side, is a missing `client-real-core` test. The core's search and exclusions are real-process tested; the zone's search requests and a choice are entity-tested; the keys over a files list are a view-fixture test.
- Lower tier: a `client-real-core` test: a `FindFiles` query reaches the core and its answer becomes the zone's list; a `view-fixture` test typing `@ma`, pressing down and enter, asserting the link draft and the text left.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 314b9bf0e9ba

### windows-agent-file-mention
- Asserts: on Windows, an `@` word lists the session directory's files through the core, a choice attaches a link, and the agent receives a `resource_link` to the file.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The drive-letter `file:///C:/…` link the agent gets is already asserted on Windows by agreed `KEEP` `windows-agent-attach` (read `tests/e2e/cases/win.rs::agent_attach`: `links[0]["uri"] == "file:///C:/Temp/notes.md"`). The file search through the pipe and a Windows directory walk is held by no staying Windows case, and is a client-against-real-core test the Windows job can run.
- Lower tier: a `client-real-core` test in the Windows `cargo test` job for `FindFiles` and a prompt with the found link, plus the `view-fixture` test of `agent-file-mention`.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 314b9bf0e9ba

### agent-attach-bounds
- Asserts: a ninth Attach File… is refused on the notice line with eight kept; a 5.1 MiB output is refused with its size and the 5 MiB limit, the terminal keeping focus; a 120 KB output is sent whole as a link to its kept file of that size.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A keeps `long` for "a real shell's 5.1 MiB through a real PTY", but program output into the scrollback is the generic output path, and the refusal's decision and words are the attach model's; A keeps `kept` for the upload to a real core, which at 120 KB is one piece (`MAX_PIECE` is 1 MiB less a header), the same single-piece upload `agent-attach-restore` holds, the link-versus-embed being the core's (`an_attached_text_is_embedded_…` links 64 KiB + 1). No staying case runs a refusal reaching the notice line: a `Workspace` test.
- Lower tier: a `Workspace` test with a fake-sink agent zone: attach nine links through Attach File… and assert the notice line; attach a 5 MiB+ output from a fed terminal and assert the notice line and focus.
- Harness: workspace-agent, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: ed57ee45f46e

### agent-attach-queue
- Asserts: a prompt with an output attached sent during a turn waits with `attachments=1` and reaches the agent embedded at the turn's end; one held by `max_tokens` and resent by `agent_resend` keeps it; one unqueued leaves no kept text.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. A says itself it keeps "on an unverified link". The discard leaving no text is real-process (`a_discarded_prompt_leaves_no_kept_text` unqueues a waiting prompt with a text and asserts the store empty); a resend and an unqueue through Brindle's client to a real core are request kinds no staying case sends, buildable as `client-real-core`.
- Lower tier: a `client-real-core` test: a waiting prompt with an uploaded text, held by `max_tokens` and resent, and one unqueued; assert what the agent got and the store.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: ce98fd552c79

### agent-attach-restore
- Asserts: quit with a sent prompt's text attachment in the conversation and a waiting prompt's; the relaunched zone shows the entry with `attachments=1` and its attached line (`name="echo a-$((0+1))" bytes=3 state=closed`), the waiting prompt, and both texts still kept; one prompt sent.
- Verdict: KEEP
- Why: more than one Brindle launch. The restored entry, attached line and queued row, with the kept texts and one prompt, need one process to leave the session detached and the next to restore and reattach it.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: f48678513920

### agent-attach-settings
- Asserts: `[agent] attachments_dir` is where a local agent's text is kept and the URI's directory; `attachments_keep_days = 0` leaves no store once the tab is closed; `-3` shows a config line naming `agent.attachments_keep_days`.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The core keeping text in a given directory and removing a 0-day store are real processes writing real directories, which is what real-process tests already do; the config's values travelling through `Agent::spawn` and the client to the core are a `client-real-core` test. Not inherent.
- Lower tier: a `client-real-core` test: a client configured with an attachments directory and 0 keep days uploads a text, then assert the store's place and its removal on close.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 40c7a0b45660

### agent-image-attach
- Asserts: a PNG attached by `--attach-file` is an image draft (`type=png … bytes=166`); sent, the entry has it closed, the draft empties, no working row and `motion=stopped`; the agent receives image content with the file's MIME type and hash; the kept file has that hash.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. A's "no real-process test sends an image" is wrong: `a_5_mib_image_reaches_the_agent_with_the_same_hash_and_reads_back_in_pieces` (in `mod images`, not gated) uploads a PNG, prompts with it and asserts the agent's `image/png` part with its hash and the kept bytes. Agreed `KEEP` `agent-image-restore` attaches PNGs by `--attach-file` and sends one through the client to the core. What only this case asserts is the motion clock released after a send with an image upload, which the view fixture can drive.
- Lower tier: `view-fixture`: attach an image draft, prompt, drive the upload's progress and reply, feed the turn's end, assert `Motion::running` is false and no working row.
- Harness: view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: e5dfa8b42201

### windows-agent-image-attach
- Asserts: on Windows, a PNG attached by `--attach-file` reaches the agent as image content of its MIME type and hash, kept, the window idle after the turn.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. An upload through the Windows pipe and core is already run by agreed `KEEP` `windows-agent-attach` (a text output); the image kind differs in the core's handling, which the real-process image tests cover, and in `--attach-file` reading a path, a platform-neutral read. The motion clock is the view fixture's. No Windows-inherent assertion; with no staying Windows image upload it is a `MOVE`, not `PARTS`, because the motion check has no lower test yet.
- Lower tier: a `client-real-core` test in the Windows `cargo test` job: upload a PNG, prompt with it, assert the agent's image part and the kept file's hash; the `view-fixture` motion test of `agent-image-attach`.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: e5dfa8b42201

### agent-image-bounds
- Asserts: a PNG over 5 MiB is refused on the notice line with nothing drafted; a third 3 MiB PNG passing 8 MiB is refused, the two before kept; a TIFF by its bytes is a link draft with its full path.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. A's two join holders don't stay: `agent-image-attach` and `agent-attach-bounds` both settle as `MOVE` here. `agent-image-restore` holds `--attach-file` reading a file into the draft, but no staying case runs an attachment refusal reaching the notice line, so the parts have no join.
- Lower tier: a `Workspace` test with a fake-sink agent zone: attach (as `--attach-file` does) a 5 MiB+ PNG, three 3 MiB PNGs and a TIFF, assert the drafts and the notice line.
- Harness: workspace-agent
- Join held by: n/a
- Confidence: medium
- Hash: bd5dbfd9281e

### agent-image-queue
- Asserts: an image attached and sent during a turn waits with its prompt (`attachments=1`) and reaches the agent as image content with its hash at the turn's end; a discarded one's kept file is removed.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The waiting image is held by `agent-image-restore` and its sending later is real-process (`a_waiting_prompt_keeps_its_image_across_a_core_restart` asserts the second prompt's image hash); the discard is real-process for a text only (`a_discarded_prompt_leaves_no_kept_text`), and an unqueue through the client to a real core is sent by no staying case. Both missing pieces are buildable.
- Lower tier: a real-process assertion that a discarded prompt's image leaves no file; a `client-real-core` test unqueuing a waiting prompt with an uploaded image.
- Harness: client-real-core, real-process
- Join held by: n/a
- Confidence: medium
- Hash: 9d5b76faf207

### agent-image-restore
- Asserts: quit with a sent image in the conversation and a waiting prompt's image; the relaunched zone shows the entry's image line (`name="one.png" bytes=2048 state=closed`) and the waiting prompt, both files are still kept with their hashes, and one prompt was sent.
- Verdict: KEEP
- Why: more than one Brindle launch. The restored image line and queued row, with both files kept, need the session left detached by one process and restored and reattached by the next.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 6c30956bf661

### agent-text-large
- Asserts: a 1 MiB command output (17,477 lines, scrollback 20,000) is attached whole and reaches the agent as a `resource_link` to a kept file of exactly its size, the attached line's bytes matching.
- Verdict: MOVE
- Why: Judges: A KEEP, B PARTS. B's join holder doesn't run this path: `MAX_PIECE` is `MAX_FRAME_PAYLOAD_SIZE` (1 MiB) less a header, so this 1,048,628-byte text takes two pieces, which no agreed staying case's upload does, and the client's `Connection::upload_written` `Written::Piece` arm (send the next piece) runs only then. `agent-attach-restore`'s tiny texts go begin, one piece, end. The piece logic is unit-tested (`an_upload_goes_begin_pieces_one_at_a_time_then_end` with 4-byte pieces) and the client session's fake-core test uploads 3 bytes, so nothing composes a multi-piece upload through the connection. A's `KEEP` is not inherent either: the fake-core harness in `src/server/client/session.rs` exists and could upload past `MAX_PIECE`; the core keeping 3 MiB exactly is real-process. Neither judge.
- Lower tier: a test in `src/server/client/session.rs`'s fake-core harness uploading more than `MAX_PIECE` bytes and asserting every piece and the end go out in order; a terminal-feed test that a 1 MiB output under a 20,000-line scrollback is read whole; `remote-agent/tests/agents.rs::a_3_mib_text_is_kept_exactly_as_sent_and_linked` already holds the core's side.
- Harness: terminal-feed, other: a multi-piece upload in `src/server/client/session.rs`'s fake-core tests
- Join held by: n/a
- Confidence: medium
- Hash: 4ad3241eb788


## Batch: chrome

### settings-preview
- Asserts: down in the Theme list selects `e2e-alt` (dump `section=Theme mode=list selected="e2e-alt" active="e2e"`), the tab's bottom-left cells are drawn in ALT_BACKGROUND, and the config is unchanged.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. A keeps it for the captured background. The preview reaches the tab through `Workspace::set_theme_preview` → `apply_tab_themes` → `ZoneTreeView::restyle` → `content.set_profile`, and a config reload reaches it through `Workspace::apply_config` → the same `apply_tab_themes` (src/workspace.rs). reload-theme-attached (KEEP) captures the drawn effect of that restyle with the same non-default theme, `e2e-alt`. What differs is the theme value chosen (`src/workspace/previews.rs::a_previewed_theme_shows_on_tabs_that_follow_the_global_one`) and the dialog's `SettingsEvent::Preview` reaching `set_theme_preview`, which a dialog-in-Workspace test reads as the zone terminal's theme. The drawn half is held; the rest is a value and wiring a test window can reach.
- Lower tier: view integration, `src/workspace.rs` tests: open settings over a message-terminal tab with the config path passed in, dispatch SettingsSectionNext and SettingsDown, assert the dialog's describe line, the active zone's terminal theme is the alt theme, and the config text unchanged.
- Harness: settings-dialog, workspace-terminal, config-path
- Join held by: n/a
- Confidence: medium
- Hash: 4a3060f3c4e8

### settings-cancel
- Asserts: after a preview, settings_cancel closes the dialog, focus is on the terminal, the background is BACKGROUND again (capture), config unchanged; opened over the command palette, which it replaces, cancel leaves no overlay and focus on the terminal.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A keeps run 1 for the background after cancel. Cancel ends the preview through the DismissEvent subscription in `Workspace::open_settings` → `end_previews` → `set_theme_preview(None)` → `apply_tab_themes`, the restyle line whose drawing reload-theme-attached (KEEP) captures; going back to the config's theme is the value `Previews::theme_for` gives with no preview, tested in `src/workspace/previews.rs::a_previewed_theme_shows_on_tabs_that_follow_the_global_one`. Run 2 is overlay state and focus, as both judges say. A Workspace test reading the zone terminal's theme, the open overlay and the focused handle fails for each regression.
- Lower tier: view integration, `src/workspace.rs` tests: preview then SettingsCancel; assert no overlay, the terminal focused, the zone terminal theme back to the config's, file unchanged; then open the command palette, open settings, cancel, assert no overlay and the terminal focused.
- Harness: settings-dialog, workspace-terminal, config-path
- Join held by: n/a
- Confidence: medium
- Hash: d9d4e031ee23

### settings-apply
- Asserts: settings_confirm on `e2e-alt` closes the dialog with focus on the terminal, the tab's background becomes ALT_BACKGROUND (capture), and the config differs only in its theme line.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The write ends in `SettingsEvent::ConfigWritten` → `crate::request_config_reload` → main.rs's `start_config_reloads` worker → `apply_config` → `Workspace::apply_config` → `apply_tab_themes`. reload-theme-attached (KEEP) runs that worker, `apply_config` and the restyle and captures the drawn result for `e2e-alt`; what it doesn't run is the dialog queueing the reload and the edited text, which a Workspace test with the worker started on a passed-in config path checks (file text, overlay, focus, zone theme). `start_config_reloads` is a plain function on `App`, so a test can start it.
- Lower tier: view integration, `src/workspace.rs` (or `src/main.rs`) tests: start the reload worker on a temp config, open settings, SettingsDown, SettingsConfirm, run until parked; assert the file text, the dialog closed, the terminal focused, the zone theme alt.
- Harness: settings-dialog, workspace-terminal, config-path
- Join held by: n/a
- Confidence: medium
- Hash: c312879ee788

### settings-profile-preview
- Asserts: in the profile editor, tabbing six fields to Theme and picking `e2e-alt` through the select's menu shows `theme="e2e-alt"` and previews ALT_BACKGROUND on the tab with the config unchanged; two cancels close the dialog, restore BACKGROUND, focus the terminal, config unchanged.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The profile preview is `SettingsEvent::ProfilePreview` → `set_profile_preview` → `apply_tab_themes` → `restyle`, the same restyle line reload-theme-attached captures; the choice of theme for the edited profile is `Previews::theme_for`, tested in `src/workspace/previews.rs` (the same module as `a_previewed_theme_shows_on_tabs_that_follow_the_global_one`). The field order, the Select menu and the ending on cancel are dialog and Workspace wiring a test window dispatches.
- Lower tier: view integration, `src/workspace.rs` tests: open settings, SettingsEdit, six FocusNext, ListDown/ListLast/ListConfirm; assert the describe line and the zone terminal theme; then two cancels and assert the theme restored, the focus and the file.
- Harness: settings-dialog, workspace-terminal, config-path
- Join held by: n/a
- Confidence: medium
- Hash: 4f7aeda29553

### settings-profile-save
- Asserts: saving the Shell profile with theme `e2e-alt` returns to the list, the tab shows ALT_BACKGROUND (capture), and the config gains `theme = "e2e-alt"` after the profile's args.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. As settings-apply: the tab follows through ConfigWritten → the reload worker → `apply_config` → `apply_tab_themes`, whose drawing reload-theme-attached captures; the file text and the zone's theme after the reload are what a Workspace test with the worker and a passed-in config path reads.
- Lower tier: view integration, `src/workspace.rs` tests: as settings-profile-preview, then SettingsConfirm with the reload worker; run until parked; assert the describe line, the exact file text, and the zone theme alt.
- Harness: settings-dialog, workspace-terminal, config-path
- Join held by: n/a
- Confidence: medium
- Hash: e9595b083a90

### settings-profile-rename
- Asserts: renaming Shell to `work` and saving, then giving `work` the theme `e2e-alt` and saving, leaves the list on `work`, writes `default_profile = "work"` and the renamed profile, and the open tab shows ALT_BACKGROUND (it followed the rename).
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The rename reaches the tab through `ConfigWritten(renames)` → `merge_renames` in the reload worker → `Workspace::apply_config(renames)` → `follow_profiles` then `apply_tab_themes`. reload-theme-attached runs that line with no renames, so the renames need their own test, and a Workspace test with the worker running reads the tab's profile name and zone theme after both saves. A also keeps it as the staying case that types into a dialog input with `--send`; that is the means, not an assertion, and `Workspace::send_to_active`'s routing to the dialog's focused input is callable in the same test.
- Lower tier: view integration, `src/workspace.rs`/`src/main.rs` tests: the reload worker on a temp config; rename and save through the dialog (text typed with `send_to_active`), edit the theme and save; assert the file, the tab's profile `work`, its zone theme alt.
- Harness: settings-dialog, workspace-terminal, config-path
- Join held by: n/a
- Confidence: medium
- Hash: 11927079332c

### settings-sections
- Asserts: the dialog opens on Profiles with the list focused and no `tmux` in its state; ctrl-tab once, twice, three times and four times show Theme, Fonts (focus on `Terminal font`), Clipboard (focus on `Copy on select`) and back to Profiles.
- Verdict: MOVE
- Why: Section order and wrap are unit-tested (`src/settings_dialog.rs::opens_on_profiles_and_sections_wrap`), ctrl-tab's binding in the dialog's contexts is unit-tested (`src/actions.rs::settings_list_keys_are_the_lists`), but the focus placed on each section's first stop is the view's `place_focus`/`default_focus`; a dialog test dispatching ctrl-tab through the keymap would assert the same.
- Lower tier: view integration, new `src/settings_dialog.rs` gpui tests: host the dialog in a modal overlay, simulate ctrl-tab N times, assert `describe` and `focused_label`.
- Harness: settings-dialog
- Join held by: n/a
- Confidence: high
- Hash: 440856edebdc

### settings-tab-wrap
- Asserts: in the profile editor, shift-tab from the name reaches the section list, a second wraps to the close X (field="close", focus in settings), and tab twice from there returns to the name, where down does nothing.
- Verdict: MOVE
- Why: Wrapping is the focus scope's (`ui/src/primitives/focus_scope.rs` tests), the stop order is `SettingsDialog::stops`, and down in an editor propagating is `move_up_down`; a dialog test with FocusNext/FocusPrev and SettingsDown would fail for the same regressions.
- Lower tier: view integration, `src/settings_dialog.rs` gpui tests: open the profile editor, dispatch FocusPrev/FocusNext/SettingsDown, assert `focused_label` and `describe`.
- Harness: settings-dialog
- Join held by: n/a
- Confidence: high
- Hash: 030b848d711c

### settings-escape-menu
- Asserts: with an unsaved rename and the profile theme select's menu open, one escape closes only the menu (editor kept, name `work`, theme still "follow global"); two escapes discard the editor back to the list; the config is unchanged.
- Verdict: MOVE
- Why: The select menu taking Dismiss first and the dialog's `dismiss` stepping back are view behaviour inside the dialog; model escapes are unit-tested (`src/settings_dialog.rs::escape_outcome_per_mode`). A dialog test with ListDown and Dismiss would make the same assertions.
- Lower tier: view integration, `src/settings_dialog.rs` gpui tests: editor, type into name, FocusNext to Theme, ListDown twice, Dismiss once/twice; assert describe and file.
- Harness: settings-dialog
- Join held by: n/a
- Confidence: high
- Hash: 60752f4d9999

### settings-focus-rings
- Asserts: capture pairs show a focus ring of list size round the profile list on open, after a key following a pointer press, round the theme list after ctrl-pagedown, and round the profile list after ctrl-pageup; the final dump has focus on `list` with keyboard modality.
- Verdict: KEEP
- Why: Pixels: each `expect_ring` compares two window captures and measures the ring band's size; the ring decision is unit-tested (`ui/src/primitives/focus_visible.rs::ring_shows_for_keyboard_focus_and_on_any_focused_input`) but that the list frame draws it at that size is only seen in a capture.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: d021a303f519

### settings-editor-select-ring
- Asserts: tab from the profile editor's name focuses the Remote select (dump field and focus stop), and captures show its ring (150-700 x 36-48 px) that a pointer press hides.
- Verdict: KEEP
- Why: Pixels: the ring round the Select is measured between two captures; no other case checks a Select's ring.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 84a7d9c19f7a

### settings-list-stop
- Asserts: on the theme list, end, home and down select `brindle-light`, tab goes on to the New button, and captures show the theme list's ring; with a second profile, end on the profile list selects `Other` with focus staying on the list.
- Verdict: SPLIT
- Why: The ring round the theme list is the same `list_frame` ring under keyboard modality that settings-focus-rings measures on the theme list; the selection keys, tab to New and the profile list's end are dialog dispatch a lower test can reach (model halves unit-tested in `src/settings_dialog.rs::home_and_end_select_the_lists_edges`).
- Lower tier: ring share PARTS: `ui/src/primitives/focus_visible.rs::ring_shows_for_keyboard_focus_and_on_any_focused_input`; the rest MOVE to `src/settings_dialog.rs` gpui tests: SettingsLast/SettingsFirst/SettingsDown and FocusNext, assert describe and `focused_label`, and SettingsLast on a two-profile list.
- Harness: settings-dialog
- Join held by: settings-focus-rings (the theme list's frame drawing its ring under keyboard modality)
- Confidence: medium
- Hash: fd2a4e19c98d

### settings-editor-connect-at-launch
- Asserts: for an ssh profile, seven tab stops reach the "Connect at launch" switch (dump `remote=ssh connect_at_launch=false`, focus stop), space turns it on without writing the config, and a local profile's dump says `remote=none connect_at_launch=-`; a capture is taken but only its existence is checked.
- Verdict: MOVE
- Why: Which stops show per kind and the dump fields are unit-tested in `src/settings_dialog/profiles.rs` (the connect_at_launch tests); the stop order and space toggling the focused switch are the dialog view's, reachable in a dialog test. The capture asserts nothing about pixels.
- Lower tier: view integration, `src/settings_dialog.rs` gpui tests: ssh profile, SettingsEdit, seven FocusNext, simulate space; assert `focused_label`, describe, file unchanged; and a local profile's describe.
- Harness: settings-dialog
- Join held by: n/a
- Confidence: high
- Hash: 6915f01a3b8b

### settings-enter-on-button
- Asserts: with an unsaved rename, four shift-tabs focus Discard and enter discards (list on Shell, config unchanged); after a preview, four shift-tabs reach Cancel and enter closes the dialog, focus on the terminal, background back to BACKGROUND (capture), config unchanged.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A keeps the Cancel run for its captured background; ending a preview is `end_previews` → `apply_tab_themes`, the restyle line reload-theme-attached captures, so the capture adds only the value a test reads from the zone terminal. Both judges agree the Discard runs are dialog key routing (enter reaching the focused button) that `simulate_keystrokes` in a hosted dialog reaches.
- Lower tier: view integration, `src/workspace.rs` tests hosting the dialog: simulate the shift-tabs and enter; assert focus stop, describe line and file, and for Cancel the overlay closed, the terminal focused and the zone theme restored.
- Harness: settings-dialog, workspace-terminal, config-path
- Join held by: n/a
- Confidence: medium
- Hash: b169e4e52646

### settings-close-button
- Asserts: from a theme editor with a retyped colour, a profile editor with an unsaved rename, and the delete question, shift-tab reaches the close X and enter closes the whole dialog with focus on the terminal and the config unchanged (BACKGROUND restored after the theme editor, `e2e-alt` kept after the delete question).
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A keeps the theme-editor run for the background after the X; that is again `end_previews` → `apply_tab_themes`, whose drawing reload-theme-attached holds. The rest, which both judges move, is the X as the last stop, enter on it, and focus back on the tab, all dialog and Workspace state.
- Lower tier: view integration, `src/workspace.rs` tests hosting the dialog: the three views, FocusPrev to the X, simulate enter; assert the focused stop is `close`, then the overlay closed, the terminal focused, the zone theme, and the file.
- Harness: settings-dialog, workspace-terminal, config-path
- Join held by: n/a
- Confidence: medium
- Hash: c8ed423c4375

### settings-builtin-theme
- Asserts: the first theme is `brindle-dark` with `origin=built-in`; e and d on it refuse with "is built in" / "New makes an editable copy" and "is built in and can't be deleted"; the last theme is `e2e-alt` with `origin=custom`, and e opens its editor.
- Verdict: MOVE
- Why: Every text and tag is unit-tested in `src/settings_dialog/themes.rs` (`the_edit_key_on_a_built_in_says_new_copies`, `the_delete_key_on_a_built_in_says_why`, `every_theme_is_tagged_built_in_or_custom`), and `list_keys_per_view` maps e and d; the view's `key_down` -> `list_op` and the SettingsFirst/SettingsLast dispatch are not composed below. A dialog test pressing e and d would fail for the same regressions.
- Lower tier: view integration, `src/settings_dialog.rs` gpui tests: Theme section, SettingsFirst, simulate `e` and `d`, assert describe; SettingsLast, `e`, assert editor.
- Harness: settings-dialog
- Join held by: n/a
- Confidence: high
- Hash: 4fcf2e584fd8

### settings-section-shortcuts
- Asserts: ctrl-tab, ctrl-shift-tab, ctrl-pagedown and ctrl-pageup switch sections (with wrap) from every kind of stop: profile list, select, text field, theme list, button, family combobox, Size field, and two switches.
- Verdict: MOVE
- Why: The keymap unit test covers the section list, a list and a button's contexts (`src/actions.rs::settings_list_keys_are_the_lists`), not a select, text input, combobox or switch, whose own contexts could shadow the keys; a dialog test focusing each stop and simulating the key through the real keymap makes the same assertion.
- Lower tier: view integration, `src/settings_dialog.rs` gpui tests with `default_bindings()` bound: for each of the ten stops, simulate the key and assert the shown section.
- Harness: settings-dialog
- Join held by: n/a
- Confidence: high
- Hash: 014f69dbcd71

### settings-section-list
- Asserts: shift-tab from the profile list focuses the section list and captures show its ring; down shows Theme with focus staying; tab goes into the theme list; end, home, up wrap to Clipboard; unsaved profile edits hold the section ("Save or discard"); leaving Theme after a preview restores BACKGROUND with the config unchanged.
- Verdict: SPLIT
- Why: The section list's ring is a pixel measurement no other case makes (KEEP). The key moves, the hold and the preview drop are dialog and Workspace wiring over unit-tested model rules (`src/settings_dialog.rs::section_keys_step_wrap_and_reach_the_ends`, `src/settings_dialog.rs::switching_sections`).
- Lower tier: ring stays e2e; the rest MOVE to `src/workspace.rs` tests hosting the dialog: FocusPrev, simulate down/tab/end/home/up, assert `focused_label` and describe; preview then leave Theme and assert the zone terminal theme restored and the file unchanged.
- Harness: settings-dialog, workspace-terminal, config-path
- Join held by: n/a
- Confidence: medium
- Hash: ad5ad52a33f5

### settings-themes-not-a-table
- Asserts: with a whole config of `themes = 3`, the Theme section opens in list mode, says "themes in <config path> is not a table", and lists the built-ins with `brindle-dark` selected.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. The parts are tested: `src/settings_dialog/themes.rs::theme_entries_name_the_path_and_cause` asserts the exact note with the path for `themes = 3` and that the built-ins are listed; `src/settings_dialog.rs::the_theme_section_shows_why_its_themes_couldnt_be_read` that the Theme section's line carries it; `src/settings_dialog.rs::list_order_and_initial_selection` the fall back to `brindle-dark`. A's join holder, settings-preview, I settle MOVE, so it can't hold the join. The other staying settings cases (settings-focus-rings, the ring runs of settings-list-stop) open the dialog over a readable file, where the note is absent and the text read never shows, so they carry the file only at its default. A Workspace `open_settings` test with the config path passed in composes the read, `Model::new` and the section switch.
- Lower tier: view integration, `src/workspace.rs` tests: a temp config of `themes = 3` passed in, open settings, SettingsSectionNext, assert the describe line holds the note with that path and `selected="brindle-dark"`.
- Harness: settings-dialog, config-path
- Join held by: n/a
- Confidence: medium
- Hash: 18a7f0904cce

### settings-fonts
- Asserts: in the Fonts section, typing 20 into Size previews at once (`size="20"`, field Size, `can_apply=true`) and the grid's line height becomes 25 with the config unchanged; cancel brings back 18; apply closes the dialog with focus on the terminal, line height 25, and adds `[font]\nsize = 20` alone. Runs on Linux and Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The line height the dump reports is the terminal element's layout, `cell_metrics` → `(font_size * line_height).round()` (src/terminal_element.rs), which needs no shaping (only the cell width asks the text system, with a fallback), so a test window that lays out the terminal draws the same number; that is the drawn effect, not the setting. The preview is `SettingsEvent::FontPreview` → `Workspace::set_font_preview` → `Settings::set_font_preview` (`src/settings.rs::a_font_preview_overrides_the_config_until_cleared`) → `refresh_windows`; apply is ConfigWritten → the reload worker. A's "the real window" is a window size and a layout a test window has too; nothing here depends on the GPU or a font's glyphs.
- Lower tier: view integration, `src/workspace.rs` tests on both platforms: open settings, go to Fonts, focus Size, select all, type 20; draw; assert the laid-out line height 25, the describe line and the file; cancel and assert 18; SettingsConfirm with the reload worker and assert 25, focus and the file.
- Harness: settings-dialog, workspace-terminal, config-path
- Join held by: n/a
- Confidence: medium
- Hash: 7a7288c2ba91

### settings-clipboard
- Asserts: the Clipboard section opens with `copy_on_select=false right_click=none`, focus on Copy on select; space, tab, space turns both on without writing; escape closes, focus on the terminal, nothing written; tab, space, enter writes `right_click = "paste"` alone keeping the comment, closes, and a right-click then pastes the OSC 52 clipboard into the shell.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A keeps `apply` for the OS clipboard, main.rs's reload and the paste reaching bash. The clipboard is set by OSC 52 inside Brindle and read back by Brindle itself on the press; no other program touches it, and the agreed table moves the plain right-click paste (clipboard-right-click-paste MOVE) on exactly that ground. The reload is the worker that reload-theme-attached runs and that a test can start. What is left is the dialog's switches and write, `Settings::config.right_click` replaced by the reload, and the press reading it, all reachable in a Workspace test with a test clipboard and a message terminal whose written bytes show the paste.
- Lower tier: view integration, `src/workspace.rs` tests: a temp config with a comment, the dialog on Clipboard, simulate space/tab/space, escape, then tab/space/enter with the reload worker; write a string to the test clipboard; right press on the terminal view; assert the file text and the terminal's written bytes.
- Harness: settings-dialog, workspace-terminal, config-path
- Join held by: n/a
- Confidence: medium
- Hash: c4d084ba7f58

### ui-font-config
- Asserts: with no `[ui_font]` and with one naming only a missing family, the dump's UI font is the built-in list's first installed family (Segoe UI on Windows); with a missing then an installed family, the installed one, the terminal font unchanged.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The dump reads `Settings` state built by `Settings::from_platform` from the config and the platform's installed families; nothing is drawn. `src/settings.rs`'s test helper `in_headless_app` runs `gpui::Application::headless()`, whose text system is the platform's own (GPUI 0.2.2: `CosmicTextSystem` in the Linux headless client, `WindowsPlatform` on Windows), and already builds `Settings::from_platform` in a test. So a unit test there resolves against the machine's real fonts, which is A's reason to keep. The rule is `src/settings.rs::the_ui_family_is_the_first_installed_of_the_config_list` and its neighbours.
- Lower tier: unit, `src/settings.rs` tests in `in_headless_app`: build `Settings::from_platform` from configs with no `[ui_font]`, `[MISSING]` and `[MISSING, <terminal family>]`; assert the UI and terminal families (`Segoe UI` first on Windows).
- Harness: other: headless GPUI app with the platform's fonts (`in_headless_app`, exists in `src/settings.rs` tests)
- Join held by: n/a
- Confidence: medium
- Hash: 544f30bbe483

### input-palette
- Asserts: with the command palette open, `--send splt`, text_input_left, `--send i` give the input "split" with the caret at 4, the palette's query is "split" and lists Split Terminal Right, and nothing was typed into the terminal.
- Verdict: MOVE
- Why: `--send` is `Workspace::send_to_active`, which a test can call; editing is `EditState` (unit-tested in `ui/src/text_input.rs`) and filtering the Command component's (unit-tested in `ui/src/components/command.rs`). A Workspace test opening the palette, calling `send_to_active`, dispatching TextInputLeft and reading the palette and the message terminal's written bytes makes every assertion.
- Lower tier: view integration, `src/workspace.rs` tests: OpenCommandPalette, `send_to_active("splt")`, dispatch TextInputLeft, `send_to_active("i")`; assert the focused input's text and caret, the palette rows, and the terminal's written bytes empty.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: high
- Hash: e09b44a03e68

### input-palette-run
- Asserts: typing "incfs" and picker_confirm runs Increase Font Size: the palette closes, no input has focus, and the grid's cell width grows.
- Verdict: MOVE
- Why: Fuzzy match, confirm and the zoom are in-process; the cell width after a zoom is `cell_metrics`' advance at the new size, which a Workspace test window that draws can read from the terminal view's grid layout (the drawn grid, not just `Settings::zoom`).
- Lower tier: view integration, `src/workspace.rs` tests: draw, record the view's layout cell width, open the palette, type, ListConfirm, draw; assert palette closed, no focused input, and a wider cell.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: medium
- Hash: a9e92d9d1a69

### input-select-all
- Asserts: in the palette filter, text_input_select_all then typing "tab" replaces "splt": input "tab", caret 3.
- Verdict: MOVE
- Why: Select-all-then-type is unit-tested in `EditState` (`ui/src/text_input.rs::select_all_then_type`); what the case adds is the action reaching the palette's focused input, which a Workspace test dispatching TextInputSelectAll to the open palette asserts.
- Lower tier: view integration, `src/workspace.rs` tests: palette open, `send_to_active`, dispatch TextInputLeft and TextInputSelectAll, `send_to_active("tab")`; assert the input.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: high
- Hash: 86c17803ff68

### input-settings-tab
- Asserts: in a new theme's editor, settings_next_field focuses Foreground; typed "zz" lands in that input (text `#...zz`, caret at its end) and the dump marks Foreground invalid.
- Verdict: MOVE
- Why: Invalid colour marking is unit-tested (`src/settings_dialog.rs::color_edits_preview_and_validate`); the next field taking focus and `send_to_active` finding the dialog's focused input are dialog and Workspace wiring a test hosting the dialog can run.
- Lower tier: view integration, `src/workspace.rs` tests: open settings, Theme section, SettingsNew, SettingsNextField, `send_to_active("zz")`; assert `focused_label`, the input's text and caret, and the describe line's `invalid`.
- Harness: settings-dialog, workspace-terminal, config-path
- Join held by: n/a
- Confidence: high
- Hash: 0a9383ebd531

### input-prompt-preselected
- Asserts: rename_tab opens the prompt and a typed "x" replaces the preselected title: input "x", caret 1.
- Verdict: MOVE
- Why: The prompt opening with its text selected and `send_to_active` replacing it are Workspace and TextInput behaviour in-process; a Workspace test with a message-terminal tab makes the assertion.
- Lower tier: view integration, `src/workspace.rs` tests: dispatch RenameTab, `send_to_active("x")`; assert the palette is a prompt and its input is "x" with the caret at 1.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: high
- Hash: a7048598b1b6

### clipboard-right-click-paste
- Asserts: with `right_click = "paste"` and the clipboard set by OSC 52, a right-click pastes it (the marker shows twice on screen) and the label reads "pasted" (label not checked on Windows).
- Verdict: MOVE
- Why: The decision is unit-tested (`src/terminal/mouse.rs::right_click_pastes_only_when_set_to_paste`); the view reads the clipboard through GPUI and calls `Terminal::paste`, and shows the label. A Workspace (or terminal view) test with a test clipboard, `right_click` set in Settings and a message terminal whose written bytes show the paste makes the same assertion, on Linux and Windows. Nothing reads the system clipboard from another program.
- Lower tier: view integration, `src/workspace.rs` tests: Settings with `right_click = Paste`, write text to the test clipboard, right press on the terminal view (`debug_pointer` or a simulated MouseDown); assert the written bytes and the feedback dump line.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: medium
- Hash: 26ad2e18d5cc

### clipboard-right-click-off
- Asserts: with the default config a right-click types nothing: a later command runs, the clipboard command's output never shows, and the marker appears once.
- Verdict: MOVE
- Why: `right_press(false, RightClick::Nothing)` is unit-tested (`src/terminal/mouse.rs::right_click_pastes_only_when_set_to_paste`); the view's use of the setting is reachable with a message terminal: a right press writes nothing.
- Lower tier: view integration, `src/workspace.rs` tests: default Settings, text on the test clipboard, right press; assert the terminal's written bytes empty and no feedback.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: high
- Hash: 2e095432259a

### clipboard-right-click-selection
- Asserts: with `right_click = "paste"`, a right-click over a select_all selection clears it and pastes (marker twice), with copy_on_select off and on, and says "pasted".
- Verdict: MOVE
- Why: The paste over a selection is `Terminal::paste` after `TerminalView::mouse_down`'s right branch; select_all and the selection state are the Terminal entity's. A Workspace test with a message terminal, select_all and a right press asserts the selection cleared and the bytes written, on both platforms.
- Lower tier: view integration, `src/workspace.rs` tests: for each copy_on_select, SelectAll, right press with text on the test clipboard; assert no selection, written bytes, feedback.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: medium
- Hash: f55c7cf1e828

### clipboard-right-click-mouse-mode
- Asserts: while `cat -v` has mouse reporting on (DECSET 1000/1006 printed by a script), a right press is reported as `[<2;6;2M` and pastes nothing; shift-right presses paste (twice, one clearing a selection) with no report; the label says pasted.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The program only turns the modes on and echoes what it is sent. The decisions are unit-tested: `src/terminal/mouse.rs::a_right_press_is_reported_while_the_program_reports` and `src/terminal/mouse.rs::shift_right_click_pastes_while_the_program_reports` (reporting with shift held is a paste). The mode set by output is the emulator's parse; the report and paste bytes are written to the session like any input, the path every typed `--send` takes. Feeding `\e[?1000h\e[?1006h` into a terminal and reading the bytes the view writes for each press makes every assertion, including the selection cleared and the label.
- Lower tier: view integration, `src/workspace.rs` tests: feed the mode-setting output to a terminal, right press, shift-right press, select all, shift-right press; assert the report and paste bytes written, the selection cleared, and the feedback.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 3ac405af2410

### clipboard-right-click-reload
- Asserts: a tab opened with the default config pastes on a right-click once the config file says `right_click = "paste"` and reload_config runs.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. `ReloadConfig` → `request_config_reload` → `start_config_reloads` (src/main.rs) → `apply_config` replaces the `Settings` global the press reads. The worker is a function a test can start; reload-theme-attached already holds it in e2e. The clipboard is Brindle's own, set by OSC 52 and read by Brindle, as in the moved clipboard-right-click-paste. A Workspace test with the worker on a passed-in config path and a message terminal asserts the paste after the reload.
- Lower tier: view integration, `src/workspace.rs`/`src/main.rs` tests: a temp config without the key, rewrite it, dispatch ReloadConfig, run until parked, right press with the test clipboard set; assert the written bytes.
- Harness: workspace-terminal, config-path
- Join held by: n/a
- Confidence: medium
- Hash: 9c215d6272c6

### clipboard-right-click-empty
- Asserts: with the clipboard emptied (by `xclip -i /dev/null`), a right-click over a selection pastes nothing, keeps the selection and says "nothing-to-paste".
- Verdict: MOVE
- Why: `xclip` only empties the clipboard first; the assertion is the view's `filter(|text| !text.is_empty())` branch, which a test clipboard holding an empty string (or nothing) reaches with a message terminal.
- Lower tier: view integration, `src/workspace.rs` tests: write an empty string to the test clipboard, SelectAll, right press; assert selection kept, nothing written, feedback `nothing-to-paste`.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: medium
- Hash: b443956e7722

### clipboard-select-label
- Asserts: a drag selection over printed text with copy_on_select on shows the "copied" label; with it off there is a selection and no label.
- Verdict: MOVE
- Why: The drag is the view's mouse handlers (driven by `debug_pointer`), the label `show_feedback` (unit-tested in `src/terminal/feedback.rs`); the text only has to be in the grid. A test feeding text into a message terminal and driving press/move/release through `TerminalView::debug_pointer` asserts the selection and the label.
- Lower tier: view integration, `src/workspace.rs` tests: feed a line of text, drag over it with copy_on_select on and off; assert selection and feedback.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: e161016242c2

### clipboard-copy-to-app
- Asserts: a drag selection copied with the copy action is read by another program (`xclip -o -selection clipboard`, or `Get-Clipboard` on Windows) as "copy-me".
- Verdict: KEEP
- Why: The OS or another program: the assertion is what a separate X client (or PowerShell) reads from the system clipboard after GPUI's platform write; no lower harness has the X or Windows clipboard.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 7853e08cbb5c

### clipboard-paste-from-app
- Asserts: text another program put on the system clipboard (xclip / Set-Clipboard) pastes into the tab with the paste action and runs ("from-42").
- Verdict: KEEP
- Why: The OS or another program: the clipboard is set by a separate process and read through the platform clipboard; no lower harness has it.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: b8ad7f68724e

### clipboard-osc52-to-app
- Asserts: a program's OSC 52 write is read by another program from the system clipboard as the exact command text.
- Verdict: KEEP
- Why: The OS or another program: the reader is xclip or Get-Clipboard in a separate process; OSC 52 parsing is unit-tested, but reaching the system clipboard is not testable below.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: b3d0c8bde619

### clipboard-primary-both-ways
- Asserts: a drag selection is the X primary selection xclip reads ("copy-me"), and text xclip made primary pastes with paste_primary ("prim-42").
- Verdict: KEEP
- Why: The OS or another program: the X primary selection shared with another X client exists only on a real display.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: a71e3e9044f6

### clipboard-image-pastes-nothing
- Asserts: with a PNG (or a bitmap on Windows) put on the system clipboard by another program, paste types nothing: the next command line is exactly the typed command.
- Verdict: KEEP
- Why: The OS or another program: what the platform clipboard hands GPUI for an image-only selection (an item with no text) comes from X or Windows; a test clipboard would only replay what the test assumed.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: 4f4c5772e518

### clipboard-multiline-line-ends
- Asserts: two copied lines reach another program as `one\ntwo` on Linux and `one\r\ntwo` on Windows, and `a\r\nb` set by another program arrives in a raw-mode program as the bytes `a\rb`.
- Verdict: KEEP
- Why: The OS or another program: the bytes are read from the system clipboard by another process and by a real program reading its PTY in raw mode; the pure halves (`copied_text_joins_lines_with_the_platforms_line_end`, `paste_normalizes_newlines` in `src/terminal/mod.rs`) don't reach the platform clipboard.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: c58d24a3e570

### palette-zone-action
- Asserts: "split terminal right" run from the command palette closes it and splits the tab into two zones, the new right half active, focus on the terminal.
- Verdict: MOVE
- Why: Filtering and confirm are in-process, and the split's tree and rects are `ZoneTree`'s (unit `src/zone_tree.rs` tests); the split starts a session, which a Workspace test can't do today. With session starts in a Workspace test, the palette confirm and the resulting zone list and focus are assertable.
- Lower tier: view integration, `src/workspace.rs` tests: open the palette, type, ListConfirm; assert palette closed, two zones, zone 2 active at the right half, the terminal focused.
- Harness: workspace-session
- Join held by: n/a
- Confidence: medium
- Hash: 276b1fc33ad7

### palette-lists-for-tab
- Asserts: a local tab's palette lists Split Terminal Right/Down with their keys, Split Right With Profile…, Close Zone with its key, Focus Zone Left, Clear Scrollback and Rename Tab, and no tmux or Split Agent commands (no agent profile).
- Verdict: MOVE
- Why: Which commands list is `palette_lists` over the focused element's available actions plus the shortcut gathering; the filters are unit-tested in `src/actions.rs` (`palette_lists_only_available_actions`) but the available-actions set from a real focus path isn't. A Workspace test with a message-terminal tab opening the palette reads the same rows.
- Lower tier: view integration, `src/workspace.rs` tests: default bindings, OpenCommandPalette over a terminal tab; assert the rows and their shortcuts.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: medium
- Hash: 7576e20f4c73

### palette-escape
- Asserts: ctrl-shift-p opens the palette with focus in it; escape closes it with focus on the terminal; the palette replaces the settings dialog and the dialog the palette (by key both ways), and escape from the replacer returns focus to the terminal.
- Verdict: MOVE
- Why: The one-overlay rule is `overlays::toggle` (unit-tested in `src/workspace/overlays.rs`), and keys resolve through the keymap; the slot focus restore is Workspace state. A Workspace test simulating the keys through `default_bindings()` asserts the open overlay and focus.
- Lower tier: view integration, `src/workspace.rs` tests: simulate ctrl-shift-p, escape, ctrl-shift-, combinations; assert overlay and focused handle.
- Harness: workspace-terminal, config-path
- Join held by: n/a
- Confidence: medium
- Hash: 61f0151113e2

### palette-tab-stays
- Asserts: tab and shift-tab in the palette keep focus in its filter with its text "split" (caret 5), and nothing reaches the terminal.
- Verdict: MOVE
- Why: tab and shift-tab resolve to FocusNext/FocusPrev in the palette's contexts (`src/actions.rs::palette_keys_and_picker_aliases`) and the palette's focus scope has one stop; a Workspace test simulating the keys asserts focus and input.
- Lower tier: view integration, `src/workspace.rs` tests: open the palette, `send_to_active("split")`, simulate tab/shift-tab/tab; assert the focused input, its text, and no bytes written to the terminal.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: high
- Hash: b6f056632fc3

### palette-wrap
- Asserts: with "font size" listing Increase/Decrease/Reset, up twice from the first row runs Decrease (cell width shrinks), down three times wraps to Increase (cell width grows), and home/end leave the highlight on Increase.
- Verdict: MOVE
- Why: Wrapping is the Command component's navigation (unit `ui/src/components/command.rs::navigation_wraps_over_the_matches_and_names_their_rows`) and home/end bind to the filter's caret (`src/actions.rs::palette_keys_and_picker_aliases`); which command ran shows in the drawn grid's cell width, which a Workspace test window that draws can read from the terminal view's layout.
- Lower tier: view integration, `src/workspace.rs` tests: palette, type "font size", simulate up/down/home/end and enter; draw and compare the view's layout cell width.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: medium
- Hash: 86a3bd7c4080

### palette-home-end
- Asserts: in the palette filter, home moves the caret to the start ("x" typed gives "xsplit", caret 1) and end back to 5.
- Verdict: MOVE
- Why: The binding is unit-tested (home -> TextInputHome in the palette's list contexts, `src/actions.rs::palette_keys_and_picker_aliases`) and the motion in `ui/src/text_input.rs::home_and_end`; a Workspace test simulating the keys in the open palette asserts the composed result.
- Lower tier: view integration, `src/workspace.rs` tests: palette, `send_to_active("split")`, simulate home, `send_to_active("x")`; assert the input; then end.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: high
- Hash: 91acdef44c26

### palette-prompt-focus
- Asserts: "rename tab" chosen with enter opens the Rename tab prompt with focus in its input; typing "renamed" and enter closes it, focus on the terminal, and the tab's title is "renamed".
- Verdict: MOVE
- Why: The prompt, focus and manual title are Workspace state (`parse_manual_title` and `refresh_displayed_title` are unit-tested in `src/workspace.rs::title_refresh_automatic_manual_and_clear`); a Workspace test with a message-terminal tab makes the assertions.
- Lower tier: view integration, `src/workspace.rs` tests: palette, type, simulate enter, `send_to_active("renamed")`, enter; assert overlay closed, terminal focused, tab title.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: high
- Hash: 2ff851d64450

### palette-fits-window
- Asserts: in captures at the default size and in a window restored at 560x440, the command palette's panel edges (border-colour rows) lie inside the window, at most 345 px and 85% of its height, and at least 300 px (the capped list).
- Verdict: KEEP
- Why: Pixels and the real window: the panel's drawn extent in a capture, and a restored real window size; the width rule is unit-tested (`ui/src/components/dialog.rs`) but not the drawn height cap.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 22e90ee6ec45

### zones-split-and-focus
- Asserts: after cd into a directory, split right, split down and focus left give the three-zone tree with zone 1 active and input reaches the left zone; focus right from the tall left zone picks the top-right zone, whose split-started shell runs in the inherited directory (`pwd`).
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The tree, rects and split rule are unit-tested (`src/zone_tree.rs::tree_split_remove_and_rects`, `src/zone_tree.rs::a_split_runs_where_its_profile_says_and_keeps_a_directory_on_its_host`); focus and input routing are Workspace state. A keeps it for the directory read from the running shell's cwd: that is `/proc` read through a server session's pid and a new session spawned there, real processes that a Workspace test with real local sessions on a real core runs without a window. The local Linux path stays held by many cases.
- Lower tier: view integration, `src/workspace.rs` tests: split, focus, `send_to_active` and the written bytes for the tree and routing; with real sessions on a real core, cd in the first zone, split, and check the new session's directory.
- Harness: workspace-session, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: ebf925908ff8

### zones-close
- Asserts: close_zone on one of two zones leaves one tab and no zones line with zone 1's output; `exit` in a split zone closes only that zone; close_tab on a split tab closes it, leaving the other tab.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A keeps `exit-zone` for a real program's exit reaching the zone through the client. The exit's travel from a real core to a terminal is the ordinary `TerminalEvent::Exited` path (restore-forget-on-exit, KEEP, ends a tab by `exit`); what this run adds is the zone tree closing that one zone on its terminal's end, `ZoneTreeView`'s handling, which a zone-tree test with two terminals, one ending, reaches. Close-zone and close-tab are zone-tree and Workspace state, as both judges agree.
- Lower tier: view integration, `src/zone_view.rs` (zone-tree): two message-terminal zones, CloseZone, and one terminal ending; assert the zones and the dump's zone lines. `src/workspace.rs`: two tabs, split, close_tab.
- Harness: zone-tree, workspace-session
- Join held by: n/a
- Confidence: medium
- Hash: 56b2cf381b62

### zones-restore
- Asserts: a run that cds two split zones into two directories and quits records `split = "horizontal"` in session.toml; the next launch restores both zones with zone 2 active, attached to the same shells (pwd shows zone-b).
- Verdict: KEEP
- Why: More than one Brindle launch: recording at quit, the kept detached sessions, and the next launch's restore and reattach through `main.rs`; regrouping recorded sessions into a split tab is unit-tested (`src/layout.rs::a_recorded_split_comes_back_whole`) but not the quit, the restart and the reattach to the live shells.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 5a40995fba78

### zones-header-colors
- Asserts: in a capture of a split tab with a profile theme, both zone headers are the terminal's background (not the chrome's), with no accent line along their top, and the active title is in the terminal foreground and the inactive one in its muted colour.
- Verdict: KEEP
- Why: Pixels: dominant colours and line checks in the capture.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: c6a3cce18854

### cards-zone-border
- Asserts: a one-zone tab is a card with a 1px border in the profile theme's card border colour, the padding in its terminal background, 6px margins in the chrome background, and the grid at the expected origin filling the card in whole cells.
- Verdict: KEEP
- Why: Pixels and measured layout: border runs, margins and the grid's position in a capture.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 150aaa220600

### cards-zone-corners
- Asserts: with no padding and a green-cleared screen, the card's corner pixel is the gap colour painted over the terminal while the first row's cells are green.
- Verdict: KEEP
- Why: Pixels: the corner cut-out over the terminal is only visible in a capture (the cut-out geometry is unit-tested in `ui/src/components/card.rs`).
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: bc98c2262fbf

### cards-zone-gap
- Asserts: a tab split right shows two 1px card borders with a 6px gap in the chrome background between them, along rows through the headers and the terminals, with nothing in the global border colour.
- Verdict: KEEP
- Why: Pixels: border runs and the gap measured in a capture.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 0a5ab30de0da

### cards-zone-ring
- Asserts: in a split tab, the active card shows a ring from the keyboard that the pointer hides; alt-left moves it to the left card; the rings sit 3px outside the cards, meet in the gap without overlapping, are the same size and in the global ring colour; a one-zone tab shows no ring.
- Verdict: KEEP
- Why: Pixels: rings found and measured between captures, and their colour.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: d7d2ab9c38bd

### tabs-strip-colors
- Asserts: in captures, the strip's empty space is the chrome background, the Alt tab's face is its theme's background active or not with no accent line, no pill round faces, the faces 4px apart, a Shell face in the global background, and the `+` icon at least 9px across with strokes of about 2px.
- Verdict: KEEP
- Why: Pixels: dominant colours, absences and the `+` glyph's measured strokes.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 28fd63677083

### tabs-strip-keys
- Asserts: focus_tab_strip puts focus on the strip without changing the tab; right from the last tab wraps to the first; home then escape returns focus to the terminal of the first; left then enter activates the previous tab and returns focus.
- Verdict: MOVE
- Why: The strip's key mapping and wrap are unit-tested (`ui/src/components/tabs.rs::arrows_move_over_enabled_triggers_and_wrap`, `src/workspace.rs::enter_and_escape_leave_the_strip`); activation and focus are Workspace state, reachable with tabs made by `launch_attach` as in `notify_outcomes_activate_matching_tabs_and_route_reports`.
- Lower tier: view integration, `src/workspace.rs` tests: three message-terminal tabs, FocusTabStrip, simulate right/home/escape/left/enter; assert the active tab and the focused handle.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: high
- Hash: 6235e09ec308

### tabs-actions-keep-focus
- Asserts: new_tab and close_tab leave focus in the active tab's terminal, and new_tab from the focused strip takes focus into the new tab's terminal.
- Verdict: MOVE
- Why: Which tab is active and which handle is focused are Workspace state; new_tab starts a session, which a Workspace test can't yet.
- Lower tier: view integration, `src/workspace.rs` tests: NewTab, CloseTab, FocusTabStrip then NewTab; assert active tab and focus.
- Harness: workspace-session
- Join held by: n/a
- Confidence: high
- Hash: 4c30ee5e9fa4

### profile-menu-items
- Asserts: the profile menu lists Shell and Other with descriptions and ctrl-alt-1/2, a separator, Settings with ctrl-shift-, , down highlights the first, focus in the menu; escape and a second open_profile_menu close it with focus on the terminal; a config-bound key opens it.
- Verdict: MOVE
- Why: The rows, keys and Settings item are unit-tested (`src/workspace.rs::profile_rows_and_menu_items_match_the_picker`, `src/workspace.rs::the_profile_menu_ends_with_settings`, `src/workspace.rs::menus_dump_their_items_and_highlight`); opening, the toggle, focus and a bound key are Workspace and keymap wiring a Workspace test reaches.
- Lower tier: view integration, `src/workspace.rs` tests: a two-profile config, OpenProfileMenu, simulate down/escape, open twice, bind ctrl-shift-m; assert the menu's describe and focus.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: high
- Hash: d97db5b9f251

### profile-menu-pick
- Asserts: down, down, enter in the profile menu opens `Other` in a new active tab whose `sh` runs a command (`picked 42`), the menu closed and focus on its terminal.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. A keeps it for a chosen profile's session starting through the server and its `sh` answering. A tab of a non-default profile with its own command, started through the server, is held by instance-unknown-profile (KEEP: `brindle terminal Logs` opens that profile's `sh` tab, `logs-2` on screen); the composed local path is held by many. What is particular here is the menu's keys choosing the profile and the new tab's focus, Workspace wiring (the agreed table moves the menu's other cases).
- Lower tier: view integration, `src/workspace.rs` tests: OpenProfileMenu, ListDown twice, ListConfirm; assert a second active tab on profile Other (or its launch request's profile) and the focus.
- Harness: workspace-session
- Join held by: n/a
- Confidence: medium
- Hash: 03981bae21ed

### profile-menu-settings
- Asserts: end and enter in the profile menu choose Settings, opening the settings dialog over the one tab with focus in it; escape then closes it with focus on the terminal.
- Verdict: MOVE
- Why: `ProfileMenuChoice::Settings` is unit-tested (`src/workspace.rs::profile_menu_choice_decodes_profiles_and_settings`); opening the dialog and the focus are Workspace wiring, needing the config path passed in.
- Lower tier: view integration, `src/workspace.rs` tests: OpenProfileMenu, ListLast, ListConfirm; assert settings open and focused; Dismiss; assert terminal focus.
- Harness: workspace-terminal, config-path
- Join held by: n/a
- Confidence: high
- Hash: 55744fa117e3

### profile-menu-palette-exclusive
- Asserts: the profile menu and the palettes replace each other in every order (menu then picker, picker then menu, palette-menu-palette), the settings dialog replaces the menu, and escape from a palette that replaced the menu returns focus to the terminal.
- Verdict: MOVE
- Why: The replacement rule is `overlays::toggle` (`src/workspace/overlays.rs::asking_again_for_the_open_overlay_closes_it`); the slots, focus and their dump are Workspace state a test window holds.
- Lower tier: view integration, `src/workspace.rs` tests: the five action sequences; assert open overlay and focus after each.
- Harness: workspace-terminal, config-path
- Join held by: n/a
- Confidence: high
- Hash: d115f9c65530

### tab-menu-items
- Asserts: the last of three tabs' menu has Move Tab Right disabled and the default keys, focus in the menu; the first tab's has Move Tab Left disabled, a lone tab's both; escape closes with focus on the terminal; a config-bound key opens it.
- Verdict: MOVE
- Why: The rows per position and their keys are unit-tested (`src/workspace.rs::tab_menu_items`, `src/workspace.rs::tab_menu_keys_follow_the_tab_contexts`); passing the active tab's index and count, opening, focus and the bound key are Workspace wiring. The titles set by OSC 2 are only the case's way of telling tabs apart.
- Lower tier: view integration, `src/workspace.rs` tests: three `launch_attach` tabs, activate each, OpenTabMenu; assert describe and focus; escape; bound key.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: high
- Hash: fc9edd699482

### tab-menu-choose
- Asserts: Move Tab Left on the second of three tabs makes it first, still active, focus on its terminal; Rename Tab opens the prompt holding the tab's title "first" with focus in it; Close Tab on the last of three closes it and activates the one before.
- Verdict: MOVE
- Why: The items' actions and moves are unit-tested (`src/workspace.rs::tab_menu_items_act_on_the_menus_tab`, `src/workspace.rs::a_menu_move_keeps_the_active_tab`); the prompt's preset text is the tab's automatic title from the program's OSC 2, which needs output fed into a Terminal to set.
- Lower tier: view integration, `src/workspace.rs` tests: three message-terminal tabs with titles fed by OSC 2, menu keys; assert order, active tab, focus, the prompt's text, and the close.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 11ce6b3a8350

### tab-menu-exclusive
- Asserts: the tab menu and the profile menu replace each other either way with focus in the menu, and escape from a tab menu opened over the command palette closes everything with focus on the terminal.
- Verdict: MOVE
- Why: Both menus share the context and profile menu slots under `overlays::toggle`; the replacement and focus are Workspace state reachable in a test window.
- Lower tier: view integration, `src/workspace.rs` tests: OpenTabMenu/OpenProfileMenu both orders, palette then tab menu then escape; assert describe and focus.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: high
- Hash: 8638727a3b01

### zone-menu-items
- Asserts: a split tab's active zone menu lists the six splits (agent ones disabled with no agent profile) and Close Zone with their default keys, focus in the menu; escape keeps both zones with focus on the terminal; a config-bound key opens it; a one-zone tab has the menu too.
- Verdict: MOVE
- Why: The rows and enabling are unit-tested (`src/zone_view.rs::zone_menu_items`); the shortcut text from the zone's key contexts, the request reaching the Workspace's menu, focus and the bound key are wiring. A split tab needs two zones in a Workspace test (session starts, or a restored split).
- Lower tier: view integration, `src/workspace.rs` tests: a two-zone tab, OpenZoneMenu; assert describe lines and focus; escape; bound key; one-zone tab.
- Harness: workspace-session, zone-tree
- Join held by: n/a
- Confidence: medium
- Hash: eb6d524c01e8

### zone-menu-choose
- Asserts: with the left zone focused, Split Terminal Down from its menu splits that zone (zone 3 below zone 1, active, rects as expected) with focus on the terminal; Close Zone from the left zone's menu closes it, leaving zone 2's terminal and no zone lines.
- Verdict: MOVE
- Why: Splitting and closing the menu's zone are `ZoneTreeView` actions on `ZoneTree` (unit-tested); the menu acting on the zone it was opened for is Workspace and zone-tree wiring; the split starts a session.
- Lower tier: view integration, `src/workspace.rs` tests: two zones, FocusZoneLeft, OpenZoneMenu, ListDown twice, ListConfirm; assert zone lines and focus; then Close Zone.
- Harness: workspace-session, zone-tree
- Join held by: n/a
- Confidence: medium
- Hash: 34564d0dcf3f

### zone-menu-too-small
- Asserts: after five splits down and seven right in the default window, the smallest zone's menu has every split disabled and Close Zone enabled.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. `ZoneTreeView::fits` (src/zone_view.rs) gives `can_split_zone` the zone's laid-out size and `cell_metrics`; the rule is tested at its edges in `src/zone_view.rs::minimum_split_size_and_describe_zones` and the menu's disabling in `src/zone_view.rs::zone_menu_items`. A keeps it because this window and font reach the limit after twelve splits; the assertion is that a zone below the minimum gets no splits, which a zone-tree test in a test window of known size, drawing a restored tree deep enough, makes (the zone_view tests already run in a `VisualTestContext`).
- Lower tier: view integration, `src/zone_view.rs` (zone-tree): `ZoneTreeView::from_restored` with a deep tree in a small test window, draw, open the smallest zone's menu, assert the six splits disabled and Close Zone enabled.
- Harness: zone-tree
- Join held by: n/a
- Confidence: medium
- Hash: d87103ab965c


## Batch: server

### remote-container-exec
- Asserts: a container profile deploys the helper (a planted `/tmp/brindle-remote-<version>` never runs), PTY output with the profile's env, a split in the OSC 7 directory on the remote, the OSC 7501 status record and OSC 9/777 notifications from the remote tab, and the container's core.log saying it started without a scope and with no login warning.
- Verdict: SPLIT
- Why: Judges: A KEEP, B SPLIT. Stay (Docker): the deploy past a planted file, PTY IO through `docker exec` and the relay, the split's shell in the remote OSC 7 directory, and the container's core.log. Move: the status record and the two notify-log lines. They are output bytes parsed by the same `SessionSink` that parses the IO line the case keeps, and nothing in the notify or status handling looks at the host (src/workspace.rs, src/notify/, src/terminal/mod.rs have no `Host` branch for them); a terminal fed the exercise's bytes in a Workspace fails for the same parse or routing regressions.
- Lower tier: the status and notification share: view integration in `src/workspace.rs`, feeding the exercise's bytes into a tab's `Terminal` and checking the status record and the notify log lines.
- Harness: terminal-feed, workspace-terminal
- Join held by: n/a
- Confidence: medium
- Hash: 6775f4583e0a

### remote-ssh-container
- Asserts: an SSH endpoint without a cached helper gets it uploaded through the generated key; the remote shell's output (with the profile's env) shows; the helper is cached under `/root/.cache/brindle`.
- Verdict: KEEP
- Why: SSH and Docker: the upload over a real `ssh`, and the cached helper in the container, are what the assertions check.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 020d716443d5

### remote-agent-ssh
- Asserts: an agent profile over SSH runs the fake agent in root's server in the container; `-p hi` is answered; after the agent exits, `agent_continue` restarts the profile's command in the container on the same session with `session/resume` of s1 (no `session/new`); one prompt per agent; after the quit root's server lists one detached session.
- Verdict: KEEP
- Why: SSH and Docker: the agent runs in the container's server through the relay over real `ssh`, the restart runs the command again in the container, and the checks read files the agents wrote there and the container's own `brindle-remote list`.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 2d6035235791

### remote-agent-login-terminal
- Asserts: an SSH agent profile needing a terminal login opens the login zone in the container with the method's `LOGIN_MODE` and not its `PATH`; the agent restarts after the login and answers the held `-p` prompt once with a new conversation; the restarted agent, the first agent and the login program all get the login shell's environment (`HOME`, `~/.profile` and `~/.bashrc` variables, `PATH`); root's server lists one detached session after the quit.
- Verdict: KEEP
- Why: SSH and a real shell's scripts: the environment checks need a real login bash reading root's `~/.profile` and `~/.bashrc` in the container over SSH.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: d9e0d942c92d

### remote-agent-attach
- Asserts: a local terminal's output sent to an SSH agent zone is kept in the container (under `attachments_dir`, else root's cache) and the agent gets that file's URI with the text; a local `notes.png` that is text by its bytes is uploaded as text and not as an image.
- Verdict: KEEP
- Why: SSH and Docker: each assertion reads what was kept in the container or what the remote agent received. The png run is the only place a file of this machine is uploaded to a remote agent; the text-by-bytes decision is unit-tested (`src/agent/model/attach.rs::an_image_is_one_by_its_bytes`), but the upload path it takes over SSH is not.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: d5d49f16343c

### remote-ssh-quit
- Asserts: quitting leaves an SSH tab's program detached in the container's server; the next launch restores the tab attached to the same session (id and pid), titled by the foreground program, with its scrollback replayed.
- Verdict: KEEP
- Why: More than one launch, plus SSH: the restore across launches reattaches a session in the container's server.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 002ac331dc76

### remote-ssh-reattach-size
- Asserts: a restored SSH tab in a launch with a smaller grid resizes the remote PTY to its grid (`stty size` equals the dump's size), not to the size it was detached at.
- Verdict: KEEP
- Why: More than one launch, plus SSH and the real window's grid: the remote PTY's size after a reattach in a second launch.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 1a22af27399a

### remote-ssh-reattach-background
- Asserts: an SSH tab restored in the background, which nothing has laid out, receives a draw at column 90 at the session's own size, so the drawn `MARK` sits at column 89 once the tab is shown.
- Verdict: KEEP
- Why: More than one launch, plus SSH: the restored remote session draws while its tab isn't laid out in the second launch.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: cd0644154bbe

### remote-ssh-split
- Asserts: an SSH tab split twice has one `ssh` process in Brindle and one relay in the container for three sessions; closing the tab ends the three programs, then the unused `ssh` and the relay.
- Verdict: KEEP
- Why: SSH and Docker: the assertions count real `ssh` processes under Brindle and relay processes in the container.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 5ceaa77e9e49

### remote-mixed-tab
- Asserts: a local zone split with the SSH profile lists each zone with its profile and host; after a quit it comes back whole with each zone attached; a launch with another state directory sweeps it into one tab per host; with the container stopped the local zone works and the SSH zone says it can't connect.
- Verdict: KEEP
- Why: More than one launch, SSH and Docker (a stopped container): every run after the first restores or sweeps sessions left by an earlier launch, on the local server and the container's.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 6d464a2f28a6

### remote-ssh-network
- Asserts: with the container cut off its network, Brindle logs the link's end with its cause (ssh exit 255 or nothing read), fails a reconnect while it is down, and once it is back has the same session (id and pid), one relay and one `ssh`; input typed meanwhile runs once.
- Verdict: KEEP
- Why: Docker and SSH: `docker network disconnect` makes a real link go silent, and the checks read real `ssh` and relay processes.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 1d0d028e04da

### remote-ssh-connect-at-launch
- Asserts: a session left unowned on the SSH host by an earlier quit opens, through a profile that connects at launch, as its own tab after the launch's local tab, which stays active.
- Verdict: KEEP
- Why: More than one launch, plus SSH: the second launch's eager connection sweeps a session the first left in the container's server.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: a2b979537c45

### remote-ssh-restored-closed
- Asserts: a restored SSH tab whose host now refuses, closed while connecting, withdraws the launch's wait for the host; the connection ends, no further `ssh` starts and no attempt fails afterwards; "Attach Session…" no longer lists the endpoint.
- Verdict: KEEP
- Why: More than one launch, SSH and Docker: a tab restored from an earlier launch against a stopped container's refusing port, with real `ssh` processes counted.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 98089045851f

### remote-offline
- Asserts: with a stopped container and a refusing SSH port, both connecting at launch, "Attach Session…" shows each endpoint offline with its cause ("is not running", "Connection refused"), then the "No detached sessions" note after both; the container stays stopped.
- Verdict: KEEP
- Why: Docker and SSH: the causes in the rows are the real `docker` and `ssh` errors; the row ordering is unit-tested (`src/picker/sessions.rs::the_note_comes_after_every_endpoint_and_only_once_nothing_is_pending`), but the failure texts and that Brindle doesn't start the container are not.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 05b7f39d93b9

### remote-palette-slow-host
- Asserts: with an eager SSH endpoint gone silent (container paused), Attach Session… opens within the open grace with this machine's detached session and the host's `listing sessions…` row.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. Docker and ssh only make a connected endpoint whose listing never answers; the assertion is the Workspace's open grace (a GPUI timer) and the sessions model with one endpoint pending. The pending row is the model's (src/picker/sessions.rs), and a Workspace test with a remote endpoint whose link never answers its listing, on GPUI's test clock, fails for a palette that waits on every endpoint or drops the pending row. As local-server-env's second process, the paused host is a way to make a state a test can make directly.
- Lower tier: view integration, `src/workspace.rs`: open the sessions palette with this machine listing one session and a remote endpoint whose listing never answers, advance past the grace, check the rows and the highlight.
- Harness: workspace-terminal, other: a scripted relay link for a remote endpoint that never answers its listing
- Join held by: n/a
- Confidence: medium
- Hash: 760508736b97

### multi-process-local
- Asserts: tabs opened, typed into and closed in a second Brindle beside the first leave the first's tabs and screen as they were.
- Verdict: KEEP
- Why: More than one Brindle process: the regression it guards is state shared across processes (the server, the state directory), which only two processes can show.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: fc80ff4be03f

### restore-local-tabs
- Asserts: quitting records two tabs with their directories, manual title, active index and window size; the next plain launch restores them (titles, active tab, `pwd` in the first) and the window size doesn't grow.
- Verdict: KEEP
- Why: More than one launch and the real window: the record written by one launch is restored by the next, and the window's recorded size must stay 1000×660 across the restore.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: c752178e5ad3

### restore-fallbacks
- Asserts: from a written state file, a missing profile and a deleted directory restore as the default profile in `$HOME` with the "profile … is gone from the config; using Shell" line; a corrupt file and an unknown version give one tab and log why; `--no-restore` gives one tab.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. Each run is one launch from a file the case writes. The fallbacks are decided in the Workspace (`session::resolve_tab` is called from src/workspace.rs's restore), tested in `src/session.rs::resolve_fallbacks`; a Workspace restore test from a `WindowState` with a removed profile and a gone directory composes it with the tab's line and spawn directory. main.rs's part is `read_launch` → `recorded_window` → `session::load`, whose errors are logged; restore-local-tabs (KEEP) holds that line into the Workspace, and a unit test of `recorded_window` on a temp directory holding a corrupt and a version-99 file covers the bad files. `--no-restore` is held by local-server-reattach-no-restore.
- Lower tier: view integration in `src/workspace.rs`, restoring a `WindowState` with a removed profile and a gone directory and checking the tab's line and its spawn request's directory; unit in `src/main.rs` for `recorded_window` on bad files.
- Harness: workspace-session, unit
- Join held by: n/a
- Confidence: medium
- Hash: e543239c20b6

### restore-no-state-dir
- Asserts: with no state directory, a plain launch opens one tab, its config line says Brindle can't save its session, and no `session.toml` or `session.lock` is written anywhere under the case directory.
- Verdict: KEEP
- Why: Judges: A KEEP, B MOVE. Wiring only the composed app has: in `main()` (src/main.rs), `launch_state_dir`'s failure becomes the window's notice and also skips the session lock, the instance listener, the restore reads and the recorder's file. A Workspace test without a state file reaches the notice and the recorder, but not the lock and listener branch, which runs nowhere but `main()`; the cli-process harness stops before a window, and this branch goes on to open one. No other case runs Brindle with no state directory. The decision itself is pure and lives in `session::state_dir`.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: 5cccf9050d6c

### restore-merge-windows
- Asserts: a written state file with two windows restores as one window with every tab in order (`one`, `two*`, `three`) and the first window's active tab, and the next record has one window.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. The merge is `src/session.rs::merging_windows_keeps_every_tab_and_the_first_windows_layout`, but its call is `recorded_window` in src/main.rs, which passes `state.windows` to it. A's join holder, tmux-legacy-config, restores a one-window file, the default, so a `recorded_window` that dropped the later windows would pass it, and I settle that case MOVE anyway. A unit test of `recorded_window` on a temp state directory with two windows closes the gap; the Workspace restore of the merged window is restore-local-tabs's line.
- Lower tier: unit in `src/main.rs`: `recorded_window` on a temp state directory holding two windows gives the merged window, tabs in order, the first non-empty window's active index.
- Harness: unit
- Join held by: n/a
- Confidence: medium
- Hash: 6e407759c236

### restore-forget-on-exit
- Asserts: the only tab's shell exiting closes the window and quits, leaving no window recorded; the next launch is normal and logs no complaint about the state.
- Verdict: KEEP
- Why: More than one launch: the state written by a quit that a real shell's `exit` caused is read by the next launch, which must not report it as bad.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: 8668668bccd3

### restore-close-window
- Asserts: close_window on the last window quits and records its tab with its directory; the next launch restores one tab in that directory.
- Verdict: KEEP
- Why: More than one launch: a record made by the quit path of one launch is restored by the next.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: f64cdfd124b2

### restore-second-instance
- Asserts: a second Brindle started while one runs restores nothing, logs that another Brindle owns the session, and records nothing; the first's two tabs are what is recorded.
- Verdict: KEEP
- Why: More than one Brindle process: the session lock taken by one process and refused to the other.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 49f46435c438

### tmux-legacy-config
- Asserts: a config with the removed tmux keys and a state file with a tmux entry between two local tabs load: the local tabs restore in order (`one*`, `two`), the config line names each ignored key, no tmux entry is saved again; the `tmux (classic)` profile opens a shell with no `TMUX`.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. Single launches from written files. The parts are unit-tested: `src/config.rs::the_removed_tmux_keys_still_load` (one finding per key, profile keys named, the profile runs the default shell), `src/session.rs::old_tmux_entries_are_skipped` (local tabs in order, the active index following, no tmux entry saved). What isn't tested below is those findings on a Workspace's config line and the restore of the parsed window, which a Workspace built from the legacy config's `Settings` (made with `Settings::from_platform(config, report)`, as main.rs and `apply_config` make it) checks. The classic tab with no `TMUX` is Brindle passing its own environment, which it lacks here.
- Lower tier: view integration in `src/workspace.rs`: a Workspace from the legacy config's Settings, restoring the parsed two-tab window; assert its config line names each finding and its tabs' order and active tab.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: medium
- Hash: 98f975a59545

### local-server-session
- Asserts: a local tab's shell runs in the terminal server: its parent is a holder, `list` shows one attached session, and the tab's shell pid is the listed one. Linux and Windows.
- Verdict: PARTS
- Why: Judges: A KEEP, B PARTS. The server half is tested on both platforms: `remote-agent/tests/core.rs::sessions_share_one_holder_that_is_neither_the_core_nor_the_client` (programs spawned through a real core are children of one holder, never the client's or the core's) and `remote-agent/tests/manage.rs::list_shows_one_line_per_session` (`list` against a real core with an attached and a detached session). Brindle's half, a local tab being a server session, has no alternative to check: Brindle runs no PTY or pseudoconsole of its own (docs/code-map.md). The join, a Brindle tab spawned in the real server, is run by local-server-reattach-quit (KEEP, both platforms), which fails unless the tab's shell (same pid, with its scrollback) outlives Brindle in the server. Not needed for the composed path, which that case and the other reattach cases hold on both platforms.
- Lower tier: `remote-agent/tests/core.rs::sessions_share_one_holder_that_is_neither_the_core_nor_the_client`, `remote-agent/tests/manage.rs::list_shows_one_line_per_session`
- Harness: n/a
- Join held by: local-server-reattach-quit: a local tab's shell spawned in the real server and kept by its holder across Brindle's quit (Linux and Windows)
- Confidence: medium
- Hash: 1a827c24c962

### local-server-close
- Asserts: closing a tab running `sleep 1000` ends `sleep` and its session; the other tab's session stays attached; Brindle keeps running. Linux and Windows.
- Verdict: PARTS
- Why: Judges: A KEEP, B PARTS. The client sends `CLOSE` for a closed session: `src/server/client/session.rs::a_spawned_session_closes_or_detaches_once_and_not_after_its_exit` (`close()` then a `Close` on the wire, once). The core's `CLOSE` ends the program: `remote-agent/tests/core.rs::input_resize_and_close`, with a Unix and a Windows body, asserts the closed session's program is no longer alive. The join, close_tab reaching `CLOSE` on a real core, is run by local-server-reattach-closed-tab (KEEP, both platforms): it closes a tab and fails if the next restoring launch finds that session still detached and opens it.
- Lower tier: `src/server/client/session.rs::a_spawned_session_closes_or_detaches_once_and_not_after_its_exit`, `remote-agent/tests/core.rs::input_resize_and_close`
- Harness: n/a
- Join held by: local-server-reattach-closed-tab: close_tab on a local tab ending its server session (Linux and Windows)
- Confidence: medium
- Hash: a5d01f1019f9

### local-server-quit
- Asserts: quitting Brindle leaves each tab's program running in a detached session.
- Verdict: PARTS
- Why: The client detaches each profile tab's session on quit, and a detached session outlives its client in a real core, each tested below. The join (Workspace quit → detach → session alive) is run by `local-server-reattach-quit`, which quits and then finds the same shell pid.
- Lower tier: `src/server/client/session.rs::quitting_leaves_each_session_once_and_the_flush_writes_it`, `remote-agent/tests/core.rs::a_detach_session_goes_back_to_its_owners_token`
- Harness: n/a
- Join held by: local-server-reattach-quit: Brindle's quit leaving its local tab's session detached and running (Linux and Windows)
- Confidence: medium
- Hash: 36f1519cb24a

### local-server-crash
- Asserts: Brindle killed (SIGKILL or `taskkill /F`) leaves each tab's program running in a detached session.
- Verdict: PARTS
- Why: A real core keeps a detach-policy session of a killed client, tested on both platforms. `local-server-reattach-crash` kills Brindle with two sessions and asserts both are detached (then reattaches the same pids), the same join with a split instead of two tabs.
- Lower tier: `remote-agent/tests/core.rs::a_sigkilled_clients_kill_session_ends_with_its_children_and_detach_survives`
- Harness: n/a
- Join held by: local-server-reattach-crash: Brindle killed with local sessions that stay detached and running (Linux and Windows)
- Confidence: medium
- Hash: 3d92dac45269

### local-server-close-zone
- Asserts: close_zone ends the zone's program and leaves the tab with the other zone (no zones line, `left-zone` shown); quitting leaves that zone's session detached. Linux and Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. close_zone reaches the session through the zone tree, a different entry from close_tab, and no staying case dispatches it against a server session (zones-close and windows-zones I settle MOVE). The client's `CLOSE` and the core's handling are the parts cited for local-server-close. A's reason is that nothing below composes the Workspace's zone close with a real core: the client-real-core harness.
- Lower tier: view integration in `src/workspace.rs`: split a tab with sessions on a real core, dispatch close_zone, check that session is closed and the other runs on, then quit and check it detached.
- Harness: workspace-session, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 79b144e7d6bf

### local-server-close-window
- Asserts: closing the window from the window manager (`WM_DELETE_WINDOW`, on Windows `WM_CLOSE`) quits without asking and leaves the program running detached.
- Verdict: KEEP
- Why: The real window manager: the close request comes from the WM (`capture::request_close`), and the assertion is what that request does.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: d1fce393ef4a

### local-server-close-command
- Asserts: a `-e` launch's program ends when close_window quits Brindle, and no session is left. Linux and Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. `-e` becoming a command tab is held on Linux by staying cases that launch with a command (shell-script-line-zsh and -fish, KEEP, run `brindle` with `-e`), and the policy is `Closing::new(command_override.is_some())` in `spawn_request` (src/terminal/mod.rs). The client closes rather than detaches such a session on quit: `src/server/client/session.rs::quitting_leaves_each_session_once_and_the_flush_writes_it`. No staying case quits with a command tab, so the join (Workspace::quit with a command tab on a real core) needs a test, which a Workspace with a real core can run.
- Lower tier: view integration in `src/workspace.rs`: open a command `LaunchRequest` on a real core, run `Workspace::quit`, check the session is gone and its program ended.
- Harness: workspace-session, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: dbd30d7f96fd

### local-server-reattach-quit
- Asserts: after a quit, a plain launch restores the tab with the same shell (pid), its scrollback back to `scroll-1`, and no bell or notification from the replay.
- Verdict: KEEP
- Why: More than one launch: the session a quit left detached is reattached by the next launch, which must replay without notifying.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: e8747f5ebe2a

### local-server-633-attach
- Asserts: a command line reported with OSC 633 `E` survives a quit; after the plain launch reattaches, Copy Last Command Line copies `make test`.
- Verdict: KEEP
- Why: More than one launch and the X clipboard: the command line kept by the server across launches is copied through the real clipboard and pasted back.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 81b754354020

### local-server-progress-attach
- Asserts: a detached session's OSC 9;4 progress (60%) is shown on its tab again after a quit and a reattaching launch.
- Verdict: KEEP
- Why: More than one launch. The core's replay of progress is tested (`remote-agent/tests/core.rs::attaching_replays_progress_and_so_does_a_restarted_core`), but no lower test feeds a replay into a `Terminal` and reads its progress, so the chain has a link tested only here.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: 7078cd27945b

### local-server-context-attach
- Asserts: a detached session's OSC 3008 context shows its badge after a reattach; ended while no client is attached, the next attach shows no badge and no context.
- Verdict: KEEP
- Why: More than one launch (three). The core test (`remote-agent/tests/core.rs::attaching_replays_contexts_until_the_program_exits`) covers contexts ending with the program, not an `end=` while detached, and nothing below feeds the replay into a `Terminal`'s badge.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: b79ee4036c3b

### local-server-reattach-crash
- Asserts: Brindle killed with a split tab: the next plain launch brings back both zones' sessions (same pids), two zones, and the left one's output.
- Verdict: KEEP
- Why: More than one launch: sessions left by a killed process are reattached by the next launch from its state file.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 3c8e144b7706

### local-server-reattach-killed
- Asserts: a recorded session killed while Brindle was gone isn't restored: in a split the other zone takes the tab; with every session gone the launch opens one fresh tab without the old screen.
- Verdict: KEEP
- Why: More than one launch (three), with sessions killed between them.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 973bacb32eec

### local-server-reattach-inactive
- Asserts: a restored tab that isn't active when its replay arrives shows its prompt right after its output.
- Verdict: KEEP
- Why: More than one launch, on both platforms. The sink's sizing is unit-tested (`src/terminal/server.rs::a_replay_into_a_terminal_nothing_laid_out_keeps_the_sessions_size`), but the inactive restored tab is the non-default branch, and the only other case that runs it is `remote-ssh-reattach-background`, which is Linux and SSH only.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: a4f1abb55cde

### local-server-reattach-closed-tab
- Asserts: a tab closed before quitting doesn't come back on the next launch; the other does.
- Verdict: KEEP
- Why: More than one launch: what the next launch restores and sweeps after the first closed one tab and quit.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 53e0384c198f

### local-server-reattach-no-restore
- Asserts: `--no-restore` leaves the detached sessions alone and records only its own tab; the next restoring launch opens the recorded tab and then the unrecorded detached session.
- Verdict: KEEP
- Why: More than one launch (three).
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: dd1251adcf29

### local-server-reattach-slow-listing
- Asserts: a restoring launch whose listing takes 3 s opens the same tabs as one answered at once: the recorded tab active, then the session a `--no-restore` launch left.
- Verdict: KEEP
- Why: More than one launch (three); the slow listing changes the startup order in the composed app, which `src/main.rs::the_launch_listing_switch_reads_fail_and_a_delay` only parses.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: aeb9633a82b1

### local-server-reattach-failed-listing
- Asserts: a restoring launch whose listing fails restores the recorded tab with a new shell in `/tmp` and leaves the recorded session detached; the next launch opens that session after the restored tab; `--attach 1` with a failed listing says the server couldn't be listed.
- Verdict: SPLIT
- Why: Judges: A KEEP, B SPLIT. Runs one to three stay: more than one launch, each reading what the previous left in the real server and state file. The fourth (`attach`) run is a single launch: `startup_launch` turning a failed listing into `Opens::Attach(id, Err(…))` is `src/main.rs::attach_without_a_listing_says_why`, the text `src/reattach.rs::a_failed_listing_names_its_cause_for_attach`. The fault switch reaching `read_launch` is run by this case's second run, which stays. The rest of its line, an `Opens::Attach` with an `Err` becoming the tab's message, is run by local-server-attach-flag's `missing` run (KEEP) with another failure's text: the same event kind, differing only in content.
- Lower tier: the `attach` run is PARTS: `src/main.rs::attach_without_a_listing_says_why`, `src/reattach.rs::a_failed_listing_names_its_cause_for_attach`
- Harness: n/a
- Join held by: local-server-attach-flag: its `missing` run's `--attach` failure (`Opens::Attach` with an error) shown as the tab's message
- Confidence: medium
- Hash: 3a5704867382

### local-server-reattach-second
- Asserts: a debug Brindle started beside a running one attaches none of the detached sessions.
- Verdict: KEEP
- Why: More than one Brindle process running at once.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: eded97add810

### local-server-layout
- Asserts: a split's sessions are detached with one layout naming the split; after a `--no-restore` run replaced the state file, the next launch sweeps them into one split tab with its active zone focused.
- Verdict: KEEP
- Why: More than one launch (three): the layout stored in the server by one launch rebuilds the tab in a later one.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 74cc316c7e4c

### local-server-layout-live
- Asserts: with Brindle killed (no DETACH), both of a split's sessions are listed with one layout naming both keys, sent live by SET_LAYOUT. Linux and Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The kill only makes sure no DETACH carries the layout, which a test can do by dropping the connection. The client's sending is `src/server/client/session.rs::layouts_are_sent_once_per_change_and_only_on_protocol_3`, the core's keeping `remote-agent/tests/core.rs::the_latest_set_layout_outlives_its_client_and_the_core`. The join, the Workspace's once-a-second recorder calling `send_layouts` on a real core, is run by no staying case; a Workspace test with real sessions runs one tick of it.
- Lower tier: view integration in `src/workspace.rs`: a split tab with sessions on a real core, one recorder tick, drop the connection without detaching, then the core's listing carries the layout on both sessions.
- Harness: workspace-session, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 7e9b1e3a39be

### local-server-palette
- Asserts: in a second launch, the sessions palette lists the first launch's detached sessions; ctrl-shift-delete kills the highlighted (newest), enter attaches the next (its output shows), and an empty palette has no rows.
- Verdict: KEEP
- Why: More than one launch: the palette reattaches a session another launch left detached, showing its replayed output; the kill and the empty list ride on the same run.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: bad91dc4cdd7

### local-server-palette-highlight
- Asserts: the sessions palette keeps its highlight by identity: down and kill removes `mk3` and leaves the highlight on the row that was third; in a later run, down, kill and enter attach `mk2` only. Linux and Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The model is unit-tested (`src/picker/sessions.rs::a_killed_row_passes_its_highlight_to_the_next_row_else_the_last`). The moved highlight's way through the view's keys to `palette_kill` and the attach is run by no staying case (local-server-palette acts only at the default row, as the earlier adjudication found). The earlier launches only leave detached sessions, which a test makes on a real core directly; A's KEEP rests on the composed path not existing below, the client-real-core harness.
- Lower tier: view integration in `src/workspace.rs`: open the sessions palette over four detached sessions on a real core, dispatch down, the kill and confirm; check which session was killed, the highlighted row, and which one was attached.
- Harness: workspace-session, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: c68be732f8ba

### local-server-palette-unlisted
- Asserts: with `BRINDLE_SERVER_HELPER` naming a missing file, the sessions palette's "this machine" row says it could not list sessions and why, and no row says nothing is detached. Linux and Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. A single launch. `src/workspace.rs::this_machines_failure_is_unlisted` turns a local listing error into `Listing::Unlisted`; the rows are the sessions model's; the helper's message is `src/server/mod.rs::the_helper_is_the_variable_or_beside_brindle`'s lookup. The failed listing reaching the palette is run by no staying case (remote-offline is the remote branch). A Workspace test whose local connection fails to start, with the helper path passed in, checks the row.
- Lower tier: view integration in `src/workspace.rs`: open the sessions palette with this machine's connection failing on a missing helper path; check the row and the absent note.
- Harness: workspace-terminal, other: the helper path passed in rather than read from `BRINDLE_SERVER_HELPER`
- Join held by: n/a
- Confidence: medium
- Hash: 90d9e326256f

### local-server-attach-flag
- Asserts: `brindle --attach ID` opens a session an earlier launch left detached, showing its output; `--attach 999` gives a tab saying it could not attach session 999 because there is no session 999.
- Verdict: KEEP
- Why: More than one launch: main's `--attach` reattaches another launch's session and shows its replay; the decision is unit-tested (`src/main.rs::attach_opens_after_the_restored_tabs_and_is_not_swept`), but not main's arguments reaching the window and the attach.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: 0462d5595bf9

### instance-second-launch
- Asserts: a plain launch beside the running Brindle exits and opens nothing; a `brindle terminal -e` launch from another directory exits, and its command runs there in a new active tab of the running Brindle.
- Verdict: KEEP
- Why: A second instance handing off to the first over the instance socket, with the running app opening the forwarded tab.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 527023cf006e

### instance-attach
- Asserts: `brindle --attach ID` beside the running Brindle opens that detached session there as the active tab, showing its output.
- Verdict: KEEP
- Why: A handoff to a running instance, attaching a session a previous launch left detached.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 8ed2094c4748

### instance-terminal-tab
- Asserts: a forwarded bare `brindle` adds no tab; a forwarded `brindle terminal` adds an active default-profile tab.
- Verdict: PARTS
- Why: Each link is tested: the launch's request (`{}` and `{"kind":"terminal"}`), its delivery over the socket, and the running instance's decision ("a plain launch only raises", "brindle terminal alone opens a default-profile tab"). `instance-second-launch` runs the same join (a bare forward and a terminal forward opening a new active tab), differing only in the request's content.
- Lower tier: `src/main.rs::a_launch_becomes_a_request_for_the_instance`, `src/instance.rs::a_forwarded_request_reaches_the_handler`, `src/main.rs::forwarded_requests_open_tabs`
- Harness: n/a
- Join held by: instance-second-launch: a forwarded launch accepted by the running Brindle and opened as its new active tab
- Confidence: medium
- Hash: 1f67c7b59565

### instance-removed-option
- Asserts: a launch with the removed `-d /tmp` beside a running Brindle exits 2, its first stderr line pointing at `brindle terminal -d /tmp`, and the running window gains no tab.
- Verdict: MOVE
- Why: Judges: A PARTS, B DUPLICATE. `parse_args` (src/main.rs) is the first thing `main` does, and its `Err` goes to `usage_error`, which prints `brindle: …` and exits 2, so the running Brindle is never reached. `src/main.rs::the_flat_launch_options_say_what_to_type_instead` asserts the exact text for `-d /srv` through `parse_args_from`, but not the exit status or that the error reaches stderr, so it isn't a DUPLICATE. A's join holder, cli-usage-errors, is neither in the agreed table nor in my list, so it can't hold the join here; no case I can rely on runs `parse_args`'s error branch to exit 2 (instance-unknown-profile's exit 2 is the running Brindle's refusal). The missing check is the binary's exit and stderr before any window: the cli-process harness. If cli-usage-errors is kept, this becomes PARTS with it as the holder.
- Lower tier: cli-process, a `cargo test` integration test running the built `brindle -d /tmp` with no display: exit 2, first stderr line holds `brindle terminal -d /tmp`.
- Harness: cli-process
- Join held by: n/a
- Confidence: medium
- Hash: 0cc7457785d4

### instance-unknown-profile
- Asserts: a forwarded `brindle terminal wrk` is refused by the running Brindle listing its profiles, exiting 2; once the running Brindle has reloaded a config adding `Logs`, a forwarded `brindle terminal Logs` opens that profile's tab.
- Verdict: KEEP
- Why: A handoff to a running instance whose reloaded config decides the answer. The refusal text is unit-tested (`src/main.rs::a_forwarded_unknown_profile_or_kind_is_refused`), but the reload feeding the forwarded launch, and the launcher's exit 2 on a usage answer, run only here.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: 6a1e3d2dd3b3

### local-server-env
- Asserts: a second Brindle started with `FOO=2` gives its tabs `FOO=2`, though the first (`FOO=1`) started the server. Linux and Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The core uses exactly the request's environment, not its own: `remote-agent/tests/core.rs::a_session_gets_exactly_the_requests_environment` starts the core with `FOO=1` and spawns with `FOO=2`, on Linux and (its Windows body) on Windows. Brindle puts its own environment in the request in `spawn_request` (`server_env(std::env::vars_os(), profile)`), tested only on Unix (`src/terminal/mod.rs::server_sessions_get_brindles_environment_with_the_profiles_over_it`). The second process only makes a server started with another environment, which a test does directly, so the multi-process chain falls under the brief's exception once the Brindle link is tested on both platforms.
- Lower tier: unit, `src/terminal/mod.rs`: a Windows twin of the `server_env` test, and a `spawn_request` test that its env holds this process's own variables (read, never set). Client-real-core in `src/server/client`: a core started with `FOO=1`, a spawn through Brindle's client with a request holding `FOO=2`, the program sees `FOO=2`.
- Harness: unit, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 6ed80e68077c

### local-server-core-restart
- Asserts: with the core killed while a tab runs a full-screen program (`less`; on Windows a pwsh script), the tab gets its screen back, the program keeps its pid and answers a key, on the alternate screen. Linux and Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The core's side is tested for real on both platforms in remote-agent/tests/core.rs (a full-screen session rebuilt after a core restart, a client back after a restart getting its replay then live output, each with a Linux and a Windows body). Brindle's client reconnecting to a real restarted core and feeding the replay into its terminal is run by no staying case and is the client-real-core harness, with the replay fed into a `Terminal`. A's reason is that composition, not an inherent e2e need.
- Lower tier: client-real-core in `src/server/client`: attach a full-screen session, kill the core, check the reconnect's replay, fed into a `Terminal`, shows the alternate screen and later input reaches the program.
- Harness: client-real-core, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 9e324838578c

### local-server-replay-quiet
- Asserts: a bell, an OSC 9 and an OSC 7501 `blocked` status notify once live and not again when the core restarts and the tab gets its replay; the status record is back. Linux and Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The terminal's quieting is `src/terminal/mod.rs::a_replay_raises_no_attention_but_keeps_its_state` (no bell or notice from a replay, the status kept). The earlier adjudication kept it because no test checks that a restarted core rebuilds status records; that is a real-process test not written yet, and the client's reconnect after a restart is client-real-core, which local-server-core-restart (also MOVE) doesn't hold for it in e2e. A missing test is a MOVE.
- Lower tier: client-real-core with terminal-feed: a session printing a bell, OSC 9 and OSC 7501, the core killed, the reconnect's replay fed into a `Terminal` raising no notification and keeping the status; real-process in remote-agent/tests/core.rs: a restarted core's replay carries the status record.
- Harness: client-real-core, terminal-feed, real-process
- Join held by: n/a
- Confidence: medium
- Hash: d2ced6675cae

### local-server-holder-lost
- Asserts: with the session's holder killed, the tab stays with its screen and a "Session lost:" line. Linux and Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The sink's line is `src/terminal/server.rs::a_lost_session_says_why_on_screen`. A real core reporting a holder's loss to Brindle's client, which calls the sink's `lost`, is run by no staying case; a client-real-core test kills the holder and checks the sink is told. A's reason is that composition.
- Lower tier: client-real-core: kill a session's holder and check the session's sink is told it was lost, its text in a `Terminal`.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 1c7e1b88393d

### local-server-reused-id
- Asserts: after the holder then the core are killed, the next core gives a new tab's session the lost one's id; input to and closing of the lost tab reach nothing, and the new tab's program runs on, attached. Linux and Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The client's guarantee is `src/server/client/connection.rs::a_lost_session_handle_never_reaches_the_session_that_reused_its_id`, against a fake link. A real core reusing the id and the Workspace's actions on the lost tab are run by no staying case; a Workspace test over a real core makes them.
- Lower tier: view integration in `src/workspace.rs` over a real core: lose a tab's session, restart the core so a new tab gets the same id, type into and close the lost tab, check the new session is untouched and attached.
- Harness: workspace-session, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: f2ebdaa0473b

### local-server-sink-panic
- Asserts: Brindle's emulator panicking on one zone's output leaves that zone open saying it can't show the session and that it can be attached again, the session listed detached with its shell running; the other zone on the same connection keeps working; after the quit the let-go session still runs. Linux and Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The client's handling is `src/server/client/connection.rs::a_sink_that_panics_is_told_broken_and_its_session_detached` (against a fake link: the broken session detached, the other still fed). A real core's view of the detach and the sibling on one connection need a client-real-core test with a sink that panics; the fault switch is Brindle's own test wiring, which such a test replaces with a panicking sink.
- Lower tier: client-real-core: two sessions on one connection, one sink panicking; check the core lists it detached and running, the other keeps its input and output, and the broken line in a `Terminal`.
- Harness: client-real-core, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 183a137291d2

### local-server-session-error
- Asserts: a holder failing on one input shows a notice line in the tab, once, and the session keeps taking input. Linux only.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The holder reports the fault and keeps running: `remote-agent/tests/holder.rs::a_holder_fault_on_input_reports_an_error_and_both_sessions_keep_running` (with the same fault switch). The client notices a session error once in its tab: `src/server/client/connection.rs::a_session_error_is_noticed_once_in_its_tab`, against a fake link. The real core carrying the holder's error to Brindle's client is client-real-core.
- Lower tier: client-real-core with the holder fault switch: the error reaches the session's sink once, and later input still runs.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 39ad84712676

### local-server-no-core-back
- Asserts: with the core and holder killed while the server directory can't be read, the tab's lost line says no server came back within 15 s and names `Permission denied`. Linux only.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The wording is `src/server/client/connection.rs::the_last_error_is_named`. A's "the OS's own error from a real directory" is a `chmod 000` a Linux test can make as well; the 15 s limit is the client's reconnect clock. A client-real-core test with the directory made unreadable and a clock passed in makes the same assertion.
- Lower tier: client-real-core: a server directory made unreadable, the core and holder killed, the lost reason checked after the reconnect limit on an injected clock.
- Harness: client-real-core, clock
- Join held by: n/a
- Confidence: medium
- Hash: 2dd61e4f03f0

### local-server-no-helper
- Asserts: Brindle with no helper beside it shows the missing-helper error naming `BRINDLE_SERVER_HELPER`; a tab opened once the helper is installed beside it (on Windows, at the variable's path) runs in the server under a holder. Linux and Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The lookup and its message are `src/server/mod.rs::the_helper_is_the_variable_or_beside_brindle` (variable, then beside the executables, with the files given). What only this case runs is the lookup not being cached, so a tab after the install finds it; that is a Workspace test starting sessions with the executable's directory passed in where the lookup reads `current_exe`, then putting the helper there. A's "the binary's real location" is that one read.
- Lower tier: view integration in `src/workspace.rs`: a session start with no helper in the given directory shows the error; after the helper is put there, a new tab runs on a real core.
- Harness: workspace-session, client-real-core, other: the executable's directory passed in where the helper lookup reads `current_exe`
- Join held by: n/a
- Confidence: medium
- Hash: 0f9ea30ff003

### local-server-upgrade
- Asserts: a second Brindle with a newer helper upgrades the core: the first Brindle's tab keeps its program (same pid) and answers; `status` shows the new core with the old holder draining.
- Verdict: KEEP
- Why: An upgrade across two Brindle processes with different helper builds.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: b714ec44b9ba

### local-server-manage
- Asserts: `brindle-remote list` run in a tab lists that tab's own session, attached, with the shell's pid. Linux and Windows.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. `remote-agent/tests/manage.rs::list_shows_one_line_per_session` tests `list` against a real core on both platforms. A's join holder, local-server-session, I settle PARTS, so it is leaving and can't hold a join. What this case adds is the helper run inside a session finding that session's server through the environment the session got, which a real-process test makes by spawning a shell session that runs `list`, plus Brindle's environment reaching the request (the `spawn_request` unit tests named under local-server-env).
- Lower tier: real-process in `remote-agent/tests/manage.rs`: spawn a shell session that runs the helper's `list` and check it lists itself attached with its pid; unit as for local-server-env.
- Harness: real-process, unit
- Join held by: n/a
- Confidence: medium
- Hash: e73bf0b647e4

### local-server-message-box
- Asserts: a message box a program in a tab opens, owned by its console window, is owned through that window by Brindle's window, and after a quit and a reattaching relaunch, by the new Brindle's window.
- Verdict: KEEP
- Why: The real window and more than one launch: Win32 window ownership chains to Brindle's window across a reattach.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 81e21b0bd46e

### local-server-inbox-host
- Asserts: a profile with `BRINDLE_CONPTY=inbox` in its environment runs its session on the inbox conhost beside a packaged OpenConsole session in one holder; both answer; the holder's log has the packaged line and one inbox line. Windows.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The host choice is the holder's, per session, from the Spawn environment (`remote-agent/src/server/platform/windows/pty.rs::the_sessions_environment_picks_the_host` in-process; `remote-agent/src/conpty/api.rs::api` logs the inbox line once). A real-process test spawning two sessions in one holder, one asking for inbox, lists the holder's children and reads its log as the case does. A profile's `env` reaching the request is `server_env`'s merge (`src/session_env/mod.rs::windows_sessions_get_one_value_per_name_whatever_its_case` for the Windows merge), unit-testable on Windows. A's "the OS" is a real holder's children, which real-process tests list.
- Lower tier: real-process in `remote-agent/tests/core.rs` (Windows): two sessions in one holder, one with `BRINDLE_CONPTY=inbox`; check one OpenConsole.exe and one conhost.exe under it, both answering, and the log lines. Unit (Windows): a profile's `env` reaches the spawn request.
- Harness: real-process, unit
- Join held by: n/a
- Confidence: medium
- Hash: a05664f0e3a1

### local-server-elevated
- Asserts: an elevated and an unelevated Brindle, with no `BRINDLE_SERVER_DIR`, run separate servers (`run-elevated` and `run`), each listing only its own session.
- Verdict: KEEP
- Why: More than one Brindle process and the OS: one runs with an elevated token and one unelevated, started through the desktop shell.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 8e89d106cf35


## Batch: terminal

### cli-usage-errors
- Asserts: eleven bad command lines (removed `-p`/`-e`, `agent` with no agent profile, a bare word, `--attach` with a subcommand, an unknown profile, a bad `--right-click`, a misspelled `--action`, `--dump-screen-after soon`, `--dump-when` alone and with `--latency-bench`) each exit 2 with no display and print a `brindle: ` line naming the fault.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. Every run goes through `usage_refusal` (read in `tests/e2e/cases/cli.rs`), which spawns the binary with `DISPLAY` and `WAYLAND_DISPLAY` removed and reads its exit and stderr: no window, pixels or other program. A keeps one parse run for `main`'s `parse_args` -> `usage_error` wiring, which a plain integration test spawning `CARGO_BIN_EXE_brindle` makes just as well; that harness is `cli-process`. It also covers the full `--right-click` wording the adjudication found the unit test lacks, and the profile runs' config load.
- Lower tier: new `tests/cli.rs`, a plain `cargo test` target spawning the built binary with `isolate`'s variables and no display, asserting exit 2 and the `brindle: ` line for each argument list.
- Harness: cli-process
- Join held by: n/a
- Confidence: medium
- Hash: 0f2a08464fbb

### cli-list-fault-switches
- Asserts: `brindle --list-fault-switches` and `brindle-remote --list-fault-switches`, with no display, exit 0 and print only `BRINDLE_TEST_` lines.
- Verdict: SPLIT
- Why: the helper half is already made at the process level by a real-process test that runs the helper binary and checks exit status and that every line starts with `BRINDLE_TEST_` (it isn't platform-gated, so it runs on Windows too). The brindle half has a unit test of the list (`fault_switches`) but none of the binary: parse to `Info::FaultSwitches`, `print_info`, exit 0 with no display. That needs no window, so a headless process test would do.
- Lower tier: helper half DUPLICATE of `remote-agent/tests/manage.rs::the_helper_lists_its_fault_switches`; brindle half MOVE to the same new `tests/cli.rs` as `cli-usage-errors`, running `CARGO_BIN_EXE_brindle --list-fault-switches` headless on both platforms (the list itself is `src/main.rs::fault_switches_are_listed_only_in_debug_builds`).
- Harness: other: cli-process (a plain integration test spawning the brindle binary headless, no e2e runner)
- Join held by: n/a
- Confidence: medium
- Hash: 38f05753cc4d

### launch-unknown-profile
- Asserts: `brindle terminal wrk` with a one-profile config exits 2 with `no profile is named "wrk" (the profiles are: Shell)`; with a config that doesn't parse, `brindle terminal Work` exits 2 saying the config has an error and listing the default config's `Shell`.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. Read `tests/e2e/cases/launch.rs::unknown_profile`: both runs are `usage_refusal`, a headless process run checking exit and stderr. `main`'s `Config::load_or_default` -> `launch_profile` -> `usage_error` is exactly what a `cli-process` test runs, with a good and a broken config file; nothing needs a window.
- Lower tier: new `tests/cli.rs` (as for `cli-usage-errors`): run the binary with each config and no display, assert exit 2 and the `brindle: ` line.
- Harness: cli-process
- Join held by: n/a
- Confidence: medium
- Hash: a51b48a3493d

### profile-shortcut-missing
- Asserts: ctrl-alt-5 with a one-profile config opens a second tab, a message tab whose screen says `There is no profile 5: the config has 1 profile.`
- Verdict: MOVE
- Why: the text is `no_such_profile_text`, unit-tested (`src/workspace.rs::a_missing_index_and_a_missing_restored_profile_are_worded`); the binding `ctrl-alt-{n}` → `NewTabWithProfile(n-1)` is in `default_bindings`. What joins them is `Workspace::launch` opening a message tab when the index is past the last profile. That is all inside one `Workspace`, and message tabs are the message terminals the existing test window already uses, so a `TestAppContext` test can bind the default keys, simulate ctrl-alt-5 and read the new tab's terminal text. No pixel or process is involved.
- Lower tier: `src/workspace.rs` tests: a window built as in `notify_outcomes_activate_matching_tabs_and_route_reports` with a one-profile config, simulate `ctrl-alt-5`, assert two tabs and the message terminal's text.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: high
- Hash: 1b4858dae90c

### commands-rename-tab
- Asserts: Rename Tab with `  server  ` sets the tab title `server`, which a later OSC 2 title doesn't override; renaming to whitespace clears it so the OSC 2 title `auto-title` shows again.
- Verdict: MOVE
- Why: the trimming and the manual-over-automatic rule are pure and unit-tested in `src/workspace.rs::title_refresh_automatic_manual_and_clear`. The rest is in-process wiring: the `rename_tab` action opening the prompt, `picker_confirm` calling the submit closure, `set_manual_title`, and an OSC 2 title reaching the zone's automatic title. A `Workspace` test window can dispatch `RenameTab`, type into the prompt and confirm; the OSC 2 title needs output fed into the tab's `Terminal`, which no test harness does yet.
- Lower tier: `src/workspace.rs` tests: dispatch `RenameTab`, type `  server  `, dispatch `PickerConfirm`, feed `ESC ] 2 ; osc-title BEL` into the terminal, assert the tab title; then rename to whitespace and assert the OSC title.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: fcf598d632e6

### dump-grid-geometry
- Asserts: a red-background cell printed at column 5, row 2 is red in the capture inside the rectangle the dump's grid line gives for that cell, and its four neighbours have no red.
- Verdict: KEEP
- Why: pixels and the debug hook's own output: the assertion is that the dumped grid geometry matches where the GPU drew the cell, which only a capture of the real window can check.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: eb2ab79a2b93

### dump-wait-for-timeout
- Asserts: at a 0.1 s step interval, a `--wait-for NEVER` gives up and the dump has `--- wait-for timeout "NEVER"` and no pending line.
- Verdict: PARTS
- Why: Judges: A PARTS, B KEEP. The debug hooks are inherent, but this hook's path is run by a staying case. Read `main.rs::wait_for_text`: `--wait-for` and `--wait-for-dump` are the same function, the target changing only the `shown` check, and the deadline branch (`WaitState::TimedOut`) is shared; the deadline dump prints `waits.describe()`. Agreed `KEEP` `dump-wait-for-dump`'s `never` run takes that branch at the same 0.1 s interval and checks its timeout line. The limit and each target's words are unit-tested.
- Lower tier: `src/main.rs::the_wait_limit_is_thirty_step_intervals`, `src/main.rs::the_wait_log_describes_pending_and_timed_out_waits`, `src/main.rs::a_dump_wait_has_lines_of_its_own`
- Harness: n/a
- Join held by: dump-wait-for-dump (`run_debug_steps` -> `wait_for_text` timing out at a 0.1 s interval -> `WaitLog` -> the deadline dump's wait line)
- Confidence: medium
- Hash: 955d7c74bc29

### dump-wait-for-pending
- Asserts: a `--wait-for` still waiting when a fixed dump is taken shows `--- wait-for pending "NEVER"` and no timeout line.
- Verdict: PARTS
- Why: Judges: A PARTS, B KEEP. Read `main.rs` (around line 2228): the deadline dump is one task for a fixed `dump_at` and for `--dump-when`, printing `screen`, `waits.describe()` and the dump-when lines (none for a fixed dump). Agreed `KEEP` `dump-when-timeout`'s `pending` run is that deadline dump taken while a `--wait-for NEVER` is still pending, and checks the pending line. The line's text is unit-tested.
- Lower tier: `src/main.rs::the_wait_log_describes_pending_and_timed_out_waits`, `src/main.rs::a_ready_dump_has_no_steps_left_but_a_deadline_dump_may`
- Harness: n/a
- Join held by: dump-when-timeout (its `pending` run: the deadline dump printed while a `--wait-for` is pending, its pending line checked)
- Confidence: medium
- Hash: 94e356445b7b

### dump-wait-for-clean
- Asserts: a `--wait-for` that finds its text leaves no wait line, and a run with no wait step has no `--- wait-for` line.
- Verdict: PARTS
- Why: Judges: A PARTS, B KEEP. Both outcomes are `WaitLog::describe` returning nothing, unit-tested. The found branch (`waits.clear`) followed by a dump with no wait lines is checked by agreed `KEEP` `shell-script-line-bash` (its `Clip::expect`, read in `tests/e2e/cases/shell.rs`, fails on any timed-out or pending wait after its found `--wait-for` steps) and by `dump-when-stale`; a fixed deadline dump's print is `dump-when-timeout`'s.
- Lower tier: `src/main.rs::the_wait_log_describes_pending_and_timed_out_waits`, `src/main.rs::the_wait_log_counts_the_steps_not_started`
- Harness: n/a
- Join held by: shell-script-line-bash (`--wait-for` steps found by `wait_for_text`, then a dump checked to hold no wait lines)
- Confidence: medium
- Hash: c1ee6f1a2813

### dump-when-early
- Asserts: `--dump-when ready-2` dumps once the text shows, well before the 20 s deadline, with no `--- dump-when` line; with two texts it waits for both.
- Verdict: KEEP
- Why: the debug hooks themselves: the ready-paced dump trigger in the running app (the pure pieces, `missing_texts` and `dump_when_lines`, are unit-tested, the trigger loop isn't and can't be without the app).
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: 38a2e5003423

### dump-when-after-steps
- Asserts: with `--action open_command_palette`, `--key escape` and `--dump-when "--- focus terminal"`, the dump comes after escape (palette closed, focus terminal) and the log has the `--dump-when: dumped … matched` note.
- Verdict: KEEP
- Why: the debug hooks themselves: that the condition is checked only after the last step ran is the step runner's ordering in the app; `dump_when_note` formatting alone is unit-tested.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: 3621dc4d42de

### dump-when-timeout
- Asserts: a never-shown `--dump-when` text dumps at the deadline with `--- dump-when timeout "NEVER"` as the last line after a screen, and the run fails naming it; with a pending wait too, the wait line comes just before the dump-when line.
- Verdict: KEEP
- Why: the debug hooks themselves: the deadline dump's assembly order (wait lines then dump-when lines) and the failure in the running app; only the separate line formats are unit-tested.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: fdf67aed7acc

### dump-when-pacing
- Asserts: under `--dump-when`, the step after a wait runs at once despite a 10 s interval, while two plain sends keep the interval (the second hasn't run at the deadline, and the log notes `: deadline`).
- Verdict: KEEP
- Why: the debug hooks themselves: `Pacing::Ready` versus fixed pacing as the step runner applies it in the app.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: 3653f4f82d8e

### dump-when-stale
- Asserts: a `--wait-for` and a `--dump-when` whose text already showed before their step are each logged once as `already showed`; the first, fresh wait isn't.
- Verdict: KEEP
- Why: the debug hooks themselves: `expected_after`, `stale_texts` and `stale_warning` are unit-tested, but the step runner reading the screen and dump just before each step and logging once per stale text is the hook's behaviour in the app.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: b3b1f14b73b2

### dump-wait-for-dump
- Asserts: `--wait-for-dump "--- focus palette"` holds the next `--send` until the palette has focus, so `split` lands in the palette input and not the terminal; a never-shown dump line gets `--- wait-for-dump timeout` and no `--wait-for` line.
- Verdict: KEEP
- Why: the debug hooks themselves: a wait on the dump text gating a later step, and its timeout line, in the running app.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: 37b0cd9e5801

### colors-local
- Asserts: a script in a local tab sends OSC 11 and OSC 10 queries and reads back the `e2e` theme's background and foreground.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The reply is `Terminal::handle_event`'s `ColorRequest` arm calling `self.write(format(…default_color…))`. Read `Terminal::write` and `send_to_active`: `--send` reaches the PTY through `Terminal::input` -> the same `write` -> `session.input`, so the reply's way to the program is the input path every terminal case runs, and what is specific to a colour query ends at `write`, which a message terminal records (`Backend::Remote` appends to `written` under `cfg(test)`). A test feeding the queries into a message terminal and reading `written()` fails for the same regressions.
- Lower tier: `src/terminal/mod.rs` tests (GPUI): a message `Terminal` with the `e2e`-like theme fed `ESC]11;?BEL ESC]10;?BEL`, run until parked, assert `written()` holds the two replies.
- Harness: terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 5e6fe7d9c832

### colors-split-zone
- Asserts: after `split_zone_right` the split is active (`count=2 active=2`) and a query script run there gets the theme's background and foreground.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. A's join holder `colors-local` settles as `MOVE`, so the reply path has no staying holder; the split's terminal is built by `Terminal::spawn` with the profile's theme, which a split test feeding the query into the new zone's terminal checks.
- Lower tier: a `Workspace` (or zone-tree) test: split the active zone, assert two zones with the new one active, feed the OSC 10/11 queries into its `Terminal` and assert `written()`.
- Harness: workspace-session, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 7b9ded75e7aa

### colors-reload
- Asserts: after the config's theme is rewritten to `e2e-alt` while running, a query script gets `e2e-alt`'s background and foreground.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. A's reload half is held by agreed `KEEP` `reload-theme-attached` (a rewrite restyles open terminals' `theme`, checked in pixels), but its other half, the reply read from that field, was to be `colors-local`'s, which moves. Once a terminal-feed test answers a query from a changed `theme`, this is `PARTS` with `reload-theme-attached`.
- Lower tier: `src/terminal/mod.rs` tests: a message terminal, set `theme` to another built-in, feed the queries, assert `written()` carries the new colours.
- Harness: terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: b637517a148c

### colors-palette
- Asserts: OSC 4 queries for 4, 196 and 1 each get one reply: the theme's blue, the cube's `ff0000`, the theme's red.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. A's join holder `colors-local` moves. B's point on the single reply checks out: `term-core/src/emulator.rs::queries_get_no_reply_and_the_title_resets` feeds `ESC]11;?` but asserts only the title, and `a_colour_query_gets_only_the_clients_reply` sits in `remote-agent/tests/core.rs`'s `mod on_windows`, so nothing on Linux asserts the core answers no colour query.
- Lower tier: `src/terminal/mod.rs` tests: feed the three OSC 4 queries into a message terminal and assert the replies in `written()`; `remote-agent/tests/core.rs`: a unix twin of `a_colour_query_gets_only_the_clients_reply`.
- Harness: terminal-feed, real-process
- Join held by: n/a
- Confidence: medium
- Hash: 5dcb97e7e6a3

### colors-palette-reload
- Asserts: after the theme is rewritten to `e2e-alt`, an OSC 4 query for 4 gets the alt theme's blue.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. As `colors-reload`: the reload join is `reload-theme-attached`'s, but the reply from the updated `theme` was to be held by `colors-local`, which moves.
- Lower tier: `src/terminal/mod.rs` tests: set a message terminal's `theme`, feed `ESC]4;4;?BEL`, assert `written()`; the unix core test of `colors-palette`.
- Harness: terminal-feed, real-process
- Join held by: n/a
- Confidence: medium
- Hash: f7b753d3959c

### reload-theme-attached
- Asserts: rewriting the theme while running repaints both zones of a split tab (background and text in alt colours, no old foreground) and the background of an inactive tab shown after switching to it.
- Verdict: KEEP
- Why: pixels: every assertion samples the capture's colours in measured cell rectangles; that the painted background and glyphs change is what a test of `Terminal::theme` alone wouldn't show.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: a71af9fa1972

### reload-config-findings
- Asserts: a config with an unknown theme, `font.size = 200` and a binding to `split_zone_rihgt` gives a config line naming all five texts, and the capture's background is `brindle-dark`'s; fixing the file while running removes the line and the capture shows the `e2e` background.
- Verdict: SPLIT
- Why: Judges: A KEEP, B SPLIT. The two backgrounds are pixels and stay. The config line's content is not: read `main.rs`: both the startup (around line 2014) and `apply_config` build `Settings::from_platform(config, report, cx)` and then call `bind_keys`, which adds `actions::bind_keys`' findings; a `#[gpui::test]` in `main.rs` can call `apply_config` with a findings config and then a clean one and read the line. So something can move, which makes it `SPLIT`, not `KEEP`.
- Lower tier: pixel checks: none. Config-line checks: MOVE to a `TestAppContext` test in `src/main.rs` that runs `apply_config` with a config read from a passed-in path (a findings config, then a clean one) and asserts `Settings::config_line`.
- Harness: config-path, workspace-terminal
- Join held by: n/a
- Confidence: low
- Hash: cc5b3e2e5448

### reload-config-editor-local
- Asserts: `open_config` with the default profile on an unresolvable SSH host opens a second tab on this machine running `$VISUAL` on this machine's config path (`editing <path>` on screen).
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. Read `Workspace::open_config`: three lines, `editor_command(&Config::path())` (which reads `VISUAL`/`EDITOR` from the environment and calls `unix_editor_command`), `config_editor_launch`, `launch_on`. The plan and the command line are unit-tested; the editor script only echoes its argument, so the real `sh` adds nothing Brindle decides. What's untested is those three lines, a `Workspace` test once the config path and the editor are passed in (ports R10 rules out setting `VISUAL` in a test).
- Lower tier: `src/workspace.rs` tests: a config whose default profile is remote, a config path and an editor passed in; dispatch `OpenConfig`, assert a second tab whose spawn request is local and runs the editor on that path.
- Harness: workspace-session, config-path
- Join held by: n/a
- Confidence: medium
- Hash: e7bf2faa9c7a

### links-local-click
- Asserts: ctrl-clicks hand a plain URL (without its full stop), an OSC 8 link and a wrapped URL to the opener; a plain click opens nothing; ctrl-hover reports the OSC 8 link and the capture shows an underline under the hovered link's blank cells and none under another link's.
- Verdict: SPLIT
- Why: Judges: A KEEP, B SPLIT. The underline is pixels and stays, with the ctrl-hover that draws it. The opened list and the hovered link are in-process: `Workspace::debug_pointer` already drives the terminal's own mouse handlers per cell, and a zone-tree window over a message terminal can make the same clicks. The opener is read from `BRINDLE_LINK_OPENER` inside `links::open`, so it must be passed in; passed as a program path, the lower test still runs a real opener and keeps A's "real program from a click" covered.
- Lower tier: underline: none. Opened links and hover: `src/zone_view.rs` tests: a message terminal holding the three links in a window sized so the long URL wraps, simulated ctrl-clicks at the cells, assert the URLs an opener passed in received, none for a plain click, and the hovered link.
- Harness: zone-tree, other: opener passed in (`links::open` reads `BRINDLE_LINK_OPENER` from the environment)
- Join held by: n/a
- Confidence: medium
- Hash: 933f134794bb

### links-mouse-mode
- Asserts: with SGR mouse reporting on and `cat -v` reading, a ctrl-click on a link opens it and isn't reported, while a plain click and a ctrl-click off the link are reported (`[<0;6;2M`, `[<16;6;3M`).
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The reports reach `cat` through `Terminal::write` -> `session.input`, the input path every terminal case runs; the decision (link first, else `mouse::report`) is `TerminalView::mouse_down`'s, and a message terminal put in mouse mode by its own text records what it writes. `cat -v` echoing the bytes adds nothing Brindle does.
- Lower tier: `src/zone_view.rs` tests: a message terminal with a URL row and `ESC[?1000h ESC[?1006h`; simulate the three clicks; assert `written()` holds exactly the two SGR reports and the opener passed in got the URL.
- Harness: zone-tree, terminal-feed, other: opener passed in (`links::open` reads `BRINDLE_LINK_OPENER` from the environment)
- Join held by: n/a
- Confidence: medium
- Hash: b542da826072

### links-opener-fails
- Asserts: with `BRINDLE_LINK_OPENER` naming a missing program, a ctrl-click on a URL puts `couldn't open https://example.com/fails` and the opener's path on the window's config line, and nothing in the terminal. Runs on Linux and Windows.
- Verdict: MOVE
- Why: the failure text is unit-tested (`src/links.rs::a_missing_program_names_it_and_the_error`) and the missing-program error from `run_opener` only on unix (`src/links.rs::a_failing_opener_answers_with_its_status` is `#[cfg(unix)]`). The rest is in-process wiring: view `open_link` → `LinkFailed` → zone tree re-emits → `Workspace::show_notice` → the config line. No lower test subscribes the workspace to a failed link. A workspace test window over a message tab with a link, a simulated ctrl-click and an opener passed in makes it on both platforms.
- Lower tier: `src/workspace.rs` tests: a message tab showing the URL, simulate ctrl-click with an opener path that doesn't exist passed in, run until parked, assert the config line names the link and the opener and the terminal text is unchanged.
- Harness: workspace-terminal, other: opener passed in (`links::open` reads `BRINDLE_LINK_OPENER` from the environment)
- Join held by: n/a
- Confidence: medium
- Hash: 0110d12b7b41

### links-refused
- Asserts: on Linux and Windows, ctrl-clicks on an OSC 8 `ms-settings:` link and a `file://elsewhere.invalid` link put both refusals on the config line, never start the (missing) opener, and write nothing into the terminal.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The refusals are decided before any opener runs and are unit-tested on every platform; what only this case joins is a click reaching `open_link` and `LinkFailed` reaching `Workspace::show_notice`. The existing `Workspace` harness can host a message tab holding both links and drive `Workspace::debug_pointer` (the hook's own per-cell mouse path, read in `src/workspace.rs`), and its tests run in the Windows job too.
- Lower tier: `src/workspace.rs` tests: a message tab with the two links, ctrl-clicks through `debug_pointer`, assert the config line holds both refusals and the terminal text is unchanged.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: medium
- Hash: d4f63ca47d0d

### links-notice-expires
- Asserts: a refused link's notice is gone from the config line after its 10 s lifetime (the log shows it was refused), and nothing was written to the terminal. Linux and Windows.
- Verdict: MOVE
- Why: the lifetime is the pure `Notices` model, unit-tested with `now` passed in (`src/workspace/notices.rs::a_notice_shows_until_its_lifetime_has_passed`, `src/workspace/notices.rs::expire_drops_only_the_notices_due_and_gives_the_next_deadline`). The untested part is `Workspace::show_notice` scheduling `expire_notices` on a timer that reads `Instant::now()`; with the clock passed in (or GPUI's test executor advanced past the deadline), a workspace test makes the same assertion without waiting 10 s.
- Lower tier: `src/workspace.rs` tests: show a link refusal through a simulated ctrl-click (as for `links-refused`), advance the clock past `NOTICE_LIFETIME`, assert the config line has no `couldn't open`.
- Harness: workspace-terminal, clock
- Join held by: n/a
- Confidence: medium
- Hash: bddaa78ed56a

### links-notice-dismissed
- Asserts: with an unknown-theme finding and a refused link's notice both on the config line, `dismiss_notices` removes the notice and keeps the finding; without it both stay. Linux and Windows.
- Verdict: MOVE
- Why: the pieces are pure and unit-tested: `src/workspace/notices.rs::dismiss_all_drops_every_notice`, and the config line keeping findings while transient notices go (`src/settings.rs::transient_notices_follow_the_window_notices_and_go_alone`). The join is `Workspace::dismiss_notices` handling the action and updating `Settings`; a workspace test window with a findings report in its `Settings`, a refused link clicked and `DismissNotices` dispatched makes the assertion.
- Lower tier: `src/workspace.rs` tests: `Settings::new` with an unknown-theme finding, a message tab with a refused link, simulate ctrl-click, assert both on the line, dispatch `DismissNotices`, assert only the finding remains.
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: medium
- Hash: 52f1eca48145

### shell-prompt-jump
- Asserts: with Brindle's bash script, two 60-line outputs, then `jump_to_previous_prompt` twice: the view's top line is the first prompt (`$ seq 1 60`, then `1`).
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The script's prompt marks are held by agreed `KEEP`s that load the same `eval "$(brindle --shell-integration bash)"` (`shell-failed-mark` places its bar by them; `shell-script-line-bash`; `agent-attach-restore` cuts output by them), so the real script isn't what this case alone checks. What it alone runs is `Terminal::jump_to_prompt` turning a target into a display offset for the action, which a zone tree over a terminal fed marked output can dispatch. A's other joins (`shell-633-marks`, `shell-clear-up-down`) move too.
- Lower tier: `src/zone_view.rs` tests: a message terminal fed two marked 60-line commands (`133;A … B … C … D`), dispatch `JumpToPreviousPrompt` twice, assert the top visible line is the first prompt.
- Harness: zone-tree, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 4de6a9a0d847

### shell-no-marks-scroll-line
- Asserts: with no shell integration, `jump_to_previous_prompt` after `seq 1 60` scrolls the view exactly one line.
- Verdict: MOVE
- Why: the fallback is `TerminalView::jump_to_prompt` scrolling `Delta(1)` when `Terminal::jump_to_prompt` finds no prompt mark; neither is tested below, and both are in-process. No shell or pixel is involved beyond producing 62 lines.
- Lower tier: `src/zone_view.rs` tests: a message terminal fed more lines than it has rows and no marks, dispatch `JumpToPreviousPrompt`, assert the display offset is 1 (top line one up from the bottom).
- Harness: zone-tree, terminal-feed
- Join held by: n/a
- Confidence: high
- Hash: 8a11622a0503

### shell-failed-mark
- Asserts: with Brindle's bash script, `false` gets a red bar 1 px left of the grid beside its prompt row; `true` gets none; the prompt's first cell has no red.
- Verdict: KEEP
- Why: pixels: the bar's colour and position in the gutter are measured in the capture; the marks behind it come from Brindle's real bash script (`133;D;1`), and `failed_spans` alone (`term-core/src/shell_integration.rs::queries`) doesn't show where it is drawn.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 1984e20831a7

### shell-select-output
- Asserts: after `printf 'one\ntwo\n'` with Brindle's bash script, `select_last_output` leaves the selection `one\ntwo`.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. A says no other staying case checks the script's output marks (`C` from preexec, `D` at the prompt); but `agent-attach-restore` (agreed `KEEP`) sends the integrated bash's last output and asserts the kept text `a-1`, which `output_to_send` cuts by exactly those `C`/`D` marks. The span is unit-tested (`the_output_to_send_says_why_there_is_none` gets `one\ntwo` from the same marked bytes); `Terminal::select_last_output` building the `Selection` and the view's action are a fed-terminal test.
- Lower tier: `src/zone_view.rs` tests: a message terminal fed `133;A $ 133;B printf 133;C one\r\ntwo\r\n 133;D;0 133;A $`, dispatch `SelectLastOutput`, assert the selection text is `one\ntwo`.
- Harness: zone-tree, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: d04f5d4abcbc

### shell-clear-up-down
- Asserts: after `seq 1 5`, an in-place clear (`CSI H CSI J CSI 3 J`), `seq 1 60` and `false`, previous then next prompt ends at the bottom (`$ false`, `$`).
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A's entry is the adjudicated `SPLIT` whose staying share is only "until a zone_view test dispatches `JumpToNextPrompt`": a missing test, so a `MOVE`. Its parts' join holder `shell-prompt-jump` moves as well. The erase rule is unit-tested; the next-prompt jump to offset 0 is a fed-terminal test.
- Lower tier: `src/zone_view.rs` tests: feed the marked sequence of `erase_in_place_forgets_prompts`, dispatch previous then next prompt, assert the display offset is 0.
- Harness: zone-tree, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 26959b9c0429

### shell-633-marks
- Asserts: a bash prompt marked only with OSC 633 `A`/`B`/`C`/`D` (typed into `PS1`) drives two prompt jumps to the first prompt.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. A's join holder `shell-prompt-jump` settles as `MOVE`, so the jump-to-offset half has no staying holder. The marks are hand-written, not a shipped script, so a fed terminal reproduces them exactly.
- Lower tier: `src/zone_view.rs` tests: as for `shell-prompt-jump` with `633;A/B/C/D` in place of 133.
- Harness: zone-tree, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 898c9ae9997f

### shell-633-copy-line
- Asserts: a command whose screen text between `B` and `C` is `wrong` but which reports `633;E;echo copied-$((6*7))\x3b echo \\done;n0nce` puts the decoded line `echo copied-$((6*7)); echo \done` on the clipboard via Copy Last Command Line (read back by pasting into bash).
- Verdict: PARTS
- Why: the decoding (`\x3b`, `\\`, the nonce dropped) and the reported line winning over the screen's span are unit-tested in term-core; the rest of the path, `copy_last_command` → `Terminal::last_command_line_text` (prompt gate, `copied_text`) → the clipboard → paste, is the same path `shell-script-line-bash` runs with a reported line from Brindle's bash script (its first copy, `echo "a;b" 'c\d'`, is a reported `E` line carrying the same `;` and `\` escapes). The two differ only in the line's content.
- Lower tier: `term-core/src/shell_integration.rs::command_line_reports`, `term-core/src/shell_integration.rs::vscode_escapes_decode`, `term-core/src/shell_integration.rs::the_last_command_line_prefers_the_reported_line`
- Harness: n/a
- Join held by: shell-script-line-bash (a reported `633;E` line → Copy Last Command Line → X clipboard → paste into a bash `read`)
- Confidence: medium
- Hash: 11a41bdce990

### shell-633-cwd
- Asserts: in a Docker container tab, a `633;P;Cwd=/tmp/a\x3bb` report makes a new tab start its shell in `/tmp/a;b`.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The case's own comment says the container is there only because local Linux tabs take their process's directory; the assertion is that the reported directory reaches the new tab's start. Read `Workspace::active_cwd_for`: same endpoint, then `working_directory`, which for `Host::Remote` is `marks.reported_dir()`; that is a `Workspace` test with a fed terminal on a non-local profile. The remote core starting a session in a requested directory is the same core every restore case asks for a directory, and the transport carries the request whole; nothing here needs Docker itself.
- Lower tier: `src/workspace.rs` tests: a tab on a remote profile whose terminal is fed `633;P;Cwd=/tmp/a\x3bb`, dispatch `NewTab`, assert the injected start's request has `cwd = /tmp/a;b`.
- Harness: workspace-session, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 2efe39581ac2

### shell-633-palette
- Asserts: with the palette filtered to `last command`, a bash tab with no prompt mark lists none of Copy Last Command Line, Select Last Command Output and Copy Last Command Output; after a printed `133;A` all three are listed.
- Verdict: MOVE
- Why: the rule is the pure `palette_lists`, unit-tested with `prompt_marks` false and true (`src/actions.rs::the_last_command_actions_are_listed_only_after_a_prompt_mark`). The join is `Workspace` gathering `has_prompt_marks()` from the active terminal into `PaletteFacts` when the palette opens; the mark is a printed byte sequence, no shell script. A workspace test with a message tab fed (or not) `133;A`, opening the palette and filtering, makes it.
- Lower tier: `src/workspace.rs` tests: open the command palette on a message tab, type `last command`, assert the three titles absent; feed `ESC]133;A BEL` into the terminal, reopen, assert all present.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 2324acd50e00

### palette-output-hidden-without-integration
- Asserts: without integration the palette doesn't list Select/Copy Last Command Output; `copy_last_output` leaves a clipboard set by OSC 52 unchanged (read back by pasting); with Brindle's bash script loaded both are listed.
- Verdict: MOVE
- Why: listing: as `shell-633-palette` (pure `palette_lists` unit-tested, join through `PaletteFacts` untested); the script's prompt mark is what `shell-failed-mark` runs. Inertness: `last_output_string` returning `None` without a prompt mark is unit-tested (`src/terminal/mod.rs::the_last_output_is_inert_until_a_prompt_mark`), and `TerminalView::copy_last_output` writes nothing on `None`; a zone-tree test with GPUI's test clipboard set beforehand asserts it is unchanged. The X clipboard round trip itself is what the clipboard cases check, not this case's subject.
- Lower tier: `src/workspace.rs` tests for the listings (as `shell-633-palette`); `src/zone_view.rs` tests: write a clipboard item, dispatch `CopyLastOutput` to an unmarked terminal fed output, assert the clipboard is unchanged.
- Harness: workspace-terminal, zone-tree, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 39abde54e7a7

### shell-script-line-bash
- Asserts: with Brindle's bash script, Copy Last Command Line copies `echo "a;b" 'c\d'` (the line the script reports from history), and after `HISTCONTROL=ignoreboth` and a space-prefixed `ls -d /`, the screen's `ls -d /` rather than the earlier `echo make`.
- Verdict: KEEP
- Why: a real shell's script: what is asserted is that `shell-integration/brindle.bash` reports (or, with no history entry, doesn't report) the line through `633;E`, which only running bash with the script shows; the copy is read back through the X clipboard.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 452b76fa5960

### shell-script-line-zsh
- Asserts: with Brindle's zsh script and an `RPROMPT`, Copy Last Command Line copies `ls -la /` without the right prompt, and a command continued onto a second line copies both lines; the right prompt is on screen.
- Verdict: KEEP
- Why: a real shell's script: `shell-integration/brindle.zsh` reporting the line as typed (no right prompt, continuation kept) needs zsh running it.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 148fc8a3de0e

### shell-script-line-fish
- Asserts: with Brindle's fish script (which sends no `B`), Copy Last Command Line copies `echo "a;b"`.
- Verdict: KEEP
- Why: a real shell's script: only fish running `shell-integration/brindle.fish` shows that its `E` report is sent and is the only way the line is known.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: e47551e5ec7d

### notify-osc-local
- Asserts: in an active local tab with `when = "always"`, OSC 777 and OSC 9 log `osc777\tBuild — <tab title>\tdone; 0 errors` and `osc9\t<tab title>\tPing`, and ConEmu's `9;4` and `9;9` log nothing.
- Verdict: MOVE
- Why: Judges: A KEEP, B PARTS. B's join holder `notify-log-at-exit` (read in `tests/e2e/cases/notify.rs::log_at_exit`) runs OSC 9 and 777 to the log, but checks only `starts_with("osc9\t")`/`ends_with("\tone")` and `starts_with("osc777\tt")`: it never asserts the tab's title, which `Workspace::on_attention` passes into `policy::layout` as `TabTitle::of(manual_title, &tab.title)`. A bug dropping that value passes it, so the join for this case's exact lines isn't held. A's `KEEP` is composed wiring, a missing harness. Neither judge.
- Lower tier: `src/workspace.rs` tests: a titled message tab fed the four sequences with a readable test log sink (`Notifier::init_for_test` drops its receiver today), assert the two lines exactly.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 18cca66c79f5

### notify-background-tab
- Asserts: with the default `when = "unfocused"`, twenty bells and an OSC 777 from a tab behind a newer active tab log exactly one bell and one OSC 777.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The bell arm of `on_attention` (`if !visible`), the activity from `strip.active()` and the limiter are run by no staying case, but nothing in them is inherent: a `Workspace` test with two message tabs makes the assertion.
- Lower tier: `src/workspace.rs` tests: two message tabs (the second active), feed 20 BELs and an OSC 777 into the first's terminal, assert one `bell` and one `osc777` line in a readable test log.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 6ba5cb5a1858

### notify-log-at-exit
- Asserts: the only tab's `-e` program sends an OSC 9 and an OSC 777 and exits, so the window closes and Brindle quits; afterwards the log holds both notifications in order.
- Verdict: KEEP
- Why: quit: the assertion is that the notification log writer is flushed by the real process's quit (`cx.on_app_quit` in `src/notify/mod.rs`) before it exits after its last tab ended. The writer's flush is unit-tested (`the_log_writer_appends_in_order_and_a_flush_waits_for_it`), but that the app's quit waits for it before the process ends is only shown by a Brindle process exiting.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: 55b4303d1ec4

### notify-osc99-chunks
- Asserts: an OSC 99 notification in three chunks, one in base64 cut mid-quad, and one `o=invisible` from the active tab log exactly `Build`/`3 failed, 9 passed` (`i=b`) and `Hello` (`i=s`).
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A's parts name `notify-osc99-update` as the join, which settles as `MOVE`, and A's staying share (`o=invisible` through `on_attention`'s occasion) is kept only until a `Workspace` test makes it: a missing test. No staying case carries `TerminalEvent::Notify99`.
- Lower tier: `src/workspace.rs` tests: feed the six chunks into an active message tab, assert the two logged lines.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: b4821b3d1578

### notify-osc99-update
- Asserts: an update with the same id is logged with `replaces`, an unnamed one without, the program's `p=close` logs `close\tosc99\ti=job`, and an unknown id's close logs nothing.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. A's reason is the composed OSC 99 route, which no lower test composes; that is a missing `terminal-feed` and readable-log harness, not an inherent need. Read `Terminal::handle_kitty`: chunks go to `notices99.feed` and out as `TerminalEvent::Notify99`, all in-process.
- Lower tier: `src/workspace.rs` tests: feed the five sequences into a message tab, assert the four logged lines.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: a231ed16fbc1

### notify-osc99-query
- Asserts: `OSC 99;i=q:p=?;` gets the capability reply byte for byte on the tab's PTY (Linux caps), and logs nothing.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. Read `handle_kitty`: the query is answered by `self.write(kitty::reply_query(id, Notifier::caps(cx)))`, the same `write` as typed input, so the PTY half is generic; the reply text is unit-tested. A message terminal with the test notifier installed records the write.
- Lower tier: `src/terminal/mod.rs` tests (GPUI): a message terminal fed the query with the test notifier installed, assert `written()` equals the reply and nothing was sent to the notifier.
- Harness: terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 65d87d1c49bc

### notify-osc99-alive
- Asserts: `p=alive` lists `a,b` while both are open; the program's close of `a` (raised with `c=1`) writes its close report; a second `p=alive` lists only `b`; the log has both notifications then `close osc99 i=a`.
- Verdict: MOVE
- Why: `answer_alive`, `close_program` and the report texts are unit-tested in `src/notify/mod.rs::clicks_and_closes_emit_outcomes_and_queries_return_reports` (with one notification) and `src/notify/kitty.rs::what_a_close_writes`. The join is `Workspace::on_zone_tree_event` answering `Request99::Alive`/`Close` through `write_osc99_report` into the same terminal; the existing workspace test only routes `Outcome::Report`. A workspace test feeding the sequences and reading `written()` makes it.
- Lower tier: `src/workspace.rs` tests: feed `i=a:c=1;First`, `i=b;Second`, `i=x:p=alive;`, `i=a:p=close;`, `i=x:p=alive;` into a message tab, assert `written()` holds the two alive replies and the close report in order, and the log lines.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 4c99a6af6616

### notify-osc99-off
- Asserts: with `osc99 = false`, an OSC 99 notification shows nothing and a query gets no reply: the next thing the program reads is the DA1 answer (`ESC [ ?`).
- Verdict: MOVE
- Why: the switch is read in `Terminal::handle_kitty` from the `Settings` global; nothing below tests it. The DA1 answer is alacritty's `PtyWrite` handled by the same `Terminal::handle_event`. A message terminal with `Settings` whose `notifications.osc99` is false, fed the notification, the query and `ESC[c`, asserting `written()` starts with the DA1 reply and holds no `ESC]99`, makes it.
- Lower tier: `src/terminal/mod.rs` tests (GPUI): as described.
- Harness: terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: d4738b79b03f

### notify-osc99-buttons
- Asserts: buttons split on U+2028 are logged (at most four, an empty label skipped, the fifth dropped): `buttons=Allow|Deny|Three|Four`; an update without `p=buttons` has none and is logged `replaces`.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. A's join holder `notify-osc99-update` settles as `MOVE`, and no staying case runs OSC 99 to the log.
- Lower tier: `src/workspace.rs` tests: feed the three sequences, assert the two logged lines.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 76a4faf25655

### notify-osc99-silent
- Asserts: `s=silent` (base64) with `u=2` is logged `silent` and `urgency=critical`; a named sound gets no flag.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. As `notify-osc99-buttons`: A's join holder moves, and no staying case runs OSC 99 to the log.
- Lower tier: `src/workspace.rs` tests: feed the two sequences, assert the two logged lines.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 8b58d40eb064

### status-local
- Asserts: run 1: `OSC 7501;?` gets `]7501;?`; the `working` child and `blocked` root records are in the dump; the blocked one notifies once; the tab's yellow dot sits before its title and not after it (capture). Run 2: a `done` record outlives the program and the prompt after it and notifies once.
- Verdict: SPLIT
- Why: Judges: A KEEP, B SPLIT. The dot's place and colour are pixels and stay (run 1's capture, which also runs the status-to-tab path with a non-default record). The query reply (`Found::Status(Query)` -> `self.write(status::QUERY_REPLY)`, read in `handle_found`), the dump's records, both notifications and run 2 are in-process and buildable as a `Workspace` test with a fed terminal; A's "it could only go as parts of this same case" is answered by moving them to that test, not by keeping them.
- Lower tier: pixel checks: none. Reply, records and notifications: MOVE to `src/workspace.rs` tests feeding the 7501 sequences (and a 133 `A` for the prompt) into an active message tab with a readable test log, asserting `written()`, the tab's status records and the log lines.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: c778778aa72d

### status-background-tab
- Asserts: with the default `when = "unfocused"`, a `blocked kind=auth app=brew` record from a tab behind a newer active tab notifies once (`Waiting for a login`), and the active tab shows no records.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. A's join holder is `status-local` run 1, whose notification checks move in the `SPLIT` above; and even kept, it runs an active tab with `when = "always"`, where `policy::wanted` ignores focus, so a bug in the `active`/`visible` `on_attention` computes for a background tab would pass it. Not the same join.
- Lower tier: `src/workspace.rs` tests: two message tabs, the second active; feed the record into the first; assert one log line and no records on the active tab.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: a3d5f9bf1c23

### progress-report
- Asserts: `OSC 9;4;1;3` and `0 ST` written apart (the shell waits on a file between them) give the tab `normal 30%`, print nothing on screen, and notify nothing with `when = "always"`.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. The scanner's state across `scan` calls is unit-tested at every split, but the client keeps one `Scanner` per `server::Sink` (a field, `self.scanner.scan_positions(bytes)` per write in `src/terminal/server.rs`), and no `Sink` test feeds a report in two writes; `progress-bar-colour` writes its report whole. So the join this case adds, a report split across two reads of the client's sink, has no staying holder. Buildable through a `Sink` into a terminal.
- Lower tier: `src/workspace.rs` (or `src/terminal/server.rs`) tests: feed the two halves through the client's `Sink` as separate writes into a message tab's terminal, assert the tab's progress is normal 30% and nothing was logged.
- Harness: workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: a349f0ac6aef

### progress-clears-at-prompt
- Asserts: with Brindle's bash script, a program that reported 40% keeps the bar while it runs; after ctrl-c and the next prompt (`133;A`) the bar is gone.
- Verdict: PARTS
- Why: Judges: A PARTS, B MOVE. Read `Terminal::handle_found`: every find goes through `found.progress_after(self.progress)`, and a change emits `TerminalEvent::Status(None)` on the same line whether it sets or clears; `Workspace::refresh_status` then rereads `progress_summary()` from the zones, so the event carries no value and the clear takes the path agreed `KEEP` `progress-bar-colour` runs with a non-default report. A prompt dropping the progress is `progress_after`'s, unit-tested on the scanner and the emulator. The script's `A` marks are held by `shell-failed-mark`.
- Lower tier: `term-core/src/osc.rs::progress_follows_reports_prompts_and_resets`, `term-core/src/emulator.rs::progress_follows_reports_and_goes_at_a_prompt_or_a_reset`
- Harness: n/a
- Join held by: progress-bar-colour (a report -> `handle_found`'s `progress_after` -> `TerminalEvent::Status` -> `Workspace::refresh_status` -> the tab's progress and dump line)
- Confidence: medium
- Hash: c6241a9e0785

### progress-zones
- Asserts: two zones report normal 30% (left) and paused 70% (right); the dump shows the tab taking the paused one and each zone its own; the capture shows the right zone header's bar yellow and none in the left's.
- Verdict: SPLIT
- Why: Judges: A KEEP, B SPLIT. The header bars are pixels and stay. The tab's line is checked only in the dump (the capture samples the zone headers, not the face), and it is `ZoneTreeView::progress_summary` -> `progress::most_pressing` over the zones' cached progress, with the per-zone lines `describe_zone_progress`: a zone tree of two fed terminals makes them.
- Lower tier: pixel checks: none. Tab and zone progress: MOVE to a `ZoneTreeView::from_restored` test with two message terminals fed `9;4;1;30` and `9;4;4;70`, asserting each zone's progress and the summary (paused 70%).
- Harness: zone-tree, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 912332b9a1ae

### progress-bar-colour
- Asserts: an error report at 50% puts a red bar along the bottom of the left half of the tab face, none in the right half and none under the face; the dump shows `state=error percent=50`.
- Verdict: KEEP
- Why: pixels: the bar's colour, length and place on the face are measured in the capture; the dump line is only the state being drawn.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 4c7a09c8541f

### context-badge
- Asserts: `run0`'s OSC 3008 start, then `ESC c`: the context stays (dump), the tab is badged privileged `root` drawn as an icon, and the capture shows a yellow warning icon after the title, nothing yellow before it, nothing red, nothing under the face.
- Verdict: KEEP
- Why: pixels: the icon's colour and position on the face; the dump lines are the state drawn. It is also the staying case that runs an OSC 3008 context from a program through `Terminal::handle_found` → `TerminalEvent::Status` → `Workspace::refresh_badge`.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 8e7902150558

### context-run0-session
- Asserts: the OSC 3008 start `run0 bash` really sends (a root `session`) gives the context line and a privileged `root` tab badge drawn as an icon; the same session for `targetuser=nobody` gives the context and no badge.
- Verdict: PARTS
- Why: what differs from `context-badge` is the sequence's content (a session, not an elevation; root versus another user); the rule is the pure context model, and the dump's context and badge lines are pure formatters, all unit-tested. The path the context takes to the tab's badge is the one `context-badge` runs.
- Lower tier: `term-core/src/context.rs::a_session_as_root_is_privileged`, `term-core/src/context.rs::describe_prints_one_line_per_context`, `src/zone_view.rs::a_privileged_badge_draws_as_a_warning_icon`, `src/workspace.rs::tab_badge_lines_name_the_tabs_with_a_badge`
- Harness: n/a
- Join held by: context-badge (OSC 3008 from a tab's program → `Terminal::handle_found` → `Status(None)` → `Workspace::refresh_badge` → the tab's badge and the dump)
- Confidence: medium
- Hash: 9f21e0075be7

### context-end
- Asserts: an elevation, a long-named container and a shell nested show three contexts and an `elsewhere` badge labelled with the container's name cut to 24 characters, drawn as text; an unknown end changes nothing and ending the elevation ends everything (no contexts, no badge).
- Verdict: PARTS
- Why: nesting, the innermost notable kind, the 24-character cut, unknown ends and ending subcontexts are all unit-tested in the context model, and the `draw=text` line in the zone view's formatter. The path to the tab's badge (set, and cleared when the stack empties, through the same `refresh_badge` assignment) is the one `context-badge` runs; the cases differ in the sequences' content.
- Lower tier: `term-core/src/context.rs::the_notable_context_is_the_innermost_notable_kind`, `term-core/src/context.rs::long_labels_end_in_an_ellipsis_at_24_characters`, `term-core/src/context.rs::an_unknown_end_is_ignored`, `term-core/src/context.rs::ending_a_context_ends_its_subcontexts`, `src/zone_view.rs::a_privileged_badge_draws_as_a_warning_icon`
- Harness: n/a
- Join held by: context-badge (OSC 3008 from a tab's program → `Terminal::handle_found` → `Status(None)` → `Workspace::refresh_badge` → the tab's badge and the dump)
- Confidence: medium
- Hash: 596237f5584c

### context-zones
- Asserts: with the left zone inside `run0` and the right (active) in none, the tab has no badge and only the left zone has a badge line; the capture shows the yellow icon in the left zone's header and none in the right's.
- Verdict: SPLIT
- Why: Judges: A KEEP, B SPLIT. The header icons are pixels and stay. The tab's badge following the active zone (`ZoneTreeView::active_badge`, read by `Workspace` at line 1593) and the zone badge lines are dump checks a zone tree of two fed terminals makes; `context-badge` has one zone, so it doesn't run the active-zone choice.
- Lower tier: pixel checks: none. Tab and zone badges: MOVE to a `ZoneTreeView::from_restored` test with two message terminals, the left fed `RUN0`'s start, the right active, asserting `active_badge()` is `None` and the badge lines.
- Harness: zone-tree, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 533d94b38559

### pointer-query
- Asserts: the OSC 22 support query `?pointer,crosshair,no-such-name,wait` gets `1,1,0,0` byte for byte on the tab's PTY.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The reply goes out through `Terminal::write`, the input path every case runs; what's specific (`ChannelEvent::Pointer` -> `Terminal::apply_pointer` -> the stacks' reply) ends at `write`, which a message terminal records. The reply text is unit-tested with this query.
- Lower tier: `src/terminal/mod.rs` tests (GPUI): feed the query through a `Sink` into a message-style terminal, assert `written()` is `ESC]22;1,1,0,0 ESC\`.
- Harness: terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: d5cfebfad5be

### pointer-current
- Asserts: after a push of `grab`, `?__current__` reads `grab` and the dump shows `shape=grab screen=primary`; after a push and a pop, a mixed query reads `0,1,text,default` and there is no pointer line.
- Verdict: MOVE
- Why: Judges: A PARTS, B MOVE. A's join holders `pointer-query` and `pointer-dump` both settle as `MOVE`, so `Terminal::apply_pointer` applying ops and writing replies has no staying holder.
- Lower tier: `src/terminal/mod.rs` tests (GPUI): feed the push and query, assert `written()` and the pointer's description; then push, pop, mixed query.
- Harness: terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 238d3ea16630

### pointer-dump
- Asserts: a push on the primary screen and one on the alternate leave `crosshair` on the alternate in the dump; leaving it brings back `pointer` on the primary; `ESC c` leaves no line.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The links A names (the dump line from `pointer_screen()`, the `Found::Reset` arm calling `self.pointer.clear()`, read in `handle_found`) are entity code a terminal fed through a `Sink` reaches; the per-screen stacks and the sink's tagging are unit-tested. Composed wiring with no lower test is a missing harness.
- Lower tier: `src/terminal/mod.rs` tests (GPUI): feed the three sequences through a `Sink`, assert `pointer_screen()` and the stacks' description after each.
- Harness: terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 0a02cd207806

### pointer-drag
- Asserts: over a program's crosshair, the last painted frame's grid pointer is `text` while the left button is held, and `crosshair` again after a drag and release (with a selection made).
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. A's reason is that `--- grid-pointer` is what the last painted frame chose. Read GPUI 0.2.2's `App::flush_effects`: under `test-support` it draws every dirty test window (`window.invalidator.is_dirty()` -> `window.draw`), so a `TestAppContext` window paints the grid element after a simulated press or release exactly when a real one would get a frame, and the element's recorded choice can be read. No GPU, window manager or OS cursor is in the assertion.
- Lower tier: `src/zone_view.rs` tests: a message terminal fed `OSC 22;>crosshair`, simulate a mouse down at a cell, let the window draw, assert the grid pointer `text`; move, mouse up, draw, assert `crosshair` and a selection.
- Harness: zone-tree, terminal-feed
- Join held by: n/a
- Confidence: low
- Hash: 104c20009289

### search-local
- Asserts: searching `line-4` over 300 lines finds 11, current index 1 on `line-49` at column 0 in the middle row; the capture shows that match in the focused-match colour, `line-48` in the match colour and `line-50` in neither.
- Verdict: KEEP
- Why: pixels: the match and focused-match backgrounds are measured in the capture. The count, index and centring are unit-tested (`src/terminal/search.rs::counts_from_the_bottom`, `src/terminal/search.rs::scroll_targets_center_and_clamp`) and here only place the cells the pixel checks read.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 13457ed7b8f6

### search-step
- Asserts: `find_next` from the newest match moves to index 2 on `line-48`; next, previous, previous wraps to index 11 on `line-4`.
- Verdict: MOVE
- Why: stepping and wrapping are unit-tested in the model (`src/terminal/search.rs::steps_up_and_down_with_wrap`, `src/terminal/search.rs::counts_from_the_bottom` for the index), but the actions bubbling from the find bar's focus to `TerminalView`'s handlers aren't, and no staying case dispatches `find_next`/`find_previous`. A zone-tree window over a terminal holding the 300 lines can open the bar, type the query and dispatch the actions through GPUI's focus.
- Lower tier: `src/zone_view.rs` tests: a message terminal with `line-1`…`line-300`, dispatch `Find`, type `line-4`, dispatch `FindNext`/`FindPrevious` and read the find state (index, current match's line).
- Harness: zone-tree, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: ede56b3f7e8d

### search-long-query
- Asserts: a 90-character query scrolls inside the find field so its end is visible (ink at the field's left edge), and no text shows in the right padding or past the field; no matches; the input holds the query with the cursor at its end.
- Verdict: KEEP
- Why: pixels and font shaping: the field's scroll, clipping and padding are measured in the capture.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 918b2afd9134

### search-input-selection
- Asserts: reopening the find bar selects the restored query, drawn highlighted (capture); end, left and `z` make the input `fozo` with the cursor at 3 and the search follows (`query="fozo"`); a control run shows no highlight.
- Verdict: SPLIT
- Why: Judges: A KEEP, B SPLIT. The selection highlight, selected and not, is pixels and stays. Whether the restored query is selected on reopening, the `TextInput` edits and the find bar re-searching on change are in-process state a zone-tree window can read after dispatching the same actions; so they can move, which makes it `SPLIT`.
- Lower tier: pixel checks: none. Editing and re-search: MOVE to `src/zone_view.rs` tests that open, close and reopen the bar, assert the input's selection, dispatch `text_input_end`/`text_input_left`, type `z`, and read the text, cursor and find query.
- Harness: zone-tree
- Join held by: n/a
- Confidence: medium
- Hash: ea9840006d43

### search-invalid-regex
- Asserts: a regex query `(` frames the field in the destructive red with no accent frame, and the find line says `regex=true invalid=true`; a valid `(a)` shows the accent frame and no red one.
- Verdict: KEEP
- Why: pixels: the frame's colour is measured as a long run in the capture. The invalid flag is unit-tested (`src/terminal/search.rs::invalid_regex_is_an_error`) and is here the state drawn.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 70f66000198b

### search-close-restores
- Asserts: `find_close` after a search closes the bar, scrolls back to the bottom (`line-300` shown) and leaves no match colour anywhere in the grid.
- Verdict: KEEP
- Why: pixels: that no match or focused-match background is drawn after the close is measured over every cell in the capture.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: c1f7f28f0cd2

### search-zones
- Asserts: with `needle` printed in both zones and the left active, a search finds one match, drawn in the focused colour in the left zone, with no match colour right of the left zone's cells.
- Verdict: KEEP
- Why: pixels: that the right zone's same text has no highlight is measured in the capture.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: c3f2eb9f7bd8


## Batch: windows

### windows-conpty-host
- Asserts: a cmd tab's console host under the holder is OpenConsole.exe (no conhost.exe), cmd.exe is the holder's child, Brindle has no console-host child, holders.log has the packaged-ConPTY line, and the screen shows `hello-host`.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. Every check but the screen reads the holder's process tree and log, which the real-process tier already reads on Windows: `remote-agent/tests/launch.rs::an_elevated_holder_s_conpty_host_runs_from_the_protected_extraction` lists a real holder's OpenConsole.exe children with `children_named`, but only when elevated and without the log line or the program's parent. `remote-agent/src/server/platform/windows/pty.rs::the_sessions_environment_picks_the_host` checks the packaged choice in-process only. Brindle runs no pseudoconsole of its own (docs/code-map.md: no in-process fallback), so "no host under Brindle" is a property of the client, checkable from a client-real-core test's own process. The screen text is held by every staying Windows shell case (windows-pwsh-integration, windows-flood-responsive). A's "the OS" is a real ConPTY under a real holder, which real-process tests run.
- Lower tier: real-process, `remote-agent/tests/holder.rs` (Windows): spawn cmd through a holder, unelevated, and assert the holder's children hold OpenConsole.exe and cmd.exe and no conhost.exe, and its stderr log has `conpty: sessions use ConPTY ` (skipped as the PackagedConpty capability is today). Client side, `src/server/client`: a session started against a real `brindle-remote` leaves the test process with no OpenConsole/conhost child.
- Harness: real-process, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 5a1cde862a2b

### windows-conpty-fallback
- Asserts: with `BRINDLE_CONPTY=inbox` in Brindle's environment, both tabs' hosts under the holder are conhost.exe (no OpenConsole), the holder logs the inbox line exactly once and never loads the packaged ConPTY, and there are two tabs.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The host choice is the holder's, from the session's environment (`remote-agent/src/conpty/api.rs::api`: the inbox line is a `Once`, the packaged load is skipped for inbox sessions); a holder test spawning two sessions whose Spawn environment has the variable fails for every regression on that side. Brindle's environment reaching the request is `spawn_request` putting `server_env(std::env::vars_os(), profile)` in it (src/terminal/mod.rs), tested only on Unix by `src/terminal/mod.rs::server_sessions_get_brindles_environment_with_the_profiles_over_it`; the Windows merge is `src/session_env/mod.rs::windows_sessions_get_one_value_per_name_whatever_its_case`. B's citation of local-server-env as a staying holder doesn't stand (I settle it MOVE below), so the Brindle-side link needs its own Windows unit test. Nothing here needs a window.
- Lower tier: real-process, `remote-agent/tests/holder.rs` (Windows): two cmd sessions with `BRINDLE_CONPTY=inbox` in the Spawn environment; assert two conhost.exe children, no OpenConsole.exe, one `BRINDLE_CONPTY=inbox` line and no `conpty: sessions use ConPTY ` line. Unit, `src/terminal/mod.rs`: the Windows twin of the `server_env` test, and a `spawn_request` test that its env holds this process's own variables (read, not set).
- Harness: real-process, unit
- Join held by: n/a
- Confidence: medium
- Hash: 90ff19e08c24

### windows-passthrough
- Asserts: a pwsh script's OSC 9 becomes a notification in BRINDLE_NOTIFY_LOG, its `?1000h`/`?1006h` set the mouse modes in the dump, and its OSC 11 query gets Brindle's e2e-theme answer, which the script reads back through the console input (`reply=ESC]11;rgb:1010/1414/1818`).
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. What only a real ConPTY shows (whether OpenConsole forwards OSC 9, the mode sets and the OSC 11 query, and whether an OSC 11 reply written as input reaches `[Console]::ReadKey` intact) is the holder and its pseudoconsole, which real-process tests run on Windows with the packaged ConPTY (holder.rs and core.rs already drive pwsh and read its output). Brindle's half (answering OSC 11 with the theme background, OSC 9 to a notice, the mode flags) is the `Terminal` fed the server's bytes, platform-free. The path between them (output to the sink, the reply written as session input) is the same one every typed `--send` and every printed line of the staying Windows shell cases take. A's "only a real ConPTY shows what it forwards" is true, and the real-process tier has one.
- Lower tier: real-process, `remote-agent/tests/holder.rs` (Windows, packaged ConPTY): the same script through a holder; assert the output carries `ESC]9;e2e-note`, `ESC[?1000h`, `ESC[?1006h` and `ESC]11;?`, then send `ESC]11;rgb:1010/1414/1818 BEL` as input and see `reply=ESC]11;rgb:1010/1414/1818`. Terminal side: feed those bytes to a `Terminal` with the e2e theme and assert the reply written, the notification, and the modes.
- Harness: real-process, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: 2c0622609d4f

### windows-glyph-width
- Asserts: in pwsh under the holder's ConPTY, `[Console]::CursorLeft` after U+2764 U+FE0F and after `e` + U+0301 is 1 each (`widths=1,1` printed by the program).
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The widths are measured by the console host and printed by the program; Brindle only shows the printed line, as every Windows shell case does. A holder test running the same script under the same ConPTY reads the same `widths=` line, so it fails for a different ConPTY build or holder flags exactly as the case does. A's "only a real ConPTY can report them" holds, and real-process tests run a real ConPTY.
- Lower tier: real-process, `remote-agent/tests/holder.rs` (Windows): spawn pwsh with the `width.ps1` body through a holder and assert its output holds `widths=1,1`.
- Harness: real-process
- Join held by: n/a
- Confidence: high
- Hash: 8e96ef2c25c0

### windows-close-mid-output
- Asserts: with a cmd tab flooding, a new tab opened, the flooding tab activated and closed, the window still dumps by its deadline with one tab left (a frozen window gives no dump).
- Verdict: KEEP
- Why: the real window. The check is that GPUI's Windows message loop still gets `WM_PAINT`/the dump timer and the quit while a flooding session (cmd retitles per iteration) is being torn down. Starvation of posted messages exists only on the real Windows platform's message pump, which `TestAppContext` doesn't run. The closing path under flood is different from `windows-flood-responsive`'s.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: a9c1f200df47

### windows-flood-responsive
- Asserts: a cmd tab printing without pause doesn't starve the window: it dumps on time, with flood lines on the screen.
- Verdict: KEEP
- Why: the real window. The regression is an unpaced main-thread wake starving `WM_PAINT` and `WM_QUIT` in the Windows message loop (`docs/reference/windows.md`, `zone_feed/pace.rs`). Only the real Windows GPUI platform has that queue; a lower test of the pacing logic can't show the window still answers.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: dd60afa3bda8

### windows-title-child
- Asserts: under the console's default title, the tab is named `PING` while ping runs under pwsh and `pwsh` once it exits; a manual title from rename_tab survives a later OSC 2; clearing the manual title brings back the OSC 2 title `auto-title`.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. The parts are tested on Windows: `src/terminal/process.rs::detection_names_the_newest_descendant_and_reads_its_elevation` (newest descendant, console hosts skipped), `src/terminal/process.rs::a_look_at_this_machine_finds_this_process` (a real Toolhelp look), and the title rule `src/workspace.rs::title_refresh_automatic_manual_and_clear` (manual wins, blank clears). The join is the title tick in `Workspace::new` (src/workspace.rs: a 1 s background timer, `process::detect` on the background executor, `set_detected`, `refresh_title`), fed a real session's pid. A's stay reasons (the real process tree; the console host's OSC 2 passing through ConPTY) are real processes and a real ConPTY, which a Workspace test with a real local session on a real core runs too; the runs need no window, pixels or second launch. No staying Windows case runs rename_tab, so `rename` and `clear-rename` need the same test, not a staying case.
- Lower tier: view integration, `src/workspace.rs` tests (Windows): a Workspace with a real local session (pwsh) on a real core; set the console's default title and run `ping -n N`, advance the title tick, assert `PING` then `pwsh`; dispatch RenameTab, type `  server  `, PickerConfirm, print an OSC 2, assert `server`; rename to blank, assert the OSC 2 title. The rename half alone also fits workspace-terminal with output fed in.
- Harness: workspace-session, client-real-core, workspace-terminal, terminal-feed
- Join held by: n/a
- Confidence: medium
- Hash: ca20acf9695e

### windows-pwsh-integration
- Asserts: Brindle's PowerShell script loaded by the README's line under a user `prompt`, in PowerShell 7 and 5.1. The prompt still draws, select_last_output selects `code=3`, `$LASTEXITCODE` survives the prompt, jump_to_previous_prompt shows `MYPROMPT> 1..60` at the top, a new tab starts in the reported `C:\Windows`, and a second launch restores both tabs with the live shell still there.
- Verdict: KEEP
- Why: a real shell's integration script. The selection and jump come from the marks that real pwsh and powershell 5.1 emit through ConPTY under a user-defined prompt. The restore is a second Brindle launch. `remote-agent/src/server/platform/windows/pty.rs::the_powershell_script_marks_commands` checks the marks' bytes only, not Brindle's selection, jump, or new-tab directory from them.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: d4763a957818

### windows-pwsh-line
- Asserts: in PowerShell 7 and 5.1 with Brindle's script loaded, copy_last_command puts the typed line (with `;`) on the Windows clipboard, which the shell reads back with `Get-Clipboard` (`clip=[...]`), with no wait timeouts.
- Verdict: KEEP
- Why: a real shell's script (OSC 633 E as real PowerShell reports the line) and the OS clipboard, read by another program (`Get-Clipboard`) after Brindle writes it.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 3f0541d31a01

### windows-dump-when
- Asserts: `--dump-when` on Windows ends the run as soon as `dumped-4` shows, well before its 30 s deadline, with no wait left pending or timed out and a `: matched` note in the log.
- Verdict: KEEP
- Why: the debug hooks themselves (`--wait-for`/`--dump-when` and their backoff timers), run on the Windows message pump, which must still deliver their timers and the quit.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 17322f722620

### windows-caption
- Asserts: `WM_NCHITTEST` at the close, max, min, empty-strip, tab and new-tab points answers HTCLOSE, HTMAXBUTTON, HTMINBUTTON, HTCAPTION, HTCLIENT and HTCLIENT at the window's real scale. A caption double-click maximizes the window and a press on maximize restores it.
- Verdict: KEEP
- Why: the real window manager. The hit-test codes, the measured layout at the real DPI scale, and Windows acting on the caption only when GPUI leaves the press unhandled.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 25c22e348b8a

### windows-tab-menu-background
- Asserts: with the second of two tabs active, a right-click on the first tab's face opens the first tab's menu (`Rename Tab|[Move Tab Left]|Move Tab Right|-|Close Tab`) and leaves the second tab active.
- Verdict: MOVE
- Why: the right-click is a client-area `WM_RBUTTONDOWN`/`UP`, not a caption message, so what it checks is GPUI's hit test reaching the tab face, then TabList's secondary press, then `open_tab_menu_at` for the clicked tab without activating it. A windowless test can make the same press with `simulate_mouse_down(MouseButton::Right)` at the tab's drawn bounds, as `src/zone_view.rs` tests already do for other elements. `ui/src/components/tabs.rs::presses_by_button` covers only the button decision. No other Windows case right-clicks a tab, and on Linux it is a manual check.
- Lower tier: a `src/workspace.rs` test window with two message-terminal tabs, the second active: right-press at the first tab's face from `debug_bounds`, then assert the active tab is still the second and the open menu's rows are the first tab's (Move Tab Left disabled).
- Harness: workspace-terminal
- Join held by: n/a
- Confidence: medium
- Hash: 12ebf2594205

### windows-zones
- Asserts: split right, split down, focus left gives `count=3 active=1` with the three rects, and session.toml records the split and active leaf; a relaunch restores the same three zones, active 1, the screen reattached, and the palette lists Split Terminal Right and Close Zone with keys; split then close_zone leaves no zones line.
- Verdict: MOVE
- Why: Judges: A SPLIT, B MOVE. A keeps the split and restore runs for "more than one launch with the ConPTY sessions kept detached and reattached". That chain on Windows is held by staying cases: local-server-layout (Windows too) splits, quits with both zones' sessions detached, relaunches and gets the split back reattached (`count=2 active=2`, `right-6` on screen), and local-server-reattach-quit restores a recorded tab from session.toml and reattaches it. What this case adds is platform-free: the nested 3-zone tree with a non-default active leaf going through session.toml (`src/session.rs::zone_tree_round_trip_and_fallbacks`, a nested tree, runs on Windows), its rects (`src/zone_tree.rs::tree_split_remove_and_rects`), `ZoneTreeView::from_restored` describing it, the palette rows, and close_zone's removal. A zone-tree test restoring that tree and a Workspace test that splits and closes would fail for the same regressions.
- Lower tier: view integration, `src/zone_view.rs` (zone-tree harness): restore the nested 3-zone tree with z1 active and assert the zone list (rects, active). `src/workspace.rs`: split right, split down, focus left, close_zone, and the palette rows with their keys (as palette-lists-for-tab moves).
- Harness: zone-tree, workspace-session, workspace-terminal
- Join held by: n/a
- Confidence: medium
- Hash: 9f5e709b801a

### windows-elevated-instances
- Asserts: an elevated and an unelevated Brindle with no state dir run at once, each an instance with its own session.toml. The elevated one's `state-elevated` is protected for Administrators and SYSTEM, and a planted unprotected one is set aside with its file. The unelevated window shows its tab with no config line and no badge.
- Verdict: KEEP
- Why: more than one Brindle process at once with different tokens (each must win its own session lock), plus the OS's ACLs on the real state directory as an elevated process makes it. Neither half can be had in one test process.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 54c68efcff7b

### windows-elevation-badge
- Asserts: on an elevated runner the tab whose program runs elevated shows `tab=1 kind=privileged label="Administrator" draw=icon`; unelevated, no badge (and the elevated half skips).
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. Token reading is tested against real processes on Windows (`src/terminal/process.rs::reads_this_processes_elevation`), detection with elevation in `src/terminal/process.rs::detection_names_the_newest_descendant_and_reads_its_elevation`, and the badge from an elevation in `src/terminal/mod.rs::a_detected_elevation_badges_a_terminal_over_its_context`. The missing join is the title tick reading a real session's program and setting the tab's badge, which a Workspace test with a real local session makes; on the elevated CI runner the test process, its core and holder, and so the program, are elevated as Brindle's are. A's "no lower test reads a real elevated process" is a test not written yet. No staying Windows case shows the badge (windows-elevated-instances checks only its absence).
- Lower tier: view integration, `src/workspace.rs` tests (Windows): a Workspace with a real local pwsh session on a real core; after a title tick, assert the tab's badge line (privileged, Administrator) when elevated and none otherwise.
- Harness: workspace-session, client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 7ff732b1e684

### windows-agent-batch-hint
- Asserts: an agent profile whose command `my-agent` is a `.cmd` on the profile's PATH isn't started: the zone reads `state=not-started` with the server's cause naming the file and `cmd /c my-agent`, the prompt is disabled, and no session is left listed.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. Both judges agree the parts are tested and the join is run by no other staying Windows case: the holder's refusal `remote-agent/tests/holder.rs::a_bare_name_that_is_a_batch_file_fails_with_how_to_run_it` (Windows, the message names the file and `cmd /c`), and the zone's rendering of a `StartFailure::Refused` in `src/agent/view/tests.rs::the_alert_shows_a_batch_files_form_and_the_banner_the_reconnect`. A's KEEP rests on the join being composed nowhere below, which is the client-real-core harness the brief says to name rather than keep for. The Windows agent path itself stays held by windows-agent-prompt-stdin and windows-agent-attach.
- Lower tier: a `src/server/client` test against a real `brindle-remote` on Windows: start an agent whose command is a batch file on the request's PATH (built as `agent::spawn` builds it from a profile), assert `StartFailure::Refused` with the hint and an empty listing; then the zone's dump line from that failure in the view fixture.
- Harness: client-real-core, view-fixture
- Join held by: n/a
- Confidence: medium
- Hash: 207b40b8d9fa

### windows-agent-prompt-stdin
- Asserts: `brindle agent Fake -p -` takes its first prompt from standard input handed to the GUI binary as a file handle and through cmd's `<` (line ending dropped; the turn is answered `Hello!`). With no standard input handle at all it exits 2 at once, saying `brindle: -p - needs a file or pipe on standard input`.
- Verdict: KEEP
- Why: the OS and `main.rs`'s arguments. The standard input handles a GUI-subsystem `brindle.exe` gets from `CreateProcessW` and from cmd's redirection (and none at all) exist only for the real binary started by another program, and the exit status is the process's.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: high
- Hash: 70d2c0d523d5

### windows-agent-markdown
- Asserts: an agent answer in Markdown is shown as parts `code`, `list` and `paragraph`. Its links are planned as Windows plans them: `file:///C:/x` gets `confirm` and `file:///etc/hosts` gets `refuse:no-drive`.
- Verdict: PARTS
- Why: the parts and link lines come from the zone model fed the agent's message, with the plan from `links::plan_here`, which the dump hook passes. The model's dump of parts and links (with the Windows plan refusing a driveless file link) is tested. So are the kind words for an unlabelled fence and a list, and that `plan_here` on Windows refuses `file:///etc/hosts`. The path from the fake agent through the holder's pipes, core and client to the zone is the same event kind (an agent message) with different content, which a staying Windows case runs.
- Lower tier: `src/agent/model/dump.rs::the_dump_shows_each_part_and_link`, `src/agent/markdown.rs::the_dumps_kind_words`, `src/agent/markdown.rs::link_actions_follow_the_terminals_plan`, `src/links.rs::plan_here_plans_for_this_machine`
- Harness: n/a
- Join held by: windows-agent-prompt-stdin (a fake agent's message answered through the holder's pipe session on Windows, to the zone's entries in the dump)
- Confidence: medium
- Hash: 960101d44486

### windows-agent-attach
- Asserts: from a pwsh tab with Brindle's script loaded, send_last_output_to_agent attaches `w-2`, and Attach File… adds `C:/Temp/notes.md`. The agent receives one resource_link `file:///C:/Temp/notes.md` and one embedded resource with text `w-2`, whose `file:///` URI names a kept file under the case's server cache directory holding `w-2`.
- Verdict: KEEP
- Why: a real shell's script. The attached text is the "last output" the real PowerShell integration marks. The drive-letter URIs are unit-tested (`remote-agent/src/acp/uri.rs`), but they ride on the same run, which must stay for the script-driven attachment.
- Lower tier: none
- Harness: n/a
- Join held by: n/a
- Confidence: medium
- Hash: 0ad2e0633b39

### windows-agent-continue
- Asserts: an agent that offered resume exits after a turn; Tab then enter continues it: the new agent is a holder's child, is sent `session/resume` of `s1` and no `session/new`, the earlier turn shows once with the restart notice, the session is open, and `again` reaches only the new agent.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The server's continue by resume runs on Windows in `remote-agent/tests/agents.rs::an_exit_is_kept_for_its_conversation_and_continued_by_resume` (methods `initialize`, `session/resume` with `s1`, the restart notice, prompts to the new agent only); the zone's restart call and the events back in `src/agent/tests.rs::a_restart_sends_agent_restart_and_the_agent_comes_back_on_the_same_session`; the button one Tab away and enter in `src/agent/view/tests.rs::the_continue_button_and_agent_continue_restart_the_agent`. The join (Brindle's client sending `AGENT_RESTART` to a real Windows core) is client-real-core; the holder-parent check is a process listing a real-process test can add. A's reasons are both of those, neither inherently e2e.
- Lower tier: client-real-core on Windows: restart an exited agent session from Brindle's client and assert the notice, `conversation s1`, and a prompt answered only by the new agent; extend the agents.rs test to assert the continued agent's parent is a holder.
- Harness: client-real-core, real-process
- Join held by: n/a
- Confidence: medium
- Hash: bd0e365d75e2

### windows-agent-login
- Asserts: a login at start offers two methods; the first chosen by keys shows logging in; Cancel login sends `$/cancel_request` and the late answer starts nothing; the second method logs in (`oauth-personal`, `api-key`, two `session/new`); the `-p` prompt is then sent once and answered.
- Verdict: MOVE
- Why: Judges: A KEEP, B MOVE. The core and agent side runs on Windows in `remote-agent/tests/agents.rs::a_cancelled_login_sends_cancel_request_and_ignores_the_late_answer` (the cancel, the ignored late answer, the second login, the method order). The keys and buttons are `src/agent/view/tests.rs::the_login_questionnaire_chooses_then_logs_in_and_cancel_login`. The join is login and cancel requests from Brindle's client through a real core, the client-real-core harness; nothing needs a window or another launch. A's "the Windows holder of the login-at-start join" is a variant of the Windows agent path, which stays held by windows-agent-prompt-stdin and windows-agent-attach.
- Lower tier: client-real-core on Windows with the scripted fake agent: login, cancel, login with the other method, asserting the zone's states and that the held first prompt goes once.
- Harness: client-real-core
- Join held by: n/a
- Confidence: medium
- Hash: 22368d5395dd

### windows-agent-login-withheld
- Asserts: for a profile run through `cmd /c`, the agent's terminal login method is shown withheld ("the login can't be run through `cmd /c`") with no args. A tab from the prompt doesn't reach it, the prompt stays disabled, no login zone opens, and no `authenticate` is sent.
- Verdict: MOVE
- Why: the withholding is a pure decision on the profile's command: `src/agent/login.rs::each_kind_offers_what_it_is`, and in the model with the dump line and the disabled prompt, `src/agent/model/login.rs::a_withheld_method_is_shown_but_not_offered`. Not tested: the view keeping a withheld-only group out of the tab order, and the profile's `cmd /c` command reaching the zone's `AgentCommand`, which `Agent::spawn` sets. The view fixture can test the first (tab from the prompt, focus stop, no Login call). The second needs an agent zone built from a profile.
- Lower tier: `src/agent/view/tests.rs`: a fixture whose command is `cmd /c …`, fed LoginRequired with one terminal method; press tab, assert the focus stop isn't `login:cli-login`, no calls, and the prompt disabled. A Workspace agent-zone test that the profile's command sets the zone's command.
- Harness: view-fixture, workspace-agent
- Join held by: n/a
- Confidence: medium
- Hash: 8db42964e4b0
