## MODIFIED Requirements

### Requirement: The cleared conversation can be found again
`/clear` SHALL leave the old conversation to the agent, so an agent that lists conversations SHALL list it under Agent Conversations…. The window SHALL show no notice saying a new conversation started or where the earlier one is.

#### Scenario: Listed again
- **WHEN** the user sends `/clear` in a zone whose agent lists conversations, and then opens Agent Conversations…
- **THEN** the earlier conversation is listed

#### Scenario: Said once
- **WHEN** the new conversation of a zone whose agent lists conversations is ready after `/clear`
- **THEN** no notice line comes up about it
