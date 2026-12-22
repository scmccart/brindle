# Spec Delta

## ADDED Requirements

### Requirement: The main conversation is told of subagents' requests
On protocol 4 the server SHALL send the attached client, with the main log's events, each permission request pending in a subagent's log: the subagent, the request's entry, the request, and its tool call when that log holds it; and SHALL say when the request is settled, by an answer, a cancel, or a trim. A replay SHALL hold those still pending. The main log SHALL NOT hold them, and the client SHALL answer them by naming the subagent's conversation.

#### Scenario: Not watching
- **WHEN** a client that watches no subagent is attached and subagent `child-1` asks permission for a call that edits `src/a.rs`
- **THEN** the client receives the request, naming `child-1`, with the call and its change

#### Scenario: Settled
- **WHEN** a client answers that request naming `child-1`'s conversation
- **THEN** the agent receives the answer, and the client is told the request is settled

#### Scenario: Attached later
- **WHEN** the request is pending, the core restarts, and a client attaches
- **THEN** its replay holds the request once, and it can answer it

### Requirement: Every subagent keeps a log
A session SHALL hold at most 64 subagents; a later one's traffic SHALL be dropped and the main log SHALL say so once. Each held subagent SHALL keep a log: at most 4 full ones, and short ones for the rest. A new subagent SHALL get a full log, the full log of the subagent that ended first being made short when there are 4; when all of those still run, it SHALL get a short one. The logs SHALL survive a restart of the terminal server.

#### Scenario: A fifth subagent
- **WHEN** four subagents have full logs, the first of them has ended, and a fifth is announced
- **THEN** the fifth has a full log, and the first keeps the end of its log as a short one

#### Scenario: Every full log's subagent still runs
- **WHEN** four subagents have full logs and still run, and a fifth is announced and sends text
- **THEN** the fifth's log holds the text, and the four keep theirs

#### Scenario: Kept across a restart
- **WHEN** 64 subagents have ended and the terminal server restarts
- **THEN** each one's log still holds its last entries

### Requirement: Subagent logs are trimmed to their end
A full subagent log SHALL be trimmed as the main log is, within 624 KiB, its text entries holding at most 128 KiB each; a short one within 64 KiB, down to 48 KiB, its text entries holding at most 16 KiB each. Streamed text past an entry's bound SHALL continue in a new entry. The newest entry SHALL always be kept, and when it alone passes the trim's mark SHALL be cut to it: a text to its end, a tool call to its title, kind, state, and the end of its output, saying that content was left out.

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
