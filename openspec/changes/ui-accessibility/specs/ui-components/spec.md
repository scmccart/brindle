# Spec Delta

## ADDED Requirements

### Requirement: Components expose their counterpart's semantics
While assistive technology is active, each component that a person can operate or that structures a surface SHALL appear in the window's accessibility tree with the role its Radix counterpart (or cmdk's, for the command list) gives it at the pinned reference, a name, and the states that counterpart exposes. A purely decorative part (a separator, a shimmer, a badge, a keyboard hint) SHALL NOT appear as a node of its own.

#### Scenario: A button is a named button
- **WHEN** a screen reader is active and a button labelled `Save` is drawn
- **THEN** the tree has a button node named `Save` that offers a click action

#### Scenario: A decorative separator is not a node
- **WHEN** a screen reader is active and a separator is drawn between two menu groups
- **THEN** no node in the tree stands for the separator

### Requirement: Checkable controls expose their checked state
A checkbox and a switch SHALL expose their checked state as checked or unchecked, a toggle its pressed state, and a radio group's items which one is chosen. The state SHALL follow the control's value on the next frame after it changes.

#### Scenario: A switch turned on
- **WHEN** a screen reader is active and a switch named `Run commands` is turned on
- **THEN** its node is a switch named `Run commands` whose state reads checked

#### Scenario: A pressed toggle
- **WHEN** a toggle is pressed
- **THEN** its node is a button whose toggled state reads pressed

### Requirement: Tab lists expose their tabs
A tab list SHALL be a tab list node whose triggers are tab nodes, each named by its label, with the active trigger selected and every trigger carrying its position and the number of tabs. A vertical tab list SHALL expose a vertical orientation.

#### Scenario: The second of three tabs is active
- **WHEN** a screen reader is active and a tab list of three triggers has its second active
- **THEN** the second tab node is selected and reads position 2 of 3, and the others are not selected

### Requirement: Overlays expose their kind and name
A dialog and a sheet SHALL be a dialog node named by its title, a popover's content a dialog node, a dropdown or context menu a menu node of menu items (a checked item a checkable menu item with its state), and a shown tooltip a tooltip node with its text.

#### Scenario: A dialog named by its title
- **WHEN** a screen reader is active and a dialog titled `Close tab?` opens
- **THEN** the tree has a dialog node named `Close tab?` holding its buttons

#### Scenario: A menu's checked item
- **WHEN** a dropdown menu is open with one item checked
- **THEN** the menu node holds menu items, and the checked one reads checked

### Requirement: Triggers expose whether their popup is open
A select, a combobox, a dropdown menu trigger and a collapsible (a tool row, a reasoning block, a chain of thought) SHALL expose whether what they open is expanded or collapsed.

#### Scenario: A select opened
- **WHEN** a select's menu opens
- **THEN** the select's trigger node reads expanded, and reads collapsed again once the menu closes

### Requirement: Lists announce their highlighted option
A command list, a select's menu and a combobox's list SHALL be a listbox node of option nodes, and while focus stays on the input or the list, the highlighted option SHALL be reported as the active descendant, selected, with its position and the number of options matching the filter.

#### Scenario: Moving down a command list
- **WHEN** a screen reader is active, a command list's input has focus, and down moves the highlight to the second of five matching items
- **THEN** the second option is reported as the focused descendant, selected, reading position 2 of 5, while keyboard focus stays in the input

### Requirement: Option nodes keep their identity
An option, a menu item and a list row SHALL keep the same node identity while its item stays in the list, whatever filtering, inserting or reordering happens around it, so assistive technology does not take a kept item for a new one.

#### Scenario: Filtering keeps a matching item's node
- **WHEN** a command list's filter narrows from ten items to three that include `Settings`
- **THEN** the `Settings` option has the same node identity before and after the filter

### Requirement: Controls without visible text take a name
An icon-only button or toggle, a checkbox, a switch, a progress bar and a dialog SHALL be given an accessible name by their owner; a component SHALL NOT be built without one. A control with visible text SHALL be named by that text unless its owner gives another name.

#### Scenario: An icon-only close button
- **WHEN** a screen reader is active and a tab's close button, which shows only an `x`, is drawn for the tab `build`
- **THEN** its node is a button named `Close build`

### Requirement: Values and progress are exposed
A progress bar SHALL expose its value between 0 and 100. A text input and a textarea SHALL expose their text as their value and their placeholder while empty. A spinner SHALL be a status node named `Loading` unless its owner names it.

#### Scenario: A progress bar at 40 percent
- **WHEN** a screen reader is active and a progress bar shows 40 percent
- **THEN** its node is a progress indicator reading 40 with a minimum of 0 and a maximum of 100

### Requirement: Assistive actions use the keyboard path
An assistive technology's click on a control SHALL do what enter or space does on it when focused, and an expand or collapse request on a trigger SHALL open or close what it controls, as its keys do. A disabled control SHALL ignore both.

#### Scenario: A screen reader activates a button
- **WHEN** a screen reader asks a focused or unfocused button to click
- **THEN** the button's action runs once, as for enter, and no pointer press is dispatched

#### Scenario: A screen reader expands a select
- **WHEN** a screen reader asks a closed select to expand
- **THEN** its menu opens on the selected option, as for enter

### Requirement: Focus is reported on the focused control's node
When a component holds keyboard focus, the accessibility tree SHALL report its node as focused, so a screen reader announces the control and not the whole window.

#### Scenario: Tab moves to a checkbox
- **WHEN** a screen reader is active and Tab moves focus to a checkbox
- **THEN** the tree's focused node is that checkbox's node
