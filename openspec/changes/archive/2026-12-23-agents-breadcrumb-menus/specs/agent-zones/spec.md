# Spec Delta

## ADDED Requirements

### Requirement: The dock's one line
An agent zone SHALL show, on one line directly above the prompt input, or as the dock's last row when no input shows, a breadcrumb of its directory, the shown conversation, and its background tasks when it has any, followed by the git badges. The line SHALL be present in every phase, below every other dock row, SHALL NOT scroll with the conversation, and SHALL hold the directory and git badges of the zone whichever conversation shows.

#### Scenario: Everything on it
- **WHEN** a zone in `~/src/api` on `main`, with no subagents and two running tasks, shows its main conversation
- **THEN** one line above the prompt input reads `~/src/api`, `Main conversation`, `2 tasks`, and `main`

#### Scenario: A subagent shown
- **WHEN** that zone shows subagent `Explore`'s conversation
- **THEN** the line reads `~/src/api`, `Explore`, `2 tasks`, and `main`, and is the dock's last row

### Requirement: The conversation menu
The breadcrumb's conversation item SHALL always show, reading `Main conversation` or the shown subagent's name. While the session holds a subagent it SHALL be a button opening a menu of `Main conversation` and, under `Subagents`, each subagent below its parent, indented by depth, with its state, the shown one checked. Choosing one SHALL show it.

#### Scenario: No subagents
- **WHEN** the session has never had a subagent
- **THEN** the item reads `Main conversation`, with no chevron and nothing to press

#### Scenario: Nested
- **WHEN** `Plan` was started by the main conversation and `Review` by `Plan`, and the user opens the menu
- **THEN** it lists `Main conversation` checked, `Plan`, and `Review` indented under `Plan`, each subagent with its state

#### Scenario: Back to main
- **WHEN** `Explore`'s conversation is shown and the user chooses `Main conversation`
- **THEN** the main conversation shows at the place the user left it, with the prompt input

### Requirement: One state for each row of the conversation menu
A subagent's row in the conversation menu SHALL say its state at the right of its name. A conversation that isn't shown and holds a pending permission request, the main one included, SHALL say `Waiting for approval` there in place of its state.

#### Scenario: Main waits while a subagent is shown
- **WHEN** subagent `Explore` is shown and the main conversation asks permission
- **THEN** the menu's `Main conversation` row says `Waiting for approval`

#### Scenario: A subagent waits
- **WHEN** the main conversation is shown, subagent `Explore` runs, and subagent `Plan` asks permission
- **THEN** `Explore`'s row ends in `running`, and `Plan`'s in `Waiting for approval` with no other state

### Requirement: The waiting badge
The breadcrumb's conversation button SHALL carry a `waiting` badge while a permission request is pending that the shown conversation doesn't show, and none otherwise.

#### Scenario: A request waits elsewhere
- **WHEN** subagent `Explore` is shown and the main conversation asks permission
- **THEN** the conversation button shows a `waiting` badge until the request is answered

#### Scenario: The main conversation is shown
- **WHEN** the main conversation is shown and subagent `Explore` asks permission
- **THEN** the request shows in the main conversation, and the conversation button has no badge

### Requirement: The tasks menu
While the session holds a background task other than the agent's own turn, the breadcrumb SHALL end in a button reading how many run or are paused (`1 task`, `2 tasks`), or `Tasks` when none does. Its menu SHALL list the tasks with their states under a heading per owning conversation, the main one first. Choosing a task SHALL show the conversation that owns it and open the task's sheet, which SHALL name that conversation.

#### Scenario: Another conversation's task
- **WHEN** the main conversation is shown, `Dev server` is its task and `Watch tests` is subagent `Explore`'s, and the user chooses `Watch tests`
- **THEN** the menu listed them under `Main conversation` and `Explore`, the zone shows `Explore`'s conversation, and `Watch tests`'s sheet is open

#### Scenario: A task with a tool call
- **WHEN** subagent `Explore`'s running shell task has a tool call, and the user chooses it
- **THEN** that call's sheet opens, saying `Shell, running, started by Explore` under its title

#### Scenario: All ended
- **WHEN** the session's only task has ended
- **THEN** the button reads `Tasks`, and its menu lists the task as ended

#### Scenario: Nothing in the background
- **WHEN** the session has never had a background task
- **THEN** the breadcrumb ends with the conversation item

### Requirement: The dock's line in a narrow zone
The line SHALL stay one line at any width, giving up in this order, only as far as needed: the changed-files mark, the lines, the ahead and behind counts, the worktree, the repository's name, the directory but for its last component, the word in the tasks' button, the end of the branch's name, the end of the conversation's name, and the directory. The conversation and tasks buttons SHALL never go, and the tooltips and the hover card SHALL still hold every detail.

#### Scenario: Git details first
- **WHEN** the zone is narrowed until the line no longer fits by a few pixels
- **THEN** the changed-files mark goes, and everything else stays whole

#### Scenario: A narrow split
- **WHEN** a zone in `~/src/api` with two running tasks is narrowed until dropping every git badge but the branch isn't enough
- **THEN** the directory reads `…/api`, then the tasks' button reads `2`, and both buttons still open their menus

#### Scenario: A name and a directory with no room
- **WHEN** the zone is so narrow that the shown subagent's name ends in an ellipsis and the directory is gone
- **THEN** the conversation button's tooltip holds the directory's full path and the whole name, and a screen reader reads the whole name

### Requirement: The dock line's keyboard stops
The conversation button, the tasks button, and the git badges SHALL each be one keyboard stop while they can be pressed or show, in that order, just before focus comes round to the prompt input or the shown subagent's conversation. Enter, space, or down on a button SHALL open its menu, and closing the menu without a choice SHALL return focus to the button.

#### Scenario: From the prompt
- **WHEN** the session has a subagent and a task, the zone is in a repository, focus is on the empty prompt input, and the user presses shift-tab three times
- **THEN** focus goes to the git badges, the tasks button, and the conversation button in turn

### Requirement: A subagent's request in the main conversation
A subagent's pending permission request SHALL show at the end of the main conversation as a request there does, its title naming the subagent and what it asks, with the detail of its tool call and its options. Several SHALL show oldest first. Choosing an option SHALL answer it for that subagent. Once it is answered in any conversation, or cancelled, it SHALL go from the main one. It SHALL also show in the subagent's own conversation.

#### Scenario: Asked and allowed
- **WHEN** the main conversation is shown and subagent `Explore` asks to run `npm test`
- **THEN** its end shows a request saying `Explore` asks to run `npm test`, and once the user presses `Allow once`, `Explore` goes on and the request is gone

#### Scenario: An edit
- **WHEN** subagent `Plan` asks to edit `src/a.rs`
- **THEN** the request in the main conversation shows the change to `src/a.rs`

#### Scenario: Answered in its own conversation
- **WHEN** the user opens `Explore`'s conversation, answers the request there, and goes back
- **THEN** the main conversation no longer shows it

#### Scenario: A double click with another request waiting
- **WHEN** `Explore` and then `Plan` ask permission, and the user double-clicks `Allow once` on `Plan`'s request
- **THEN** `Plan`'s request alone is allowed, though `Explore`'s takes its place under the pointer

### Requirement: A trimmed subagent conversation says so
When a subagent's older entries were trimmed and none is left to fetch, its conversation SHALL start with a marker saying how many went (`142 earlier entries trimmed`). A finished subagent's conversation SHALL stay open to reading, however long it was.

#### Scenario: A long finished subagent
- **WHEN** subagent `Plan` ended after 200 entries, of which the last 58 are kept, and the user opens it and scrolls to its start
- **THEN** it starts with `142 earlier entries trimmed`, and ends with `Plan`'s last message

#### Scenario: Nothing trimmed
- **WHEN** a subagent's conversation holds every entry
- **THEN** it shows no marker

### Requirement: Showing one conversation at a time
An agent zone SHALL show one conversation at a time, the main one or a subagent's, drawn as the main conversation is. The main conversation SHALL keep its scroll position while a subagent's shows, and a subagent's SHALL open at its end. What a zone shows SHALL be its own choice, not the session's. When a shown subagent's record goes, the zone SHALL show the main conversation.

#### Scenario: Opened and back
- **WHEN** the user scrolls the main conversation up, opens subagent `Explore`, scrolls to its end and goes back to the main conversation
- **THEN** the main conversation is at the place the user left it, and opening `Explore` again shows its end

#### Scenario: Taken over
- **WHEN** one Brindle's zone shows subagent `Explore` and another Brindle takes the session over
- **THEN** the other Brindle's zone shows the main conversation until it chooses `Explore`

## MODIFIED Requirements

### Requirement: Agent zone status
An agent zone SHALL hold its session's activity as a status: `working` (starting, logging in, a turn or the agent's own turn running), `blocked` (a permission, a subagent's included, or a question waiting), `done` (a turn ended normally, the agent's own included), `error` (a turn ended for a refusal or a limit, or failed; the agent needs a login, failed or exited) or `idle` (a cancelled or stopped turn included). The zone header's and tab's dots SHALL show it as a program status record's state.

#### Scenario: Blocked in a background tab
- **WHEN** an agent in a background tab asks permission
- **THEN** that tab shows the yellow status dot

#### Scenario: A question in a background tab
- **WHEN** an agent in a background tab asks a question
- **THEN** that tab shows the yellow status dot

#### Scenario: A subagent asks in a background tab
- **WHEN** the turn of an agent in a background tab has ended, and its subagent `Explore` asks permission
- **THEN** that tab shows the yellow status dot, and a notification names `Explore` and what it asks

#### Scenario: Refusal is an error
- **WHEN** an agent ends a turn with the stop reason `refusal`
- **THEN** the zone's status is `error`

#### Scenario: Logging in is working
- **WHEN** the user chooses a login method and the agent hasn't answered yet
- **THEN** the zone's status is `working`

#### Scenario: The agent's own turn
- **WHEN** the agent runs a turn of its own after a late answer, then reports itself idle
- **THEN** the zone's status is `working`, then `done`

### Requirement: A focused permission button is in view
When keyboard focus moves with tab or shift-tab onto a button of a pending permission row that isn't wholly in view, a subagent's in the main conversation included, the conversation SHALL scroll the least distance that shows the row, its top when the row is taller than the view. When a permission button has focus and the user scrolls its row wholly out of view, focus SHALL go back to the prompt input.

#### Scenario: Tab to a request below the view
- **WHEN** the user has scrolled up, a permission request arrives below the view, and the user presses tab in the prompt input
- **THEN** the conversation scrolls to show the request's row with its `Reject` button focused, and enter answers `Reject`

#### Scenario: A request already in view
- **WHEN** a pending permission row is wholly in view and the user tabs onto its button
- **THEN** the conversation doesn't scroll

#### Scenario: Scrolled away from a focused button
- **WHEN** a permission row's button has focus and the user scrolls the row out of view with the wheel
- **THEN** the prompt input has focus, and the request stays pending

#### Scenario: More subagents' requests than fit
- **WHEN** nine subagents' requests wait in the main conversation, which shows its end, and the user presses tab in the prompt input
- **THEN** the oldest request's row is wholly in view with its first button focused

### Requirement: An agent zone shows its directory
An agent zone SHALL show the directory its agent works in, from its first frame and in every phase. The breadcrumb above the prompt input SHALL show it as its first item, and the prompt input SHALL NOT show it. The home directory SHALL be written `~`. A path longer than 40 characters SHALL keep only its last two components after `…/`. A remote host SHALL be named first. The full path SHALL be the label's tooltip.

#### Scenario: A local directory
- **WHEN** the user opens a Claude zone in `/home/u/src/api`, which isn't in a git repository
- **THEN** the breadcrumb directly above the prompt input reads `~/src/api` and `Main conversation`, the directory's tooltip reads `/home/u/src/api`, and the prompt input's bottom row holds no directory

#### Scenario: A remote, long directory
- **WHEN** the user opens `A8 Claude` in `/srv/projects/customer-portal/services/billing-api`
- **THEN** the label reads `A8:…/services/billing-api`

#### Scenario: Shown while starting
- **WHEN** the agent is still starting
- **THEN** the label already shows the directory

### Requirement: The breadcrumb keeps the conversation's end in view
When the dock's line changes height, a conversation following its end SHALL stay at its end, and one scrolled away SHALL keep the items it shows.

#### Scenario: Narrowed while following the end
- **WHEN** the conversation is at its end and the zone is narrowed until the dock's line no longer fits whole
- **THEN** the line is still one line, and the conversation's last item is still fully in view above the dock

#### Scenario: The git row appears while following the end
- **WHEN** the conversation is at its end and the zone's first git read is answered with a repository on `main`
- **THEN** the git badges show on the dock's line, and the conversation's last item is still fully in view above the dock

### Requirement: No prompt input in a subagent's conversation
While a zone shows a subagent's conversation, the prompt input SHALL be hidden, the predicted prompt with it, and focus SHALL go to the conversation. A permission request in the shown subagent's conversation SHALL be answered there as in the main conversation.

#### Scenario: Hidden
- **WHEN** the zone shows subagent `Explore`'s conversation
- **THEN** no prompt input shows, the dock's one line is its last row, and the conversation has focus

#### Scenario: No predicted prompt
- **WHEN** the agent predicted the prompt `Run the tests` and the zone shows subagent `Explore`'s conversation
- **THEN** no prediction shows, and it shows again once the main conversation is shown

#### Scenario: A subagent's request
- **WHEN** subagent `Explore`'s conversation is shown and holds a pending permission request
- **THEN** the request's options show in its place in the conversation, and choosing one answers it

### Requirement: A subagent no call is linked to
A subagent no call is linked to SHALL have no line in its parent's conversation, and SHALL be reached from the conversation menu and Next Subagent.

#### Scenario: A subagent no call is linked to
- **WHEN** subagent `Explore` runs and no call in the main conversation is linked to it
- **THEN** the main conversation has no line for it, and the conversation menu lists it

### Requirement: A background task's sheet
Opening a task SHALL show the conversation that owns it. With a tool call it SHALL open that call's sheet; without one, a sheet with its name, kind, state, description, summary and output file. Both sheets SHALL end in a `Stop` button while the task runs or is paused and can be stopped, which asks the server to stop it; a refusal SHALL show on the zone's notice line.

#### Scenario: Stop
- **WHEN** the user opens running task `ping`'s sheet and presses `Stop`
- **THEN** the server is asked to stop `ping`, and once it has, the sheet shows no `Stop`

### Requirement: The dump names the shown conversation and the background work
The zone's dump SHALL say which conversation is shown while the session holds a subagent, list each subagent, background task and the goal with their facts, each subagent's request the main conversation shows, and the items of the breadcrumb's two menus, open or not, then print the shown conversation's entries. A session with no subagent, task or goal SHALL add none of these lines.

#### Scenario: No background work
- **WHEN** the session has never had a subagent, a background task or a goal, and the dump is taken
- **THEN** it holds no `--- shown`, `--- child`, `--- task`, `--- goal`, `--- line` or `--- menu-item` line

#### Scenario: A subagent shown
- **WHEN** the zone shows subagent 1, `Explore`, running, and the dump is taken
- **THEN** it holds `--- shown thread=1 name="Explore"`, a `--- child thread=1 parent=main name="Explore" state=running` line, and `Explore`'s entries

### Requirement: An agent zone shows its repository's state
When an agent zone's directory is in a git repository, the dock's line SHALL end in the git row, in order: the repository's name, unless the zone is at its top level; the branch, or `detached` and the short commit; the linked worktree's name when it is one; commits ahead and behind the upstream when nonzero; lines added and removed against `HEAD` when nonzero; and a changed-files mark with its count when any file changed, each changed file counted once.

#### Scenario: A branch with work
- **WHEN** an agent zone works in `~/src/api` on branch `main`, 2 commits ahead of its upstream, with 5 changed files adding 120 lines and removing 34
- **THEN** the breadcrumb starts with `~/src/api`, and the git row on the same line reads `main`, `↑2`, `+120 −34` and `● 5`, with no repository name since the directory ends with it

#### Scenario: A subdirectory
- **WHEN** an agent zone works in `~/src/brindle/remote-agent`, in the repository whose top level is `~/src/brindle`, on branch `main`, 2 ahead, with 5 changed files adding 40 lines and removing 12
- **THEN** the git row reads `brindle`, `main`, `↑2`, `+40 −12` and `● 5`

#### Scenario: A file staged and changed again
- **WHEN** the zone's only change is `a.txt`, staged and then changed again
- **THEN** the git row's changed-files mark reads `● 1`, and its hover card says staged 1 and unstaged 1

#### Scenario: A clean checkout
- **WHEN** the zone's directory is its repository's top level, on `main`, level with its upstream, with no changes
- **THEN** the git row shows `main` and nothing else

#### Scenario: A detached worktree
- **WHEN** the zone works in `~/wt/feature-x`, the top level of linked worktree `feature-x`, checked out at commit `a1b2c3d` with no branch
- **THEN** the git row shows `detached a1b2c3d` and `wt feature-x`, with no repository name

#### Scenario: In a linked worktree's subdirectory
- **WHEN** the zone works in `~/wt/feature-x/src`, inside linked worktree `feature-x` on branch `fix`
- **THEN** the git row shows `feature-x`, `fix` and `wt feature-x`, the name being the worktree's top-level directory

### Requirement: The repository's details
Hovering the git row, or focusing it with the keyboard, SHALL open a hover card naming the repository's top-level path, the branch and commit, the upstream (or that it is gone), the worktree's and the main worktree's paths, the staged, unstaged, untracked and conflicted counts, the lines added and removed, how long ago the state was read, and whether untracked files weren't counted. The row SHALL be one keyboard stop, after the breadcrumb's buttons.

#### Scenario: Details
- **WHEN** the user hovers the git row of a zone on branch `main` tracking `origin/main`, with 1 staged, 2 unstaged and 1 untracked file, read 12 s ago
- **THEN** a hover card shows the repository's top-level path, branch `main`, the commit, `origin/main`, staged 1, unstaged 2, untracked 1, conflicted 0, and "read 12 s ago"

#### Scenario: Keyboard
- **WHEN** focus moves with tab from the breadcrumb to the git row
- **THEN** the hover card opens, and a screen reader reads the repository's name when the row shows it, the branch, the ahead and behind counts and the changed-files count

### Requirement: A repository state that can't be read
The git row SHALL be absent for a directory that isn't in a repository, for a host whose terminal server can't read git state, and until the first read is answered. It SHALL show a muted badge, its reason in the hover card, when `git` isn't installed on the host, when git refuses the directory, and when git is too slow and nothing was read before; when git is too slow after an earlier read, the earlier state SHALL stay, marked stale.

#### Scenario: No repository
- **WHEN** an agent zone works in `/tmp`
- **THEN** the dock's line holds the breadcrumb alone, directly above the prompt input

#### Scenario: No git on the host
- **WHEN** an agent zone on `A8` works in `/srv/app` and `A8` has no `git`
- **THEN** the git row shows a muted `no git`, and its hover card says git isn't installed on `A8`

#### Scenario: Dubious ownership
- **WHEN** git refuses the zone's directory because the repository is owned by another user
- **THEN** the git row shows a muted `git error`, and its hover card shows git's message

#### Scenario: Too slow
- **WHEN** an earlier read showed `main`, and git takes over 2 s on the next read even without untracked files
- **THEN** the git row still shows `main`, marked stale, and its hover card says git status took over 2 s

#### Scenario: An older host
- **WHEN** the zone's host runs a terminal server that doesn't read git state
- **THEN** no git row shows, and the zone works as before

## REMOVED Requirements

### Requirement: The directory is the breadcrumb's current item
**Reason**: The conversation is always an item after the directory; see "The dock's one line".
**Migration**: None.

### Requirement: The breadcrumb names the shown subagent
**Reason**: One conversation item names what is shown, and its menu shows the nesting; see "The conversation menu".
**Migration**: The menu's `Main conversation`, or Back to Main Conversation, leads back.

### Requirement: Showing a subagent's conversation
**Reason**: No subagent's log is dropped any more; replaced by "Showing one conversation at a time".
**Migration**: None.

### Requirement: The background-work menu
**Reason**: Split into "The conversation menu" and "The tasks menu".
**Migration**: Each half of the old menu is a button on the dock's line.

### Requirement: Attention crosses conversations
**Reason**: A subagent's request shows in the main conversation, and the breadcrumb's badge moves to the conversation button; see "A subagent's request in the main conversation" and "The conversation menu".
**Migration**: None.

### Requirement: The git row's place
**Reason**: The git badges share the breadcrumb's line; see "The dock's one line".
**Migration**: None.

### Requirement: The git row stays one line
**Reason**: The whole line gives way in one order; see "The dock's line in a narrow zone".
**Migration**: None.
