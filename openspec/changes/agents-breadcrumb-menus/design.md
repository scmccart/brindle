# Design

## Context

- `AgentView::trail` draws the breadcrumb, with the background-work `DropdownMenu` at the row's end. `git_row` is a row below, fitted by `GitView::fit`.
- `ChatModel::trail` gives the crumbs and `background_menu` the rows, both pure.
- The core keeps a log per subagent, at most four. `room_for_a_log` drops the first-ended one's for a fifth, and `trim_child` drops a log whose newest entry alone passes the mark.
- A rewind, or a continue into another conversation, drops every log and keeps the records (`forget_children`), so those say "too long to keep" too, and records from several rewinds pass the 64.
- A subagent that ends with a request pending leaves it waiting.
- Any subagent log's trim makes the next checkpoint whole (`write_agent_checkpoint`).
- A client gets a subagent's entries only while it watches that subagent, one at a time. Records (`Child`) come with the main log.
- Permission requests do arrive under the subagent's session id (`claude-agent-acp-0.117.1-air-subagent.log`), so the core puts them in the subagent's log. That is right for the agent, and it is why the main conversation has nothing to show today.
- Nor does anything else tell the person: `Transcript::activity` and `ChatModel::activity` read the main turn and the main log only, so a zone whose subagent waits has no `blocked` status and sends no notification.

## Goals / Non-Goals

**Goals:** the approved mockup; no subagent conversation lost within the 64; a request answered where the person is.

**Non-Goals:** more than 64 subagents; prompting a subagent; changing how the git state is read or its hover card.

## Decisions

### 1. One line, from one model

A pure `dock_line(...) -> DockLine` gives, in order, `Directory`, `Conversation {label, menu}`, `Tasks {running, menu}` or none, and the git badges. The view draws it as one row directly above the input, or as the dock's last row when no input shows.

- **Conversation:** `Main conversation` or the shown subagent's name, always there. It is a menu button when the session has a subagent, else plain text. Ancestors are not crumbs: the menu shows the nesting.
- **Tasks:** `1 task`, `2 tasks` for those running or paused; `Tasks` when every held one has ended; no item with none. The agent's own turn isn't counted, as today.
- The directory is no link: the menu leads back, as does Back to Main Conversation.

### 2. Two menus

- **Conversations:** `Main conversation`, then `Subagents` in start order under their parents, indented by depth, each with its state at the row's end, as in the mockup; the shown one checked. A row says one thing: one that waits and isn't shown says `Waiting for approval` in place of its state (decided after the review, 2026-12-23).
- **Tasks:** a heading per owning conversation, main first and then in the conversation menu's order, over its tasks in start order with their states. A task whose owner isn't held goes under `Main conversation`. Choosing a task shows its owner and opens its sheet, which names the owner: a line of a task's own sheet, and `Shell, running, started by Explore` under the title of a call's, as in the mockup.

Both rows and choices are keyed by thread and task id, never by index (`types R3`).

### 3. Narrow zones

`fit(widths, room)` is pure and measured, with no breakpoints. It applies steps until the line fits: drop the changed-files mark, the lines, ahead and behind, the worktree, and the repository's name; shorten the directory to `…/` and its last component; shorten `2 tasks` to `2`; end the branch in an ellipsis; end the conversation's label in one; drop the directory. The conversation and tasks buttons are never dropped. The hover card and tooltips keep every detail: the conversation item's tooltip has its whole name once it is cut, after the directory's path once that is gone, and the tasks button's its words. The buttons' names for assistive technology are never cut.

### 4. A subagent's request in the main conversation

The request stays in the subagent's log, answered by naming its thread and entry, so the existing requirement "A subagent's permission requests are answered in its conversation" holds unchanged on the wire. What is new is that the main conversation is told of it:

- `Event::Asked {thread, entry, request, call}`: the pending `Entry::Permission` and, when the subagent's log holds it, its tool call's entry, so the person sees the command or diff they allow.
- `Event::AskSettled {thread, entry}`: answered, cancelled, or trimmed.

The core derives both from the subagents' logs, so nothing new is checkpointed and the two can't disagree after a restart. They go with the main transcript, live and in replay. At most `MAX_WAITING` (16) requests wait in a session, and each event is within `MAX_EVENT`.

- **Derived in one place.** At a step's end the reducer compares the requests waiting before it with those waiting after, so every way a request ends (an answer, a stop, the agent's withdrawal, a trim, the subagent's end, a rewind, a clear, the agent's exit) settles it with no code of its own. They leave the step apart from the log's events (`Output::asks`), so no checkpoint holds them.
- **Oldest first survives a restart:** the waiting requests are kept, and checkpointed, in the order they came. That is the order of an array the checkpoint already has.
- **The call is the one shown.** It is taken before the step's trims, so a live client sees the whole diff. When the call changes while the request waits, `Asked` is sent again and replaces the one held. A call that would take the event past `MAX_EVENT` is cut as decision 5 cuts an entry. A replay whose log no longer holds the call has none, and `request` still names it.
- **A settled ask nobody was told of** changes nothing, so a client that attaches in between can't break.
- **A subagent that ends** has its waiting requests answered cancelled, as a stop does: its state says ended, and nothing is left to ask for. One that asks after its end is answered cancelled at once, with a notice in its log. One announced again while it waits stays blocked. So a record reads blocked exactly while a request of its own waits.

The client keeps the asks by `(thread, entry)` and draws them after the last entry of the main conversation, oldest first, with the same `Confirmation` as the main log's requests, titled `Explore asks to run npm test`. Their buttons join the zone's stops after the main requests'. A settled ask goes; its outcome is in the subagent's log. Only a person's press answers (`process R19`).

- **A settled ask brings the one above it under the pointer,** so `Confirmation` takes only the first click of a run: a double click answers one request. Slower clicks are `agents-moved-request-guard`.
- **Tab shows what it lands on:** the request's row is revealed as a main request's is, and one scrolled away gives focus back.
- **Rendered once:** a request's row is built when it comes or changes. A task's or a subagent's event copies and renders none.

While a subagent's conversation shows, only its own requests show in it. Others are told by a `waiting` badge on the conversation button, by `Waiting for approval` on their conversation's menu row, and by the zone's status and its notification (question 3). The badge is `DockLine`'s `Conversation {label, menu, waiting}`: a pure answer to whether any pending request isn't shown in the conversation on screen. With the main conversation shown it never is, since every request shows there.

A pending ask makes the zone `blocked` and notifies, titled as the main conversation's requests are and with the subagent named in the body. `Transcript::activity` reads a blocked child as `blocked` too, while the agent is ready, so the session list agrees. This is new: today only the main conversation's requests do either.

### 5. Every subagent keeps the end of its log

A log is **full** or **short**, a closed `LogSize`:

| | Kept | Limit | Trimmed to | Text entry cap |
| --- | --- | --- | --- | --- |
| Full | 4 | 624 KiB | 468 KiB | 128 KiB |
| Short | the other 60 | 64 KiB | 48 KiB | 16 KiB |

- A new subagent gets a full log while there are fewer than four. Else the full log whose subagent ended first is made short, and the new one is full. When all four still run, the new one is short, and stays so.
- Trimming always keeps the newest entry. When that entry alone passes the mark, as a big tool call can, it is **cut** instead of the log being dropped: a text entry keeps its end; a tool call keeps its title, kind, state, and the end of its output, and loses its other content, saying so. `Event::Cut {id, entry}` tells a watching client.
- A pending request in entries trimmed away is answered cancelled with a notice, as today, and now with a checkpoint before the answer goes out; an ended subagent has none (decision 4).
- **A pending request that must be cut stays pending:** its option ids are kept whole, since an answer sends them back, and its title, description, and option names keep their start and end in `…`. A cut never changes an outcome, and the fold refuses one that would.
- **What points into a log goes with what is cut:** the open output follows its item to its new place or closes, the remembered diffs of a cut call are forgotten, and the calls by id are read again from the log.
- **After a rewind, or a continue into another conversation,** the subagents keep their records and their logs, ended. The agent's ids name none of them any more, and they count among the 64. A clear takes both, as today.

So the bound to state is: **the last 48 KiB of every subagent's conversation, or the end of its last entry, always survive.** `ChildLog::Dropped` can't be reached, so `ChildLog` and `Child::log` go. Traffic from a 65th subagent is still dropped, and it has no record to show.

### 6. What it costs

A log costs a checkpoint at most twice its limit plus `CHILD_LOG_STATE` (149,632 bytes). Sixty short logs add 60 × (131,072 + 149,632) = 16,842,240 bytes:

| | Today | With this |
| --- | --- | --- |
| `LARGEST_CHECKPOINT` | 68,160,997 | 85,003,237 |
| Left under `MAX_CHECKPOINT_LEN` (100,663,296) | 32,502,299 | 15,660,059 |

"Today" is with Send now's `steer` request (64 bytes). That is the bound for text that all needs escaping, with an output open in every log. Sixty real short logs are about 3.75 MiB. Another change that adds checkpoint state must recompute the sum; `limits.rs` asserts it.

**How often:** a short log trims every 16 KiB, so 60 streaming ones would make nearly every checkpoint whole under today's rule. A subagent log's trim or cut no longer does: a segment carries it as any event, and the size rule (`chain_form`) still writes a whole one once the segments outgrow the base, and keeps the chain within `MAX_CHECKPOINT_LEN`.

### 7. The trim marker

Entries in a log are numbered from 1 without gaps, so when no earlier entry is left to fetch, the first held entry's number less one is how many went. Nothing is added to the wire. The marker is the conversation's first row, `142 earlier entries trimmed`, and takes no focus. While earlier entries can be fetched, the Earlier row shows instead.

### 8. Meeting `agents-subagent-spawn-line`

- Its lines and this menu both show a subagent's conversation; neither replaces the other. Its `waiting for approval` on a start line stays right.
- Its "A gone log" scenario and `LOG_DROPPED` have no case left. Whichever change lands second removes them.
- It modifies "A subagent no call is linked to", "A subagent is linked to the call that started it", and "A subagent's state". The first two named "the background-work menu"; this change says "the conversation menu" in both, and in that change's own deltas, and otherwise leaves all three alone.
- Both move `LARGEST_CHECKPOINT`; the second recomputes it.

### 9. Restarts, crashes, and upgrades

- **Core restart or upgrade:** both sizes of log are checkpointed. Asks are derived again from them. An older checkpoint's dropped log, and one a rewind had dropped, becomes an empty short one, whose conversation is empty and has no marker.
- **Brindle crash or takeover:** a new client gets the records and the asks in its replay, and shows the main conversation.
- **Versions:** protocol 4 shipped in v0.4.0 and is amended in place by the user's decision as its only consumer. The events and the lost field change both sides in one build, pinned by transcripts and fuzz cases (`process R4`–`R6`).

## Layer map

- **Pure:** `dock_line`, `fit`, the two menus' rows, and the marker's count in `src/agent/model/`; the ask list in `Transcript` (`asks`); `cut` in `transcript/src/cut.rs`; log sizes and the choice of log to shorten in `acp/reduce/children.rs`; the asks' derivation in `acp/reduce/asks.rs`.
- **Shell:** `Step` sends the events; `AgentView` measures in prepaint and draws.

## Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The line | shadcn `Breadcrumb`: https://ui.shadcn.com/docs/components/breadcrumb | Approved gap G23 (a dock row above the input), widened by the mockup to hold the git badges after the crumbs |
| The `waiting` badge on the conversation button | shadcn `Badge`: https://ui.shadcn.com/docs/components/badge | Approved gap G26 (a badge on a breadcrumb item), now on the menu item; kept by the user on 2026-12-22 |
| Conversation and tasks items | shadcn `Breadcrumb`, "Dropdown" example: a `DropdownMenuTrigger` with a chevron inside `BreadcrumbItem` | none: a `BreadcrumbItem::Menu` in `brindle-ui` |
| Their menus | shadcn `DropdownMenu` with `DropdownMenuLabel` and checkbox items: https://ui.shadcn.com/docs/components/dropdown-menu | Nested rows are indented, as today's menu does; a row's state is `MenuItem::mark` (approved gap G21), as the mockup shows it |
| A subagent's request | AI Elements Confirmation: https://ui.shadcn.com/docs/ai-elements/confirmation | A double click asks once: a settled request brings another one's button under the pointer (after the review, 2026-12-23) |
| Trim marker | `brindle-ui`'s `Marker`, as "Show whole message" uses | Approved in the mockup: a dashed line; drawn as `Marker` draws if that has no dashed form |

## Risks / Trade-offs

- [Half the checkpoint slack goes] → the numbers are asserted, and the performance suite times a checkpoint with 64 logs.
- [With more than four subagents running at once, the fifth on keep only 64 KiB] → question 1.
- [A request in two places could be answered twice] → the core takes the first answer; the second is refused as already answered, as for two clients today.

## Migration Plan

None beyond decision 9.

## Questions for the user (answered)

**The recommendations were taken without asking (2026-12-22):** (a) in all three.

1. **How much of each subagent's conversation is kept?**
   - a. Four in full (624 KiB), the other 60 their last 64 KiB. *Recommended:* nothing disappears, the ones you are likely to open stay long, and half the checkpoint's room is left.
   - b. Eight in full, 56 short: 5 or more parallel subagents stay long, and about 10 MiB of room is left.
   - c. All 64 alike at about 128 KiB: simpler, but every long one is cut hard, and little room is left.
2. **With a nested subagent shown, does the line show its ancestors?**
   - a. No, only its own name; the menu shows the nesting. *Recommended:* it is the mockup, and it keeps the line short.
   - b. Yes, as links before it, as today.
3. **You are reading one subagent and another conversation asks for permission. What tells you?**
   - a. The notification and the zone's `blocked` status, and `Waiting for approval` in the conversation menu; no badge on the line. *Recommended:* it keeps to the mockup.
   - b. Also a badge on the conversation button, only while a request waits somewhere you aren't looking. **Chosen by the user on 2026-12-22,** in place of (a): with `when = "unfocused"`, the default, no notification comes for the tab being looked at.
