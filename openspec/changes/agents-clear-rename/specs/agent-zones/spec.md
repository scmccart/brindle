## MODIFIED Requirements

### Requirement: Zone commands
An agent zone SHALL offer commands of Brindle's own that act on the zone, `/exit`, and `/clear` and `/rename` where they are available, whatever the agent offers. Each SHALL also be callable by `brindle:` followed by its name. When the agent offers a command with a zone command's name, Brindle's SHALL be the one listed and run, and the agent's SHALL NOT be listed. An option whose command would take a zone command's name SHALL take the next free one.

#### Scenario: Offered with no agent commands
- **WHEN** the agent offers no commands and no options, and the user types `/e`
- **THEN** the list shows `/exit`, marked as Brindle's, described as closing the zone and ending its agent

#### Scenario: The agent offers its own exit
- **WHEN** the agent offers commands named `exit` and `compact`, and the user types `/ex`
- **THEN** the list shows Brindle's `/exit` once, and sending `/exit` closes the zone, the agent receiving no prompt

#### Scenario: The agent offers its own rename
- **WHEN** the agent takes a title and offers a command named `rename`, and the user types `/ren`
- **THEN** the list shows Brindle's `/rename` once, marked as Brindle's, with the hint `<title>`

#### Scenario: The long name
- **WHEN** the user sends `/brindle:exit`
- **THEN** the zone closes as `/exit` closes it

#### Scenario: An option with the same name
- **WHEN** the session has an option named `Exit` and the user types `/exit`
- **THEN** the list shows Brindle's `/exit` and the option's `/exit-2`

### Requirement: Zone commands stay in Brindle
A prompt that is a zone command alone on its line, after any whitespace, SHALL be carried out by Brindle, the prompt input emptied, and SHALL NOT be sent to the agent, queued or added to the conversation. A prompt with more lines after the command's line SHALL be sent as a prompt. Text after a zone command that takes nothing SHALL be kept in the input with the reason. A launch's first prompt and a queued or held prompt SHALL stay text.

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
- **WHEN** the agent takes a title, and the user sends `/rename Build`
- **THEN** the agent received no prompt, and nothing was queued

#### Scenario: A first prompt stays text
- **WHEN** Brindle is launched with `brindle agent Fake -p /exit`
- **THEN** the agent receives the prompt `/exit` once it is ready, and the zone stays open

## ADDED Requirements

### Requirement: Starting a new conversation with /clear
`/clear` SHALL ask the terminal server to start a new conversation with the zone's running agent, and the zone SHALL then show only the new conversation, with the same profile, directory and agent process, and the old session's option values. Until the new conversation is ready the zone SHALL show the old one and say a new one is starting, and prompts sent meanwhile SHALL go to the new conversation.

#### Scenario: An idle agent
- **WHEN** an agent zone's turn has ended after one exchange and the user sends `/clear`
- **THEN** the zone shows no earlier messages, the agent's process is the same, and a prompt sent next reaches the agent in a new session

#### Scenario: Options carried
- **WHEN** the session's mode is `plan` while the profile's starting mode is `default`, and the user sends `/clear`
- **THEN** the new conversation's mode is `plan`

#### Scenario: A split zone
- **WHEN** a tab has a terminal zone and an agent zone, and the user sends `/clear` in the agent zone
- **THEN** the agent zone keeps its place and focus, and the terminal zone is unchanged

#### Scenario: The agent can't start a second session
- **WHEN** the agent answers the new session's request with an error, and the user had sent `/clear`
- **THEN** the zone shows a notice that the agent couldn't start a second conversation and was restarted, then the new conversation alone, with the same directory and options

#### Scenario: The restart fails
- **WHEN** the agent started again for that clear fails to start
- **THEN** the zone shows the old conversation, says the agent failed to start, and offers Continue conversation, which continues the old conversation

### Requirement: When /clear is available
`/clear` SHALL be listed and carried out only while the prompt input takes text, the zone's terminal server can clear a conversation, and no clear is under way. Otherwise a typed `/clear` SHALL be refused with the reason beside the prompt input, the text kept, and SHALL NOT be sent to the agent.

#### Scenario: A server that can't clear
- **WHEN** the zone's terminal server is a build that can't clear a conversation, and the user types `/clear` and presses enter
- **THEN** the agent receives nothing, the text stays, and the prompt input says the server can't clear a conversation

#### Scenario: Twice
- **WHEN** the user sends `/clear` and sends it again before the new conversation is ready
- **THEN** the second is refused with the reason that a clear is under way

### Requirement: The cleared conversation can be found again
`/clear` SHALL leave the old conversation to the agent, so an agent that lists conversations SHALL list it under Agent Conversations…. When the agent lists conversations, the window's notice line SHALL say the earlier conversation is there.

#### Scenario: Listed again
- **WHEN** the user sends `/clear` in a zone whose agent lists conversations, and then opens Agent Conversations…
- **THEN** the earlier conversation is listed

#### Scenario: Said once
- **WHEN** the new conversation of a zone whose agent lists conversations is ready after `/clear`
- **THEN** the notice line says the earlier conversation is under Agent Conversations…

### Requirement: /clear asks first while the agent works
While the agent is working or waiting for permission, `/clear` SHALL ask for confirmation, naming the working agent, with Cancel focused, before anything is sent. Confirming SHALL stop the turn and then clear; cancelling SHALL leave the turn going and focus in the empty prompt input.

#### Scenario: A working agent
- **WHEN** an agent zone's turn is running and the user sends `/clear`
- **THEN** a confirmation asks to clear the conversation with Cancel focused, the prompt input is empty, and the turn goes on

#### Scenario: Cancelled
- **WHEN** that confirmation is open and the user presses escape
- **THEN** the conversation and its turn are unchanged

#### Scenario: Confirmed
- **WHEN** that confirmation is open and the user presses tab and then enter
- **THEN** the turn ends cancelled, and the zone then shows the new conversation

### Requirement: /clear clears the tab's manual title
When the new conversation is ready after `/clear`, the manual title of the zone's tab SHALL be cleared when the zone is the tab's active zone, so the tab reads the new conversation's title.

#### Scenario: A renamed tab
- **WHEN** the agent's tab was renamed `Build`, and the user sends `/clear`
- **THEN** the tab reads the profile's name until the new conversation is titled

### Requirement: When /rename is available
`/rename` SHALL be offered only when the zone's agent is ready and either takes a title or offers its own command named `rename`. Elsewhere it SHALL NOT be listed, text beginning `/rename` SHALL be sent to the agent as typed, `/brindle:rename` SHALL be refused with the reason beside the prompt input, and Rename Tab SHALL stay as it is.

#### Scenario: An agent that takes a title
- **WHEN** the agent takes a title, and the user types `/ren`
- **THEN** the list shows `/rename`

#### Scenario: An agent with its own rename command
- **WHEN** the agent doesn't take a title but offers a command named `rename`, and the user types `/ren`
- **THEN** the list shows Brindle's `/rename` once

#### Scenario: An agent with neither
- **WHEN** the agent neither takes a title nor offers `rename`, and the user types `/ren`
- **THEN** the list shows no `/rename`

#### Scenario: The long name with neither
- **WHEN** the agent neither takes a title nor offers `rename`, and the user sends `/brindle:rename Build`
- **THEN** the agent receives nothing, the text stays, and the prompt input says the agent can't rename its conversation

### Requirement: Renaming with /rename through the agent's title
When the agent takes a title, `/rename` followed by a title SHALL name the conversation through the terminal server, as renaming the tab does, without a prompt, and the zone's tab SHALL take that title.

#### Scenario: Renamed
- **WHEN** an agent zone runs a fake ACP agent that takes a title, and the user sends `/rename Build`
- **THEN** the agent receives `session/set_title` with `Build` and no prompt, and the tab reads `Build`

#### Scenario: During a turn
- **WHEN** that zone's turn is running and the user sends `/rename Build`
- **THEN** the agent receives `session/set_title` with `Build`, and the turn goes on

#### Scenario: A refusal
- **WHEN** the server refuses the rename because an earlier one is unanswered
- **THEN** the notice line says why

### Requirement: Renaming with /rename through the agent's command
When the agent doesn't take a title but offers its own `rename` command, `/rename` followed by a title SHALL send the prompt `/rename` and the title to the agent, which SHALL show in the conversation as a user message and the agent's reply, and the zone's tab SHALL take that title. During a turn the prompt SHALL be queued as any prompt is, and refused as any prompt is when the queue is full.

#### Scenario: Forwarded
- **WHEN** an agent zone runs a fake ACP agent that doesn't take a title and offers `rename`, and the user sends `/rename Build`
- **THEN** the agent receives the prompt `/rename Build`, the conversation shows it and the agent's reply, and the tab reads `Build`

#### Scenario: Queued
- **WHEN** that zone's turn is running and the user sends `/rename Build`
- **THEN** the prompt `/rename Build` is queued, and reaches the agent when the turn ends

### Requirement: /rename takes the rest of its line
`/rename` SHALL take the text after its name on the same line, trimmed, as the conversation's title; a blank title SHALL count as none.

#### Scenario: A title with spaces
- **WHEN** the agent takes a title, and the user sends `/rename   Fix the build  `
- **THEN** the agent receives `session/set_title` with `Fix the build`

### Requirement: /rename alone asks for the title
`/rename` with no title, where `/rename` is available, SHALL open a prompt to rename the conversation holding its current title, whose submit SHALL do what `/rename` with that title does.

#### Scenario: No title
- **WHEN** the user sends `/rename` in an agent zone whose conversation is titled `Hello`
- **THEN** a Rename conversation prompt opens holding `Hello`, and the prompt input is empty
