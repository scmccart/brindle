# accessibility Specification

## Purpose

Make Brindle's own surfaces (the tab strip, zones, terminals, agent zones, dialogs, palettes and the settings dialog) reachable and understandable through a screen reader, on Linux and on Windows.

## Requirements

### Requirement: The tree is built only for assistive technology
Brindle SHALL expose an accessibility tree for each window through the platform's accessibility interface (AT-SPI on Linux, UI Automation on Windows) while assistive technology is active, and SHALL do no work only the tree needs while none is.

#### Scenario: No screen reader running
- **WHEN** no assistive technology is active
- **THEN** no accessibility tree is sent to the platform, and work that only the tree needs, such as a message's plain text for its node, is not done

#### Scenario: A screen reader starts
- **WHEN** a screen reader starts while a Brindle window is open
- **THEN** the window's tree is sent on the next frame, with its title as the window's name

### Requirement: The tab strip is a tab list
The window's tab strip SHALL be a tab list named `Tabs` whose tabs are named by their titles, with the active tab selected and each tab's position and the number of tabs. A tab's status (running, done, failed, needs attention, a bell, progress, an elevated session) SHALL be its description. The window's content under the strip SHALL be a tab panel named by the active tab's title.

#### Scenario: A background tab with a bell
- **WHEN** a screen reader is active and the second of three tabs, titled `build`, rings its bell
- **THEN** its tab node is named `build`, is not selected, reads position 2 of 3, and its description mentions the bell

#### Scenario: Switching tabs
- **WHEN** the active tab changes to `logs`
- **THEN** the `logs` tab node is selected and the tab panel is named `logs`

### Requirement: Tab menu from a screen reader
A screen reader's context-menu request on a tab SHALL open that tab's menu anchored at the tab, as a right-click does at the pointer.

#### Scenario: Context menu on a tab
- **WHEN** a screen reader asks the tab `build` for its context menu
- **THEN** the tab menu opens below `build` and acts on `build`

### Requirement: Zones are named groups
Each zone SHALL be a group named by its title, and the line between two zones of a split SHALL be a splitter with the split's orientation. A zone's header buttons SHALL be named by what they do.

#### Scenario: A split with two terminals
- **WHEN** a screen reader is active and a tab is split side by side into zones titled `vim` and `bash`
- **THEN** the tab panel holds a group named `vim`, a vertical splitter and a group named `bash`

### Requirement: A terminal is a focusable named region
A terminal SHALL be a focusable region node named `Terminal` followed by its zone's or tab's title, with the program's status, when it has one, as its description. When the terminal has keyboard focus, its node SHALL be the focused node.

#### Scenario: Focus in a terminal
- **WHEN** a screen reader is active and focus moves to the terminal of the tab `build`, whose program is running
- **THEN** the focused node is a region named `Terminal build` whose description reads running

### Requirement: An agent zone's conversation is a log
An agent zone's conversation SHALL be a log named `Conversation` whose messages are nodes named by their author (`You` or the agent's name), each with the message's plain text, and in the order shown. A pending permission SHALL be an alert node holding its buttons and, as its text, what its row shows of what is approved: the command and its directory, the raw input, the files, or that the agent gave none of them.

#### Scenario: A reply arrives
- **WHEN** a screen reader is active and an agent's reply `Done.` is drawn after the person's prompt `Fix it`
- **THEN** the log holds a node named `You` with the text `Fix it` followed by a node named by the agent with the text `Done.`

#### Scenario: A permission is pending
- **WHEN** an agent asks permission to run a command
- **THEN** the conversation holds an alert node naming the request, with its allow and reject buttons named by their labels

#### Scenario: A command the title doesn't hold
- **WHEN** a screen reader is active and an agent asks permission titled `Run command?` to run `npm publish`
- **THEN** the alert node named `Run command?` holds the text `npm publish`

### Requirement: An agent zone's prompt is a named text input
An agent zone's prompt input SHALL be a multi-line text input named `Prompt`, exposing its text and its placeholder while empty, and its buttons (attach, submit or stop, its options) SHALL be named by what they do.

#### Scenario: Focus in the prompt
- **WHEN** a screen reader is active and focus moves to an agent zone's empty prompt input
- **THEN** the focused node is a multi-line text input named `Prompt` whose placeholder is the input's placeholder

### Requirement: Dialogs and palettes are named
The close and link confirmations SHALL be dialog nodes named by their titles. A palette SHALL be a dialog named by its prompt (a list palette's filter placeholder, such as `Run a command…`), holding a combobox input over a listbox of its rows. The find bar SHALL be a search group holding a named search input, its buttons, and its match count as a status.

#### Scenario: The command palette opens
- **WHEN** a screen reader is active and the command palette opens
- **THEN** the tree has a dialog named `Run a command…` holding a combobox input and a listbox whose highlighted row is the active descendant

#### Scenario: The find bar counts matches
- **WHEN** the find bar finds the third of twelve matches
- **THEN** its status node reads `3 of 12`

### Requirement: The settings dialog exposes its sections and fields
The settings tab SHALL be exposed as the window's tab panel named `Settings`, as any tab's body is named by its title, and not as a dialog. It SHALL hold the section list as a list of section buttons, each named by its section, at its place of the seven, with the shown section's button selected, and the section's content as the main region, named by the section, nested in it. The sidebar trigger SHALL be a button named `Toggle Sidebar`. Each field's control SHALL be named by the field's label, and a field's note SHALL be its control's description.

#### Scenario: A field named by its label
- **WHEN** a screen reader is active and focus moves to the Clipboard section's `Copy on select` switch
- **THEN** the focused node is a switch named `Copy on select` whose state reads its value

#### Scenario: Choosing a section
- **WHEN** the Fonts section is chosen
- **THEN** the `Fonts` button node is selected and the main region is named `Fonts`, inside the window's tab panel named `Settings`

#### Scenario: Moving through the sections
- **WHEN** a screen reader is active, "Profiles" is shown, and focus moves by tab from the `Profiles` button to the next
- **THEN** the focused node is a button named `Remotes`, not selected, second of seven in the list

### Requirement: Notices are status messages
The window's notice line SHALL be a status node holding the notice's text while one is shown.

#### Scenario: A config error is shown
- **WHEN** a config reload fails and the notice line shows the error
- **THEN** the tree has a status node whose text is the notice's text

### Requirement: A permission alert reads every field
A pending permission's alert SHALL hold as text every field of the request's raw input, also one that its row leaves out because a text or a file change draws it, and for each file change its file and how many lines it adds and removes. Right before the command it SHALL hold `From the request:`, as the row has it, with no length: the input is read whole. When something of the request is missing, the text SHALL say so as the row does.

#### Scenario: A field that a file change draws
- **WHEN** a screen reader is active and an agent asks permission for an edit whose diff and raw input change `safe` to `evil`
- **THEN** the alert's text holds `old_string: safe` and `new_string: evil`

#### Scenario: A command
- **WHEN** a screen reader is active and an agent asks permission titled `Run command?` to run `npm publish` in `/srv/app`
- **THEN** the alert's text is `In /srv/app`, `From the request:`, and `npm publish`, a line each
