# Spec Delta

## ADDED Requirements

### Requirement: The server sums Copilot's usage records beside the agent
For an agent named `Copilot` in `initialize`, the server SHALL sum the `session.usage_record` events of the session's `events.jsonl`, under `session-state/<session id>` in Copilot's home, when the session becomes ready and when a turn ends. It SHALL keep under `copilot` the summed AI credits (`totalNanoAiu`) and `cost`, the record count, and the newest record's `aiCreditsStatus` and time, and send the conversation when they change.

#### Scenario: A turn ends
- **WHEN** a fake ACP agent named `Copilot` answers a prompt, and its `events.jsonl` holds two `session.usage_record` events with `totalNanoAiu` 500000000 and 750000000 and `cost` 1 and 0.33
- **THEN** the client receives the conversation holding, under `copilot`, credits 1250000000, cost 1.33 and 2 records

#### Scenario: A later turn
- **WHEN** a later turn ends and the file has gained one record with `totalNanoAiu` 250000000
- **THEN** the client receives the conversation holding credits 1500000000 and 3 records

#### Scenario: Nothing new
- **WHEN** a turn ends and the file has gained no usage record since the last read
- **THEN** the client receives nothing for it

#### Scenario: A continued conversation
- **WHEN** an agent session continues a Copilot conversation whose `events.jsonl` already holds usage records
- **THEN** the conversation holds their sums once the session is ready, before any prompt

#### Scenario: Another agent
- **WHEN** an agent named `Fake Agent` answers a prompt, and a `session-state` folder named by its session id holds usage records in its Copilot home
- **THEN** the conversation holds nothing under `copilot`

### Requirement: The server reads only what it needs of Copilot's event log
The server SHALL read only the `events.jsonl` of the folder named by the session's own ACP session id, and only a session id that is a single file name. It SHALL keep only the sums, the count, and the newest record's `aiCreditsStatus` and time, never sending, logging or keeping any other part of the file. Each read SHALL start where the last one stopped while the file has not shrunk.

#### Scenario: Only the sums
- **WHEN** the file's usage records follow user messages, agent messages and tool output
- **THEN** the conversation holds the sums, and nothing of the messages or output

#### Scenario: An id that names another folder
- **WHEN** a `Copilot` agent's session id is `../other`
- **THEN** no file is read and the conversation holds nothing under `copilot`

#### Scenario: The file starts again
- **WHEN** the conversation holds credits 1250000000, and the file is replaced by a shorter one holding one record with `totalNanoAiu` 100000000
- **THEN** at the next turn's end the conversation holds credits 100000000 and 1 record

### Requirement: An unreadable event log changes nothing else
An event log that is missing or can't be read SHALL leave the conversation's kept sums as they are, the session going on, and the server SHALL try again at the next turn's end. A usage record whose credits or cost the server can't read SHALL add nothing for that field, and a line still being written SHALL be summed only once it is complete.

#### Scenario: No file
- **WHEN** a Copilot session's turn ends and its Copilot home has no `events.jsonl` for it
- **THEN** the client receives nothing for it, and the session takes its next prompt

#### Scenario: A record cut short
- **WHEN** the file ends with a usage record still being written, without its line end, and the next read finds it complete
- **THEN** the record is counted once, at the next read

#### Scenario: A record of another shape
- **WHEN** a usage record's `totalNanoAiu` is `"many"` and its `cost` is 1
- **THEN** the conversation's credits are unchanged by it and its cost is added

#### Scenario: The file appears later
- **WHEN** the first turn's end finds no file, and the second turn's end finds one with usage records
- **THEN** the conversation holds their sums after the second turn

### Requirement: A large event log is read in parts
A read SHALL take at most 64 MiB of the file, and a line longer than 64 KiB SHALL be passed over without being decoded. While a read leaves the file's end unread, the server SHALL read on at once and send the sums only when the read reaches the end it saw.

#### Scenario: A long session
- **WHEN** a Copilot session's `events.jsonl` is 100 MiB with usage records throughout
- **THEN** the conversation holds the sums of every record once, and never a sum of part of the file

#### Scenario: A long tool output
- **WHEN** a 200 KiB line of tool output that mentions `session.usage_record` lies between two usage records
- **THEN** both records are summed and the long line adds nothing

### Requirement: A conversation keeps Copilot's sums
Copilot's sums SHALL survive a core restart and an upgrade, the agent's exit, and an agent restart that continues the same ACP session, as Codex's limits do. A core that adopts a session SHALL read the file again from its start and SHALL NOT count a record twice.

#### Scenario: Core killed after a read
- **WHEN** the conversation holds credits 1250000000 from 2 records, the core is killed with SIGKILL, and a new core adopts the session
- **THEN** a client attaching afterwards receives the conversation with credits 1250000000, and after the next turn adds a record with `totalNanoAiu` 250000000 it holds credits 1500000000 and 3 records
