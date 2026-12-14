## MODIFIED Requirements

### Requirement: The directory is the breadcrumb's current item
While the zone shows its main conversation, the directory SHALL be the breadcrumb's current page: in the foreground colour, not a link, with no separator after it. The breadcrumb's row SHALL be present in every phase, directly above the prompt input when it shows and below the plans, the alert, the login row and the suggestion when they show, and SHALL NOT scroll with the conversation.

#### Scenario: The only item
- **WHEN** an agent zone shows its main conversation
- **THEN** the breadcrumb holds one item, the directory, drawn as the current page, with no separator and nothing to press

#### Scenario: Below a suggestion
- **WHEN** the agent predicts a prompt and its suggestion shows
- **THEN** the suggestion is above the breadcrumb's row, and the row is directly above the prompt input

#### Scenario: A long conversation
- **WHEN** the conversation is scrolled up by several pages
- **THEN** the breadcrumb is still directly above the prompt input, in the same place

## ADDED Requirements

### Requirement: The breadcrumb names the shown subagent
While the zone shows a subagent's conversation, the directory SHALL be a link back to the main conversation, followed by the shown subagent's ancestors as links and the shown subagent as the current page. Past three items, the items between the directory and the shown subagent's parent SHALL be one ellipsis item.

#### Scenario: A subagent shown
- **WHEN** the zone in `~/src/api` shows subagent `code-reviewer`'s conversation
- **THEN** the breadcrumb reads `api › code-reviewer`, `api` a link and `code-reviewer` the current page, and pressing `api` shows the main conversation

#### Scenario: Deep
- **WHEN** the zone shows subagent `c`, whose parent is `b`, whose parent is `a`, started by the main conversation
- **THEN** the breadcrumb reads the directory, an ellipsis, `b` and `c`

### Requirement: Showing a subagent's conversation
An agent zone SHALL show one conversation at a time, the main one or a subagent's, drawn as the main conversation is. The main conversation SHALL keep its scroll position while a subagent's shows, and a subagent's SHALL open at its end. What a zone shows SHALL be its own choice, not the session's. When a shown subagent's record goes, or its log is gone, the zone SHALL show the main conversation, saying so for a gone log.

#### Scenario: Opened and back
- **WHEN** the user scrolls the main conversation up, opens subagent `Explore`, scrolls to its end and goes back to the main conversation
- **THEN** the main conversation is at the place the user left it, and opening `Explore` again shows its end

#### Scenario: Taken over
- **WHEN** one Brindle's zone shows subagent `Explore` and another Brindle takes the session over
- **THEN** the other Brindle's zone shows the main conversation until it chooses `Explore`

### Requirement: No prompt input in a subagent's conversation
While a zone shows a subagent's conversation, the prompt input SHALL be hidden, and so SHALL the predicted prompt's button, since it sends to the main conversation, and focus SHALL go to the conversation. A permission request in the shown subagent's conversation SHALL be answered there as in the main conversation.

#### Scenario: Hidden
- **WHEN** the zone shows subagent `Explore`'s conversation
- **THEN** no prompt input shows, the breadcrumb's row is the dock's last row, and the conversation has focus

#### Scenario: No predicted prompt
- **WHEN** the agent predicted the prompt `Run the tests` and the zone shows subagent `Explore`'s conversation
- **THEN** no predicted prompt's button shows, and it shows again once the main conversation is shown

#### Scenario: A subagent's request
- **WHEN** subagent `Explore`'s conversation is shown and holds a pending permission request
- **THEN** the request's options show in its place in the conversation, and choosing one answers it

### Requirement: A subagent's tool line
A tool call a subagent is linked to, or that the agent marks as a subagent's, SHALL be drawn with the `bot` icon. While the subagent it started runs or waits, the line SHALL show the running state, whatever the call's own status, and say `waiting for approval` while it waits; once the subagent ends, the line SHALL show the call's own status, saying `failed` or `cancelled` when the subagent did.

#### Scenario: A background subagent's line
- **WHEN** the Agent call `call_1` started subagent `Explore`, its own status is completed, and `Explore` still runs
- **THEN** `call_1`'s line shows the running state

#### Scenario: A forked skill's line
- **WHEN** the Skill call `call_2` is linked to the forked skill `tally`, which still runs
- **THEN** `call_2`'s line has the `bot` icon and shows the running state

### Requirement: A press on a subagent's line
A press on a subagent's line linked to its subagent SHALL show the subagent's conversation; on one not linked, it SHALL open the tool call's sheet.

#### Scenario: Opened from its line
- **WHEN** the user presses `call_1`'s line, linked to `Explore`
- **THEN** the zone shows `Explore`'s conversation

#### Scenario: Unlinked
- **WHEN** the user presses a subagent's line that no subagent is linked to
- **THEN** the tool call's sheet opens

### Requirement: A subagent no call is linked to
A subagent no call is linked to SHALL have no line in its parent's conversation, and SHALL be reached from the background-work menu and Next Subagent.

#### Scenario: A subagent no call is linked to
- **WHEN** subagent `Explore` runs and no call in the main conversation is linked to it
- **THEN** the main conversation has no line for it, and the background-work menu lists it

### Requirement: The background-work menu
While the session holds a subagent or a background task other than the agent's own turn, the breadcrumb's row SHALL end in a dropdown listing, under `Conversations`, the main conversation and each subagent in start order with its state, the shown one checked; under `Background tasks`, each task with its state and kind. Choosing a conversation SHALL show it; a task, open its sheet. Its button SHALL say what runs.

#### Scenario: Two subagents running
- **WHEN** the session has subagents `Explore` and `Plan`, both running, and the main conversation is shown
- **THEN** the button reads `2 subagents running`, and its menu lists `Main conversation` checked, `Explore` and `Plan`

#### Scenario: A task
- **WHEN** the session has one running shell task `ping` and no subagent
- **THEN** the button reads `1 task running`, and choosing `ping` opens its sheet

#### Scenario: Nothing in the background
- **WHEN** the session has never had a subagent or a background task
- **THEN** the breadcrumb's row holds no dropdown

### Requirement: Attention crosses conversations
When a conversation that isn't shown, the main one or a subagent's, holds a pending permission request, the background-work menu's row for it SHALL say `Waiting for approval`, the dropdown's button SHALL lead with the count of such conversations, and the conversation's breadcrumb item, when the trail shows one, SHALL carry a destructive badge reading `waiting`.

#### Scenario: An ancestor waits
- **WHEN** subagent `b`, started by subagent `a`, is shown, and `a` asks permission
- **THEN** the breadcrumb's `a` item carries a destructive badge `waiting`, and `b`'s doesn't

#### Scenario: A subagent waits while main is shown
- **WHEN** the main conversation is shown and subagent `Explore` asks permission
- **THEN** the button reads `1 waiting for approval`, and `Explore`'s row says `Waiting for approval`

#### Scenario: Main waits while a subagent is shown
- **WHEN** subagent `Explore` is shown and the main conversation asks permission
- **THEN** the button reads `1 waiting for approval`, and the `Main conversation` row says `Waiting for approval`

### Requirement: A backgrounded command's line
A tool line whose call was backgrounded SHALL show the running state and the description `in background` while its task runs (`paused` while it is paused), and once the task ends SHALL show the call's own status, saying `failed` or `stopped` when the task did. A press on the line SHALL open the call's sheet when the call has something to show, and otherwise the task's own sheet once the task is known, so the task's `Stop` is reachable before the call has any output.

#### Scenario: Running in the background
- **WHEN** a Bash call ended `completed` with the backgrounded mark and its task runs
- **THEN** its line shows the running state and `in background`

#### Scenario: Pressed before any output
- **WHEN** the user presses the line of a backgrounded call whose task `ping` runs and whose call has no output yet
- **THEN** the zone's sheet shows task `ping`'s own sheet, ending in `Stop`

#### Scenario: Stopped
- **WHEN** that task is stopped
- **THEN** the line shows the call's status and `stopped`

### Requirement: A background task's sheet
Opening a task with a tool call SHALL show the conversation the call is in and open that call's sheet; opening a task without one SHALL open a sheet with its name, kind, state, description, summary and output file. Both sheets SHALL end in a `Stop` button while the task runs or is paused and can be stopped, which asks the server to stop it; a refusal SHALL show on the zone's notice line.

#### Scenario: Stop
- **WHEN** the user opens running task `ping`'s sheet and presses `Stop`
- **THEN** the server is asked to stop `ping`, and once it has, the sheet shows no `Stop`

### Requirement: The goal's line
While the session holds a goal, the plans area SHALL show it first, as a plan line with the `target` icon titled `Goal: ` and the objective, its description the goal's status followed by the tokens used and the time run when the agent sends them, in the running state while the goal is active. The line SHALL hold no buttons.

#### Scenario: Codex's goal
- **WHEN** the agent reports goal `Ship` active with 6149 tokens used in 17 seconds
- **THEN** the plans area's first line reads `Goal: Ship`, its description `active · 6149 tokens · 17s`, in the running state

#### Scenario: Claude's goal
- **WHEN** the agent reports goal `Ship` active, with no tokens or time
- **THEN** the line's description reads `active`

### Requirement: The agent's own turn shows as working
While no turn the user sent runs and the agent's own turn runs (a task of kind turn), the zone SHALL show its working row with that task's name.

#### Scenario: After a background command
- **WHEN** the turn has ended and the agent starts its own turn `Claude is working`
- **THEN** the zone shows a working row reading `Claude is working`, and none once that task ends

### Requirement: Subagent, task and goal commands in the palette
While an agent zone has focus, the command palette SHALL list Back to Main Conversation while a subagent is shown, Next Subagent and Previous Subagent while the session has a subagent, Stop Background Task… while a task can be stopped, and Pause Agent Goal, Resume Agent Goal and Clear Agent Goal while the goal can take that action.

#### Scenario: The goal's actions
- **WHEN** the goal is active and the agent advertised `set` and `clear`
- **THEN** the palette lists Clear Agent Goal and neither Pause Agent Goal nor Resume Agent Goal

### Requirement: Stepping through subagents
Next Subagent and Previous Subagent SHALL step through the subagents in the order they started, from the main conversation to the first or the newest, and stay put at either end.

#### Scenario: Stepping
- **WHEN** the session has subagents `a` and `b`, the main conversation is shown, and the user runs Next Subagent twice and then Next Subagent again
- **THEN** the zone shows `a`, then `b`, and then still `b`

### Requirement: The dump names the shown conversation and the background work
The zone's dump SHALL say which conversation is shown while the session holds a subagent, list each subagent, background task and the goal with their facts, and the background-work menu's trigger and items while the menu shows, then print the shown conversation's entries. A session with no subagent, task or goal SHALL add none of these lines.

#### Scenario: No background work
- **WHEN** the session has never had a subagent, a background task or a goal, and the dump is taken
- **THEN** it holds no `--- shown`, `--- child`, `--- task`, `--- goal` or `--- background` line

#### Scenario: A subagent shown
- **WHEN** the zone shows subagent 1, `Explore`, running, and the dump is taken
- **THEN** it holds `--- shown thread=1 name="Explore"`, a `--- child thread=1 parent=main name="Explore" state=running` line, and `Explore`'s entries
