## MODIFIED Requirements

### Requirement: Zone commands
An agent zone SHALL offer commands of Brindle's own that act on the zone, `/exit`, `/clear` and `/rename`, whatever the agent offers. Each SHALL also be callable by `brindle:` followed by its name. When the agent offers a command with a zone command's name, Brindle's SHALL be the one listed and run, and the agent's SHALL NOT be listed. An option whose command would take a zone command's name SHALL take the next free one.

#### Scenario: Offered with no agent commands
- **WHEN** the agent offers no commands and no options, and the user types `/e`
- **THEN** the list shows `/exit`, marked as Brindle's, described as closing the zone and ending its agent

#### Scenario: The agent offers its own exit
- **WHEN** the agent offers commands named `exit` and `compact`, and the user types `/ex`
- **THEN** the list shows Brindle's `/exit` once, and sending `/exit` closes the zone, the agent receiving no prompt

#### Scenario: The agent offers its own rename
- **WHEN** the agent offers a command named `rename`, and the user types `/ren`
- **THEN** the list shows Brindle's `/rename` once, marked as Brindle's, with the hint `<title>`

#### Scenario: The long name
- **WHEN** the user sends `/brindle:exit`
- **THEN** the zone closes as `/exit` closes it

#### Scenario: An option with the same name
- **WHEN** the session has an option named `Exit` and the user types `/exit`
- **THEN** the list shows Brindle's `/exit` and the option's `/exit-2`

### Requirement: Zone commands stay in Brindle
A prompt that is a zone command alone on its line, after any whitespace, SHALL be carried out by Brindle, the prompt input emptied, and SHALL NOT be sent to the agent, queued or added to the conversation. A prompt with more lines after the command's line SHALL be sent as a prompt. Text after a zone command that takes nothing SHALL be kept in the input with the reason; `/rename` SHALL take the rest of its line as its title. A launch's first prompt and a queued or held prompt SHALL stay text.

#### Scenario: Not a user message
- **WHEN** the user sends `/exit` and confirms where asked
- **THEN** the agent received no prompt, and nothing was queued

#### Scenario: More lines follow
- **WHEN** the user sends two lines, `/exit` and `then summarise`
- **THEN** the agent receives both lines as one prompt, and the zone stays open

#### Scenario: Text after it
- **WHEN** the user types `/exit now` and presses enter
- **THEN** nothing is sent, the zone stays open, the text stays, and the prompt input says `/exit` takes nothing after it

#### Scenario: Text after /clear
- **WHEN** the user types `/clear all` and presses enter
- **THEN** nothing is sent, the conversation stays, the text stays, and the prompt input says `/clear` takes nothing after it

#### Scenario: A rename's title is not a prompt
- **WHEN** the user sends `/rename Build`
- **THEN** the agent received no prompt, and nothing was queued

#### Scenario: A first prompt stays text
- **WHEN** Brindle is launched with `brindle agent Fake -p /exit`
- **THEN** the agent receives the prompt `/exit` once it is ready, and the zone stays open

## ADDED Requirements

### Requirement: Starting a new conversation with /clear
`/clear` SHALL end the zone's agent session as closing the zone does and start, in the same zone, a new conversation with the same profile, on the same host and in the conversation's directory, without asking for a directory. The new conversation SHALL take the old session's current option values as its starting values. The zone SHALL keep its place, look and focus, and show the agent starting.

#### Scenario: An idle agent
- **WHEN** an agent zone's turn has ended after one exchange and the user sends `/clear`
- **THEN** the zone shows no earlier messages and says the agent is starting, the old agent session is no longer listed, and a prompt sent once it is ready reaches a new session of the agent

#### Scenario: Same directory and profile
- **WHEN** a zone of profile `Fake` runs in `/work/app` and the user sends `/clear`
- **THEN** the new agent of profile `Fake` starts in `/work/app`, and no directory palette opens

#### Scenario: Options carried
- **WHEN** the session's mode is `plan` while the profile's starting mode is `default`, and the user sends `/clear`
- **THEN** the new conversation starts with mode `plan`

#### Scenario: A split zone
- **WHEN** a tab has a terminal zone and an agent zone, and the user sends `/clear` in the agent zone
- **THEN** the agent zone keeps its place and focus, and the terminal zone is unchanged

### Requirement: The cleared conversation can be found again
`/clear` SHALL leave the old conversation to the agent, as closing a zone does, so an agent that lists conversations SHALL list it under Agent Conversations…. When the agent lists conversations, the window's notice line SHALL say the earlier conversation is there.

#### Scenario: Listed again
- **WHEN** the user sends `/clear` in a zone whose agent lists conversations, and then opens Agent Conversations…
- **THEN** the earlier conversation is listed, and choosing it asks where to open it once the new agent runs

#### Scenario: Said once
- **WHEN** the user sends `/clear` in a zone whose agent lists conversations
- **THEN** the notice line says the earlier conversation is under Agent Conversations…

### Requirement: /clear asks first while the agent works
While the agent is working or waiting for permission, `/clear` SHALL ask for confirmation, naming the working agent, with Cancel focused, before anything ends. Cancelling SHALL leave the turn going and focus in the empty prompt input.

#### Scenario: A working agent
- **WHEN** an agent zone's turn is running and the user sends `/clear`
- **THEN** a confirmation asks to clear the conversation with Cancel focused, the prompt input is empty, and the turn goes on

#### Scenario: Cancelled
- **WHEN** that confirmation is open and the user presses escape
- **THEN** the conversation and its turn are unchanged

#### Scenario: Confirmed
- **WHEN** that confirmation is open and the user presses tab and then enter
- **THEN** the old agent session ends and the zone shows a new conversation starting

### Requirement: /clear clears the tab's manual title
`/clear` SHALL clear the manual title of the zone's tab, so the tab reads the new conversation's title.

#### Scenario: A renamed tab
- **WHEN** the agent's tab was renamed `Build`, and the user sends `/clear`
- **THEN** the tab reads the profile's name until the new conversation is titled

### Requirement: Renaming with /rename
`/rename` followed by a title SHALL rename the zone's tab to that title, as the tab's rename prompt does, so the conversation is named through the agent when the agent is ready and takes a title, and the tab alone is named otherwise. A title that is blank after trimming SHALL be treated as `/rename` alone.

#### Scenario: An agent that takes a title
- **WHEN** an agent zone runs a fake ACP agent that takes a title, and the user sends `/rename Build`
- **THEN** the agent receives `session/set_title` with `Build` and no prompt, and the tab reads `Build`

#### Scenario: An agent that can't take a title
- **WHEN** the agent didn't advertise the title capability, and the user sends `/rename Build`
- **THEN** the agent receives nothing, and the tab reads `Build`

#### Scenario: During a turn
- **WHEN** an agent zone's turn is running and the user sends `/rename Build`
- **THEN** the tab reads `Build`, and the turn goes on

#### Scenario: A refusal
- **WHEN** the server refuses the rename because an earlier one is unanswered
- **THEN** the notice line says why, and the tab reads `Build`

### Requirement: /rename alone opens the rename prompt
`/rename` with no title SHALL open the tab's rename prompt with the tab's current title, as Rename Tab does.

#### Scenario: No title
- **WHEN** the user sends `/rename` in an agent zone titled `Fake`
- **THEN** the rename prompt opens holding `Fake`, and the prompt input is empty
