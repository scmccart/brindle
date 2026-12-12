## ADDED Requirements

### Requirement: Conversations' option values are kept
The option values Brindle keeps for conversations SHALL be kept in the agent options file (see "The agent options file"), for the 128 conversations whose values changed most recently, each by its host and conversation id. They SHALL outlast the conversation's tab, a quit and a reboot. A conversation's entry that can't be read SHALL be left out, the rest of the file kept.

#### Scenario: Kept across a reboot
- **WHEN** a conversation had the model `sonnet`, Brindle quit, the machine rebooted, and the user continues the conversation from the conversations palette
- **THEN** the new session brings the model `sonnet` for it

#### Scenario: The oldest dropped
- **WHEN** Brindle keeps values for 128 conversations, and a 129th conversation's values change
- **THEN** the conversation whose values changed longest ago is no longer kept
