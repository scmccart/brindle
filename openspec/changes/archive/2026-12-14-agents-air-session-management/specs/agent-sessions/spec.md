## MODIFIED Requirements

### Requirement: The server declares AIR and compaction
In every agent session's `initialize`, whatever its profile, agent or settings, the server SHALL declare AIR in `clientCapabilities._meta.jetbrains.air` at `version` 1 with exactly the capabilities `diffPatch`, `sessionFailure`, `recommendedValue`, `loadReplayEnd`, `sessionIndex` and `sessionRewind`. It SHALL declare `clientCapabilities.session` `compaction`, `promptSuggestions` and `cursors`. The rest of `initialize` SHALL be as without them.

#### Scenario: Initialize
- **WHEN** a client starts an agent session running the fake ACP agent
- **THEN** the agent receives `initialize` with `session.compaction`, `session.promptSuggestions`, `session.cursors` and `_meta.jetbrains.air` holding `version` 1 and the capabilities `diffPatch`, `sessionFailure`, `recommendedValue`, `loadReplayEnd`, `sessionIndex` and `sessionRewind`, beside the capabilities it had before

#### Scenario: Every profile declares AIR
- **WHEN** two agent sessions start with different profiles and agents
- **THEN** each agent receives the same AIR declaration in its `initialize`

## ADDED Requirements

### Requirement: The server reads what the agent offers for its conversations
The server SHALL read from the agent's `initialize` answer whether it serves the session index, archive, rename and rewind (AIR capabilities `sessionIndex`, `sessionArchive`, `sessionRename`, `sessionRewind`, at AIR version 1), and whether it forks (`sessionCapabilities.fork`). Archive and rename SHALL count only with the index. A missing, malformed or other-version declaration SHALL read as none, without failing the session. Clients SHALL learn whether the conversation can be forked.

#### Scenario: An agent with the index
- **WHEN** the fake agent answers `initialize` with AIR capabilities `sessionIndex`, `sessionArchive`, `sessionRename` and `sessionRewind`, and `sessionCapabilities.fork`
- **THEN** the session's conversation says it can be forked, and the server sends archive, rename and rewind requests to it when asked

#### Scenario: A malformed declaration
- **WHEN** the agent's AIR capabilities are the string `all` instead of a list
- **THEN** the session starts as usual, and a request to archive or rewind is refused saying the agent can't

### Requirement: Cursors before user messages become points
The server SHALL place each session cursor the agent announces that sits right before a user message on that message, as a point allowing rewind, fork or both: anchored before that message, or after the last agent entity the log identifies before it with none identified between. A cursor SHALL be placed when first announced or never; one that can't be read or placed, or allows nothing, SHALL be ignored. Points SHALL be kept with the log, sent to clients and kept across a core restart.

#### Scenario: A live prompt's cursor
- **WHEN** the agent's message `m1` is in the log, the client sends a prompt, and the agent announces cursor `c2` anchored after `m1` allowing fork and rewind
- **THEN** the prompt's user message has a point `c2` allowing fork and rewind

#### Scenario: An end cursor
- **WHEN** the agent's turn ends with message `m1` and the agent announces cursor `e1` anchored after `m1` allowing fork, before any later prompt
- **THEN** no user message gets a point from `e1`, and the next prompt's cursor anchored after `m1` is placed on that prompt

#### Scenario: A cursor after a compaction
- **WHEN** the agent compacts the conversation, the client sends a prompt, and the agent announces a cursor anchored after that compaction allowing fork and rewind
- **THEN** the prompt's user message has that point

#### Scenario: A replayed cursor
- **WHEN** a load replays user message `u1` into a fresh log and the agent announces cursor `c1` anchored before `u1` allowing fork
- **THEN** that user message has a point allowing fork

#### Scenario: A cursor that can't be placed
- **WHEN** the agent announces a cursor anchored after a tool call that is followed by another agent message before the next user message
- **THEN** no user message gets a point, and the session goes on

#### Scenario: A notice between
- **WHEN** the agent's message `m1` is followed in the log by a notice, the client sends a prompt, and the agent announces a cursor anchored after `m1`
- **THEN** the prompt's user message has that point

### Requirement: A replay into a kept log keeps its points
When a load replays a conversation into a log the server kept, the replay's cursors SHALL leave the log's points as they are.

#### Scenario: A muted replay
- **WHEN** a kept log's user message `two` has point `c2`, and a load replays the conversation with cursor `c2` anchored before the replayed `two`
- **THEN** `two` still has point `c2`, and no other user message gains a point

### Requirement: A point follows its cursor's updates
A later update of a placed cursor SHALL change only what its point allows; an update allowing neither rewind nor fork SHALL remove the point. A newer cursor placed on the same user message SHALL replace the older point.

#### Scenario: Capabilities cleared
- **WHEN** a user message has point `c2`, and the agent updates `c2` with capabilities `null`
- **THEN** the user message has no point

#### Scenario: A newer cursor
- **WHEN** a user message has point `c2`, and the agent places cursor `c3` on the same message
- **THEN** the user message's point is `c3`

### Requirement: A client rewinds a conversation to before a user message
A client SHALL be able to ask to rewind the conversation to before a user message whose point allows it. The server SHALL send `_session/rewind` with that cursor and answer once the agent has. When the agent rewinds, the server SHALL cut the log from that message on, keeping the conversation, options, commands and plans, and SHALL add a notice that the conversation was rewound and files weren't changed back. Prompts sent meanwhile SHALL wait for the answer.

#### Scenario: Rewound
- **WHEN** the log holds prompts `one`, `two` and `three` with their answers, the client asks to rewind to before `two`, and the agent answers `{"rewound": true}`
- **THEN** the log holds `one` and its answer followed by the rewind notice, and the client's request succeeds

#### Scenario: A prompt during the rewind
- **WHEN** a client sends a prompt after the rewind request and before the agent's answer
- **THEN** the agent receives the prompt after its rewind answer, and it follows the cut

#### Scenario: A page after the cut
- **WHEN** a client attaches after a rewind
- **THEN** its page holds no entry that was cut

#### Scenario: The next prompt after a rewind
- **WHEN** the log was rewound to before `two`, the client sends prompt `four`, and the agent announces a cursor anchored after `one`'s answer allowing fork and rewind
- **THEN** `four` has that point

### Requirement: Refusing a rewind before sending it
A rewind request SHALL be refused with an error saying why, and the agent SHALL receive nothing, when the agent isn't ready, a turn runs, a prompt waits, a rewind, clear or fork is out, the agent didn't declare rewind, or the user message has no point allowing it. The server SHALL never cancel a turn to rewind.

#### Scenario: While a turn runs
- **WHEN** a turn is running and the client asks to rewind
- **THEN** the request is refused saying to stop the agent's turn first, and the agent receives nothing

### Requirement: The agent declines a rewind
When the agent answers that it didn't rewind, the server SHALL cut nothing and refuse the request in plain words for each of the agent's reasons: it is busy, background work would stop, the message is before a compaction, it refused, or it couldn't save the rewind; any other reason SHALL be named. When the agent answers with an error, the server SHALL cut nothing, add a notice with its message and refuse with it; an unknown-cursor error SHALL also remove the point.

#### Scenario: Background work
- **WHEN** the agent answers `{"rewound": false, "reason": "backgroundWork"}`
- **THEN** the log is unchanged, and the request is refused saying background work is running and rewinding would stop it

#### Scenario: An unknown reason
- **WHEN** the agent answers `{"rewound": false, "reason": "quotaHold"}`
- **THEN** the request is refused saying the agent didn't rewind, naming `quotaHold`

#### Scenario: An unknown cursor
- **WHEN** the agent answers the rewind with error `-32602`
- **THEN** the log is unchanged except for a notice with the agent's message, and that user message no longer has a point

### Requirement: A rewind survives a core restart
A rewind out when the terminal server's core restarts SHALL still cut the log when the agent's answer arrives, and the cut SHALL reach clients that attach again. The client's request SHALL fail with the connection's error.

#### Scenario: Killed mid-rewind
- **WHEN** a rewind is out, the core is killed and restarted, and the agent then answers `{"rewound": true}`
- **THEN** a client attaching again sees the log cut and the rewind notice

### Requirement: A client forks a conversation
A client SHALL be able to ask to fork the conversation, whole or before a user message whose point allows forking. The server SHALL send `session/fork` with that cursor or none, then close the new conversation on that agent, and answer with the new conversation's id and directory. The source SHALL be unchanged. The request SHALL be refused saying why when the conversation can't be forked, the agent isn't ready, or a turn, rewind, clear or fork is out, and with the agent's message on its error.

#### Scenario: Fork before a message
- **WHEN** the client asks to fork before a user message with point `c2`, and the agent answers `session/fork` with session `f1`
- **THEN** the agent receives `session/fork` with cursor `c2` and then `session/close` of `f1`, and the client receives conversation `f1` in the session's directory

#### Scenario: Fork of the whole conversation
- **WHEN** the client asks to fork without naming a message
- **THEN** the agent receives `session/fork` with no cursor

#### Scenario: An agent that can't fork
- **WHEN** the agent's `initialize` offered no fork, and the client asks to fork
- **THEN** the request is refused saying the agent can't fork conversations, and the agent receives nothing

### Requirement: Listing with the agent's index
When the agent serves the session index, a list request SHALL ask for up to 100 conversations a page: those not archived, or, when the client asks, the archived ones only. The reply SHALL say the agent serves the index and give each conversation's archived flag, state (running, idle, needs input, reviewing or failed; unknown ones left out) and last prompt time, when the agent says. An archived list from an agent without the index SHALL be refused saying it can't list them.

#### Scenario: Index facts
- **WHEN** the agent serves the index and lists a conversation whose AIR row holds `state` `requires_action` and `lastPromptAt` `2026-12-10T09:00:00Z`
- **THEN** the client receives it as needing input, prompted at that time, and the reply says the agent serves the index

#### Scenario: Archived only
- **WHEN** the client asks for the archived conversations
- **THEN** the agent receives `session/list` whose AIR list record asks for `archived` conversations, and the client receives them marked archived

#### Scenario: Without the index
- **WHEN** the agent doesn't serve the index and the client asks for the archived conversations
- **THEN** the request is refused saying the agent can't list archived conversations

#### Scenario: Rows without a state
- **WHEN** the agent serves the index and its AIR rows hold `archived` and `lastPromptAt` but no `state`
- **THEN** the client receives each conversation with its last prompt time and no state

#### Scenario: The last page
- **WHEN** the agent answers a list with `"nextCursor": null`
- **THEN** the client's reply offers no next page

### Requirement: Archiving and renaming a listed conversation
A client of a ready or choosing agent session SHALL be able to ask its agent to archive, unarchive or rename one of its conversations by id, when the agent serves archive or rename. The server SHALL send `_session/archive`, `_session/unarchive` or `_session/rename`, answer once the agent has, and give the agent's errors in its words. The server SHALL never send `session/delete`.

#### Scenario: Archive
- **WHEN** a choosing session's agent serves archive, and the client asks to archive conversation `c7`
- **THEN** the agent receives `_session/archive` for `c7`, and the client's request succeeds when it answers

#### Scenario: Rename an archived Codex thread
- **WHEN** the client asks to rename `c7`, and the agent answers with error `-32600` whose reason is `archived`
- **THEN** the request is refused saying an archived conversation can't be renamed

#### Scenario: Rename an archived conversation the agent allows
- **WHEN** `c7` is archived, the client asks to rename it, and the agent answers `{}`
- **THEN** the client's request succeeds

### Requirement: An agent's error gives its details
Where the server says an agent's error in its words (a refused rewind, fork, archive, rename or continue), it SHALL give the error's message followed by the error's `data.details` when that is non-empty text.

#### Scenario: An archived Codex thread continued
- **WHEN** a client continues conversation `c7`, and the agent answers `session/load` with error `-32603` `Internal error` whose `data.details` is `session c7 is archived`
- **THEN** the session's refusal says the agent couldn't continue the conversation, with `Internal error: session c7 is archived`

### Requirement: Refusing an archive or rename
An archive or rename request SHALL be refused saying why, sending the agent nothing, when the agent doesn't serve it, when it names the session's own conversation (an archive saying to close its zone first, a rename saying to rename it in its zone), when another archive or rename is out on the session, or when a title cleans to nothing.

#### Scenario: The session's own conversation
- **WHEN** the client asks to archive the conversation the session shows
- **THEN** the request is refused saying to close its zone first, and the agent receives nothing

#### Scenario: An empty title
- **WHEN** the client asks to rename a listed conversation to three spaces
- **THEN** the request is refused saying the title is empty, and the agent receives nothing
