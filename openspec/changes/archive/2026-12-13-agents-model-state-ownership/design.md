# Design

## Context

See proposal.md, "Why". The state as of `origin/main` at `09a38877`, re-read in task 1.1 at `4354450f` (after `agents-air-codex`, `agents-usage-codex`, `agents-usage-copilot`, `agents-form-elicitation`, `agents-usage-ledger` and `agents-reducer-phase-flags` merged):

- `ChatModel` (`src/agent/model/mod.rs`) has 67 private fields: the 61 counted at `09a38877`, `commentary_steps` (`agents-air-codex`), and `drafts`, `previews`, `reply_refusals`, `agent_turn` and `agent_turn_end` (`agents-form-elicitation`). `agents-usage-codex`, `agents-usage-copilot`, `agents-usage-ledger` and `agents-reducer-phase-flags` added none. Its 27 child modules (`question.rs`, from `agents-form-elicitation`, is the new one, and already in `PURE_MODULES`) are `impl ChatModel` blocks plus free functions; as children of `model/` they reach every field (`agents-module-structure` decision 21).
- Who touches which field, from a count of `self.<field>` in each module's production code (test modules left out):

| Field(s) | Read in | Written in |
|---|---|---|
| `phase` | 15 modules | `phase.rs` (life events), `change.rs` (`absorb`), `ledger.rs` (a refused restart) |
| `link`, `life`, `handle` | 8–10 modules each | `phase.rs`, `mod.rs` (`set_link`, `session_running`) |
| `turn`, `activity`, `slot` | `attention`, `blocks`, `dump`, `queue`, `prompt`, `ledger` | `change.rs` (`absorb`) only |
| `conversation`, `agent_name` | `recovery`, `usage`, `limits`, `options`, `choosing`, `dump`, `mod` | `change.rs`, `choosing.rs` (`forget_conversation`) |
| `entries`, `rendered`, `texts`, `blocks`, `facts`, `undrawn`, `drawn_tail`, `toggled`, `auto_open`, `steps`, `step_heads`, `steps_live`, `steps_toggled`, `render_failed`, `stats` | mostly `change.rs` and `blocks.rs`; `entries` and `facts` also by `attention`, `ledger`, `dump`, `attach`, `notices`, `failure` | `change.rs`, `blocks.rs`, `phase.rs` (`respawning` clears the toggles), `plan.rs` (`render_failed`) |
| `rows`, `fetched` (attachment rows) | `attach.rs` (`row_state`, which the view draws under a user entry; a row's change marks its entry undrawn) | `attach.rs`, `change.rs` (`trim`), `phase.rs` (`respawning`) |
| `pending` | `ledger`, `paging`, `choosing`, `login`, `attach` | `ledger.rs` (`sent`, `replied`), `paging.rs` (`fetch`), `choosing.rs`, `attach.rs`, `phase.rs` (`restarting`), `change.rs` (a reset drops fetches) |
| `uncertain` | `ledger.rs` | `ledger.rs`, `phase.rs` (`nothing_will_replay`), `change.rs` (a reset settles it) |
| `window`, `paging` | `paging.rs`, `ledger.rs` (`taken`) | `paging.rs` (`follow_window`, `fetched`) |
| `login_note`, `terminal_login`, `command` | `login.rs`, `dump.rs`, `phase.rs` | `login.rs`, `ledger.rs`, `mod.rs` (`finish` forgets both) |
| `attached`, `next_draft`, `sending` | `attach.rs`, `ledger.rs`, `phase.rs` | `attach.rs`, `ledger.rs` (a sent prompt takes them), `phase.rs` |
| `refusal` | `mod`, `dump` | nine modules |
| `choosing` (`Choosing`, with `pub(super)` fields) | `choosing`, `ledger`, `mod`, `recovery` | `choosing.rs`, `mod.rs` (`finish`), `ledger.rs` |
| `commentary_steps` (added by `agents-air-codex`) | `blocks.rs` (the step groups, a commentary's draw), `dump.rs` | `blocks.rs` (`take_steps`, `refresh_steps_but`) |
| `agent_turn`, `agent_turn_end` (added by `agents-form-elicitation`) | `attention` (`working_row`, `activity`), `queue`, `dump`, `mod` (`turn_running`) | `change.rs` (`absorb`, from the `SessionCopy`) only |
| `drafts`, `previews`, `reply_refusals` (added by `agents-form-elicitation`) | `question.rs` only | `question.rs` only (`follow_drafts` drops all three together for a question no longer waiting) |

- Five model files are missing from `tests/architecture.rs`'s `PURE_MODULES` and from `functional-core-imperative-shell.md`'s "Whole pure modules" table: `change.rs`, `facts.rs`, `steps.rs`, `notices.rs` and `harness.rs`. `the_pure_modules_read_nothing_ambient` doesn't walk them today.
- `agents-absorb-cost`'s protocol is the one cross-cutting flow: `copy_changes` (first half, under `AgentShared`'s lock, reads the list to size copies), `absorb` (second half: applies entry copies, then the `SessionCopy`, slot, lists, plans and window, then `finish`), `draw(Due)` (renders marked entries). `life_event` draws first, changes the session, refreshes rows, failures and steps, then `finish`.

Constraints: no behaviour, dump, wire or state change (proposal); GPUI-free model (`fcis R1`, `R5`); `Cargo.lock` untouched; the repository is not rustfmt-formatted, so no `cargo fmt`.

## Goals / Non-Goals

**Goals:**
- Each concern with an invariant of its own is a type with private fields (`types R11`), whose methods are the only writers of those fields.
- The facts most concerns read are one value passed by reference, written in one place.
- `finish` composes each concern's part of `Absorbed`.
- Every model file is a checked pure module.

**Non-Goals:**
- `d.md` observation 2 (one fold owned by the UI thread): the model keeps mirroring the transcript's turn, slot and phase through `ChangeCopy`.
- Changing `ChatModel`'s public methods, `Absorbed`, `ChangeCopy`'s public shape, the dump's text or any `pub use` path the view or the entity names.
- Splitting the prompt input's completion (`draft`, `completion`, `dismissed`, `mentions`) or the attachment sheet: they read across concerns (commands, options, phase, entries) and have no two-field invariant that broke; a later change can take them if one appears (`types R12`).
- New tests of behaviour: the existing tests are the pin.

## Layers

All of it is pure code in `brindle`, `src/agent/model/` (`fcis R1`, `R5`): GPUI-free models and functions. No entity, thread, loop handler or seam changes; no crate reference changes (`ports R1`–`R3`). `src/agent/mod.rs` (the `Agent` entity), `src/agent/view/` and `src/agent/tests.rs` call the same `ChatModel` methods. No wire message, config key or state file changes (`process R4`–`R6`, `R15` don't apply), nothing in the terminal server changes, and nothing a person sees changes, so there is no design-system table.

## Decisions

### 1. The shared facts are one `Session`, owned by `ChatModel` (proposal question 1; `types R1`, `R11`)

`model/phase.rs` gains:

```rust
pub(super) struct Session {
    phase: AgentPhase,
    link: Link,
    life: SessionLife,
    handle: SessionHandle,
    turn: TurnState,
    activity: Activity,
    slot: Slot,
    /// The conversation as the zone last knew it (kept while a new
    /// session's transcript has none yet).
    conversation: Option<Conversation>,
    /// The agent's name from the last `Ready` that gave one.
    agent_name: Option<String>,
    /// The agent's own turn and how it last ended (task 1.1: added by
    /// `agents-form-elicitation`, mirrored from the transcript as `turn`
    /// is, and read with it by `turn_running`, the working row and the
    /// activity; the end must agree with the turn it follows).
    agent_turn: AgentTurn,
    agent_turn_end: Option<AgentTurnEnd>,
}
```

with readers for each field and writers named for the event that changes them: `apply(SessionCopy) -> Moved { turn: bool, activity: bool }` (what `absorb` does today with the copy, including the `Ready` name, keeping a missing conversation, and the agent's own turn and its end), `set_link`, `set_life`, `set_phase` (the life events), `set_handle`, `set_slot`, `forget_conversation`. `running(&TurnState)` and `agent_ready` become `Session` methods beside their free forms, which stay for the existing tests. `SessionHandle` moves from `mod.rs` to `phase.rs` beside `Link` and `SessionLife`; `mod.rs` re-exports it so its path doesn't change.

Concern methods that read the facts take `&Session`; the free functions that already take parts (`queue_row(slot, phase, life)`, `prompt_status`, `shown_suggestion`, `settles_clear`) keep their arguments, so their tests don't move. Only `ChatModel` holds a `&mut Session`, so only it writes the facts.

*Rejected:* one concern owns each fact and exposes readers. The phase is written by `absorb` and by every life event (`not_started`, `ended`, `lost`, `broken`, `restarting`, `respawning`), the slot by `absorb` and by `unqueue`; no concern is the natural owner, and readers on an owner would make every concern depend on that one. *Rejected:* copying the facts into each concern (the mirror `d.md` observation 2 already counts as one too many).

### 2. Where the cut pays (proposal question 2; `types R10`–`R12`)

The rule: a concern becomes a type when two or more of its fields must agree, or it has a protocol of its own; otherwise its fields stay on `ChatModel` and its code stays `impl ChatModel` methods over `&self`. `agents-client-state-fixes`' three findings were all two fields of one concern disagreeing, and each type below holds such a pair.

| Type | Module | Fields it takes from `ChatModel` | The invariant it holds |
|---|---|---|---|
| `ChatList` | `model/list/mod.rs` (decision 3) | `entries`, `rendered`, `render_failed`, `stats`, `blocks`, `toggled`, `auto_open`, `steps`, `step_heads`, `steps_live`, `commentary_steps` (task 1.1: the commentary drawn as steps, which the step groups take and refresh with `steps`), `steps_toggled`, `texts`, `facts`, `undrawn`, `drawn_tail`, `rows`, `fetched` | every per-entry map holds only held ids (a trim, a reset and a new log drop them together); `rendered`, `texts`, `facts` and `blocks` follow `entries` through `undrawn` (`agents-absorb-cost` decisions 3, 4, 7); `fetched` holds only rows that are `Loading` |
| `Ledger` | `ledger.rs` | `pending`, `uncertain` | each request id is answered once; a reset drops fetches; an uncertain prompt is settled exactly once (by the replay, or by `nothing_will_replay`) |
| `Pages` | `paging.rs` | `window`, `paging` (the `Paging` enum stays, as the struct's `before`) | the paging count follows the window; `Earlier::Loading` is derived from the ledger, never stored (`agents-client-state-fixes` decision 7) |
| `Login` | `login.rs` | `command`, `login_note`, `terminal_login` | the note and the terminal login are forgotten together when the agent no longer needs a login (`finish`) |
| `Choosing` | `choosing.rs` | (already a type) | its `pub(super)` fields `started`, `launch` and `note` become private behind `conversation_started()`, `take_launch(&Session, replayed, running)` and `set_note`; `finish`'s choosing block moves into `take_launch` |
| `Outbox` | `attach.rs` | `attached`, `next_draft`, `sending` | each `DraftKey` is given once; a send in progress holds the prompt's attachments until its uploads end or fail; a sent prompt takes them |
| `Questions` (task 1.1) | `question.rs` | `drafts`, `previews`, `reply_refusals` (added by `agents-form-elicitation`) | a question's previews and its refusal exist only beside its draft, and all three follow the waiting questions together (`follow`): one that got its outcome or went with a trim takes all three |

What stays on `ChatModel`, and why:
- `early` (`Early`): already one enum with its invariant (`agents-client-state-fixes` decision 3); a wrapper would add nothing (`types R12`).
- `refusal`: the one line beside the input, written by nine concerns as their outcome; a setter on a type would be the same write.
- `queue`, `seen`, `profile`, `note`, `endpoint_note`, `directory`, `transcript`, `details`, `start`, `starting_options`, `commands`, `options`, `plans`, `draft`, `completion`, `dismissed`, `mentions`, `sheet`, `clears`, `clear`, `suggestion`, `suggestions`: single values, settings or already-typed state (`Plans`, `Mentions`, `ZoneSheet`, `ClearProgress`) with no second field to agree with.
- `attention.rs`, `recovery.rs`, `queue.rs`, `dump.rs`, `failure.rs`, `suggestion.rs`, `usage.rs`, `limits.rs`, `options.rs`, `mention.rs`, `startup.rs`, `notices.rs`, `sheet.rs`, `plan.rs`: functions over shared facts and the types above; they stay `impl ChatModel` methods, reading through `self.session`, `self.list` and the others' readers.

The other concerns reach a type only through its methods: `choosing.rs`, `login.rs`, `paging.rs` and `attach.rs` call `self.ledger.sent(id, Sent::…)`, `self.ledger.take(id)` and `self.ledger.holds(|sent| …)` instead of the map; `attach.rs` marks a user entry through `self.list.mark_changed(id)`; `sheet.rs` steps over `self.list.entries()`; `ledger::taken` reads `self.list.entries()`, `self.pages.window()` and `self.session.slot()`.

Placing the fields task 1.1 found, by the rule above: `commentary_steps` joins `ChatList` (per-entry, refreshed with the step groups and dropped with them); `agent_turn` and `agent_turn_end` join `Session` (a mirrored fact like `turn`, written only by `apply`, the end agreeing with the turn it follows); `drafts`, `previews` and `reply_refusals` are three per-entry maps that must agree, so they become the `Questions` type in `question.rs` (tasks 7.3 and 7.4) rather than `ChatList` fields, since only `question.rs` reads them and they follow the waiting questions, not every held entry.

`ChatModel`'s public methods, `Absorbed`, `ChangeCopy`, `Copied` and every `pub use` keep their names and paths, so nothing outside `model/` changes except where a test names a field.

### 3. The list is the directory `model/list/` (`types R11`; `agents-module-structure` decision 21)

`ChatList`'s methods are spread over four of today's files: `change.rs` (`copy_entry`, `apply_copy`, `trim`, `draw` and the render and redraw helpers, `Undrawn`, `Mark`, `Due`), `blocks.rs` (drawing an entry, the tool rows, the toggles, the copy actions), `steps.rs` (the step groups) and `facts.rs`. For them to reach `ChatList`'s fields while the rest of `model/` can't, they become children of the module that defines it:

```
src/agent/model/list/mod.rs      ChatList, its constructor, readers, trim, reset, new_log
src/agent/model/list/change.rs   the list's halves of the change protocol, draw
src/agent/model/list/blocks.rs   (moved whole, then rewritten to impl ChatList)
src/agent/model/list/steps.rs    (moved whole)
src/agent/model/list/facts.rs    (moved whole)
```

`model/change.rs` keeps what composes: `ChangeCopy`, `SessionCopy`, `ChatModel::copy_changes` (which asks `self.list.copy_entries(transcript, &changes)` for the entry copies and copies the session facts itself) and `ChatModel::absorb`. `Copied` moves to `list/change.rs` and is re-exported. `model/mod.rs` re-exports `list::blocks::{Block, BlockBody, …}` and `list::change::Due` where it re-exports them today.

The list's protocol, with `&Session` where it reads the facts:
- `ChatList::copy_entries(&self, &Transcript, &Changes) -> Vec<(EntryId, Copied)>`: today's entry half of `copy_changes`.
- `ChatList::absorb(&mut self, changes: &Changes, entries, &mut Ledger) -> Absorbing { splices, last_user_moved: bool }`: today's reset/trim/apply branch of `absorb` (the reset's "a fetch in flight belongs to the copy that is gone" goes through the ledger argument).
- `ChatList::turn_moved(&mut self)`: marks the unfinished rows, as `absorb` does when the turn or the latest user message moved.
- `ChatList::draw(&mut self, due: Due, &Session) -> Vec<Splice>`, and `after_life_event(&mut self, &Session, ZoneNow) -> Vec<Splice>` (today's `refresh_rows(Rows::All)`, `refresh_failures`, `refresh_steps` and `working`).
- `ChatList::new_log(&mut self)`: what `respawning` clears (toggles, rows, fetched; `agents-client-state-fixes`).

`ChatModel::absorb` becomes the composition, in today's order: the list's half, then `self.session.apply(copy)` (and `turn_moved` when the turn moved), the clear's settling, the completion refresh, the slot, the lists, the plans, `self.pages.follow(window, …)`, the uncertain prompt's settling, `finish`.

*Rejected:* `ChatList` in `blocks.rs` with `pub(super)` fields, which would let every model module write them again (what this change removes); one flat `list.rs` of about 3,500 lines.

### 4. The pure-module check covers every model file (`fcis R8`; `ports R15`)

`PURE_MODULES` and fcis's "Whole pure modules" table list `src/agent/model/{mod,phase,ledger,queue,prompt,startup,login,recovery,sheet,choosing,paging,attention,dump,options,attach,mention,failure,suggestion,usage,limits,plan,change,notices,harness}.rs` and `src/agent/model/list/{mod,change,blocks,steps,facts}.rs`, in one commit with the move (`the_pure_module_list_matches_the_fcis_table` compares them). This also closes today's gap: `change.rs`, `facts.rs`, `steps.rs`, `notices.rs` and `harness.rs` aren't walked by `the_pure_modules_read_nothing_ambient`. If the walk finds an ambient read in them, it is fixed in the same group, not exempted. The bands check (`app_modules_stay_in_their_bands`, `APP_BANDS`) bands `brindle`'s top-level modules only (`agent` is band 4), so `model/list/` needs no change there.

### 5. The dump stays one reader of the whole model (proposal question 3)

`describe`, `wait_text` and `lines` stay `impl ChatModel` methods in `dump.rs`, reading `self.session`, `self.list.entries()`, `self.list.rendered(id)`, `self.login.note()`, `self.ledger`, and the fields left on `ChatModel`. Each concern does not get its own `lines`: the dump's line order interleaves concerns (the `--- agent` line alone reads the phase, the login, the queue, the refusal and the settings), `docs/reference/debug-hooks.md` documents that order, and the e2e cases match it. `part_lines` reads only the renders and moves to `ChatList::part_lines(id, plan)`, which `lines` calls.

### 6. Tests (proposal question 4; `fcis R8`; `testing R1`, `R15`)

- Every existing model test, and `src/agent/tests.rs`, stays as it is and passes unchanged between groups: they drive the public methods through the test `Zone`, and they are the evidence that behaviour didn't change. A test that reads a private field (`harness.rs` reads `model.entries`, `rendered` and `blocks`) reads it through the owning type's reader.
- Each new type gets unit tests in its own file's `mod tests` that build only it, for the invariant decision 2 names: `ChatList` (a trim drops every per-entry map's ids through it; a new log clears toggles and rows; `fetched` drops with its row), `Ledger` (an answer takes its id once; a reset's `forget_fetches`; `holds`), `Pages` (`earlier` with and without a fetch held), `Login` (`forget` drops note and terminal login together), `Outbox` (keys are never reused; a sent prompt empties it), `Session` (`apply` reports what moved and keeps a missing conversation).
- The test `Zone` keeps building a whole `ChatModel` with an `AgentShared`: the cross-concern tests need it.
- The e2e agent cases (`tests/e2e/cases/agent*.rs`) run once at the end as the integration check (dump text and real sessions), under `scripts/with-xvfb` in a `systemd-run --user --scope`.

### 7. Order with the open agent changes (proposal question 5)

- After `agents-air-codex` and `agents-usage-codex`, which are implemented and touch `dump.rs` and nearby: task 1.1 rebases on `main` with them merged and re-reads the model files, refreshing decision 2's table.
- `agents-usage-copilot` changes `usage.rs`'s functions and `dump.rs`'s `usage_line`, which don't move; whichever lands second rebases with small conflicts at most.
- Before `agents-chat-selection` is designed: its conversation-wide selection is per-entry state that belongs in `ChatList` (trimmed and reset with the entries), so its design should start from this shape.
- Each group below lands as its own commit with every test passing, so a concurrent change rebases onto one concern at a time.

### 8. No spec delta

No behaviour changes, so the change declares no spec and keeps `skip_specs: true` in `.openspec.yaml`, as `agents-module-structure` did.

### Rules relied on

`fcis R1`, `R5` (GPUI-free model), `R8` (tests in the file); `types R1` (one enum per exclusive state; `Paging`, `Early`), `R10` (derived state named for what refreshes it; `Undrawn`, `Earlier`), `R11` (private fields behind methods; the point of the change), `R12` (no wrapper without a meaning: why `Early`, `refusal` and the completion stay); `ports R15` (the bands check); `testing R1` (the layer of each test). No exception is needed.

## Risks / Trade-offs

- [A large diff collides with an agent change in flight] → one commit per concern (groups 2–7), landed when no agent change touches `model/`; task 1.1 checks.
- [Borrowing: a list method needs `&mut self.list` and `&self.session` at once] → they are disjoint fields of `ChatModel`, so split borrows compile; a method that needs the whole model stays on `ChatModel`.
- [A concern's method needs a fact the design didn't pass] → pass it as an argument (a plain value or `&Session`), never widen a field's visibility; record the case in the design's As built notes.
- [The dump changes by accident when a reader is rewritten] → the dump tests in `dump.rs` and the e2e agent cases compare its text; group 8 runs them.
- [`PURE_MODULES` now walks five files it skipped, and finds an ambient read] → fixed in group 2 by passing the value in (`fcis R2`, `R3`), never exempted.
- [More indirection: `self.session.phase()` for `self.phase`] → accepted; the readers are inline and the compiler now checks who writes.

## Migration Plan

Code-only and internal: no state, wire or config migration, nothing to roll back beyond reverting the commits. Each group is one commit that compiles, passes `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`, so the work can stop after any group.

`docs/code-map.md`'s agent entry (its `ChatModel` paragraphs) is updated in each group for the concern that group moves, and `docs/architecture/functional-core-imperative-shell.md`'s table with `tests/architecture.rs` in group 2.

## Open Questions

None that changes the approach or the tasks. The exact reader names (`entries()`, `holds`, `take_launch`) are the implementer's within decision 2's types.

## As built

- Group 2: `harness.rs` is not in `PURE_MODULES` or fcis's table. It is the test `Zone`, declared `#[cfg(test)] mod harness;`, so it has no production code, and `the_neutral_code_is_never_gated` requires every whole pure module to be declared by a production `mod` line. The ambient-read walk found nothing in `change.rs`, `facts.rs`, `steps.rs` or `notices.rs`.
- Group 3: `Moved` carries only `turn`: what `absorb` does when the activity changes reads the derived `ChatModel::activity()`, not the copied one, so an `activity` flag would have no reader. Task 3.1's first test is `applying_a_session_copy_says_whether_the_turn_moved` accordingly. A respawn writes the phase, life, link, turn, slot and handle at once, through one more writer, `start_over`; a test that builds a phase and a turn the events wouldn't uses the test-only `set_turn`. The clear's settling reads the phase before the copy moves it, so `absorb` checks it against the copy's agent (`SessionCopy`'s fields are `pub(super)` now) before `Session::apply`. `turn_running` is a `Session` method; `agent_ready` stays the free function `zone_now` calls, since nothing else would call a method form. `mod.rs` keeps `Activity`, `AgentTurn`, `Conversation`, `Slot` and `SessionLife` imported for the tests' `super::*`.
- Group 4.1: for `model/change.rs` to compose without naming `Undrawn`'s fields, the move already splits `copy_changes` and `absorb` at the list's halves (`copy_entries`, `take_entries`, `turn_moved`, still `impl ChatModel` until 4.2). `change.rs`'s tests move with the list's code, except `a_prediction_shows_after_the_turn_and_a_reload_hides_it`, which is the composition's. The moved files' `pub(super)` items are `pub(in crate::agent::model)`.
- Group 4.2: the list's draw reads more of the zone than the session: the working row needs the profile's name, the tail the start's steps, and every entry's draw the notice setting and toggle. So `draw`, `after_life_event`, `new_log`, the toggles and the redraws take a `list::Context` (the session, the profile, the start, `transcript` and `details`), which `ChatModel::list_in_context` builds for each call and which is never kept; `working_row`, `notice_hidden` and `startup_rows` became free functions the context and the model share. `after_life_event` takes the rows to check, since the draw ends with it for the rows it marked. `new_log` returns the respawn's splices in `respawning`'s order (rows, thoughts, steps, working row; no failure alerts), so the respawn draws as before. `ChatList::absorb(&Changes, entries) -> Absorbing` has no ledger argument until group 5: the reset's fetch drop stays in `ChatModel::absorb`. The sheet's check moved from the trim to `ChatModel::absorb`, after the list's half and only for a trim (as before, a reset doesn't close it): closing it marks rows, which commutes with the copies' marks. `attach.rs` keeps the rows' state machine and writes through `set_row` (which drops a row's bytes unless it is loading), `close_row`, `close_rows`, `fetch`, `take_fetched`, `drop_fetched` and `mark_changed`; `open_attachment` moved to `attach.rs`, beside `open_row`. A plan's render failure goes through `first_render_failure`. The public calls the view makes stay on `ChatModel`, each a line in `list/mod.rs` calling the list. The grep check's two hits outside `list/` are other types' own: `ChangeCopy::copied`'s `self.entries` and `RenderStats::rendered`.
- Group 5: `Ledger` adds `get` (an attachment read's row, while it waits), `uncertain` (whether a lost prompt waits, for `in_flight`) and `forget` (a respawn's clear) to the design's methods. The reset's `forget_fetches` is called by `ChatModel::absorb` beside `ChatList::absorb`, which takes no ledger (group 4.2). `Pages::failed` is a fetch that couldn't go; `Pages::fetched` takes the reply's outcome. The `self.pending` grep's hits outside `ledger.rs` are `Facts`' own pending requests in `list/facts.rs`.
- Group 6: `Login` adds `end_terminal() -> bool` (a cancel's and a terminal login's end, which take it) beside the design's methods; `start_terminal` clears the note as `choose_login` did. `Choosing` adds `relaunch` (a list asked for at launch that came back as "starting", `ledger.rs`), `still_started` (the reader `started_choosing` and `keeps_session` use), a private `started` constructor and `note` reader; `take_launch` also runs `conversation_started` on a ready agent, so `finish`'s two choosing blocks are one call in the same order. `is_choosing` reads a free `choosing_now(&Session)` the method shares.
- Group 7: `Outbox`'s methods are `attachments`, `push` (the next key), `pop`, `remove` and `clear` (each nothing while a send holds the attachments), `prompt_taken`, `begin`, `sending`, `sending_mut` and `end_send`; `ChatModel::attach` keeps its limits and calls `push`. `Questions::follow` takes the waiting questions with each one's held form (none when the held entry isn't a question), so it builds only from its argument; `refuse` keeps a refusal only beside a draft, which `reply_refused` already checks through `waiting`. `Questions::is_empty` is test-only. Two existing tests that named a moved field changed: `question.rs`' trim check reads `questions.is_empty()`, and its refusal check reads `questions.refusal` for both questions. `dump.rs`' tests import `BTreeMap` themselves now that `mod.rs` has no use for it.
- Group 8: `ChatModel` had 67 fields before and has 32 after: `session`, `list`, `ledger`, `pages`, `login`, `choosing`, `outbox` and `questions`, plus the 24 decision 2 keeps (`early`, `refusal`, and the 22 single values and typed states it lists). `git diff --stat main -- src ':!src/agent/model'` is empty: outside the model only `tests/architecture.rs`, `docs/architecture/functional-core-imperative-shell.md`, `docs/code-map.md` and this change's files changed. Arguments added beyond the design: `list::Context` in place of `&Session` for the list's draws (group 4.2), and the rows `after_life_event` checks. The agent e2e run (`-- agent`) passed 50 cases with none changed; the 5 `remote-agent-*` cases skipped because the static musl fake ACP agent isn't built on this machine.
- Architecture review follow-up: `SessionCopy`'s fields are private again (unlike group 3's note): `absorb`'s clear check reads `SessionCopy::agent()`, `Session::apply` takes the copy apart with `into_parts()`, and `phase.rs`' tests build one with the test-only `SessionCopy::new`. `Choosing` gained `dir()`, `unlisted()` and `mark_unlisted()`, so no `impl ChatModel` touches its fields; no other part's fields are touched outside its own module (the list's own tests under `list/` read `ChatList`'s fields, as group 4.2 says). `list_context` and `list_in_context` share `Context::of`. The list helpers only `list/` calls are `pub(super)` now; the rest stay `pub(in crate::agent::model)` because the model's other modules or the test `Zone` call them, or because a wider function returns them (`Absorbing`, `HeldText`).
