## ADDED Requirements

### Requirement: Rewind and Fork on a user message
A user message SHALL show a Rewind action when its point allows rewinding, the agent declared rewind on ACP v1, the agent is ready, no turn runs and no prompt waits. It SHALL show a Fork action when its point allows forking, the conversation can be forked, the agent is ready and no turn runs. Each SHALL be an icon button in the message's footer with a tooltip, `Rewind to here` and `Fork from here`. Neither SHALL show while a turn runs, or with a terminal server that doesn't take them.

#### Scenario: Both actions
- **WHEN** an idle zone's conversation can be forked, its agent declared rewind, and a user message has a point allowing fork and rewind
- **THEN** that message's footer shows Rewind and Fork

#### Scenario: During a turn
- **WHEN** a turn is running
- **THEN** no user message shows Rewind or Fork

#### Scenario: The first message
- **WHEN** the agent announced no cursor for the conversation's first user message
- **THEN** that message shows neither action

### Requirement: Rewinding asks first
Rewind SHALL open a confirmation titled `Rewind the conversation?`, saying that the agent forgets this message and everything after it and that files it changed aren't changed back, with Cancel focused and a `Rewind` action. Confirming SHALL ask the terminal server to rewind; Cancel SHALL send nothing. A refused rewind SHALL show its reason on the notice line and change nothing.

#### Scenario: Cancelled
- **WHEN** the user presses Rewind and chooses Cancel
- **THEN** nothing is sent and the conversation is unchanged

#### Scenario: Refused
- **WHEN** the user confirms a rewind and the agent answers that background work is running
- **THEN** the notice line says background work is running and rewinding would stop it, and the conversation is unchanged

### Requirement: A rewound message returns to the input
When a rewind succeeds, the conversation SHALL end before the rewound message with the rewind notice, and an empty prompt input SHALL hold the rewound message's text, without its attachments. A prompt input holding a draft SHALL keep it.

#### Scenario: Rewound
- **WHEN** the user presses Rewind on user message `two`, confirms, and the agent rewinds
- **THEN** the conversation ends with `one`'s answer and the rewind notice, and the prompt input holds `two`

#### Scenario: A draft is kept
- **WHEN** the prompt input holds a draft and a rewind succeeds
- **THEN** the draft is unchanged

### Requirement: A fork opens as a chosen conversation
Fork SHALL ask the terminal server to fork before that message. The new conversation SHALL open as a conversation chosen in the conversations palette opens from a zone whose agent runs: the palette asks Split Right, Split Down or New Tab, and the new zone continues the fork. Escape at that question SHALL open nothing and say the fork is under Agent Conversations…. A refused fork SHALL show its reason on the notice line.

#### Scenario: Fork from a message into a split
- **WHEN** the user presses Fork on user message `two`, the agent forks to `f1`, and the user chooses Split Right
- **THEN** a zone to the right continues conversation `f1`, and the first zone's conversation is unchanged

#### Scenario: Escape
- **WHEN** the agent forks and the user presses escape at the question
- **THEN** no zone opens, and the notice line says the fork is under Agent Conversations…

### Requirement: Rewind and fork from the palette
`Rewind Agent Conversation…` SHALL list the zone's user messages that offer Rewind, newest first, each by its first line, and choosing one SHALL open the rewind confirmation. `Fork Agent Conversation…` SHALL list `Whole conversation` first when the conversation can be forked, then the user messages that offer Fork, and choosing one SHALL fork there. Each SHALL be listed only in an agent zone, while it has something to offer.

#### Scenario: Rewind from the palette
- **WHEN** the user runs Rewind Agent Conversation… and chooses `two`
- **THEN** the rewind confirmation opens for that message

#### Scenario: Fork the whole conversation
- **WHEN** the user runs Fork Agent Conversation… and chooses `Whole conversation`, then New Tab
- **THEN** a new tab's zone continues the forked conversation

#### Scenario: Nothing to rewind
- **WHEN** no user message of the zone offers Rewind
- **THEN** Rewind Agent Conversation… isn't listed in the command palette

### Requirement: Conversation rows show the agent's state
When the agent says a listed conversation is running, needs input, is reviewing or has failed, its row SHALL say so after the time, before `open`. The time SHALL be when the conversation was last prompted when the agent says, else when it was last active. A conversation continued with `-c` SHALL be the one last prompted, else the one last active.

#### Scenario: Needs input
- **WHEN** the agent lists `Fix the upload test`, last prompted two hours ago, needing input
- **THEN** its row shows `2 hours ago · needs input`

#### Scenario: Running and open
- **WHEN** a listed conversation is running and a zone shows it
- **THEN** its row shows its time, then `running`, then `open`

### Requirement: Archived conversations in the palette
When the agent serves the session index, the conversations palette SHALL end with an `Archived conversations…` row listing the archived conversations of that profile and directory, under a title naming them archived, with escape going back. Choosing an archived conversation SHALL unarchive it, then open it as any chosen conversation, saying on the notice line that it was unarchived. A refused unarchive SHALL show its reason and open nothing.

#### Scenario: Listing archived conversations
- **WHEN** the agent serves the index and the user chooses `Archived conversations…`
- **THEN** the palette lists the agent's archived conversations in that directory

#### Scenario: Opening an archived conversation
- **WHEN** the user chooses archived conversation `Old spike`
- **THEN** the agent unarchives it, it opens as a chosen conversation, and the notice line says `Old spike` was unarchived

#### Scenario: An agent without the index
- **WHEN** the agent doesn't serve the index
- **THEN** the palette has no `Archived conversations…` row

### Requirement: Archiving from the palette
`Archive Agent Conversation…` SHALL list the profile's conversations in the directory as the conversations palette does, and choosing one SHALL archive it and say on the notice line that it is under Archived conversations…. A conversation a zone shows SHALL be listed disabled, saying to close its zone to archive it. It SHALL be listed where the conversations palette is, and an agent's refusal SHALL show in the palette's place.

#### Scenario: Archive
- **WHEN** the user runs Archive Agent Conversation… and chooses `Add paging`
- **THEN** the agent archives it, the notice line says it is under Archived conversations…, and the conversations palette no longer lists it

#### Scenario: An open conversation
- **WHEN** a zone shows `Fix the upload test` and the user runs Archive Agent Conversation…
- **THEN** its row is disabled and says to close its zone to archive it

### Requirement: Renaming from the palette
`Rename Agent Conversation…` SHALL list the profile's conversations in the directory as the conversations palette does, and choosing one SHALL ask for its title in the `Rename conversation` prompt, holding its current title. A conversation a zone shows SHALL be renamed through that zone, as `/rename` renames it; any other through the agent's index. An agent's refusal SHALL show in the palette's place.

#### Scenario: Rename a listed conversation
- **WHEN** the user runs Rename Agent Conversation…, chooses `Add paging` and enters `Paging API`
- **THEN** the agent renames it to `Paging API`, and the conversations palette lists it so

#### Scenario: Rename an open conversation
- **WHEN** a zone shows `Fix the upload test` and the user renames it to `Upload test` from the palette
- **THEN** that zone's tab and its conversation take the title `Upload test`, as with `/rename`
