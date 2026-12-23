## ADDED Requirements

### Requirement: A confirmation press its owner holds back
A requested confirmation SHALL tell an owner that asks where each frame paints each action's button. As the primary button goes down on an action, it SHALL ask such an owner whether to hold the press back, and one held back SHALL ask for no action, take no focus, and reach nothing the confirmation is in. It SHALL look the same whether or not presses are held back. Enter, space, and a press by assistive technology SHALL never be held back.

#### Scenario: Held back
- **WHEN** the owner holds presses back and the user clicks `Allow once`
- **THEN** the owner is asked for nothing, focus stays where it was, and what is around the confirmation gets no press

#### Scenario: Enter while presses are held back
- **WHEN** the owner holds presses back, `Allow once` has focus, and the user presses enter
- **THEN** the owner is asked for `Allow once`

### Requirement: A message scroller counts its scrolls
A message scroller SHALL count each scroll by the wheel, its bar, its button, or its owner, and SHALL count nothing for items that change or an end it follows, so its owner can tell the two kinds of move apart.

#### Scenario: Told apart from items changing
- **WHEN** an item grows and another is added, and then the user turns the wheel over the scroller
- **THEN** the count is unchanged by the first two and higher after the third
