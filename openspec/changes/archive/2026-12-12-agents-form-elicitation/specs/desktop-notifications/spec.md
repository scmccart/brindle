# Spec Delta

## ADDED Requirements

### Requirement: Agent question notifications
An agent zone whose status becomes `blocked` for a question SHALL raise the notification "Agent notifications" describes, with ` needs an answer` in place of ` needs permission` in its title, subject to the same focus rule, rate limits and replay rule.

#### Scenario: Question in a background tab
- **WHEN** the agent of profile `Fake`, in a background tab with no manual title and a zone the agent hasn't named, asks the question `Which database?`
- **THEN** a notification appears titled `Fake needs an answer`

#### Scenario: A replayed question
- **WHEN** Brindle reopens an agent zone whose session waits on a question
- **THEN** no notification appears

### Requirement: Agent question notification text
A question notification's body SHALL be the question's message, cut to its first line, followed on a second line by the field titles joined by ` · `, ending ` · +N more` when N more of the zone's requests and questions wait. Every platform's notifier SHALL show both lines.

#### Scenario: Two fields
- **WHEN** the agent asks `Which database?` with fields `Engine` and `Version`, and nothing else waits
- **THEN** the notification's body is `Which database?` then `Engine · Version`

### Requirement: The agent's own turn notifies as a turn does
When the agent's own turn ends without a stop, its zone SHALL raise the notification a turn ending normally raises, with the body `Done`, subject to the same focus rule, rate limits and replay rule. One the user stopped SHALL raise none, as a cancelled turn raises none.

#### Scenario: Done in a background tab
- **WHEN** the agent of profile `Codex`, in a background tab, runs a turn of its own after a late answer and reports itself idle
- **THEN** a notification appears titled `Codex` with the body `Done`

#### Scenario: Stopped
- **WHEN** the user stops the agent's own turn and the agent reports itself idle
- **THEN** no notification appears
