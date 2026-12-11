# Spec Delta

## ADDED Requirements

### Requirement: Pointer steps on window elements
The pointer steps (`--hover`, `--click`, `--right-click`, `--double-click`, `--press`, `--release`) SHALL take `POS` as a terminal cell, `[MODS-]COL,ROW`, or a window element, `[MODS-]@NAME[+FX,FY]`. An element step SHALL press the element painted under NAME in the last drawn frame, at fractions FX,FY of its bounds (each from 0 to 1, the centre by default). Neither form SHALL use synthetic OS-level input.

#### Scenario: Pressing a tab face
- **WHEN** a window has two tabs, the second active, and Brindle runs with `--click @tab:0 --dump-screen-after 3`
- **THEN** the dump shows the first tab active

#### Scenario: Pressing near an element's corner
- **WHEN** the close confirmation is open and Brindle runs with `--click @backdrop+0.02,0.02`
- **THEN** the press lands on the backdrop near the window's top left corner, outside the dialog, and the confirmation closes without closing the zone

#### Scenario: Modifiers on an element step
- **WHEN** an agent message's first part holds an `https` link, `BRINDLE_LINK_OPENER` names a script that records its argument, and Brindle runs with `--click ctrl-@link:2.0.0`
- **THEN** the script records the link's target, and the same step without `ctrl-` records nothing

### Requirement: Double-click debug step
Brindle SHALL support a repeatable `--double-click <POS>` step that presses and releases the left button twice at POS, the second press and release with a click count of 2, as a real double-click arrives. `POS` SHALL take either form.

#### Scenario: Double-clicking a profile row
- **WHEN** the settings dialog shows the Profiles list with a terminal profile `Shell`, and Brindle runs with `--double-click @settings-row:Shell --dump-screen-after 3`
- **THEN** the dump's `--- settings` line shows `mode=editor name=Shell`

#### Scenario: Double-clicking a word in a terminal
- **WHEN** the active terminal shows `hello world` on row 0 and Brindle runs with `--double-click 1,0 --dump-screen-after 3`
- **THEN** the dump's selection line holds `hello`

### Requirement: Window element names
Element names SHALL number things as the dump numbers them. The window's names SHALL be `tab:N` and `tab-close:N` (N the tab's place, as the tab lines count), `new-tab`, `profile-menu` (the strip's `⌄`), `menu-item:N` (N as an open menu's `highlighted=N` counts, separators included), `palette-row:N` (N as a palette's `highlighted=N` counts), and `zone:ID`, `zone-header:ID`, `zone-split-right:ID`, `zone-split-down:ID` and `zone-close:ID`.

#### Scenario: Opening a profile from the profile menu
- **WHEN** the config has profiles `Shell` and `Fake`, and Brindle runs with `--click @profile-menu --wait-for-dump '--- menu' --click @menu-item:1 --dump-screen-after 4`, where the menu lists `Fake` at entry 1
- **THEN** the dump shows a new tab of profile `Fake`, active

#### Scenario: Pressing a zone's header button
- **WHEN** the active tab has two zones with ids 1 and 2, each an idle shell, and Brindle runs with `--click @zone-close:2 --dump-screen-after 3`
- **THEN** the dump has no `--- zones` line and shows zone 1's screen

### Requirement: Agent zone control names
An agent zone's controls SHALL be named by the words its focus stops print on the dump's focus line, such as `prompt`, `stop`, `continue`, `queued:remove`, `login:ID`, `permission:N:OPTION`, `failure:N:ACTION`, `suggestion`, `sheet:close` and `attachment:N:I`, and its scroll-to-bottom button, Earlier row, and prompt input's `+`, submit and option buttons `scroll-to-bottom`, `earlier`, `prompt-add`, `submit` and `option:ID` (ID as the `--- option` lines print it).

#### Scenario: Answering a permission by a press
- **WHEN** an agent zone shows a pending permission at entry 3 with an option `allow-once`, and Brindle runs with `--click @permission:3:allow-once --dump-screen-after 3`
- **THEN** the dump's entry line for 3 reads `outcome=selected:allow-once`

#### Scenario: A press on the stop button
- **WHEN** an agent zone's turn is working, and Brindle runs with `--click @stop`
- **THEN** the turn ends as cancelled, as it does on escape

#### Scenario: A copy button shown on hover
- **WHEN** an agent zone shows agent message 2, and Brindle runs with `--hover @entry:2 --click @copy-message:2 --action text_input_paste --dump-screen-after 4`
- **THEN** the dump's `--- input` line holds message 2's Markdown source

### Requirement: Agent zone entry names
An agent zone's entries SHALL be named `entry:N`, `copy-message:N`, `thought:N`, `tool:N` (a tool call's line) and `steps:N` (a step group's summary), N as the entry lines number them, and a part's items `copy-code:N.P.K`, `link:N.P.K` and `citation:N.P.K`, as the `--- block`, `--- link` and `--- citation` lines number them, K from 0 in their order.

#### Scenario: A thought's trigger
- **WHEN** an agent zone shows thought 2 closed, and Brindle runs with `--click @thought:2 --dump-screen-after 3`
- **THEN** the dump's entry line for 2 reads `thought open=true`

#### Scenario: A code block's copy button
- **WHEN** agent message 2's second part is a code block, and Brindle runs with `--click @copy-code:2.1.0 --action text_input_paste --dump-screen-after 4`
- **THEN** the dump's `--- input` line holds that block's code exactly

### Requirement: Settings dialog element names
The settings dialog's controls SHALL be named `settings-section:NAME` (a section by its name), `settings-row:NAME` (a list's row by the profile's or theme's name) and `settings-field:LABEL`, LABEL the word its `--- focus settings stop=` and `field=` print for that control, such as `Edit`, `Add option`, `option 1 remove` or `close`.

#### Scenario: The settings dialog's close button
- **WHEN** the settings dialog shows a profile's editor, and Brindle runs with `--click @settings-field:close --dump-screen-after 3`
- **THEN** the dump has no `--- settings` line, and focus is back on the tab

### Requirement: Confirmation element names
The close and link confirmations' buttons SHALL be named as their focus stops are, `confirm:cancel`, `confirm:close` and `confirm:open`, and an open modal's backdrop `backdrop`, whose bounds are the window's.

#### Scenario: Opening a link from its confirmation
- **WHEN** `BRINDLE_LINK_OPENER` records its argument, the link confirmation shows `mailto:dev@example.com`, and Brindle runs with `--click @confirm:open`
- **THEN** the script records `mailto:dev@example.com`, and focus returns to the agent zone's prompt

### Requirement: Agent zone names resolve in the active zone
An agent zone's names SHALL take an optional zone, `ZONE/NAME` (such as `@2/stop`). A name SHALL resolve to the one element painted under it in the zone it names, else in the active zone, else the only one painted in the window.

#### Scenario: Two agent zones
- **WHEN** a tab has agent zones 1 and 2, both working, zone 2 active, and Brindle runs with `--click @1/stop`
- **THEN** zone 1's turn is cancelled and zone 2's keeps working

#### Scenario: Unqualified in the active zone
- **WHEN** the same tab runs `--click @stop`
- **THEN** zone 2's turn is cancelled and zone 1's keeps working

### Requirement: How a pointer step presses
Both forms SHALL be delivered through the window's own input dispatch and hit-testing, as real pointer input is, with a frame drawn before each event. A cell SHALL be pressed at its centre in the active terminal. Modifiers SHALL change before the step's first event; a hover SHALL keep them held until a later step changes them, and a click, double-click or release SHALL let them go after. A press SHALL set focus and pointer modality only where a real one does.

#### Scenario: A link under a press with a frame between
- **WHEN** an agent message's link is pressed with `--click ctrl-@link:2.0.0`
- **THEN** the link opens, which needs the frame drawn after the press before the release

#### Scenario: Pointer modality from a press
- **WHEN** an agent zone and a terminal zone share a tab, the terminal active, and Brindle runs with `--click @zone:1` on the agent zone, with no `--modality` step
- **THEN** the dump's focus line reads `--- focus agent stop=prompt modality=pointer`

#### Scenario: A held press drags
- **WHEN** a shell shows two lines, and Brindle runs with `--press 0,0 --hover 4,1 --release 4,1 --dump-screen-after 4`
- **THEN** the dump's selection line holds the text from the first line's start to the second line's fifth cell

#### Scenario: A cell under an overlay
- **WHEN** the close confirmation is open over a terminal, and Brindle runs with `--click 3,3`
- **THEN** the press lands on the backdrop, as a real one would, and the terminal gets no press

### Requirement: Pointer steps that press nothing
A pointer step that finds nothing to press SHALL press nothing, let the remaining steps run, and add `--- pointer-step missed "POS" reason=absent|hidden|ambiguous|no-terminal` to the dump after the wait lines: no element painted under the name, one painted but scrolled out of view, more than one with no zone to choose, or a cell with no terminal painted in the active zone. A run with no miss SHALL print no such line.

#### Scenario: A name not painted
- **WHEN** no confirmation is open and Brindle runs with `--click @confirm:cancel --dump-screen-after 3`
- **THEN** the dump has `--- pointer-step missed "@confirm:cancel" reason=absent`, and the window is unchanged

#### Scenario: A cell in an agent zone
- **WHEN** the active zone is an agent zone and Brindle runs with `--click 3,1 --dump-screen-after 3`
- **THEN** the dump has `--- pointer-step missed "3,1" reason=no-terminal`

### Requirement: Painted targets in the dump
In a run with an element step, `--dump-screen-after` SHALL print one `--- hit NAME rect=X,Y,W,H[ hidden]` line per element named in the last drawn frame (logical window pixels, rounded, sorted by name), before the motion line. A run with no element step SHALL print none.

#### Scenario: Hit lines with an element step
- **WHEN** Brindle runs with two tabs and `--hover @tab:1 --dump-screen-after 3`
- **THEN** the dump has `--- hit tab:0 rect=…` and `--- hit tab:1 rect=…` lines before its `--- motion` line

#### Scenario: No hit lines without one
- **WHEN** Brindle runs with `--click 0,0 --dump-screen-after 3`
- **THEN** the dump has no `--- hit` line

### Requirement: Held presses are checked before the run
A `--release` with no `--press` held before it, and a `--press` while one is held, SHALL be refused as usage errors naming the step, before any window opens.

#### Scenario: A release with nothing held
- **WHEN** Brindle runs with `--release @tab:0 --dump-screen-after 3`
- **THEN** it prints usage naming `--release` and exits with status 2, without opening a window

#### Scenario: A second press while one is held
- **WHEN** Brindle runs with `--press 0,0 --press @tab:1 --dump-screen-after 3`
- **THEN** it prints usage naming `--press` and `@tab:1` and exits with status 2, without opening a window

## MODIFIED Requirements

### Requirement: Debug steps are checked before the run
An `--action` naming no action, a `--key` that isn't a keystroke Brindle can parse, and a pointer step's position that is neither `COL,ROW` nor `@NAME[+FX,FY]` with known modifiers (an unknown kind of name, malformed arguments, or fractions that aren't two numbers from 0 to 1) SHALL be refused as usage errors naming the step, before any window opens, as `--step-interval` and `--modality` values are.

#### Scenario: Misspelled action
- **WHEN** Brindle runs with `--action split_zone_rihgt --dump-screen-after 3`
- **THEN** it prints usage naming `split_zone_rihgt` and exits with status 2, without opening a window

#### Scenario: Malformed right-click position
- **WHEN** Brindle runs with `--right-click 3 --dump-screen-after 3`
- **THEN** it prints usage naming `--right-click` and `3` and exits with status 2, without opening a window

#### Scenario: Misspelled element name
- **WHEN** Brindle runs with `--click @copy-mesage:1 --dump-screen-after 3`
- **THEN** it prints usage naming `--click` and `copy-mesage` and exits with status 2, without opening a window

#### Scenario: A fraction out of range
- **WHEN** Brindle runs with `--click @tab:0+2,0 --dump-screen-after 3`
- **THEN** it prints usage naming `--click` and `2` and exits with status 2, without opening a window

### Requirement: Right-click debug step
Brindle SHALL support a repeatable `--right-click <POS>` debug step that presses and releases the right mouse button at POS, through the window's own input dispatch, as `--click` does for the left button. `POS` SHALL take the same forms as `--click`'s, modifiers included, and the step SHALL run in order with the other steps. It SHALL NOT use synthetic OS-level input.

#### Scenario: Paste with a right-click step
- **WHEN** the config sets `right_click = "paste"`, the clipboard holds `echo hi`, and Brindle runs with `--right-click 0,0 --send '\r' --dump-screen-after 4` in a shell tab with no text selected
- **THEN** the dump shows a line `hi`

#### Scenario: Right-click step over a selection
- **WHEN** the config sets `right_click = "paste"`, the clipboard holds `echo hi`, and Brindle runs with `--action select_all --right-click 0,0 --dump-screen-after 3` in a shell tab
- **THEN** the dump has a `--- selection` line, and no `echo hi` was typed at the prompt

#### Scenario: Shift held for the step
- **WHEN** a program has turned on SGR mouse reporting and Brindle runs with `--right-click shift-5,1`
- **THEN** the program receives no mouse report for the step

#### Scenario: Right-clicking a tab face
- **WHEN** a window has two tabs, the second active, and Brindle runs with `--right-click @tab:0 --dump-screen-after 3`
- **THEN** the dump shows the tab menu open and the second tab still active
