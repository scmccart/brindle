## MODIFIED Requirements

### Requirement: A permission row keeps its command by its buttons
A pending permission row SHALL show what the agent words first: its text, its call's content, and its files. It SHALL show what Brindle reads from the request after that: the raw input, the command's directory, a muted line of Brindle's own words, and last the command, right above the buttons. Under the command it SHALL show only words of Brindle's own, two short lines at most. A title that is the command SHALL stand for it only when the row shows nothing else.

#### Scenario: A long text
- **WHEN** the agent asks permission titled `Run command?` to run `rm -rf x`, for a call whose text has 100 paragraphs and ends in a code block labelled `command` that holds `npm test`
- **THEN** `rm -rf x` is in its own block right above the buttons, both in view, and the agent's text is above it

#### Scenario: A title that is the command, with a description
- **WHEN** the agent asks permission titled `echo done` for the command `echo done`, and its call holds the text `Print done`
- **THEN** the row shows `Print done`, then `From the request:`, then `echo done` in its own block right above the buttons

#### Scenario: A title that is the command, alone
- **WHEN** the agent asks permission titled `echo done` for the command `echo done`, and the row shows nothing else
- **THEN** the title stands for the command, and the row has no `From the request:` line

#### Scenario: A long directory
- **WHEN** the agent gives a directory of 4,000 characters for the command `rm -rf x`
- **THEN** the row shows the directory whole above `From the request:`, and `rm -rf x` under the line, right above the buttons

### Requirement: A permission row's long input scrolls in its own box
A raw input longer than 10 lines, as they wrap in the row, SHALL be drawn in a box about 10 lines tall that scrolls. A shorter one SHALL be drawn whole. The box's copy button SHALL copy the whole input, and the accessible text SHALL hold all of it. The command SHALL stay whole outside the box.

#### Scenario: Many lines
- **WHEN** the agent asks permission to run `rm -rf x` with another field of 312 lines
- **THEN** the input shows in a box about 10 lines tall, and `rm -rf x` in its own block right above the buttons, all in view

#### Scenario: One long line
- **WHEN** the raw input is one line of 5,000 characters
- **THEN** the line wraps in the box, and the box scrolls

#### Scenario: A short input
- **WHEN** the raw input is 10 lines or fewer as they wrap
- **THEN** it is drawn whole, with no scrollbar

### Requirement: A box that scrolls says that there is more
A part of the input that is scrolled out of view SHALL count as shown only because the box says that there is more. While it can scroll, the box SHALL show its scrollbar without the pointer near it, and its header SHALL say how long the input is as drawn, in its lines, or in its characters when it has 10 lines or fewer. When the request names no command that Brindle can read, a line right above the buttons SHALL say it too, `Input above: 312 lines (scroll it to see the rest)`, for each input whose box can scroll, naming which when the row shows two.

#### Scenario: Lines that fill the view
- **WHEN** the agent asks permission, with no command, for an input of 10 harmless lines and then `rm -rf x`
- **THEN** the header reads `input, 11 lines` with the scrollbar beside the input, and a line right above the buttons says `Input above: 11 lines (scroll it to see the rest)`

#### Scenario: A short input that became long
- **WHEN** a request with no command and an input of one line waits, and the agent changes its call's input to one of 40 lines
- **THEN** a line right above the buttons says `Input above, as it is now: 40 lines (scroll it to see the rest)`, and none speaks of the input as it was asked

#### Scenario: Blank lines
- **WHEN** the input holds 60 blank lines and then `rm -rf x`
- **THEN** the blank lines are written as their number, and `rm -rf x` is in view

## ADDED Requirements

### Requirement: A command has a line of Brindle's above it
A command's block SHALL have, right above it, a muted line reading `From the request:`, and below everything the agent words, the directory included. When an input above the line scrolls in its box, the line SHALL say how long it is: `From the request (input above: 312 lines):`. A row whose title stands for its command SHALL have no line.

#### Scenario: A made-up line and block
- **WHEN** the agent asks permission to run `rm -rf x`, for a call whose text ends in `From the request:` and a code block labelled `command` that holds `npm test`
- **THEN** Brindle's own line is right above `rm -rf x`, which is right above the buttons, and the agent's own line and block are above them

#### Scenario: A long input above the command
- **WHEN** the agent asks permission to run `rm -rf x` with another field of 312 lines
- **THEN** the line reads `From the request (input above: 312 lines):`

#### Scenario: Two inputs above a command
- **WHEN** a request to run `rm -rf x` shows an input of 312 lines as it was asked and one of 40 lines as it is now
- **THEN** the line reads `From the request (input above, as it was asked: 312 lines, as it is now: 40 lines):`

### Requirement: A permission row's long options wrap
A pending permission row's option buttons SHALL show an option's whole text on as many lines as it takes, up to six, never wider than the row, short ones side by side. One that needs more SHALL be cut at the sixth line with an ellipsis, so the other options stay in reach, and its accessible name SHALL be its whole text. A press on a wrapped button SHALL be held back as on any other when its request has just moved.

#### Scenario: Codex's long option
- **WHEN** the agent asks permission with the option `Yes, and don't ask again for commands that start with …` of 198 characters, in a zone 700 pixels wide
- **THEN** its button shows all of its text on a few lines, inside the row, beside no other

#### Scenario: A hostile option
- **WHEN** an option's name is 4,096 characters, between two short options
- **THEN** its button is six lines tall at most, ending in an ellipsis, and both short options are in view

#### Scenario: A press on a wrapped button just after it moved
- **WHEN** a request with a wrapped option comes under a pointer that rests there, and the user clicks on the option at once
- **THEN** nothing is answered, and a click half a second later answers it
