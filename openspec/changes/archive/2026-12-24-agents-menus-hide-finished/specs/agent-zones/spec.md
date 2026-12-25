# Spec Delta

## MODIFIED Requirements

### Requirement: The conversation menu
The breadcrumb's conversation item SHALL always show, reading `Main conversation` or the shown subagent's name. While the session holds a subagent it SHALL open a menu of `Main conversation` and, under `Subagents`, each subagent below its parent, indented by depth, with its state, the shown one checked. The menu SHALL hide a subagent that has ended, unless it is shown, waits, or has a live one under it, and SHALL end in a row that shows them. Choosing a subagent SHALL show it.

#### Scenario: No subagents
- **WHEN** the session has never had a subagent
- **THEN** the item reads `Main conversation`, with no chevron and nothing to press

#### Scenario: Nested
- **WHEN** `Plan` was started by the main conversation and `Review` by `Plan`, both run, and the user opens the menu
- **THEN** it lists `Main conversation` checked, `Plan`, and `Review` indented under `Plan`, each subagent with its state

#### Scenario: Back to main
- **WHEN** `Explore`'s conversation is shown and the user chooses `Main conversation`
- **THEN** the main conversation shows at the place the user left it, with the prompt input

#### Scenario: Finished ones hidden
- **WHEN** `Explore` runs, `Runner` waits for approval, and six others have ended, however they ended
- **THEN** the menu lists `Main conversation`, `Explore`, and `Runner`, then a separator and `Show 6 finished`

#### Scenario: Kept for what is under or on screen
- **WHEN** an ended `Plan` has a running `Review` under it, and the ended `Lint`'s conversation is shown
- **THEN** `Plan` and `Lint` are listed, and the other ended ones are not

#### Scenario: Nothing live
- **WHEN** every subagent has ended and none is shown
- **THEN** the menu lists `Main conversation`, a separator, and `Show N finished`, with no `Subagents` heading

### Requirement: The tasks menu
While the session holds a background task other than the agent's own turn, the breadcrumb SHALL end in a button reading how many run or are paused (`1 task`, `2 tasks`), or `Tasks` when none does. Its menu SHALL list the tasks that run or are paused, with their states, under a heading per owning conversation, the main one first, and SHALL end in a row that shows the rest. Choosing a task SHALL show the conversation that owns it and open the task's sheet, which SHALL name it.

#### Scenario: Another conversation's task
- **WHEN** the main conversation is shown, `Dev server` is its task and `Watch tests` is subagent `Explore`'s, both run, and the user chooses `Watch tests`
- **THEN** the menu listed them under `Main conversation` and `Explore`, the zone shows `Explore`'s conversation, and `Watch tests`'s sheet is open

#### Scenario: A task with a tool call
- **WHEN** subagent `Explore`'s running shell task has a tool call, and the user chooses it
- **THEN** that call's sheet opens, saying `Shell, running, started by Explore` under its title

#### Scenario: Finished tasks hidden
- **WHEN** `Dev server` runs and `Build` and `Lint`, `Explore`'s only tasks, have ended
- **THEN** the menu lists `Dev server` under `Main conversation`, no `Explore` heading, and `Show 2 finished`; choosing it lists `Explore` with both

#### Scenario: All ended
- **WHEN** the session's only task has ended
- **THEN** the button reads `Tasks`, and its menu holds only `Show 1 finished`, which lists the task as ended

#### Scenario: Nothing in the background
- **WHEN** the session has never had a background task
- **THEN** the breadcrumb ends with the conversation item

## ADDED Requirements

### Requirement: Showing the finished rows
A menu with finished rows hidden SHALL end, after a separator, in `Show N finished`, N the rows it adds. Choosing it by pointer or keyboard SHALL list them in place with the menu open and the row highlighted, reading `Hide finished`, which folds them again. With none hidden there SHALL be no row, and every opening SHALL start folded.

#### Scenario: Show them all
- **WHEN** the user chooses `Show 6 finished`, by pointer or with enter on it
- **THEN** the six are listed in place, the menu stays open, the row reads `Hide finished` and is highlighted, and choosing it again folds the list

#### Scenario: A new opening
- **WHEN** the user closes an expanded menu and opens it again
- **THEN** it opens folded

#### Scenario: Nothing hidden
- **WHEN** every row is shown
- **THEN** the menu has no `Show N finished` row
