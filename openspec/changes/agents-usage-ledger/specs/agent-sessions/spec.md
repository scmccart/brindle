# Spec Delta

## ADDED Requirements

### Requirement: The server reads Claude's usage beside the agent
For an agent named `@agentclientprotocol/claude-agent-acp` in `initialize`, the server SHALL read the session's own transcript in Claude's projects folder when the session becomes ready and when a turn ends, and keep under `claude` the number of API requests and, per model, the tokens of each kind, counting a request repeated across lines once. It SHALL send the conversation when they change.

#### Scenario: A turn ends
- **WHEN** a fake ACP agent named `@agentclientprotocol/claude-agent-acp` answers a prompt, and its transcript holds two responses of model `claude-sonnet-5-5`, one written on three lines with the same request id
- **THEN** the client receives the conversation holding, under `claude`, 2 requests and the two responses' tokens for that model

#### Scenario: Another agent
- **WHEN** an agent named `Fake Agent` answers a prompt, and Claude's projects folder holds a transcript named by its session id
- **THEN** the conversation holds nothing under `claude`

### Requirement: The server reads only what it needs of Claude's transcript
The server SHALL read only the transcript named by the session's own ACP session id, and only an id that is a single file name. It SHALL keep only counts and token sums, never sending, logging or keeping any message, tool output or path from the file. Each read SHALL start where the last one stopped while the file has not shrunk, and a large file SHALL be read in parts, as Copilot's log is.

#### Scenario: Only the sums
- **WHEN** the transcript's responses follow user messages and tool output
- **THEN** the conversation holds the sums, and nothing of the messages or output

#### Scenario: An id that names another folder
- **WHEN** a Claude agent's session id is `../other`
- **THEN** no file is read and the conversation holds nothing under `claude`

### Requirement: Claude's sums survive and change nothing else
Claude's sums SHALL survive a core restart, an upgrade and a continue of the same ACP session, without counting a request twice. A transcript that is missing or can't be read SHALL leave the kept sums as they are and the session going on, tried again at the next turn's end; a line still being written SHALL count only once complete.

#### Scenario: No file
- **WHEN** a Claude session's turn ends and no transcript of it is found
- **THEN** the client receives nothing for it, and the session takes its next prompt

#### Scenario: Core killed after a read
- **WHEN** the conversation holds 2 requests under `claude`, the core is killed and a new core adopts the session
- **THEN** a client attaching afterwards receives 2 requests, and after a turn with one more response, 3
