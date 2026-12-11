# Spec Delta

## MODIFIED Requirements

### Requirement: The server declares AIR and compaction
In every agent session's `initialize`, whatever its profile, agent or predicted prompt setting, the server SHALL declare AIR in `clientCapabilities._meta.jetbrains.air` at `version` 1 with exactly the capabilities `diffPatch`, `sessionFailure`, `recommendedValue`, `loadReplayEnd` and `planContentDelta`, and SHALL declare `clientCapabilities.session.compaction` and `clientCapabilities.session.promptSuggestions`. The rest of `initialize` SHALL be as without them.

#### Scenario: Initialize
- **WHEN** a client starts an agent session running the fake ACP agent
- **THEN** the agent receives `initialize` with `session.compaction`, `session.promptSuggestions` and `_meta.jetbrains.air` holding `version` 1 and the capabilities `diffPatch`, `sessionFailure`, `recommendedValue`, `loadReplayEnd` and `planContentDelta`, beside the capabilities it had before

#### Scenario: Every profile declares AIR
- **WHEN** two agent sessions start with different profiles and agents
- **THEN** each agent receives the same AIR declaration in its `initialize`

## ADDED Requirements

### Requirement: An agent message keeps its phase
The server SHALL keep the phase the agent gives an agent message chunk in its AIR record, `commentary` or `final_answer`, with the message. A chunk with no phase, a phase of another value, or a record the server can't read SHALL give a message with no phase. The phase SHALL be sent to attached clients with the message and kept in every replay.

#### Scenario: Codex's commentary
- **WHEN** the agent streams `I'll run the tests.` in chunks whose AIR record holds `phase` `commentary`
- **THEN** the log holds one agent message `I'll run the tests.` whose phase is commentary

#### Scenario: No phase
- **WHEN** the agent streams `Done.` in chunks with no AIR record
- **THEN** the log holds the agent message `Done.` with no phase, as before

#### Scenario: An unknown phase
- **WHEN** a chunk's AIR record holds `phase` `summary`
- **THEN** its text is kept as an agent message with no phase, and the session carries on

### Requirement: A change of phase starts a new message
An agent message chunk whose phase differs from the phase of the agent message it would continue SHALL start a new agent message. Chunks of the same phase SHALL continue the message as chunks with no phase do.

#### Scenario: Commentary, then the answer
- **WHEN** the agent streams `Checking.` as commentary and, with nothing between, `It works.` as its final answer
- **THEN** the log holds two agent messages, `Checking.` with the commentary phase and `It works.` with the final answer phase

#### Scenario: One phase throughout
- **WHEN** the agent streams `It ` and `works.` both as its final answer
- **THEN** the log holds one agent message `It works.`

### Requirement: A Markdown plan grows by appended text
When a Markdown plan update's AIR record holds `contentDelta`, the server SHALL append that text to the Markdown plan it holds with the update's id, ignoring the update's own text, and SHALL send attached clients only the appended text. The plan SHALL stay within its bounds, its end dropped past them as when it is sent whole. A later whole plan SHALL replace it as before.

#### Scenario: Streamed
- **WHEN** the agent sends a Markdown plan `p1` holding `1. Read it.`, then an update of `p1` with empty text and `contentDelta` `\n2. Fix it.`
- **THEN** the session holds plan `p1` with the text `1. Read it.\n2. Fix it.`, and attached clients were sent the appended text alone

#### Scenario: Whole again
- **WHEN** the agent then sends `p1` whole as `1. Read it.\n2. Fix it well.`
- **THEN** the session holds that text

### Requirement: Appended plan text with nowhere to go
Appended text for a plan the session doesn't hold, or for a checklist plan, SHALL NOT be kept, and SHALL add one warning notice that the agent sent plan text Brindle couldn't place. The session SHALL carry on, and the agent's next whole plan SHALL be kept as any plan is. Appended text for a plan a client dismissed SHALL count as a change to it.

#### Scenario: No such plan
- **WHEN** the agent sends `contentDelta` for plan `p9`, which the session doesn't hold
- **THEN** no plan is added, and a warning notice says the agent sent plan text Brindle couldn't place

#### Scenario: A dismissed plan grows
- **WHEN** a client dismissed Markdown plan `p1`, and the agent appends text to it
- **THEN** the plan comes back holding its text with the appended text after it

### Requirement: A command that sets an option is kept with it
When an available command's AIR record holds a `commandAction` of kind `setConfigOption` with a config id and a value, and optionally a reset value, the server SHALL keep the option id, the value and the reset value with the command, and send them with the command list. Another kind of action, or one it can't read, SHALL leave the command as it would be without the record.

#### Scenario: Codex's plan command
- **WHEN** the agent offers the command `plan` whose action sets `collaboration_mode` to `plan` with the reset value `default`
- **THEN** attached clients receive the command `plan` with the option `collaboration_mode`, the value `plan` and the reset value `default`

#### Scenario: A prompt prefix
- **WHEN** the agent offers the command `goal` whose action's kind is `prefixPrompt`
- **THEN** attached clients receive `goal` as a command that sets no option
