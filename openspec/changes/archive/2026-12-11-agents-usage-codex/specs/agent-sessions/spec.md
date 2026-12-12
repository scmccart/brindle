# Spec Delta

## ADDED Requirements

### Requirement: The server reads Codex's limits beside the agent
For an agent session whose agent names itself `codex-acp` in `initialize`, the server SHALL read the `rate_limits` of the newest `token_count` record in that session's rollout file, under `sessions` in Codex's home (the agent's `CODEX_HOME`, else `.codex` in the agent's home), when the session becomes ready and when a turn ends. It SHALL keep them with the conversation, under `codex`, with the record's time, and send the conversation to attached clients when they change.

#### Scenario: A turn ends
- **WHEN** a fake ACP agent named `@agentclientprotocol/codex-acp` answers a prompt, and its rollout file ends with a `token_count` record whose `rate_limits` has `primary` at `used_percent` 42 and `secondary` at 12
- **THEN** the client receives the conversation holding those `rate_limits` under `codex`

#### Scenario: A newer record
- **WHEN** a later turn ends and the file's newest `token_count` record has `primary` at 57
- **THEN** the client receives the conversation holding `primary` at 57

#### Scenario: Nothing new
- **WHEN** a turn ends and the newest record's `rate_limits` are the ones the conversation holds
- **THEN** the client receives nothing for it

#### Scenario: A continued conversation
- **WHEN** an agent session continues a Codex conversation whose rollout file already holds a `token_count` record with `rate_limits`
- **THEN** the conversation holds them once the session is ready, before any prompt

#### Scenario: Another agent
- **WHEN** an agent named `Fake Agent` answers a prompt, and a rollout file named by its session id holds `rate_limits` in its Codex home
- **THEN** the conversation holds nothing under `codex`

#### Scenario: A relative Codex home
- **WHEN** a Codex agent's `CODEX_HOME` is a relative path, and a turn ends
- **THEN** no folder is read, neither one relative to the server nor `.codex` in a home, and the conversation holds nothing under `codex`

### Requirement: The server reads only what it needs of a rollout
The server SHALL read only the rollout file named by the session's own ACP session id, only from its end (at most 1 MiB), and keep only a `token_count` record's `rate_limits` and time. It SHALL never send, log or keep any other part of the file.

#### Scenario: Another session's rollout
- **WHEN** Codex's home holds a rollout file for another session id with `rate_limits`, and none for this session
- **THEN** the conversation holds nothing under `codex`

#### Scenario: Only the limits
- **WHEN** the rollout's newest `token_count` record follows agent messages and tool output
- **THEN** the conversation holds the `rate_limits` and the record's time, and nothing of the messages or output

### Requirement: An unreadable rollout changes nothing else
A rollout file that is missing, can't be read or isn't found within the read's time bound, or whose end holds no `token_count` record with `rate_limits` the server can read, SHALL leave the conversation's kept limits as they are, and the session SHALL go on. The server SHALL try again at the next turn's end, never remembering the failure.

#### Scenario: No file
- **WHEN** a Codex session's turn ends and its Codex home has no rollout file for it
- **THEN** the client receives nothing for it, and the session takes its next prompt

#### Scenario: A record cut short
- **WHEN** the rollout's last line is a `token_count` record still being written, without its line end, and an earlier complete one has `rate_limits`
- **THEN** the conversation holds the earlier record's `rate_limits`

#### Scenario: No limits in the record
- **WHEN** the conversation holds `primary` at 42, and the newest `token_count` record's `rate_limits` is `null`
- **THEN** the conversation keeps `primary` at 42

#### Scenario: The file appears later
- **WHEN** the first turn's end finds no rollout file, and the second turn's end finds one with `rate_limits`
- **THEN** the conversation holds them after the second turn

### Requirement: What the server reads beside the agent is bounded
A `rate_limits` value that encodes to more than 4 KiB SHALL be left out, the kept value staying, and counted with the conversation as a key left out.

#### Scenario: Too large
- **WHEN** the newest `token_count` record's `rate_limits` holds a 5 KiB string
- **THEN** the conversation keeps what it held under `codex` and counts one key left out

#### Scenario: Too large, read again
- **WHEN** the next turn ends and the newest record is the same one, still past 4 KiB
- **THEN** the client receives nothing for it, and the count stays at one

### Requirement: A conversation keeps Codex's limits
What the server read of a conversation SHALL survive a core restart and an upgrade, the agent's exit, and an agent restart that continues the same ACP session, as the usage does. A new ACP session SHALL start with nothing read.

#### Scenario: Core killed after a read
- **WHEN** the conversation holds Codex's `rate_limits`, the core is killed with SIGKILL, and a new core adopts the session
- **THEN** a client attaching afterwards receives the conversation with those `rate_limits`, and the next turn's end reads the same rollout file

#### Scenario: After the agent exits
- **WHEN** a Codex agent that offered `session/resume` exited after its conversation held `rate_limits`
- **THEN** a client attaching afterwards receives the conversation with them
