## MODIFIED Requirements

### Requirement: Agent sessions in the sessions palette
The sessions palette SHALL list detached agent sessions with the terminals of their endpoint, each row marked as an agent with its activity in place of a title, followed by its conversation's title when it has one and by when the agent last said the conversation changed (`updated 5 minutes ago`, `updated yesterday`, or a date) when it said so, and its command and directory. Enter on such a row SHALL attach it as a new agent tab, with the profile "Launch reattaches detached agent sessions" in `session-restore` gives it, and `picker_kill` SHALL end it.

#### Scenario: Attach a detached agent
- **WHEN** an agent session waiting on a permission request is detached, and the user runs "Attach Session…"
- **THEN** its row is marked as an agent that is blocked, and enter on it opens an active agent tab showing the conversation and the pending request

#### Scenario: Kill a detached agent
- **WHEN** the user highlights a detached agent session's row and presses ctrl-shift-delete
- **THEN** the agent ends and its row disappears

#### Scenario: A titled conversation
- **WHEN** a detached agent session's conversation is titled `Build` and its turn ended, and the user runs "Attach Session…"
- **THEN** its row reads `agent · done · Build`, and typing `build` in the palette keeps it listed

#### Scenario: When the conversation changed
- **WHEN** a detached agent session's conversation is titled `Build`, its agent last said it changed on 1970-01-01, and the user runs "Attach Session…"
- **THEN** its row reads `agent · done · Build · updated 1970-01-01`
