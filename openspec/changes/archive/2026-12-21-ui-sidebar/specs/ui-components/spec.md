# Spec Delta

## MODIFIED Requirements

### Requirement: Components draw from the active tokens
Every component SHALL take its colours, corner radius and text sizes only from the active token set: background, foreground, card, popover, primary, secondary, muted, accent, destructive (each with its foreground), border, input, ring, the sidebar's surface, foreground, primary, accent (each with its foreground), border and ring, and radius. The active token set SHALL be that of the innermost theme scope the component is drawn in, else the window's. Replacing the window's token set SHALL redraw every visible component outside a theme scope with the new values, with no other step.

#### Scenario: Switching to dark tokens
- **WHEN** the gallery shows a default button with the light token set active, and the dark token set is made active
- **THEN** the button is redrawn in the dark set's primary and primary-foreground colours

#### Scenario: Inside a scope
- **WHEN** the window's token set is the light one and a default button is drawn inside a theme scope of the dark set
- **THEN** the button is drawn in the dark set's primary and primary-foreground colours, and a button beside the scope in the light set's

#### Scenario: A sidebar takes the sidebar tokens
- **WHEN** the gallery shows a sidebar with the light token set active, and the dark token set is made active
- **THEN** the sidebar is redrawn on the dark set's sidebar colour, its active menu button on the dark set's sidebar accent

### Requirement: Built-in neutral token sets
The component set SHALL provide a light and a dark token set matching shadcn/ui's neutral theme, its sidebar colours included. A dark set's border and input colours SHALL be the foreground at low opacity, as in shadcn/ui, and so SHALL its sidebar border.

#### Scenario: Neutral light background
- **WHEN** the built-in light token set is active
- **THEN** the background is white and the primary colour is shadcn/ui's neutral primary

#### Scenario: Neutral sidebar colours
- **WHEN** the built-in light token set is active
- **THEN** the sidebar colour is shadcn/ui's neutral sidebar (`oklch(0.985 0 0)`), a shade off the white background, and the dark set's sidebar primary is shadcn/ui's dark sidebar primary (`oklch(0.488 0.243 264.376)`)

### Requirement: Sheets
A sheet SHALL be a modal panel at the end side of its owner's area, or at its start side when its owner asks, as tall as it, over an overlay, with a title, an optional description, a close button and the owner's content, which scrolls within. Escape, the close button and a press on the overlay SHALL ask the owner to close it. It SHALL keep focus inside while open and give focus back, once closed, to what had it before it opened.

#### Scenario: Escape closes
- **WHEN** a sheet is open and the user presses escape
- **THEN** the owner is asked to close it, and once it does focus is back where it was

#### Scenario: A sheet at the start side
- **WHEN** an owner opens a sheet on the left side
- **THEN** the panel is drawn at its area's left edge with its border on its right, and escape still asks the owner to close it

### Requirement: Triggers expose whether their popup is open
A select, a combobox, a dropdown menu trigger, a collapsible's trigger (a collapsible's own trigger, or a button, a sidebar group label or a sidebar menu button acting as one) and a collapsible (a tool row, a reasoning block, a chain of thought) SHALL expose whether what they open is expanded or collapsed.

#### Scenario: A select opened
- **WHEN** a select's menu opens
- **THEN** the select's trigger node reads expanded, and reads collapsed again once the menu closes

#### Scenario: A collapsible's trigger
- **WHEN** a closed collapsible's trigger is activated
- **THEN** the trigger node read collapsed before and reads expanded once its owner opens the collapsible

## ADDED Requirements

### Requirement: Collapsible open state
A collapsible SHALL be open or closed as its owner holds it, and its trigger SHALL ask the owner to flip that state on a primary click, and on enter or space while focused. A disabled collapsible's trigger SHALL be drawn at half opacity, ask nothing and take no focus.

#### Scenario: Trigger by keyboard
- **WHEN** a closed collapsible's trigger has focus and the user presses enter
- **THEN** the owner is asked to open it

#### Scenario: Disabled
- **WHEN** a disabled collapsible's trigger is clicked
- **THEN** the owner is asked nothing

### Requirement: Collapsible content
A collapsible's content SHALL be drawn only while the collapsible is open, where its owner places it, and SHALL take no room and hold no Tab stop while closed.

#### Scenario: Closed content holds no stop
- **WHEN** a collapsible holding a button in its content is closed and the user presses tab from its trigger
- **THEN** focus moves to the next stop after the collapsible, not to the hidden button

### Requirement: Collapsible triggers on other controls
A button, a sidebar group label and a sidebar menu button SHALL be able to act as a collapsible's trigger, wherever they sit inside the collapsible: each then asks the collapsible's owner to flip it when activated, and exposes its expanded state.

#### Scenario: A menu button opens a sub-menu
- **WHEN** a sidebar menu button `Settings` acting as its collapsible's trigger is clicked while the collapsible holding its sub-menu is closed
- **THEN** the owner is asked to open it, and once open the sub-menu shows under `Settings`

### Requirement: Collapsible sidebar trigger looks
As Brindle additions, a sidebar group label acting as a collapsible's trigger SHALL be drawn at `text-sm`, on the sidebar accent under the pointer, with a `chevron-down` at its end that becomes `chevron-up` while open; and a sidebar menu button acting as one SHALL end in a `chevron-right` that becomes `chevron-down` while open.

#### Scenario: Group label chevron
- **WHEN** a collapsible sidebar group labelled `Help` is closed, then opened
- **THEN** its label ends in `chevron-down`, then in `chevron-up`, and its menu shows only once open

### Requirement: Sidebar open state
A sidebar SHALL be expanded or collapsed, and separately open or closed as a narrow-window sheet, as its owner holds both. Each way to toggle it SHALL ask the owner for the new state, and SHALL change the sheet's when the window is narrow, else the expanded state. A sidebar SHALL start expanded with its sheet closed unless its owner says otherwise, and SHALL keep nothing on disk.

#### Scenario: The trigger collapses it
- **WHEN** an expanded sidebar's trigger is pressed in a window 1200px wide
- **THEN** its owner is asked to collapse it, and its sheet state is unchanged

#### Scenario: A toggle in a narrow window
- **WHEN** a sidebar's trigger is pressed in a window 600px wide
- **THEN** its owner is asked to open its sheet, and its expanded state is unchanged

### Requirement: Sidebar layout
A sidebar SHALL be a column at the left or right side of its provider's area, as tall as it, 16rem wide while expanded, on the sidebar colour in the sidebar foreground, beside the inset, which fills the rest. The sidebar variant SHALL draw a border line on its inner edge; the floating variant a rounded, ringed and shadowed panel inset by 0.5rem; the inset variant draw its sidebar on the sidebar colour and the inset as a rounded, shadowed panel with a 0.5rem margin.

#### Scenario: Default sidebar
- **WHEN** a provider holds a left sidebar of the default variant, expanded, and an inset, in a window 1200px wide
- **THEN** the sidebar is 16rem wide at the area's left edge with a border line on its right, and the inset fills the remaining width

#### Scenario: Right side
- **WHEN** the same sidebar is on the right side
- **THEN** it is drawn at the area's right edge with its border line on its left, and the inset is to its left

### Requirement: Sidebar collapses off its side
A collapsed sidebar whose collapsible mode is offcanvas SHALL take no width and show nothing, its inset filling the provider's area. Its controls SHALL be neither drawn nor reachable by Tab while it is collapsed.

#### Scenario: Collapsed offcanvas
- **WHEN** an offcanvas sidebar is collapsed in a window 1200px wide
- **THEN** the inset fills the whole area and Tab moves from the inset's last stop to its first without reaching a menu button

### Requirement: Sidebar collapses to icons
A collapsed sidebar whose collapsible mode is icon SHALL be a 3rem strip (4rem in the floating and inset variants) whose menu buttons show their icon alone in a 2rem square. Group labels, group actions, menu actions, badges and sub-menus SHALL be hidden. A menu button given a tooltip SHALL show it only while so collapsed in a wide window.

#### Scenario: Icon strip
- **WHEN** an icon-collapsible sidebar holding a menu button with the `house` icon, the label `Home` and the tooltip `Home` is collapsed in a window 1200px wide
- **THEN** the sidebar is 3rem wide, the button shows the icon without its label, and resting the pointer on it shows the tooltip `Home`

#### Scenario: No tooltip while expanded
- **WHEN** the same sidebar is expanded and the pointer rests on the button
- **THEN** no tooltip is shown

### Requirement: Non-collapsible sidebar
A sidebar whose collapsible mode is none SHALL always be drawn expanded at its side, at every window width, and toggling it SHALL ask its owner for the new state while changing nothing drawn.

#### Scenario: None stays in a narrow window
- **WHEN** a non-collapsible sidebar is drawn in a window 600px wide
- **THEN** it is drawn at its side, 16rem wide, and no sheet opens

### Requirement: Sidebar in a narrow window
In a window narrower than 768px, a sidebar that can collapse SHALL NOT be drawn at its side: while its owner says its sheet is open it SHALL be drawn as a modal sheet from its side, 18rem wide, on the sidebar colour, with no close button and an unseen title `Sidebar`. Escape and a press on the overlay SHALL ask the owner to close the sheet.

#### Scenario: The sheet opens and closes
- **WHEN** a left offcanvas sidebar's sheet is opened in a window 600px wide and the user presses escape
- **THEN** the sidebar showed as an 18rem sheet at the left edge over an overlay, holding its menu, the owner is asked to close it, and focus is back on what had it before

#### Scenario: Widening the window
- **WHEN** a sidebar's sheet is open and the window is widened to 1000px
- **THEN** the sheet is no longer drawn and the sidebar is drawn at its side as its expanded state says

### Requirement: Sidebar trigger
A sidebar trigger SHALL be a ghost, small icon button showing `panel-left`, named `Toggle Sidebar`, that toggles its provider's sidebar when activated, by a primary click or by enter or space while focused.

#### Scenario: Trigger by keyboard
- **WHEN** an expanded sidebar's trigger has focus in a window 1200px wide and the user presses space
- **THEN** the owner is asked to collapse the sidebar

### Requirement: Sidebar rail
A sidebar rail SHALL be a 1rem strip straddling the sidebar's inner edge that toggles the sidebar on a primary click, shows a 2px line in the sidebar border colour under the pointer, shows a resize pointer, and SHALL NOT be a Tab stop. It SHALL show a `Toggle Sidebar` tooltip, drawn as the Tooltip component (the reference's `title`), while the pointer rests on it, expanded or collapsed; the tooltip SHALL NOT take the rail's presses, its pointer or its line, and SHALL NOT add a second name for assistive technology.

#### Scenario: Rail click
- **WHEN** the user clicks an expanded sidebar's rail
- **THEN** the owner is asked to collapse the sidebar, and the rail never took keyboard focus

#### Scenario: Rail tooltip
- **WHEN** the pointer rests on a sidebar's rail, expanded or collapsed, and then the user presses it
- **THEN** a `Toggle Sidebar` tooltip shows, the press hides it and still asks the owner to toggle the sidebar

### Requirement: Sidebar binds no key
A sidebar SHALL bind no keyboard shortcut of its own: its owner toggles it, from a command of its own, by the same rule as the trigger (the sheet when the window is narrow, else the expanded state). Ctrl-b SHALL reach whatever has focus, inside the sidebar's area or out of it.

#### Scenario: The owner toggles it
- **WHEN** an expanded sidebar's owner toggles it in a window 1200px wide, and again in a window 600px wide
- **THEN** the first toggle collapses it, and the second opens its sheet

#### Scenario: Ctrl-b is not the sidebar's
- **WHEN** a menu button of an expanded sidebar has focus and the user presses ctrl-b
- **THEN** the sidebar's owner is asked nothing

### Requirement: Sidebar header, footer, content and separator
A sidebar's header and footer SHALL be columns padded 0.5rem with a 0.5rem gap, at its top and bottom. Its content SHALL fill the height between them and scroll, with no scroll bar, hiding its overflow while collapsed to icons. A sidebar separator SHALL be a separator in the sidebar border colour, inset 0.5rem on each side.

#### Scenario: Content scrolls between header and footer
- **WHEN** a sidebar's content holds more menu items than fit between its header and footer
- **THEN** the header and footer stay in place and the content scrolls

### Requirement: Sidebar input
A sidebar input SHALL be an input 2rem tall that fills its row, on the background colour with no shadow.

#### Scenario: Input in the header
- **WHEN** a sidebar's header holds a sidebar input
- **THEN** the input fills the header's width at 2rem tall

### Requirement: Sidebar groups
A sidebar group SHALL be a column padded 0.5rem holding an optional label, an optional action and its content. The label SHALL be 2rem tall, `text-xs` in the sidebar foreground at 70%. The action SHALL be a 1.25rem square button at the group's top right. Both SHALL hide while the sidebar is collapsed to icons.

#### Scenario: Label and action
- **WHEN** a group labelled `Projects` with a `plus` action named `Add Project` is drawn in an expanded sidebar
- **THEN** the label shows above the group's menu and the action sits at the group's top right, a Tab stop that asks the owner when activated

### Requirement: Sidebar menu buttons
A sidebar menu SHALL be a column of items, 0.25rem apart. A menu button SHALL fill its item, show an icon and a label cut with an ellipsis, in sizes default (2rem tall), sm (1.75rem, `text-xs`) and lg (3rem), in variants default and outline (on the background, ringed in the sidebar border). An active button SHALL be on the sidebar accent in its foreground, `font-medium`; a hovered one SHALL be on the sidebar accent too.

#### Scenario: Active button
- **WHEN** a menu holds `Profiles` active and `Fonts` not
- **THEN** `Profiles` is drawn on the sidebar accent in medium weight and `Fonts` on the sidebar colour, until the pointer is over it

### Requirement: Sidebar menu keyboard
Each enabled menu button, menu action, group action and sub-menu button given a focus handle SHALL be a Tab stop of its own, in drawn order. Enter, space or a primary click SHALL activate it. Up, down, home and end SHALL do nothing on it. A focused one SHALL show a 2px ring in the sidebar ring colour when focus came from the keyboard. A disabled one SHALL be drawn at half opacity and SHALL NOT activate or take focus.

#### Scenario: Tab through the menu
- **WHEN** the first of three menu buttons has focus and the user presses tab twice
- **THEN** the third button has focus with its ring, and no button was activated

#### Scenario: Arrows do nothing
- **WHEN** a menu button has focus and the user presses down
- **THEN** focus stays on it and its owner is asked nothing

### Requirement: Sidebar menu actions and badges
A menu action SHALL be a 1.25rem square button at its item's end, over the end of the item's button, which leaves room for it, and a press on it SHALL NOT activate that button. The owner can ask for it to show only while the item is hovered or holds focus. A menu badge SHALL be a 1.25rem-tall `text-xs` count at its item's end, taking no pointer events. Both SHALL hide while the sidebar is collapsed to icons.

#### Scenario: Action on hover
- **WHEN** a menu item holds a button, an action shown on hover and a badge reading `24`, in a window 1200px wide
- **THEN** the badge shows at the item's end, and the action shows only while the pointer is over the item or focus is in it

### Requirement: Sidebar menu skeletons
A menu skeleton SHALL be a 2rem-tall row holding an optional 1rem square skeleton and a 1rem-tall skeleton bar between 50% and 90% of the row's width, the width fixed for that skeleton for as long as its owner draws it under the same id.

#### Scenario: Stable skeleton width
- **WHEN** a menu shows five skeletons and is drawn again
- **THEN** each skeleton's bar has the width it had before, each between half and nine tenths of its row

### Requirement: Skeletons
A skeleton SHALL be a block on the muted colour with rounded corners, whose strength pulses at the step its owner gives, and SHALL take no focus or pointer events.

#### Scenario: A pulsing skeleton
- **WHEN** an owner draws a skeleton at two different steps of its pulse
- **THEN** the block is drawn on the muted colour at two different strengths

### Requirement: Sidebar sub-menus
A sub-menu SHALL be a column of items under a menu button, indented 0.875rem behind a border line in the sidebar border colour. A sub-menu button SHALL be 1.75rem tall in sizes md (`text-sm`) and sm (`text-xs`), active or not as the owner says, and SHALL hide, with its sub-menu, while the sidebar is collapsed to icons.

#### Scenario: Nested items
- **WHEN** a menu button `Settings` holds a sub-menu of `General` (active) and `Team`
- **THEN** both show indented under `Settings` behind a border line, `General` on the sidebar accent

### Requirement: Sidebar inset
A sidebar inset SHALL fill the provider's area beside its sidebar, on the background colour, and hold its owner's content.

#### Scenario: Inset variant
- **WHEN** a provider holds an inset-variant sidebar and an inset, expanded, in a window 1200px wide
- **THEN** the area is on the sidebar colour and the inset is a rounded, shadowed panel 0.5rem from the area's top, right and bottom edges, touching the sidebar

### Requirement: Sidebar inset header and content
As Brindle additions, a sidebar inset SHALL be able to hold a header, a 4rem-tall row padded 1rem at its sides with a border line under it, holding the sidebar trigger, a vertical separator and its owner's content, and under it a content area padded 1rem, its children 1rem apart, that fills the rest and scrolls.

#### Scenario: Header over content
- **WHEN** an inset holds a header with a trigger and a breadcrumb, and a content area holding a list
- **THEN** the trigger, a short vertical rule and the breadcrumb sit in one row over a border line, and the list is under it, padded from the inset's edges

### Requirement: Sidebar semantics
While assistive technology is active, a sidebar menu SHALL be a list node of list item nodes; a menu button, menu action, group action, trigger and rail button nodes named by their text or by the name their owner gives (the trigger and rail `Toggle Sidebar`); a sub-menu button a link node; the inset the main region; the narrow-window sheet a dialog node named `Sidebar`, and a collapsible's own trigger a button node. An active menu or sub-menu button SHALL be selected.

#### Scenario: Reading the menu
- **WHEN** a screen reader is active and focus moves to the active `Profiles` button, the first of seven in a sidebar menu
- **THEN** the focused node is a button named `Profiles`, selected, inside a list item, first of seven, of a list

#### Scenario: A collapsible's trigger reads its state
- **WHEN** a screen reader is active and focus moves to a closed collapsible's own trigger named `Toggle details`
- **THEN** the focused node is a button named `Toggle details` that reads collapsed, and an expand request opens the collapsible as enter does

#### Scenario: Collapsed button keeps its name
- **WHEN** an icon-collapsed sidebar's `Home` button, drawn as its icon alone, has focus
- **THEN** the focused node is still a button named `Home`
