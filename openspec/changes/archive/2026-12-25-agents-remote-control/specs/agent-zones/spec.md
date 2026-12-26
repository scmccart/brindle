# agent-zones Specification Delta

## ADDED Requirements

### Requirement: The Remote Control button
While the session's agent offers Remote Control and the server can change it, an agent zone SHALL show a `Remote` button after the session's options in the prompt input's bottom row: with a dot while it is on, muted without one while it is off or unknown, and with a spinner while it is changing. It SHALL change only when the server reports the state changed. It SHALL NOT be a keyboard stop. Its accessible name SHALL say that it is connected, not connected, or changing, and none of these while it isn't known.

#### Scenario: Connected
- **WHEN** the agent reports Remote Control connected as the session starts
- **THEN** the button shows its dot, and the conversation has no message about it

#### Scenario: Not offered
- **WHEN** the agent offers no Remote Control command
- **THEN** the prompt input's bottom row has no `Remote` button

#### Scenario: Not known
- **WHEN** the agent offers Remote Control and has reported nothing of it
- **THEN** the button is muted, with no dot

### Requirement: Remote Control's menu
A pointer press on the `Remote` button SHALL open a menu anchored to it. While Remote Control is on, the menu SHALL be headed `Remote Control connected` and hold Open Session Link and Copy Session Link when there is a link, and Turn Off. Otherwise it SHALL be headed `Remote Control` and hold Turn On.

#### Scenario: Copy the link
- **WHEN** Remote Control is on with a link and the user chooses Copy Session Link
- **THEN** the clipboard holds that link

#### Scenario: Turned off
- **WHEN** the user chooses Turn Off and the agent confirms it
- **THEN** the button shows a spinner, then is muted with no dot, and the conversation has no new message

#### Scenario: On without a link
- **WHEN** Remote Control is on and the server has no link
- **THEN** the menu holds only Turn Off

### Requirement: When Remote Control can't be changed
While the agent works, Turn On and Turn Off SHALL be disabled and say the agent is working. While the state is changing, a press on the button SHALL open nothing, and a menu open as it starts to change SHALL close, giving the focus back. While a request for a change isn't answered, another SHALL ask nothing. A refused change SHALL show its reason on the window's notice line. Escape and Stop Agent Turn SHALL send the server a stop while the state is changing, as while a turn runs.

#### Scenario: Stopping a change
- **WHEN** Remote Control is changing with no turn running, and the user presses escape in the zone
- **THEN** the server receives a stop, and holding the key sends no other

#### Scenario: The menu is open as it changes
- **WHEN** the user has the menu open from the prompt input, and the server reports the state changing
- **THEN** the menu closes, and what the user types goes to the prompt input

#### Scenario: While the agent works
- **WHEN** a turn runs and the user opens the menu while Remote Control is on with a link
- **THEN** Turn Off is disabled and says the agent is working, and Copy Session Link still works

#### Scenario: Refused
- **WHEN** the server refuses the change
- **THEN** the notice line shows its reason, and the button is as it was

### Requirement: The session link stays out of the dump
The debug dump of an agent zone SHALL say whether Remote Control is on, off, changing, or unknown while its button shows, and SHALL NOT hold the session link of its state.

#### Scenario: Connected with a link
- **WHEN** Remote Control is on with a link and the zone is dumped
- **THEN** the dump has `remote=on`, and nothing of the link

### Requirement: Remote Control in the command palette
The command palette SHALL list Turn Agent Remote Control On while the active agent zone's Remote Control is off or unknown, Turn Agent Remote Control Off while it is on, and Copy Remote Control Link while there is a link, each doing what its menu row does. It SHALL list none of them while the state is changing, or where the zone shows no `Remote` button.

#### Scenario: While it's on
- **WHEN** the active zone's Remote Control is on with a link
- **THEN** the palette lists Turn Agent Remote Control Off and Copy Remote Control Link, and not Turn Agent Remote Control On

#### Scenario: In a terminal zone
- **WHEN** a terminal zone is active
- **THEN** the palette lists none of them
