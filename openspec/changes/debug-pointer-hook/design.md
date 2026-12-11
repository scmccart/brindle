# Design

## Context

See proposal.md for why. This design replaces decision 16 of `agents-markdown` (commit `1d90bb6`, reverted the next commit), which was written against gpui 0.2.2 and an older tree. What changed since:

- **The blocker is gone.** gpui 0.3.0 makes `DispatchEventResult` `pub` (`gpui-0.3.0/src/window.rs:2829`), so `Window::dispatch_event(&mut self, PlatformInput, &mut App) -> DispatchEventResult` (`window.rs:6605`) can be called from Brindle. It is the call the platform layer makes for real input: it stores the event's position and modifiers, hit-tests against the last drawn frame, and runs the frame's mouse listeners, capture then bubble.
- **A mouse event still never draws first,** and `InteractiveText` still registers its mouse-up listener only in a frame painted after its mouse-down set `mouse_down_index` (`elements/text.rs:1253`). So a frame must be drawn between a down and an up, and before a step's first event.
- **`Window::draw` is public** and Brindle already calls it before a dispatch: `--key` runs `draw_for_dispatch` (`window.draw(cx).clear(cx)`, `src/main.rs`) before `dispatch_keystroke`. `draw` builds the frame and swaps it into `rendered_frame`, which is what hit-testing reads; presenting it is the platform's next frame's job.
- **Pointer steps today.** `--hover`, `--click`, `--right-click`, `--press` and `--release` parse `[MODS-]COL,ROW` (`terminal_view::PointerStep::parse`), and `run_debug_steps` calls `Workspace::debug_pointer`, which hands the step to the active `TerminalView::debug_pointer`, which calls its own `mouse_move`/`mouse_down`/`mouse_up` with a cell's centre and keeps `MouseState::debug_held` for a drag. Only two e2e cases use them: `links-local-click` (`.hover("ctrl-0,1")`) and a clipboard drag in `tests/e2e/cases/clipboard.rs` (`press`, `hover`, `release`).
- **View tests already press elements.** gpui's `debug_selector` records bounds in test builds only (compiled out unless `test` or `debug_assertions` with `test-support`, `elements/div.rs:907`), and about 45 tests press through `VisualTestContext::simulate_click` at `debug_bounds(...)` (agent view tests, `zone_view.rs`, `workspace/window_tests*`, and most `brindle-ui` components). So a GPUI test window can already show most press behaviour (`testing R13`); what the hook adds is the launched app.
- **The dump has grown** since the old name list: agent zones' focus stops (`AgentView::focused_stop`: `prompt`, `continue`, `conversations`, `new`, `queued:*`, `login:ID`, `login:submit`, `login:cancel`, `permission:N:OPTION`, `failure:N:ACTION`, `suggestion`, `sheet:close`, `attachment:N:I`, `stop`), step groups (`--- steps key=N`), tool lines that open the zone's sheet, citations (`--- citation entry=N part=K`), options (`--- option id=…`), palettes and menus counted by `highlighted=N`, and the settings dialog's stops named by label (`SettingsDialog::focused_static_label`: `sections`, `list`, a field's or button's label, `option N remove`, `close`).

## Goals / Non-Goals

**Goals:**
- One pointer path for every pointer step: both the cell form and a new element form go through `Window::dispatch_event`, with a frame drawn before each event.
- Element names that come from what the dump already numbers or names, as a closed enum, so a case needs no layout numbers.
- Zero cost to runs that name no element.
- Each manual pointer check that can be automated gets a home: a view test where a GPUI test window shows it, an e2e case where only the launched app does.

**Non-Goals:**
- Wheel scrolling, drags of tabs and scroll thumbs, and hover timing (tooltips, cards). `PlatformInput::Scroll` would be one more event kind, but its steps, deltas and checks are a change of their own (task 8.1 proposes it).
- Anything the operating system does with a pointer: the cursor's shape on screen, Windows' `WM_NCHITTEST` caption hit-testing, drag and drop from other programs. These stay manual or keep their own probes (`windows-caption-hit-test`).
- A pixel form (`--click-at X,Y`): rejected below.

## Decisions

### 1. Delivery: `Window::dispatch_event`, in process

The runner calls `window.dispatch_event(input, cx)` inside `cx.update_window(...)`, outside `Workspace::update`, as `--key` does, since the listeners update the workspace themselves.

Alternatives, all from the 2026-11-25 list and now moot: a `[patch.crates-io]` gpui with one `pub` (changes `Cargo.lock`'s gpui source, against the lockfile rule); X11 `SendEvent` and Windows `PostMessage` to Brindle's own window (platform seams for a test hook, two implementations, `ports R4`); calling each element's app-side handler (can't reach `InteractiveText` links, and proves no hit-testing); `VisualTestContext`'s `simulate_*` (test-support only, not in release builds, which the archive jobs test).

### 2. The cell form moves onto the same path (open question 2 of the proposal)

**Chosen: yes, in this change.** A `COL,ROW` step resolves to the active terminal's cell centre (`GridLayout::cell_center`, read from the active zone's view) and is dispatched like an element step. `TerminalView::debug_pointer`, `MouseState::debug_held` and `Workspace::debug_pointer` are deleted, and `PointerAction`, `PointerButton` and `PointerStep` move from `terminal_view.rs` into the new pure `src/pointer_hook.rs`.

Why:
- The cost that made decision 16 defer it is small now: two e2e cases use cell steps, and both go through the same events a real pointer sends (a ctrl hover; a press, move and release at the same cell). The `Workspace` test window already shows that dispatched presses reach cells, select by drag and set the grid's pointer (`a_test_window_lays_out_the_terminal_and_a_press_reaches_its_cell`, `a_selection_drag_over_a_programs_crosshair_shows_the_text_beam_while_held`).
- One path means one held-button state, one modifier policy and one frame plan, and a press and release of different forms (a cell pressed, a tab released) needs no refusal.
- A cell press then meets what a real one meets: an overlay above the grid, the zone tree's focus on press, the grid's hitbox and pointer. Today's direct call skips all of them.

Alternative: keep cells on `TerminalView`'s handlers and propose the move later (decision 16's choice). Rejected for the reasons above; it would also keep two held states that a mixed press and release could split.

What changes for cell steps: `--release` now moves to its cell (with the button held) before the up, as a real release arrives at a position; every case that uses it already hovers there first. A cell step with no terminal painted in the active zone is the miss `no-terminal` (decision 6) rather than an error log.

### 3. The frame plan: a synchronous draw before each event

Pure: `pointer_hook::plan(action, modifiers, &Held) -> Vec<HookEvent>`, `HookEvent::{Modifiers(Modifiers), Move, Down(PointerButton, u8), Up(PointerButton, u8)}`. The shell runs each event as one `update_window` call: `draw_for_dispatch(window, cx)` (the same draw `--key` uses), then `dispatch_event`. Between events the runner yields to the foreground executor once, so effects and spawned work a down queued run before the up, as they do between real events.

| Step | Events |
| --- | --- |
| `--hover` | `Modifiers(m)` if `m` differs from what is held, `Move` (with `pressed_button` while a press is held) |
| `--click`, `--right-click` | `Modifiers(m)` if it differs, `Move`, `Down(b, 1)`, `Up(b, 1)`, `Modifiers(none)` if any were held |
| `--double-click` (new) | as `--click` with the left button, then `Down(left, 2)`, `Up(left, 2)`, then the release of modifiers |
| `--press` | `Modifiers(m)` if it differs, `Move`, `Down(left, 1)`; the left button and `m` stay held |
| `--release` | `Move` (pressed), `Up(left, 1)`, `Modifiers(none)` if any were held |

Each event is preceded by a draw, so there is a frame between every down and its up. The target is resolved once per step, after the step's first draw, from the records that draw made; every event of the step goes to that point, so if a hover moves what is under it, the press lands on whatever is there now, as a real one would. `Held { button: Option<PointerButton>, modifiers: Modifiers }` is a GPUI-free model with `apply(&HookEvent)`; the runner keeps one per window.

`ModifiersChanged` events go out as real ones do (ctrl down before a ctrl-click, up after), so the agent zone's redraw on a modifiers change and `Response`'s pointing-hand guard see them. A hover keeps its modifiers held so a ctrl hover's link feedback stays for the dump (`links-local-click`).

Alternatives:
- *`refresh()` then two `on_next_frame` hops, abandoned past the step interval as the miss `no-frame`* (decision 16). Rejected: it waits on the platform's frame clock, which made idle Wayland an open risk and added a timed failure; the synchronous draw is already proven by `--key`, needs no timer, and can't miss.
- *All of a step's events in one `update_window`.* Rejected: effects flush only at the end of an update, so a down's deferred work would run after the up.
- *No draw between events* (`Div`'s click keeps its pending down in shared state). Rejected: links would never click.

### 4. Element names: a closed enum, worded as the dump words things

`pointer_hook::HitName` (with `FromStr` and `Display`, round-trip tested; `types R1`, `R6`, `R11`) is `KIND[:ARGS]`. Each name is the word the dump already prints for that thing, so a case reads a dump, then names what it saw.

| Name | Element | Numbered or worded as |
| --- | --- | --- |
| `tab:N`, `tab-close:N` | a tab face, its close button | the tab lines' places, from 0 |
| `new-tab`, `profile-menu` | the strip's `+` and `⌄` | |
| `menu-item:N` | an open menu's entry | `--- menu … highlighted=N`, separators counted |
| `palette-row:N` | a palette list's row | `--- palette … highlighted=N` |
| `zone:ID`, `zone-header:ID`, `zone-split-right:ID`, `zone-split-down:ID`, `zone-close:ID` | a zone's body, header and its buttons | `--- zone id=ID` |
| `prompt`, `continue`, `conversations`, `new`, `queued:remove`, `queued:send-again`, `queued:discard`, `login:ID`, `login:submit`, `login:cancel`, `permission:N:OPTION`, `failure:N:ACTION`, `suggestion`, `sheet:close`, `attachment:N:I`, `stop` | an agent zone's focus stops | `--- focus agent stop=…` |
| `entry:N`, `copy-message:N`, `thought:N`, `tool:N`, `steps:N` | an entry's element, its copy button (in the message's footer, always shown), a thought's trigger, a tool call's line, a step group's summary | the entry lines' N; `--- steps key=N` |
| `copy-code:N.P.K`, `link:N.P.K`, `citation:N.P.K` | a part's K-th code block's copy button, link (its first character's box), citation chip | `--- block`, `--- link`, `--- citation entry=N part=P`, K from 0 in order |
| `scroll-to-bottom`, `earlier`, `prompt-add`, `submit`, `option:ID` | the scroll button, the Earlier row, the prompt input's `+`, submit and option buttons | `--- option id=ID` |
| `confirm:cancel`, `confirm:close`, `confirm:open` | the close and link confirmations' buttons | `--- focus confirm stop=…` |
| `backdrop` | the open modal's backdrop, the whole window | |
| `settings-section:NAME`, `settings-row:NAME`, `settings-field:LABEL` | the settings dialog's sections, a list's row, any control it can focus | the section's name; the profile's or theme's name; `--- focus settings stop=` and `field=` |

The agent zone's stop words are one vocabulary, not two: `AgentView::focused_stop` builds its words from the same `pointer_hook::AgentHit` values (`AgentHit::Stop(…)`'s `Display`), so the focus line and the names can't drift. Likewise the settings dialog's names wrap the label `focused_static_label` and `focused_option_label` return.

Rows and sections are named by name, not index, where the dump names them so (`types R3`); tabs, menu entries and palette rows by place, because the dump numbers them by place and a case presses within the frame it read.

An agent zone's names can be qualified `ZONE/NAME` (`@2/stop`): the registry records them inside a `HitScope` of the zone's id. Unqualified, a name resolves in the active zone, else to the only record in the window.

Alternatives: *raw window pixels* with `rect=` in dump lines (a case would need one run to read a rectangle and a second to press it, against layout, fonts and scale that can differ; rejected in decision 16 too); *per-target options* (`--click-copy-code N.P.K`: a dozen options instead of one grammar); *gpui's `debug_selector`* (compiled out of release builds).

### 5. The registry stays off unless a run has an `@` step

`brindle-ui`'s `primitives/hit_targets.rs`, ported from the WIP patch: a crate global keyed by `WindowId` (like the focus-visible `Modalities`), created only by `enable_hit_targets(cx)`. `main` calls it before the window opens (`ports R11`) when `Args::has_element_steps()` is true; a test window's helper calls it in tests. Without it:
- `.hit_target(name)` wraps the element in a `HitTarget` element that lays out, prepaints and paints its child alone (no layout node of its own), and whose paint checks `cx.has_global::<HitTargets>()` and records nothing. That one check per named element per frame is the whole cost.
- The dump prints no `--- hit` lines, so existing cases' dumps don't change.

With it, `HitTarget::paint` records `{ name (with its scopes), bounds clipped to window.content_mask(), hidden }`. `Workspace::render` clears the window's records first; it runs on every draw, because no view in Brindle is `cached` (checked: no `.cached(` in `src/` or `ui/src/`).

Components whose pressable parts the owner can't reach take names from the owner as a function of a component-local closed enum: `CodeBlock::hit_target(name)`, `Response::hit_targets(|ResponseTarget| …)` (`CopyCode { block, index }`, `Link { block, index }` as the link's first character's box from its `TextLayout`, `Citation { block, index }`), `TabList::hit_targets(|TabTarget| …)` (`Face(ix)`, `Close(ix)`), `Menu`/`DropdownMenu` entries, `Command` rows, and `PromptInput::hit_targets(|PromptTarget| …)` (its text, `+`, submit, option buttons, queue row buttons, actions and stop). The modal overlay records `backdrop` itself. Names are plain strings: the UI crate knows no Brindle vocabulary (`ports R2`).

Alternatives: *always on* (a record per named element per frame in every run, for nothing); *a cargo feature* (the archive jobs test release builds, which would lack it); *recording in prepaint through an absolutely placed `canvas`* (decision 16's sketch; the WIP's wrapper element is simpler, adds no child, and records what was painted).

### 6. A miss is a dump line, not a panic (`railway R1`, `R5`, `R7`)

`pointer_hook::resolve(&[Recorded], &PointerTarget, active_zone, Option<GridLayout-derived point>) -> Result<Point<Pixels>, Miss>`, `Miss::{Absent, Hidden, Ambiguous, NoTerminal}`:
- `absent`: no record under the name (in the named zone, the active zone, or the window);
- `hidden`: recorded, but clipped to nothing (scrolled out of a list);
- `ambiguous`: more than one record, none in the named or active zone;
- `no-terminal`: a cell step with no terminal painted in the active zone.

A missed step dispatches nothing, logs a warning naming the step, and goes into a `PointerLog` beside the `WaitLog`; the dump prints `--- pointer-step missed "POS" reason=WORD` after the wait lines and before `--- steps unstarted`, POS escaped as the wait lines escape their text. The run goes on: the rest of the steps run, and the case decides (the harness fails a case on a miss line unless it expects one, task 6.1). A missed step is the run's visible state, which is what `railway R6` asks of a failure; there is no tab it belongs to.

What can't be known until the run (whether a name is painted) is a miss. What can be known at launch is a usage error (status 2, before any window opens, naming the option): an unknown kind or malformed arguments, fractions outside `[0, 1]`, unknown modifiers, a `--release` with nothing held, a second `--press` while one is held (`pointer_hook::check_holds(&steps)`).

A press on a recorded element that something else covers (a modal over it) is not a miss: it lands on whatever is on top, as a real press does. The `--- hit` lines and the case's own assertions show it.

### 7. Where each manual pointer check goes (`testing R13`, `R16`, `R19`)

A GPUI test window can press through `simulate_click` at `debug_bounds` today, so a check whose question is "does a press on X do Y in this window" becomes a view or `Workspace` test. A check that needs the launched app (the hook itself, the system clipboard, another program, Windows' real window, the release build) becomes an e2e case. To keep names honest, the `Workspace` test window gains `Window::press(name)`, `hover(name)` and `double_click(name)`, which enable the registry, draw, resolve through `pointer_hook::resolve` and press through `simulate_*`: view tests then use the same names e2e cases do, and a name a view forgot is a test failure, not an e2e one.

| Manual check (README, `agents.md`) | Home | Where |
| --- | --- | --- |
| permission buttons, a permission's `Reject` | view test (exists in part: keyboard) | `src/agent/view/tests.rs` |
| the stop button | view test | `src/agent/view/tests.rs` |
| the queue row's remove, send-again, discard | view test | `src/agent/view/tests.rs` |
| a thought's trigger | view test | `src/agent/view/tests.rs` |
| a message's copy button, the clipboard | view test (test clipboard) and e2e (`agent-pointer-copy`, system clipboard) | both |
| presses on a message, a thought's label, a tool line, the Earlier row and the scroll button leaving the caret in the prompt | view test (partly exists: `a_right_press_on_a_message_keeps_the_prompt_focused`) | `src/zone_view.rs` |
| a press into an inactive agent zone focusing it | exists (`a_press_into_an_inactive_agent_zone_focuses_its_prompt`); line removed | `src/zone_view.rs` |
| the close confirmation's buttons and backdrop | `Workspace` test | `src/workspace/window_tests/agents.rs` |
| an agent profile's header split buttons each opening an agent zone | `Workspace` test | `src/workspace/window_tests/agents.rs` |
| the profile menu opening on `⌄`, closing on a second press, press-drag-release choosing, its Settings item | `Workspace` test | `src/workspace/window_tests.rs` |
| the settings dialog's `X` from an editor | `Workspace` test (exists by key: `the_close_button_closes_the_dialog_from_an_editor_and_the_delete_question`; add a press) | `src/workspace/window_tests/settings.rs` |
| the settings dialog with an agent profile: Type select, Add option, a row's remove, the Run commands switch, a double-click on its row | `Workspace` test | `src/workspace/window_tests/settings.rs` |
| Continue conversation, Conversations…, New conversation; the choosing screen's buttons | view test | `src/agent/view/tests.rs` |
| the login row: a method's row, a withheld one, Log in, Cancel login | view test (exists by key: `the_login_questionnaire_chooses_then_logs_in_and_cancel_login`; add presses) | `src/agent/view/tests.rs` |
| the directory palette's rows; the conversations palette's rows and More… | `Workspace` test | `src/workspace/window_tests/agents.rs` |
| an `@` word's file row attaching | view test | `src/agent/view/tests.rs` |
| a code block's copy button, the clipboard exactly | view test exists (`code_blocks_copy_from_their_button_and_the_palette`); e2e for the system clipboard (`agent-pointer-copy`) | e2e |
| ctrl-click on a link opening it, a plain click doing nothing; the link confirmation's Cancel, backdrop, enter, Open | e2e (`agent-pointer-links`: the opener is another program, `BRINDLE_LINK_OPENER`) | `tests/e2e/cases/agent.rs` |
| the pointer hook in an agent zone, end to end, with zone qualification | e2e (`agent-pointer-turn`: permission, stop, `ZONE/NAME`) | `tests/e2e/cases/agent.rs` |
| a code block's copy, a permission, and a `mailto:` link's confirmation on Windows | e2e (`windows-agent-pointer`) | `tests/e2e/cases/win.rs` |
| the hook itself: tabs, the profile menu, hover, modality, hit and miss lines | e2e (`pointer-element`) | `tests/e2e/cases/pointer.rs` (new) |

What stays manual (`testing R16`): wheel scrolling, drags of tabs and the scroll thumb with a real pointer, hover tooltips and cards and their timing, the pointing hand and every other cursor shape, right-click menus at the real pointer's place, IME, legibility in the themes, real agents, and real desktop notifications. The README's and `agents.md`'s lines are reworded to say so, each press check named where it moved.

### 8. Layers and crates

| Part | Layer | Crate and module |
| --- | --- | --- |
| `PointerAction`, `PointerButton`, `PointerStep`, `PointerTarget`, `At`, `HitName`, `AgentHit`, `PartItem`; parsing; `resolve`; `Held`; `plan`; `input`; `check_holds`; the `--- hit` and miss line formats | pure, whole module (joins `PURE_MODULES` and `fcis`'s table) | `brindle`, `src/pointer_hook.rs` (new), ports R15 Band 6: it names `ids` (Band 6), `brindle-transcript`'s `EntryId` and `gpui` value types only, so views in Bands 2 to 4 can name it |
| The hit-target registry, `HitTarget`, `HitScope`, component namers, `backdrop` | shared UI primitive | `brindle-ui`, `ui/src/primitives/hit_targets.rs` (new) and the components named in decision 5 |
| Parsing the options, `--double-click`, `check_holds`, enabling the registry | composition root | `src/main.rs` |
| Running steps: draws, dispatch, yields, the `PointerLog` | shell | `src/main.rs` (`run_debug_steps`, a new `pointer_step`) |
| Clearing records on render, the `--- hit` lines in the dump, the active zone and grid | shell | `src/workspace.rs` |
| Naming elements | views | `src/workspace.rs`, `src/zone_view.rs`, `src/agent/view.rs`, `src/close_confirm.rs`, `src/link_confirm.rs`, `src/settings_dialog.rs` and its section modules, `src/picker.rs` |

No decision sits in a view or the runner: what a name is, where it resolves, which events a step sends and what a miss says are `pointer_hook`'s (`fcis R1`, `R9`); the runner gathers the records, the active zone and the grid, calls, and dispatches. No crate reference changes direction: `brindle-ui` gains nothing beyond `gpui` (`ports R2`, `R3`). No platform `cfg` is added (`ports R4`): delivery is the same call on Linux and Windows.

No wire message, config key, state file or terminal server code changes, so `process R4`–`R6`, `R15` and `R1`–`R3`, `R12` have nothing to pin.

### 9. Design system

Nothing a person sees changes. The `HitTarget` wrapper adds no layout node and paints nothing, and the registry is off outside debug runs.

| Part | Component or pattern | Difference | Kind |
| --- | --- | --- | --- |
| `HitTarget`, `HitScope` (instrumentation, invisible) | none; not a part a person sees | none drawn | not applicable |
| The namer builders on `CodeBlock`, `Response`, `TabList`, `Menu`, `DropdownMenu`, `Command`, `PromptInput` and the overlay's `backdrop` record | their own shadcn/ui counterparts, unchanged in anatomy, sizes, variants and states | an option the counterpart lacks, with no visual effect | to confirm: see Open Questions 1 |

## Risks / Trade-offs

- [A synchronous draw outside the platform's frame callback behaves differently from a platform frame] → `--key` has drawn this way for every key step since `draw_for_dispatch` landed, on Linux and Windows; the frame is presented at the platform's next request as any other.
- [A cell case changes underneath when cells move to dispatch] → only `links-local-click` and the clipboard drag case use cell steps; both are rerun under `scripts/with-xvfb` in task 3.4, and the `Workspace` tests that already dispatch to cells stay.
- [A target covered by an overlay is pressed "successfully" on the overlay] → the dump's `--- hit` lines and the case's own assertion on the outcome show it; it is what a real press does.
- [A view made `cached` later stops repainting its children, so their records vanish after the first frame] → the `Workspace` name test (task 4.4) draws twice before resolving, and `docs/code-map.md` notes the dependency beside the registry.
- [The lone-modifier keystroke gpui may emit on a modifier release] → a real ctrl-click makes the same one; it matters only if a lone-modifier binding ever exists.
- [On the user's desktop (`:0`), a real pointer over the window between steps overwrites `mouse_position`] → `debug-hooks.md` says so; headless runs and CI's Windows desktop have no moving pointer.
- [On Windows, a dispatched move doesn't move the OS cursor, and `cursor::show_now` posts a `WM_SETCURSOR` for the real one] → harmless to the steps (hit-testing reads gpui's `mouse_position`); the cursor's shape stays a manual check.
- [The namer builders widen components' APIs for a test hook] → each takes a closed enum of the component's own parts; nothing changes when no namer is given (the "Unnamed parts" scenario).
- [`ports R11` says "no registry looked up by name"] → that rule is about service lookup (no DI container); the hit-target registry holds painted bounds for a debug observation, and its global is created in `main.rs` before the window opens, as R11 asks. See Open Questions 2.

## Migration Plan

Additive for users: no default, key, config or state changes. For tests and scripts, `--right-click`'s usage message changes wording (`tests/cli.rs`'s expectation moves with it), and cell steps now go through the window's dispatch, so a cell under an overlay hits the overlay. Rollback is a revert of the change; the WIP patch stays in `~/.cache/claude-tasks/brindle/agents-markdown/`.

## Open Questions

1. **Do the namer builders count as Brindle additions under `design R8`?** *Decided 2026-12-11: no, as recommended.* They are options the shadcn/ui counterparts lack, but they draw nothing and change no anatomy, size, variant or state; they are test instrumentation like gpui's `debug_selector`. Recommendation: they don't; list them once in `ui/README.md` under a short "Test instrumentation" note beside the primitives, with no gap id. If the user wants them as additions, each gets a `//! Brindle addition (Gn)` line and an approved gap id before task 2.2 lands; the tasks don't otherwise change.
2. **Does `ports R11`'s "no registry looked up by name" cover the hit-target registry?**  *Decided 2026-12-11: no, as recommended.* Recommendation: no, since it is data for the dump and the hook, not a service registry; if the user reads it otherwise, add the exception to R11's doc, ended when a public gpui API names elements in release builds.
