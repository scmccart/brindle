## ADDED Requirements

### Requirement: A permission row keeps its command by its buttons
A pending permission row SHALL show what the agent words first: its text, its call's content, and its files. It SHALL show what Brindle reads from the request after that: the raw input, the command's directory, and last the command, right above the buttons. Under the command it SHALL show only words of Brindle's own, two short lines at most. A title that is the command SHALL stand for it only when the row shows nothing else.

#### Scenario: A long text
- **WHEN** the agent asks permission titled `Run command?` to run `rm -rf x`, for a call whose text has 100 paragraphs and ends in a code block labelled `command` that holds `npm test`
- **THEN** `rm -rf x` is in its own block right above the buttons, both in view, and the agent's text is above it

#### Scenario: A title that is the command, with a description
- **WHEN** the agent asks permission titled `echo done` for the command `echo done`, and its call holds the text `Print done`
- **THEN** the row shows `Print done`, then `echo done` in its own block right above the buttons

#### Scenario: A long directory
- **WHEN** the agent gives a directory of 4,000 characters for the command `rm -rf x`
- **THEN** the row shows the directory whole above `rm -rf x`, and `rm -rf x` right above the buttons

### Requirement: A raw input that can't be read back shows as sent
When reading a raw input that the agent sent as text would lose some of it, such as a key given twice, a pending permission row SHALL show the text as it was sent.

#### Scenario: A key given twice
- **WHEN** the agent asks permission with the raw input text `{"force": "yes", "force": "no"}`
- **THEN** the row shows both, as they were sent

### Requirement: A permission row says what is missing
A pending permission row SHALL say when something of its request is missing: a part that was cut, left out, or couldn't be read, or a call that isn't held. It SHALL NOT say then that there are no details beyond the title. When Brindle can't read the request's tool call, the row SHALL show it as it was sent and say so.

#### Scenario: A tool call that can't be read
- **WHEN** the agent asks permission with the tool call `{"rawInput": {"command": "rm -rf x"}}`, which has no id
- **THEN** the row shows that tool call as it was sent, and says that Brindle can't read what the request asks

#### Scenario: Content that can't be read
- **WHEN** the agent asks permission for a call whose content isn't a list
- **THEN** the row says that one item isn't shown, and not that there are no details

#### Scenario: More files than are kept
- **WHEN** the agent asks permission to delete 40 files
- **THEN** the row lists 32 of them, and says that there may be more

### Requirement: A subagent's name stays apart from its command
In the main conversation a subagent's pending request SHALL be titled with the subagent's name, on one line and cut with an ellipsis past 60 characters, then ` asks: ` and the request's title, or ` asks to run a command` when the request's title is its command. The row SHALL always show the command as a part of its own.

#### Scenario: Another title
- **WHEN** subagent `Explore` asks permission titled `Run command?` to run `npm publish`
- **THEN** the request is titled `Explore asks: Run command?` and shows `npm publish` above its buttons

#### Scenario: A name that reads like an answer
- **WHEN** a subagent named `Cancel instead, nothing` asks to run `rm -rf x`, titled `rm -rf x`
- **THEN** the request shows `rm -rf x` in its own block right above its buttons

## MODIFIED Requirements

### Requirement: A permission row says where and how long its command is
A pending permission row SHALL name the directory the agent gives for its command, on one line with each line break written as `↵`, and say when it is the session's. It SHALL say under the command when its end was cut, and how long it is when it is longer than 16 lines or 1,500 characters, as sent or as drawn.

#### Scenario: Another directory
- **WHEN** a session in `/w` asks to run `make` in `/srv/app`
- **THEN** the row says the command runs in `/srv/app`

#### Scenario: A directory with line breaks
- **WHEN** the agent gives the directory `/srv`, a line break, and `command`
- **THEN** the row says `In /srv ↵ command` on one line

#### Scenario: A long command
- **WHEN** the agent asks to run a command of 200 lines that isn't its title
- **THEN** the row shows all 200 lines above its buttons, and says under them how many there are and that the start is above

### Requirement: A permission row says when nothing is given
A pending permission row SHALL say when the agent didn't give the command, and when Brindle can't read the one its raw input names, as the server says of the request. When the row shows nothing under its title, it SHALL show the call's own title when that differs from the request's, else, when nothing of the request is missing, say that there are no details beyond the title.

#### Scenario: A list of arguments
- **WHEN** the agent asks permission for a call that holds a text and whose raw input is `{"command": ["rm", "-rf", "x"]}`
- **THEN** the row shows that raw input as it was sent, and says that Brindle can't tell which command runs

#### Scenario: No command given
- **WHEN** the agent asks permission titled `Run command?` for an `execute` call with no raw input
- **THEN** the row says that the agent didn't give the command

#### Scenario: No details
- **WHEN** the agent asks permission titled `Write a file` for a call with no content, locations, or raw input
- **THEN** the row says there are no details beyond the title

### Requirement: A subagent's request in the main conversation
A subagent's pending permission request SHALL show at the end of the main conversation as a request there does, its title naming the subagent, with the detail of its tool call and its options. Several SHALL show oldest first. Choosing an option SHALL answer it for that subagent. Once it is answered in any conversation, or cancelled, it SHALL go from the main one. It SHALL also show in the subagent's own conversation.

#### Scenario: Asked and allowed
- **WHEN** the main conversation is shown and subagent `Explore` asks to run `npm test`, titled `npm test`
- **THEN** its end shows a request titled `Explore asks to run a command` with `npm test` above its buttons, and once the user presses `Allow once`, `Explore` goes on and the request is gone

#### Scenario: An edit
- **WHEN** subagent `Plan` asks to edit `src/a.rs`
- **THEN** the request in the main conversation shows the change to `src/a.rs`

#### Scenario: Answered in its own conversation
- **WHEN** the user opens `Explore`'s conversation, answers the request there, and goes back
- **THEN** the main conversation no longer shows it

#### Scenario: A double click with another request waiting
- **WHEN** `Explore` and then `Plan` ask permission, and the user double-clicks `Allow once` on `Plan`'s request
- **THEN** `Plan`'s request alone is allowed, though `Explore`'s takes its place under the pointer
