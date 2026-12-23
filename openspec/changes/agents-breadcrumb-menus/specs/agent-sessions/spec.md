# Spec Delta

## ADDED Requirements

### Requirement: The main conversation is told of subagents' requests
On protocol 4 the server SHALL send the attached client, with the main log's events, each permission request pending in a subagent's log: the subagent, the request's entry, the request, and its tool call when that log holds it, again when that call changes. A replay SHALL hold those still pending, oldest first. The main log SHALL NOT hold them.

#### Scenario: Not watching
- **WHEN** a client that watches no subagent is attached and subagent `child-1` asks permission for a call that edits `src/a.rs`
- **THEN** the client receives the request, naming `child-1`, with the call and its change

#### Scenario: Attached later
- **WHEN** the request is pending, the core restarts, and a client attaches
- **THEN** its replay holds the request once, and it can answer it

### Requirement: A subagent's request is settled once
The client SHALL answer a subagent's request by naming the subagent's conversation, and only the first answer SHALL count; a later one SHALL be refused as already answered. The server SHALL tell the attached client when a request it was told of is settled: by an answer, a cancel, a trim, or the subagent's end, each of the last three answering the agent cancelled. A request that comes after its subagent ended SHALL be answered cancelled at once, and told of to nobody.

#### Scenario: Settled
- **WHEN** a client answers that request naming `child-1`'s conversation
- **THEN** the agent receives the answer, and the client is told the request is settled

#### Scenario: The subagent ends first
- **WHEN** `child-1` ends while its request is pending
- **THEN** the agent is answered cancelled, and the client is told the request is settled

#### Scenario: Asked after the end
- **WHEN** `child-1` has ended and then asks permission
- **THEN** the agent is answered cancelled, `child-1`'s log says why, and the session isn't blocked

#### Scenario: Answered twice
- **WHEN** a client answers that request `allow`, and then answers it `reject`
- **THEN** the agent receives `allow` alone, and the second answer is refused as already answered

### Requirement: Every subagent keeps a log
A session SHALL hold at most 64 subagents; a later one's traffic SHALL be dropped and the main log SHALL say so once. Each held subagent SHALL keep a log, at most 4 of them full and the rest short, through its end, a rewind, a continue into another conversation, and a restart of the terminal server.

#### Scenario: Kept across a restart
- **WHEN** 64 subagents have ended and the terminal server restarts
- **THEN** each one's log still holds its last entries

#### Scenario: After a rewind
- **WHEN** subagent `child-1` ran and the user rewinds the conversation
- **THEN** `child-1` is ended, and a client that watches it still gets its entries

### Requirement: Which subagent logs are full
A new subagent SHALL get a full log, the full log of the subagent that ended first being made short when there are 4; when all of those still run, it SHALL get a short one.

#### Scenario: A fifth subagent
- **WHEN** four subagents have full logs, the first of them has ended, and a fifth is announced
- **THEN** the fifth has a full log, and the first keeps the end of its log as a short one

#### Scenario: Every full log's subagent still runs
- **WHEN** four subagents have full logs and still run, and a fifth is announced and sends text
- **THEN** the fifth's log holds the text, and the four keep theirs

### Requirement: Subagent logs are trimmed to their end
A full subagent log SHALL be trimmed as the main log is, within 624 KiB, its text entries holding at most 128 KiB each; a short one within 64 KiB, down to 48 KiB, its text entries holding at most 16 KiB each. Streamed text past an entry's bound SHALL continue in a new entry. A request in entries trimmed away SHALL be answered cancelled.

#### Scenario: A long subagent conversation
- **WHEN** subagent `child-1`'s full log passes 624 KiB
- **THEN** its oldest entries are dropped until it is within its trim mark, and its newest entry is kept

#### Scenario: Long streamed text
- **WHEN** subagent `child-1`, with a full log, streams 200 KiB of text in one message
- **THEN** its log holds the text in two entries

### Requirement: A subagent log's newest entry is cut, not dropped
The newest entry of a subagent's log SHALL always be kept, and when it alone passes the trim's mark SHALL be cut to it: a text to its end; a tool call to its title, kind, state, and the end of its output, saying that content was left out; a permission request to its options and the start of its title and description, pending as it was.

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

### Requirement: A blocked subagent blocks its session
While the agent is ready and a subagent is blocked on a permission request, the session list SHALL show the session's activity as `blocked`, whatever the main conversation's turn is doing.

#### Scenario: After the main turn
- **WHEN** an agent session's turn has ended with `end_turn` and its subagent waits on a permission request
- **THEN** the list shows it as `blocked`, and as `done` once the request is answered

#### Scenario: Announced again while it waits
- **WHEN** a subagent waits on a permission request and the agent announces it again
- **THEN** the list still shows the session as `blocked` until the request is answered

#### Scenario: The agent exited
- **WHEN** the agent exits while its subagent waits on a permission request
- **THEN** the session's activity is `error`

## MODIFIED Requirements

### Requirement: A subagent is linked to the call that started it
The server SHALL link a subagent to the tool call that started it, in its parent's log, only from what the agent sent: the first of the subagent's updates naming as its parent tool use a call its parent's log holds. When none does, the subagent SHALL stay unlinked, reachable from the conversation menu alone.

#### Scenario: Linked by its parent tool use
- **WHEN** the main log holds tool calls `call_a` and `call_b`, and subagent `child-1`'s first tool call carries `_meta.claudeCode.parentToolUseId` `call_b`
- **THEN** `child-1` is linked to `call_b`

#### Scenario: A call the log doesn't hold
- **WHEN** subagent `child-1`'s tool calls carry `_meta.claudeCode.parentToolUseId` `toolu_9`, a call the agent never reported
- **THEN** the subagent is unlinked

## REMOVED Requirements

### Requirement: Subagent conversations are bounded
**Reason**: No subagent's log is dropped for another's any more; replaced by "Every subagent keeps a log" and "Which subagent logs are full".
**Migration**: A log a checkpoint says was dropped reads as an empty short log.

### Requirement: A subagent's log is trimmed
**Reason**: A log is cut to its end rather than dropped; replaced by "Subagent logs are trimmed to their end".
**Migration**: None.

### Requirement: A client watches one subagent conversation
**Reason**: There is no gone log to refuse; replaced by "Watching one subagent's conversation".
**Migration**: None.
