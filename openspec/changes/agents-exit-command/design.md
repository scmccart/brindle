# Design

## Context

See proposal.md for why. Facts this design rests on, from `main` at f8a732d (2026-11-30):

- **Slash commands are already partly local.** `src/agent/commands.rs` (a whole pure module, in `PURE_MODULES`) holds `command_text` (the text from its first non-whitespace `/`), `completion(text, cursor, commands, options)` (the agent's commands, then the option commands, prefix matches first), `completion_key(key, stage)`, `accept`, `option_commands` (short names, `brindle:NAME` long names, `shadowed` when an agent command holds the short one) and `local_command(text, options, agent) -> Option<Local>` (`Local::{Set, Choose, NoSuchChoice}`). `ChatModel::submit` (`model/prompt.rs`) checks `local` before anything is sent and returns `Submit::{Send, Set, Choose, Nothing(Why)}`; `Agent::prompt` (`src/agent/mod.rs`) acts on it. The agent's own commands are sent as prompt text. The server leaves out any agent command whose name starts with `brindle:` (`agent-sessions` spec).
- **No captured agent offers `exit` or `quit`** (`remote-agent/tests/fixtures/acp/`: Claude, Codex, Copilot, Antigravity and the deprecated claude-code-acp). The nearest is Codex's `logout`.
- **Closing a zone.** `ZoneTreeView::request_close_zone(id)` asks `close::close_plan` (pure): `Now` closes through `close_zone_by_id`, `Ask(busy)` emits `CloseZoneAsk`, on which `Workspace` opens the close confirmation (`CloseTarget::Zone`), Cancel focused. Busy is the model's `close_busy()`: `working` or `blocked` by the shown status, never while logging in. `close_zone_by_id` closes a terminal login's zone with its agent zone, calls `AgentView::close` → `Agent::close` → `Requests::close` (`CLOSE`), moves focus to the most recently focused zone of the sibling subtree, and emits `TerminalEvent::Exited` when the tab has no zone left; `Workspace::remove_tab` then closes the tab, and the window on its last tab (`window.remove_window()`, the session store forgetting it), and `on_window_closed` quits Brindle with the last window. Brindle flushes queued messages on exit (`remote::local::flush`).
- **An agent zone never closes itself.** Its subscriptions in `ZoneTreeView` take status, title, `LoginZone`, `AgentAsk::{Conversations, Options, AttachFile}` (forwarded to the window), `OptionRefused` and `AttachRefused`; "the agent … never `Exited`: its zone stays until the user closes it".
- **In the server**, `CLOSE` is `client_close` → `hang_up`: the holder closes the agent's standard input and ends it and its processes after a grace (`agent-sessions`' "Agent sessions follow the close policies"); an ended agent's kept session just ends. The session is no longer listed, so nothing restores it. The agent's own copy of the conversation is untouched: an agent that lists conversations offers it again under Agent Conversations….
- **ACP's `session/close`.** Every current agent captured advertises `sessionCapabilities.close: {}` (Claude 0.112/0.113, Codex 2.12, Copilot 1.0.115–117, Antigravity 1.5.16/17; schema crate 1.22.0's `CloseSessionRequest`: the agent cancels ongoing work and frees the session). The server never sends it: every close is a hang-up.
- **Where the prompt input takes text.** `PromptStatus::Disabled` makes the text area read-only and enter does nothing (`brindle-ui`'s `enter_submits`); that is every phase but a ready agent with its link up: connecting, starting, choosing, needing or running a login, failed, exited, lost, broken, reconnecting. Enter submits while `Ready` and `Streaming` (a turn running, a permission pending included) and `Sending` (shown as streaming).
- **Typed in full, a command still takes two enters today:** while the list shows, enter writes the highlighted name and a space (`agents-commands` flag 33: e2e cases press escape before sending a command typed in full).

## Goals / Non-Goals

**Goals:**
- `/exit` behaves as Close Zone on its own zone, with no second close path: one busy rule, one confirmation, one place a zone's session ends.
- A closed enum for commands of Brindle's own that act on the zone, so a later one is a variant and a compile error at each place that must decide.
- No server, wire, transcript, checkpoint, config or state-file change.

**Non-Goals:** `/quit` or other aliases (open question 5); other zone commands (`/clear`, `/new`, `/rename`); `/exit` in a zone whose prompt input is read-only (open question 3); asking the agent to close its ACP session before the hang-up (open question 4); running a zone command from `-p` or from a queued or held prompt; changing how an agent's command typed in full is sent (two enters).

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `ZoneCommand` and its name, long name, description and argument rule; the zone commands in `completion`, `completion_key` and `local_command`; `CommandBy` on a command row; option commands avoiding a zone command's name; the dump's mark | pure | `brindle`, `src/agent/commands.rs` |
| `Submit::Zone`, `Why::TakesNothing`, `KeyOutcome::Zone`, the refusal's reason | GPUI-free model | `src/agent/model/{prompt, options}.rs` |
| `Agent::prompt` and the key path acting on `Submit::Zone`/`KeyOutcome::Zone`: the draft emptied, `AgentAsk::Close` emitted | shell (entity) | `src/agent/mod.rs`, `src/agent/view.rs` |
| `AgentAsk::Close` → `request_close_zone` | shell (entity) | `src/zone_view.rs` |
| The badge on a row: `suggestions_of` maps `CommandBy` | shell (view mapping) | `src/agent/view.rs` |
| `Suggestion::badge`, drawn with `Badge` | component | `brindle-ui`, `ui/src/components/prompt_input.rs`, the gallery |

The close decision stays `close::close_plan`'s, and the confirmation `Workspace`'s, unchanged. No crate reference, dependency list or platform seam changes (`ports R1`, `R3`, `R4`).

## Decisions

### 1. `/exit` is Close Zone on its own zone (`fcis R1`, `R9`)

The model decides that the text is `/exit` and returns it as data (`Submit::Zone(ZoneCommand::Exit)`); the `Agent` entity empties the draft (`AgentUpdate::ClearDraft`) and emits `AgentAsk::Close`; `ZoneTreeView`'s subscription (now `subscribe_in`, since closing needs the window) calls `request_close_zone(id, window, cx)`, the same call the header's × makes. From there `close_plan` decides, the confirmation asks when busy, and `close_zone_by_id` sends `CLOSE`, moves focus and closes the tab with its last zone.

*Rejected:* closing from inside the agent entity (`Agent::close` directly), which would end the session without the zone tree, leaving an empty zone; a new wire message (an `AGENT_EXIT` or a client-side `session/close`), which a client-only command doesn't need: `CLOSE` already ends the agent (open question 4 is about every close, not this command).

### 2. A closed enum of zone commands (`types R1`, `R2`, `R12`)

```rust
pub enum ZoneCommand { Exit }
impl ZoneCommand {
    pub const ALL: [ZoneCommand; 1] = [ZoneCommand::Exit];
    pub fn name(self) -> &'static str;          // "exit"
    pub fn long(self) -> &'static str;          // "brindle:exit"
    pub fn description(self) -> &'static str;   // "Close this zone and end its agent"
}
pub enum CommandBy { Agent, Option, Zone(ZoneCommand) }   // on Pick::Command { name, by }
pub enum Local { Set {..}, Choose {..}, NoSuchChoice {..}, Zone(ZoneCommand), TakesNothing { command: ZoneCommand } }
pub enum Submit { Send(..), Set {..}, Choose {..}, Zone(ZoneCommand), Nothing(Why) }   // Why gains TakesNothing
pub enum KeyOutcome { Redraw, Text(..), Set {..}, Refused(..), Zone(ZoneCommand) }
pub enum AgentAsk { Conversations, Options {..}, AttachFile, Close }
```

- The enum exists for the one command there is (`types R12`): it is the table `completion` and `local_command` read, not a plug-in point. A later command adds a variant, and every `match` on it (the entity's action, the texts) fails to compile until it is handled (`types R2`, no `_ =>`). Every zone command takes nothing after its name today, so there is no argument type yet; the first command that takes one brings it.
- **What the types rule out:** a choice or file row can't claim an owner (only `Pick::Command` carries `CommandBy`), so no badge can land on one; a zone command can't be sent as a prompt (it never becomes `Submit::Send`), and a refused one names its command (`TakesNothing { command }`), not free text.
- `CommandBy::Option` and `::Zone` are both Brindle's: the view maps them to the badge, `Agent` to none.

*Rejected:* a table of boxed handlers or a trait per command (a seam around a decision, `ports R6`); folding zone commands into `OptionCommand` (an option command names an option id and a value, which `/exit` has neither of).

### 3. Precedence: Brindle's zone commands win (open question 1)

- `local_command` checks zone commands first: `/exit` and `/brindle:exit` are Brindle's whatever the agent offers. `completion` leaves out an agent command whose name is a zone command's short name, since typing it can't run it, and lists the zone command once, under its short name (its long name when the word typed starts with `brindle:`, as option commands are).
- The server already keeps `brindle:` names out of agents' lists, so the long name can't be taken.
- An option command whose name would be a zone command's takes the next free suffix (`exit-2`), as two options of the same name do; `option_commands` counts the zone names as taken.
- Why Brindle's wins here when an agent's wins over an option command: an option command's name comes from the agent's own option, so a clash is the agent's own doing and its command is likely the one meant; `/exit` is a name the user types from habit, meaning the zone, and an agent's `/exit` could only end the agent's process or ACP session, which the zone would show as an exited agent, a worse `/exit`.
- If the user chooses the other way, the change is one rule in `commands.rs`: the zone command becomes shadowed like an option command (`shadowed`, listed and run by `/brindle:exit` only), and the "The agent offers its own exit" scenario flips.

### 4. What counts as `/exit` (`types R6`, `railway R6`)

- `local_command` reads the text's `command_text`, trimmed at the end: one line whose word is a zone command's name (`exit` or `brindle:exit`) and nothing after it is `Local::Zone(Exit)`; with text after the word on the same line it is `Local::TakesNothing { command }`, whose reason ("/exit takes nothing after it") shows beside the input where `NoSuchChoice`'s does, the text kept (a typo never closes a zone, and never goes to the agent); with more lines after the command's line it isn't a command, and is sent as a prompt, as for option commands.
- An IME composition takes enter first (`Why::Composing`), as before.
- A launch's `-p /exit`, a queued prompt and a held prompt sent again are text, as option commands are (`agents-commands` decision 6).

### 5. Where `/exit` works

Wherever the prompt input takes text and enter submits: a ready agent, a running turn, a pending permission, a send in progress. A read-only input (every `PromptStatus::Disabled`) takes no typing, so a zone whose agent is connecting, starting, choosing, logging in, exited, failed or lost, or whose link is reconnecting, is closed with Close Zone or its × as today (open question 3).

### 6. A busy agent asks first (open question 2)

`/exit` goes through `close_plan` like every other close, so a working or blocked agent opens the confirmation with Cancel focused. The draft is emptied before the request, so a cancelled confirmation leaves an empty input with focus back in it (the confirmation's existing focus return), and the turn goes on. A send in progress (`Sending`, the turn idle) isn't busy, as for Close Zone: the upload goes with the session.

*Rejected:* closing at once because typing `/exit` is deliberate: a reflex `/exit` while a permission waits would end the turn unasked, and Close Zone would then be the safer of two ways to do the same thing.

### 7. The last zone, tab and window

As Close Zone: the tab's last zone closes the tab, the window's last tab the window (forgotten by the session store), and the last window quits Brindle, its queued `CLOSE` flushed on exit. The agent session is ended, not detached, so the next launch doesn't restore it. This is what `exit` in a shell zone does today.

### 8. The completion list (`ports R2`)

- **Rows:** zone commands come after the option commands in `completion`'s input order, ranked as all commands are (prefix matches first), with no hint and `description()`; `Pick::Command { name, by: CommandBy::Zone(..) }`.
- **The mark:** `brindle-ui`'s `Suggestion` gains `badge: Option<SharedString>`, drawn after the description as the outline `Badge` in muted colours, the description cut before it; the app passes `Some("Brindle")` for `CommandBy::Option` and `::Zone`. Plain values only: the component knows nothing of commands. Listed in `ui/README.md` as an addition to shadcn's command item, shown in the gallery.
- **Enter runs a zone command typed in full:** `completion_key(key, &Completion)` (it now reads the highlighted row and the query, not just the stage) returns `CompletionAction::Run` for enter when the highlighted row is a zone command whose short or long name equals the word typed; the model gives `KeyOutcome::Zone(command)`, which the entity acts on as on `Submit::Zone`. Enter on a partial word, and tab always, write the name and a space as for any command.
- **A press on a zone command's row writes its name**, as tab does, and never runs it, unlike enter on a fully typed one: a list that moves under the pointer must not end an agent.

*Rejected:* grouping the list under "Agent" and "Brindle" headings, which would break the prefix-first order across both; a mark only for `/exit`, leaving option commands looking like the agent's.

### 9. The dump (`testing R2`)

A completion row of Brindle's ends with `  (Brindle)` after its description (`/exit    Close this zone and end its agent  (Brindle)`, `/mode  <choice>  Mode: auto  (Brindle)`); the agent's rows are as before. A refused `/exit now` shows in `--- prompt … refusal="/exit takes nothing after it"`. A close is seen through the existing lines: the tabs, `--- zones`, `--- focus` and `--- confirm close target=zone:ID busy=ID:working`. CLAUDE.md's description of the completion rows says so.

### 10. Failures

- `/exit` with text after it: the reason beside the input, nothing closed or sent (decision 4).
- A `CLOSE` the link can't carry at once: Close Zone's existing path (`Session::close` ends the session once the link is back, while Brindle runs). No new failure.

### 11. Versions, restarts, crashes and upgrades (`process R1`–`R6`, `R12`, `R15`)

No wire message, config key, state file, transcript event or checkpoint field changes, so no versions meet differently and no transcript test is added. The server sees an ordinary `CLOSE`: a core restart, an upgrade or a Brindle crash before the `CLOSE` is written does what it does to a Close Zone at that moment.

### 12. Tests (`testing R1`, `R13`)

- **Unit (`commands.rs`):** `local_command` for `/exit`, ` /exit `, `/brindle:exit`, `/exit now` (`TakesNothing`), `/exit` with a second line (`None`), `/exit` with an agent command `exit` (still `Zone`); `completion` for `/e` (the zone row, `CommandBy::Zone`), `/` (the order agent, option, zone), an agent `exit` left out, an option `Exit` as `exit-2`, `brindle:` listing `/brindle:exit`; `completion_key` returning `Run` only for a fully typed zone command and `Accept` for a partial one or tab; the dump rows' mark.
- **Model (`model/prompt.rs`, `model/options.rs`):** `submit("/exit")` → `Submit::Zone(Exit)` while ready and while streaming, the refusal cleared; `/exit now` → `Nothing(Why::TakesNothing)` with the reason; composing → `Composing`; enter on the list → `KeyOutcome::Zone`; a press → `Text("/exit ", 6)`.
- **Entity (`src/agent/tests.rs`):** `Agent::prompt("/exit")` emits `ClearDraft` and `AgentAsk::Close` and makes no request (`take_calls` empty).
- **Zone tree (`src/zone_view.rs` tests, beside `closing_a_busy_agent_zone_asks_and_an_idle_one_closes_at_once`):** `AgentAsk::Close` on an idle zone closes it (`Call::Close`, the tab exited when it was the only zone; the other zone focused when it wasn't), and on a working one emits `CloseZoneAsk` and closes nothing.
- **E2E (`tests/e2e/cases/agent_exit.rs`, each `needs_fake_agent()`):** `agent-exit-idle` (an agent tab and a shell tab: `/exit` closes the agent tab, the agent got no `session/prompt`, only the shell's session is listed), `agent-exit-split` (a shell zone beside the agent zone: the shell zone is left with focus), `agent-exit-busy` (a held turn: the confirmation `close target=zone:1 busy=1:working`, the prompt empty; escape keeps the zone and turn; tab and enter close it), `agent-exit-completion` (`/e` lists `/exit … (Brindle)`; an agent offering `exit` still has `/exit` close the zone with no prompt sent; `/exit now` refused with the text kept). Each keeps another tab or zone open, since closing a window's last tab ends the run before its dump. `agent-command-completion` must still pass: it reads the agent's rows whole and Brindle's by their start.
- **Self-test:** `Dump::completion_rows` over rows with the mark.
- **Gallery:** a suggestion with a badge (`-- --check`).
- **Manual:** a pointer press on the `/exit` row writes it and closes nothing; the badge's look in brindle-light, brindle-dark and solarized-dark and at a large profile font size; a real agent (Claude, Codex) ended by `/exit`, no process of it left.

## Risks / Trade-offs

- [An agent later offers its own `/exit` that does something the user wants] → its row is hidden and Brindle's runs; open question 1 says how to flip it, and the server's command list still holds it.
- [`/exit` and enter in the window's only tab quits Brindle] → as a shell's `exit` and Close Zone already do; a busy agent asks first.
- [A typed `/exit` closes in one enter while `/compact` still takes two] → a zone command has nothing to complete; changing agent commands is out of scope.
- [The badge adds width to every Brindle row] → it is short and after the description, which is cut first.
- [A user's habit is `/quit`] → a later change can give `Exit` that second name (open question 5).

## Open questions (the user's)

Each is designed as recommended; a different answer changes the decision named.

1. **Precedence when an agent offers `exit`.** Recommended: Brindle's `/exit` always wins and the agent's is hidden (decision 3), unlike option commands, where the agent's wins. The alternative keeps the option commands' rule: the agent's `/exit` runs and Brindle's is `/brindle:exit`.
2. **Whether a busy agent asks.** Recommended: yes, the same confirmation as Close Zone (decision 6). The alternative closes at once on a typed `/exit`.
3. **`/exit` in a read-only zone.** An exited, failed or lost agent's zone, where a user may most want to type it, has a read-only input. Recommended: leave it out of this change (Close Zone and the × close it); letting a read-only input take zone commands only is a change to the prompt input's states that deserves its own design.
4. **Asking the agent to close first.** Every current agent advertises ACP's `session/close`, which Brindle never sends; every close, `/exit` included, hangs the agent up. Recommended: a separate change that sends `session/close` with a short bound before the hang-up on every close path (server-side, in the reducer and `client_close`), so agents can cancel work and save cleanly.
5. **`/quit` as a second name.** Claude Code, Codex and Gemini accept both. Recommended: not now, as the brief asks for `/exit` alone.

## Migration Plan

Nothing to migrate: no stored or wire form changes. A Brindle without this change sends `/exit` to the agent as a prompt, as before.
