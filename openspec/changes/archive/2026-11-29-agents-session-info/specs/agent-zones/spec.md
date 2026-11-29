## ADDED Requirements

### Requirement: Context usage under the prompt input
An agent zone whose conversation has a usage SHALL show it at the end of the row under the prompt input, as `Context`, the share of the window used rounded down, and the tokens used and the window's size, shortened to thousands (`k`) or millions (`M`). The zone SHALL follow the conversation's usage as it changes, keep it while the agent is stopped, and show nothing without one. It SHALL be neither pressable nor a keyboard stop.

#### Scenario: Shown
- **WHEN** the conversation's usage is 29754 tokens of 400000
- **THEN** the zone shows `Context 7% · 29.8k/400k` after its options under the prompt input

#### Scenario: Follows the agent
- **WHEN** the agent then reports 52000 tokens of 400000
- **THEN** the zone shows `Context 13% · 52k/400k`

#### Scenario: No usage
- **WHEN** the agent has sent no usage
- **THEN** nothing about usage shows under the prompt input

#### Scenario: No window size
- **WHEN** the conversation's usage is 9449 tokens of a window of size 0
- **THEN** the zone shows `Context 9.4k`

#### Scenario: Not a stop
- **WHEN** the prompt input has focus and the user presses tab
- **THEN** focus doesn't land on the usage

### Requirement: The session's cost under the prompt input
An agent zone whose conversation has a cost SHALL show it after the usage under the prompt input, separated by ` · `, or alone when there is no usage: US dollars as `$` and the amount rounded to the cent, a positive amount under half a cent as `<$0.01`, and any other currency as the amount to two decimals and the currency's code. The cost SHALL NOT change whether the usage is marked nearly full.

#### Scenario: Beside the usage
- **WHEN** the conversation's usage is 43983 tokens of 1000000 and its cost 0.2040919 USD
- **THEN** the zone shows `Context 4% · 44k/1M · $0.20`

#### Scenario: Alone
- **WHEN** the conversation has a cost of 0.25 USD and no usage
- **THEN** the zone shows `$0.25`

#### Scenario: Another currency
- **WHEN** the conversation's cost is 0.2 EUR and it has no usage
- **THEN** the zone shows `0.20 EUR`

### Requirement: A nearly full context window is marked
The usage under the prompt input SHALL be drawn in the theme's warning colour once 80% or more of the window is used, and muted like the options below that or when the window's size is 0.

#### Scenario: Nearly full
- **WHEN** the conversation's usage is 340000 tokens of 400000
- **THEN** the zone shows `Context 85% · 340k/400k` in the warning colour

#### Scenario: Just under
- **WHEN** the conversation's usage is 319999 tokens of 400000
- **THEN** the zone shows `Context 79% · 320k/400k`, muted

### Requirement: Renaming an agent's tab names its conversation
When the user renames a tab through the rename prompt and its active zone is an agent zone whose agent is ready and takes a title, Brindle SHALL ask the server to give the conversation that title. Clearing a tab's title, a title equal to the conversation's, a restored tab's title, and an agent that is stopped or doesn't take a title SHALL send nothing. A refusal SHALL show its reason on the window's notice line. The tab's title SHALL stay the manual one in every case.

#### Scenario: Renamed
- **WHEN** a tab's active zone runs a fake ACP agent that takes a title, and the user renames the tab `Build`
- **THEN** the agent receives `session/set_title` with `Build`, and the tab reads `Build`

#### Scenario: An agent that can't take a title
- **WHEN** the agent didn't advertise the title capability, and the user renames its tab `Build`
- **THEN** the agent receives nothing, and the tab reads `Build`

#### Scenario: Cleared
- **WHEN** the user clears a renamed agent tab's title
- **THEN** the agent receives nothing, and the tab reads the zone's title again

#### Scenario: A shell zone active
- **WHEN** a tab holds an agent zone and a shell zone, the shell zone is active, and the user renames the tab
- **THEN** the agent receives nothing
