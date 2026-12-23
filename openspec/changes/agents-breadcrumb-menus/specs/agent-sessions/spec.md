# Spec Delta

## ADDED Requirements

### Requirement: The main conversation is told of subagents' requests
On protocol 4 the server SHALL send the attached client, with the main log's events, each permission request pending in a subagent's log: the subagent, the request's entry, the request, and its tool call when that log holds it; and SHALL say when the request is settled, by an answer, a cancel, a trim, or the subagent's end, which SHALL answer it cancelled. When the tool call changes while the request is pending, the server SHALL send the request again with the call as it is. A replay SHALL hold those still pending, oldest first. The main log SHALL NOT hold them, and the client SHALL answer them by naming the subagent's conversation. Only the first answer SHALL count; a later one SHALL be refused as already answered.

#### Scenario: Not watching
- **WHEN** a client that watches no subagent is attached and subagent `child-1` asks permission for a call that edits `src/a.rs`
- **THEN** the client receives the request, naming `child-1`, with the call and its change

#### Scenario: Settled
- **WHEN** a client answers that request naming `child-1`'s conversation
- **THEN** the agent receives the answer, and the client is told the request is settled

#### Scenario: The subagent ends first
- **WHEN** `child-1` ends while its request is pending
- **THEN** the agent is answered cancelled, and the client is told the request is settled

#### Scenario: Attached later
- **WHEN** the request is pending, the core restarts, and a client attaches
- **THEN** its replay holds the request once, and it can answer it

### Requirement: Every subagent keeps a log
A session SHALL hold at most 64 subagents; a later one's traffic SHALL be dropped and the main log SHALL say so once. Each held subagent SHALL keep a log: at most 4 full ones, and short ones for the rest. A new subagent SHALL get a full log, the full log of the subagent that ended first being made short when there are 4; when all of those still run, it SHALL get a short one. A rewind, or a continue into another conversation, SHALL end the subagents and keep their logs. The logs SHALL survive a restart of the terminal server.

#### Scenario: A fifth subagent
- **WHEN** four subagents have full logs, the first of them has ended, and a fifth is announced
- **THEN** the fifth has a full log, and the first keeps the end of its log as a short one

#### Scenario: Every full log's subagent still runs
- **WHEN** four subagents have full logs and still run, and a fifth is announced and sends text
- **THEN** the fifth's log holds the text, and the four keep theirs

#### Scenario: Kept across a restart
- **WHEN** 64 subagents have ended and the terminal server restarts
- **THEN** each one's log still holds its last entries

#### Scenario: After a rewind
- **WHEN** subagent `child-1` ran and the user rewinds the conversation
- **THEN** `child-1` is ended, and a client that watches it still gets its entries

### Requirement: Subagent logs are trimmed to their end
A full subagent log SHALL be trimmed as the main log is, within 624 KiB, its text entries holding at most 128 KiB each; a short one within 64 KiB, down to 48 KiB, its text entries holding at most 16 KiB each. Streamed text past an entry's bound SHALL continue in a new entry. The newest entry SHALL always be kept, and when it alone passes the trim's mark SHALL be cut to it: a text to its end, a tool call to its title, kind, state, and the end of its output, saying that content was left out; a pending permission request to its options and the start of its title and description, still pending. A request in entries trimmed away SHALL be answered cancelled. A trim or a cut SHALL NOT answer a request any other way.

#### Scenario: A long subagent conversation
- **WHEN** subagent `child-1`'s full log passes 624 KiB
- **THEN** its oldest entries are dropped until it is within its trim mark, and its newest entry is kept

#### Scenario: Long streamed text
- **WHEN** subagent `child-1`, with a full log, streams 200 KiB of text in one message
- **THEN** its log holds the text in two entries

#### Scenario: Made short
- **WHEN** ended subagent `child-1`'s full log of 500 KiB is made short, and its last entry is a 100 KiB message
- **THEN** the log holds that message's end, within 48 KiB, and nothing older

#### Scenario: A large last call
- **WHEN** a short log's newest entry is a tool call whose content alone is 200 KiB
- **THEN** the log keeps the call with its title, its state, and the end of its output, and the call says content was left out

### Requirement: Watching one subagent's conversation
On protocol 4, when the server's welcome says it can, a client SHALL be able to watch one subagent conversation of an attached session at a time: the server SHALL answer with its newest page, then send its events, until a later watch replaces it, a watch of none ends it, or the client detaches. A subagent's log's events SHALL go only to a client watching it; its record and its pending requests, with the main log, to the attached client. A watch of a subagent not held SHALL be refused.

#### Scenario: Watching
- **WHEN** subagent `child-1` has five entries and a client watches it, and then the agent sends a sixth
- **THEN** the client receives a page holding the five entries, then the sixth

#### Scenario: Not watching
- **WHEN** a client attached to the session watches nothing, and the agent sends an entry on `child-1`, then ends it
- **THEN** the client receives the change to `child-1`'s record and not the entry; once it watches `child-1`, its page holds the entry

#### Scenario: An unknown subagent
- **WHEN** a client watches subagent 9 of a session that holds two
- **THEN** the server answers with an error, and the watch the client had goes on

## MODIFIED Requirements

### Requirement: The session list shows agent sessions
On protocol 4 the session list SHALL mark each agent session with its activity (`idle`, `working`, `blocked`, `done` or `error`, the names of program status), the name the agent gave in `initialize`, its conversation's title when it has one, and the time the agent last said the conversation changed (`updatedAt`) when it said one, whatever the agent's state. `working` covers starting, logging in and a running turn, `blocked` a pending permission request, a subagent's included, `done` a turn that ended with `end_turn`, `idle` a cancelled turn or a new session, and `error` everything that stopped the agent or a turn, a login demand included.

#### Scenario: Blocked and done
- **WHEN** one agent session waits on a permission request and another has finished a turn with `end_turn`
- **THEN** the list shows the first as `blocked` and the second as `done`

#### Scenario: A subagent waits
- **WHEN** an agent session's turn has ended with `end_turn` and its subagent waits on a permission request
- **THEN** the list shows it as `blocked`

#### Scenario: Turn refused by the model
- **WHEN** an agent ends a turn with stop reason `refusal`
- **THEN** the session's activity is `error`

#### Scenario: Logging in
- **WHEN** an agent session's agent is logging in
- **THEN** the list shows it as `working`

#### Scenario: A titled conversation
- **WHEN** an agent has titled its conversation `Hello.txt file creation` and finished its turn
- **THEN** the list shows the session as `done` with the title `Hello.txt file creation`

#### Scenario: Untitled
- **WHEN** an agent session's agent has given no title
- **THEN** the list shows the session with no title

## REMOVED Requirements

### Requirement: Subagent conversations are bounded
**Reason**: No subagent's log is dropped for another's any more; replaced by "Every subagent keeps a log".
**Migration**: A log a checkpoint says was dropped reads as an empty short log.

### Requirement: A subagent's log is trimmed
**Reason**: A log is cut to its end rather than dropped; replaced by "Subagent logs are trimmed to their end".
**Migration**: None.

### Requirement: A client watches one subagent conversation
**Reason**: There is no gone log to refuse; replaced by "Watching one subagent's conversation".
**Migration**: None.
