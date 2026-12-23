## ADDED Requirements

### Requirement: A permission row's long input scrolls in its own box
A raw input longer than 16 lines, as they wrap in the row, SHALL be drawn in a box about 16 lines tall that scrolls. A shorter one SHALL be drawn whole. The box's copy button SHALL copy the whole input, and the accessible text SHALL hold all of it. The command SHALL stay whole outside the box.

#### Scenario: Many lines
- **WHEN** the agent asks permission to run `rm -rf x` with another field of 312 lines
- **THEN** the input shows in a box about 16 lines tall, and `rm -rf x` in its own block right above the buttons, all in view

#### Scenario: One long line
- **WHEN** the raw input is one line of 5,000 characters
- **THEN** the line wraps in the box, and the box scrolls

#### Scenario: A short input
- **WHEN** the raw input is 16 lines or fewer as they wrap
- **THEN** it is drawn whole, with no scrollbar

### Requirement: A box that scrolls says that there is more
A part of the input that is scrolled out of view SHALL count as shown only because the box says that there is more. While it can scroll, the box SHALL show its scrollbar without the pointer near it, and its header SHALL say how long the input is as drawn, in its lines, or in its characters when it has 16 lines or fewer. When the request names no command that Brindle can read, a line right above the buttons SHALL say it too, for each input whose box can scroll; when the row shows the input as it was asked and as it is now, the line SHALL name which it means.

#### Scenario: Lines that fill the view
- **WHEN** the agent asks permission, with no command, for an input of 16 harmless lines and then `rm -rf x`
- **THEN** the header reads `input, 17 lines` with the scrollbar beside the input, and a line right above the buttons says that the input is 17 lines long

#### Scenario: A short input that became long
- **WHEN** a request with no command and an input of one line waits, and the agent changes its call's input to one of 40 lines
- **THEN** a line right above the buttons says that the input as it is now is 40 lines long, and none speaks of the input as it was asked

#### Scenario: Blank lines
- **WHEN** the input holds 60 blank lines and then `rm -rf x`
- **THEN** the blank lines are written as their number, and `rm -rf x` is in view

### Requirement: The wheel over a long input
The wheel over a long input's box SHALL scroll the box and not the conversation, and once the box is at its end in that direction, the conversation. A scroll of the conversation that brings the box under a pointer that doesn't move SHALL go on scrolling the conversation.

#### Scenario: Past the end
- **WHEN** the user scrolls down over the box past its last line
- **THEN** the conversation scrolls on

#### Scenario: A box that comes under the pointer
- **WHEN** the user scrolls the conversation and the box comes under the pointer
- **THEN** the conversation scrolls on, and the box stays at its place

### Requirement: A long input from the keyboard
While it can scroll, a long input's box SHALL be a keyboard stop just before its request's buttons. The arrow keys, page up, page down, home, end, and space SHALL scroll it. It SHALL NOT take focus by itself or by a press.

#### Scenario: Reading, then refusing
- **WHEN** a request with a long input waits, the prompt input has focus, and the user presses tab, end, and tab again
- **THEN** the box shows the input's last lines, and focus is on the request's first button
