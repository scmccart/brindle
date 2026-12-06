## MODIFIED Requirements

### Requirement: Slash command completion
When the first character of the prompt input's text that isn't whitespace is `/` and the cursor is in that word, an agent zone SHALL list above the input the commands that match the word typed after `/`: the agent's commands and Brindle's own (its option commands and zone commands), each with its input hint and description, Brindle's marked as Brindle's, names that start with the word first. The list SHALL follow the text as the user types, and SHALL NOT show when no command matches.

#### Scenario: Typing a slash
- **WHEN** the agent offers `compact`, `context` and `review`, and the user types `/`
- **THEN** the list shows all three with their descriptions, the first highlighted

#### Scenario: Narrowing
- **WHEN** the user then types `co`
- **THEN** the list shows `compact` and `context`, and not `review`

#### Scenario: No match
- **WHEN** the user types `/zzz`
- **THEN** no list shows

#### Scenario: Past the first word of an agent's command
- **WHEN** the user types `/compact keep the plan`
- **THEN** no list shows

#### Scenario: A slash later in the text
- **WHEN** the user types `see src/main.rs`
- **THEN** no list shows

#### Scenario: A space typed first
- **WHEN** the user types a space and then `/co`
- **THEN** the list shows `compact` and `context`, as it does without the space

#### Scenario: Brindle's commands are marked
- **WHEN** the agent offers the command `compact` and an option named `Mode`, and the user types `/`
- **THEN** the list shows `/compact` unmarked, then `/mode` and `/exit`, each marked as Brindle's

### Requirement: Choosing a slash command
While the command list shows, up and down SHALL move its highlight, enter and tab SHALL replace the typed word with the highlighted command's name followed by a space, and escape SHALL close the list until the text stops being a command word; none of these SHALL send the prompt, move keyboard focus or stop a turn. Enter SHALL run a fully typed zone command. A press on a row SHALL choose that command. A chosen command of the agent's SHALL be sent only when the user sends the prompt, as text.

#### Scenario: Enter takes the command
- **WHEN** the list shows `compact` highlighted and the user presses enter
- **THEN** the prompt input holds `/compact ` with the cursor at its end, nothing is sent, and the list is closed

#### Scenario: Then enter sends
- **WHEN** the user presses enter again
- **THEN** the agent receives the prompt `/compact`

#### Scenario: Escape closes the list
- **WHEN** the list shows while a turn is running and the user presses escape
- **THEN** the list closes, the turn goes on, and the text is unchanged

#### Scenario: Without a list, keys are as before
- **WHEN** no list shows and the user presses tab
- **THEN** focus moves to the zone's next stop

#### Scenario: A zone command typed in full
- **WHEN** the user types `/exit`, the list shows `/exit` highlighted, and the user presses enter
- **THEN** the zone closes as `/exit` closes it, after one enter

#### Scenario: A zone command typed in part
- **WHEN** the user types `/ex`, the list shows `/exit` highlighted, and the user presses enter
- **THEN** the prompt input holds `/exit ` and the zone stays open

## ADDED Requirements

### Requirement: Zone commands
An agent zone SHALL offer commands of Brindle's own that act on the zone, today only `/exit`, whatever the agent offers. Each SHALL also be callable by `brindle:` followed by its name. When the agent offers a command with a zone command's name, Brindle's SHALL be the one listed and run, and the agent's SHALL NOT be listed. An option whose command would take a zone command's name SHALL take the next free one.

#### Scenario: Offered with no agent commands
- **WHEN** the agent offers no commands and no options, and the user types `/e`
- **THEN** the list shows `/exit`, marked as Brindle's, described as closing the zone and ending its agent

#### Scenario: The agent offers its own exit
- **WHEN** the agent offers commands named `exit` and `compact`, and the user types `/ex`
- **THEN** the list shows Brindle's `/exit` once, and sending `/exit` closes the zone, the agent receiving no prompt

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

#### Scenario: A first prompt stays text
- **WHEN** Brindle is launched with `brindle agent Fake -p /exit`
- **THEN** the agent receives the prompt `/exit` once it is ready, and the zone stays open

### Requirement: Closing an agent zone with /exit
`/exit` SHALL close its agent zone as Close Zone does: at once when the agent is neither working nor waiting for permission, else after the close confirmation, and closing SHALL end the agent session in the terminal server. It SHALL be carried out whenever the prompt input takes text, during a turn too. Closing the tab's last zone SHALL close the tab, and the window's last tab SHALL close the window.

#### Scenario: An idle agent
- **WHEN** an agent zone's turn has ended and the user sends `/exit`
- **THEN** the zone closes at once, and within a few seconds its agent is gone and no session is listed for it

#### Scenario: A working agent asks first
- **WHEN** an agent zone's turn is running and the user sends `/exit`
- **THEN** the close confirmation names the working agent with Cancel focused, the prompt input is empty, and the turn goes on

#### Scenario: Cancelled
- **WHEN** that confirmation is open and the user presses escape
- **THEN** the zone stays open with focus in its empty prompt input, and the turn goes on

#### Scenario: Confirmed
- **WHEN** that confirmation is open and the user presses tab and then enter
- **THEN** the zone closes, and its agent ends

#### Scenario: One of two zones
- **WHEN** a tab has a terminal zone and an agent zone, and the user sends `/exit` in the idle agent zone
- **THEN** the agent zone closes, the terminal zone fills the tab and has focus, and the tab stays

#### Scenario: The tab's only zone
- **WHEN** the window has two tabs, the first an idle agent zone alone, and the user sends `/exit` in it
- **THEN** that tab closes, and the other tab is active

#### Scenario: The window's only tab
- **WHEN** an idle agent zone is the only zone of a window's only tab and the user sends `/exit`
- **THEN** the window closes, and when it was Brindle's last window Brindle quits, its agent session ended rather than kept for the next launch
