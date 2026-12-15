## ADDED Requirements

### Requirement: A conversation continued into a new session gets its options back
Brindle SHALL keep the option values each conversation it shows last had while its agent was ready, per host and conversation, and SHALL bring them when it continues that conversation into a new session: a restored or open zone whose session was lost, `brindle agent -c` and `-r`, a conversation chosen in the conversations palette, and a choosing zone's choice. A conversation this Brindle never showed SHALL bring none.

#### Scenario: Continued with -c after a reboot
- **WHEN** the user set the model `Sonnet` and the mode `Plan` in a conversation, the machine rebooted, and the user runs `brindle agent Claude -c` in its directory, and the agent answers with the model `Opus` and the mode `Default`
- **THEN** the agent receives the request setting the model to `sonnet`, then the one setting the mode to `plan`, the zone's options show `sonnet` and `plan` once it is ready, and the conversation shows a notice that its Model was set back to Sonnet, as Brindle last had it

#### Scenario: A restored tab whose session was lost
- **WHEN** an agent tab's conversation had the model `sonnet`, the terminal server was stopped, and the next launch restores the tab, continuing the conversation in a new session
- **THEN** the new session brings the model `sonnet` for the conversation

#### Scenario: A conversation never shown here
- **WHEN** the user chooses in the conversations palette a conversation started from the agent's own command line
- **THEN** the new session brings no values, and the agent's own values stand

### Requirement: A conversation's values follow what the agent showed ready
The values kept for a conversation SHALL be its options' current values each time they change while its agent is ready. A choice option whose current value is none of its choices SHALL keep the value kept before, and the agent's stop SHALL NOT clear them.

#### Scenario: A value reported in passing
- **WHEN** a conversation's mode was `plan`, the agent then reports the mode's current value empty while ready, and the conversation is continued into a new session
- **THEN** the new session brings the mode `plan`
