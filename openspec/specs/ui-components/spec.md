# ui-components Specification

## Purpose
Give Brindle's interface one shared set of themed components and overlay behaviours, modelled on shadcn/ui, so every dialog, popover, list and control looks and responds to keys and the pointer the same way.

## Requirements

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

### Requirement: Sizes follow the window's text scale
Component padding, heights, radii and text sizes SHALL scale with the window's root text size, so a larger interface text size enlarges components proportionally.

#### Scenario: Larger text size
- **WHEN** the window's root text size doubles
- **THEN** a default button's height and text size double

### Requirement: Escape dismisses the topmost overlay
When overlays are stacked (a popover opened from a dialog, say), Escape SHALL request dismissal of the topmost overlay only. The overlays below SHALL stay open.

#### Scenario: Popover over a dialog
- **WHEN** a dialog is open with a select's menu open inside it, and the user presses Escape
- **THEN** the menu closes and the dialog stays open

### Requirement: Outside presses dismiss the topmost overlay
A pointer press outside the topmost overlay SHALL request its dismissal. A press inside a higher overlay SHALL NOT count as outside any overlay below it. Overlays other than the topmost SHALL ignore outside presses.

#### Scenario: Pressing inside a nested menu
- **WHEN** a dialog has a select's menu open, and the user presses an item in the menu, which lies outside the dialog's bounds
- **THEN** the item is chosen and the dialog stays open

#### Scenario: Pressing outside both
- **WHEN** a dialog has a popover open, and the user presses the dialog's backdrop
- **THEN** only the popover closes

### Requirement: Modal overlays block what is beneath
While a modal overlay (a dialog) is open, pointer hover and presses SHALL NOT reach content beneath it, and keyboard focus SHALL stay inside it. A non-modal overlay (a popover or a select's menu) SHALL block pointer events only within its own bounds.

#### Scenario: Clicking behind a dialog
- **WHEN** a dialog is open over a button, and the user presses where the button shows through the backdrop
- **THEN** the button is not activated, and the dialog is asked to dismiss

### Requirement: Focus stays inside a modal overlay
In a modal overlay, Tab SHALL move focus to the next focusable control inside it and shift-Tab to the previous, in the overlay's order. Focus SHALL wrap from the last control to the first and back, and SHALL NOT reach controls outside the overlay.

#### Scenario: Wrapping forward
- **WHEN** a dialog's last control has focus and the user presses Tab
- **THEN** the dialog's first control has focus

### Requirement: Focus moves into an overlay when it opens
Opening an overlay SHALL focus the control it designates as initial, else its first focusable control, else the overlay itself, so its keys work at once.

#### Scenario: Dialog with an input
- **WHEN** a dialog whose first control is a text input opens
- **THEN** typing goes into that input

### Requirement: Focus returns when an overlay closes
Closing an overlay SHALL return focus to whatever had focus when it opened, if that still exists. If it no longer exists, closing SHALL leave focus for the overlay's owner to set.

#### Scenario: Back to the trigger
- **WHEN** a select's trigger has focus, the user opens its menu, and presses Escape
- **THEN** the trigger has focus again

### Requirement: Focus rings for keyboard focus
A focused control SHALL show a ring in the ring colour when it got focus from the keyboard (Tab, shift-Tab, an arrow key, or an overlay opened by a key). A control focused by a pointer press SHALL NOT show the ring, except text inputs, which show it whenever focused.

#### Scenario: Clicked button
- **WHEN** the user clicks a button
- **THEN** the button has focus and shows no ring

#### Scenario: Tabbed button
- **WHEN** the user presses Tab and focus lands on a button
- **THEN** the button shows the ring

### Requirement: Anchored placement
An anchored overlay SHALL be placed against its trigger on the requested side (top, bottom, left or right), aligned to the trigger's start, centre or end, at a fixed offset. When the overlay does not fit on that side within the window, it SHALL flip to the opposite side. It SHALL stay within the window, at least a small margin from its edges.

#### Scenario: Flip near the bottom edge
- **WHEN** a select near the bottom of the window opens a menu taller than the space below it
- **THEN** the menu opens above the trigger

### Requirement: List navigation
In a list of options, up and down SHALL move the highlight to the previous and next enabled option, skipping disabled ones, and home and end to the first and last. Moving the pointer over an enabled option SHALL highlight it. The highlighted option SHALL be scrolled into view. A list SHALL either wrap at its ends or stop, as the component defines.

#### Scenario: Skipping a disabled option
- **WHEN** a list highlights option 1, option 2 is disabled, and the user presses down
- **THEN** option 3 is highlighted

### Requirement: Typeahead
In a select, typing printable characters SHALL move the highlight (or, when the menu is closed, the selection) to the first enabled option whose label starts with the typed text, case-insensitively. Characters typed within one second of each other SHALL accumulate. Repeating a single character SHALL cycle through the options starting with it.

#### Scenario: Cycling by letter
- **WHEN** a select's open menu lists `bash`, `fish`, `foot`, the highlight is on `bash`, and the user types `f` and, two seconds later, `f` again
- **THEN** the highlight is on `foot`

### Requirement: Buttons
A button SHALL activate on a primary pointer click, and on enter or space while it has focus. A disabled button SHALL be drawn muted, SHALL NOT activate, and SHALL NOT take focus. Buttons SHALL come in the variants default, destructive, outline, secondary, ghost and link, and the sizes default, small, large and icon, styled as in shadcn/ui.

#### Scenario: Space activates
- **WHEN** a button has focus and the user presses space
- **THEN** the button's action runs once

#### Scenario: Disabled button
- **WHEN** the user clicks a disabled button
- **THEN** nothing runs and focus does not move

### Requirement: Inputs
An input SHALL frame a text input, as defined by the `text-input` capability, with the input colour as its border. It SHALL show the ring when focused, and the destructive colour as its border when marked invalid. Pressing anywhere in the frame SHALL focus the text input.

#### Scenario: Invalid input
- **WHEN** an input is marked invalid
- **THEN** its border is drawn in the destructive colour

### Requirement: Checkboxes and switches
A checkbox and a switch SHALL each show an on or off state set by their owner, and SHALL ask the owner to flip it on a primary click or on space while focused. A switch SHALL also be flipped by enter while focused; a checkbox SHALL NOT be (enter passes to what is around it). A disabled one SHALL be drawn muted and SHALL NOT ask.

#### Scenario: Toggling a switch with space
- **WHEN** an off switch has focus and the user presses space
- **THEN** the owner is asked to turn it on, and the switch shows on once the owner does

#### Scenario: Toggling a switch with enter
- **WHEN** an off switch has focus and the user presses enter
- **THEN** the owner is asked to turn it on

#### Scenario: Enter on a checkbox
- **WHEN** a checkbox has focus and the user presses enter
- **THEN** the owner is not asked, and the key passes to what is around the checkbox

### Requirement: Dialogs
A dialog SHALL be a modal overlay centred in the window over a dimmed backdrop, with an optional title, description, body and footer. Escape and a press on the backdrop SHALL ask the dialog to dismiss. The dialog SHALL close only when it agrees, so it can keep itself open, for example to show an error.

#### Scenario: Dismiss from the backdrop
- **WHEN** a dialog that accepts dismissal is open and the user presses its backdrop
- **THEN** the dialog closes and focus returns to what had it before

### Requirement: Popovers
A popover SHALL open when its trigger is activated and close when the trigger is activated again. It SHALL be a non-modal, anchored overlay. Escape and outside presses SHALL close it, and its content SHALL be able to close it.

#### Scenario: Toggling from the trigger
- **WHEN** a popover is open and the user clicks its trigger
- **THEN** the popover closes

### Requirement: Selects
A select SHALL show its selected option's label, or a placeholder when none is selected. Activating it, or pressing up or down while it has focus, SHALL open a menu of its options below the trigger, highlighting the selected option. The menu SHALL NOT wrap.

Enter or a click on an option SHALL select it and close the menu. Escape SHALL close the menu without changing the selection. The owner SHALL be told only when the selected option actually changes.

#### Scenario: Choosing an option
- **WHEN** a select shows `bash`, the user opens it, presses down to `fish` and presses enter
- **THEN** the select shows `fish`, its owner is told of the change, and the trigger has focus

#### Scenario: Re-choosing the same option
- **WHEN** a select shows `bash` and the user opens it and clicks `bash`
- **THEN** the menu closes and the owner is not told of a change

### Requirement: Command filtering
A command list SHALL show a filter input above its items, which may be grouped under headings. Typed text SHALL filter items by a case-insensitive subsequence match on their labels, keeping their order. Groups left with no items SHALL be hidden, and a message SHALL show when nothing matches. Each change to the filter SHALL highlight the first match. When its owner replaces the items, the filter text SHALL be kept, and the item the owner names SHALL be highlighted if it matches the filter and is enabled. Otherwise the first match SHALL be highlighted.

#### Scenario: Filtering
- **WHEN** a command list holds `Split Right` and `Close Tab`, and the user types `spr`
- **THEN** only `Split Right` is listed and it is highlighted

#### Scenario: Nothing matches
- **WHEN** the user types text that matches no item
- **THEN** no group heading is shown and the empty message is

#### Scenario: Items replaced
- **WHEN** a command list holds `alpha`, `beta` and `gamma` with `beta` highlighted, and its owner replaces them with `alpha`, `beta`, `delta` and `gamma`, naming `beta`
- **THEN** `beta` is still highlighted, and the filter text is unchanged

#### Scenario: Named item filtered out
- **WHEN** the filter is `ga`, and the owner replaces the items naming one that doesn't match `ga`
- **THEN** the first item matching `ga` is highlighted

### Requirement: Command navigation
While the filter input has focus, up and down (also ctrl-p and ctrl-n) SHALL move the highlight, wrapping at the ends. Enter or a click on an item SHALL confirm it to the owner. Escape SHALL tell the owner the list was cancelled.

#### Scenario: Wrapping
- **WHEN** the last item is highlighted and the user presses down
- **THEN** the first item is highlighted

### Requirement: Command separators
A command list's owner SHALL be able to place a separator between two adjacent groups. A separator SHALL be drawn as a 1px line in the border colour across the full width of the list, past the groups' padding. A separator SHALL show only while both groups beside it list items under the current filter, so it SHALL never show above the first row, below the last row, or next to another separator. A separator SHALL NOT be highlighted or confirmed, and up and down SHALL pass over it.

#### Scenario: Separator between groups
- **WHEN** a command list has groups `Tabs` and `Panes` with a separator between them, and the filter is empty
- **THEN** a line in the border colour spans the list's width between the last row of `Tabs` and the heading of `Panes`

#### Scenario: A group beside the separator is filtered out
- **WHEN** a command list has groups `Tabs` and `Panes` with a separator between them, and the user types text that matches items in `Panes` only
- **THEN** no separator shows, and the `Panes` heading is the first row

#### Scenario: Moving past a separator
- **WHEN** the last item of `Tabs` is highlighted, a separator follows `Tabs`, and the user presses down
- **THEN** the first enabled item of the next group is highlighted

### Requirement: Overlays can ignore outside presses
A modal overlay SHALL be openable so that a pointer press outside it does not request its dismissal. Escape and every other way of closing SHALL be unaffected, and the backdrop SHALL still block the pointer from reaching what is beneath. Overlays opened above such an overlay SHALL still dismiss on their own outside presses.

#### Scenario: Press on the backdrop
- **WHEN** a dialog opened to ignore outside presses is showing and the user presses its backdrop
- **THEN** the dialog stays open, focus stays where it was, and the press reaches nothing beneath

#### Scenario: Escape still dismisses
- **WHEN** the same dialog is showing and the user presses Escape
- **THEN** dismissal is requested, as for any dialog

#### Scenario: Menu inside such a dialog
- **WHEN** the dialog has a select's menu open and the user presses the dialog's body outside the menu
- **THEN** only the menu closes

### Requirement: Components follow shadcn and Radix behaviour
Where a component has a shadcn/ui counterpart (built on Radix), its keyboard and pointer behaviour SHALL match that counterpart's at the pinned reference. Every difference SHALL be listed in the crate's documentation as a toolkit constraint, naming the fact that forces it, or a gap the user approved, naming the approving change; any other is a defect. An app SHALL NOT add keys to a component's behaviour; a behaviour shadcn lacks is proposed to the user as a gap first.

#### Scenario: Closed select trigger keys
- **WHEN** a select has focus with its menu closed
- **THEN** enter, space, up and down open the menu on the selected option, and left, right, home and end do nothing

#### Scenario: A difference is documented
- **WHEN** a component differs from its shadcn counterpart
- **THEN** the crate's documentation lists the difference, its kind, and the toolkit fact or the approving change

### Requirement: Select pointer behaviour
A select's trigger SHALL open its menu on a primary pointer press, and the menu SHALL pick the option under the pointer on release, so press, drag onto an option and release is one gesture. As in Radix, the release ending the opening press SHALL be ignored after a move of at most 10px and SHALL close the menu after a larger one. A press outside an open menu SHALL only close it.

#### Scenario: One gesture
- **WHEN** the user presses the trigger, drags onto the third option and releases
- **THEN** the third option is selected, the menu is closed and the owner is told of the change

#### Scenario: Release where the press began
- **WHEN** the user presses the trigger and releases it without moving
- **THEN** the menu is open, with the selected option highlighted

#### Scenario: Dragged release outside the menu
- **WHEN** the user presses the trigger, moves the pointer more than 10px while holding it, and releases over the trigger or elsewhere outside the menu
- **THEN** the menu is closed, the selection is unchanged and the owner is not told of a change

#### Scenario: Press outside an open menu
- **WHEN** a menu is open and the user presses a button outside it
- **THEN** the menu closes and the button is not activated

### Requirement: Tooltips
A tooltip SHALL show a short label, and optionally a shortcut, beside a control after the pointer has rested on it for 500 ms. It SHALL hide when the pointer leaves the control, when the control is pressed, and on Escape. A tooltip SHALL NOT take focus, SHALL NOT receive pointer events, and SHALL NOT appear on a disabled control.

#### Scenario: Hover shows it
- **WHEN** the pointer rests on a control that has a tooltip for 500 ms
- **THEN** the tooltip appears beside the control with its label

#### Scenario: Press hides it
- **WHEN** a tooltip is showing and the user presses the control
- **THEN** the tooltip hides and the control still activates

#### Scenario: Shortcut shown
- **WHEN** a tooltip is given a shortcut
- **THEN** the shortcut is drawn after the label as keycaps

### Requirement: Keyboard shortcut display
A shortcut SHALL be drawn as one keycap per key, using the key names the keymap prints (`ctrl`, `shift`, `alt`, `cmd`, a letter or a named key), in the muted foreground on the muted background. A shortcut of several strokes SHALL show a gap between the strokes.

#### Scenario: Chord
- **WHEN** a shortcut `ctrl-shift-t` is shown
- **THEN** three keycaps read `ctrl`, `shift` and `t`

### Requirement: Separators
A separator SHALL be a one-pixel rule in the border colour, horizontal or vertical, spanning its container. It SHALL NOT take focus or pointer events and SHALL NOT be a stop in list or menu navigation.

#### Scenario: Skipped by navigation
- **WHEN** a menu highlights the item above a separator and the user presses down
- **THEN** the item below the separator is highlighted

### Requirement: Toggles
A toggle SHALL show a pressed or unpressed state set by its owner, and SHALL ask the owner to flip it on a primary click, and on enter or space while it has focus. A pressed toggle SHALL be drawn with the accent background and foreground, an unpressed one transparent, with the muted background on hover, as shadcn's toggle. A disabled toggle SHALL be drawn muted and SHALL NOT ask. Without a focus handle a toggle SHALL NOT take focus on a press.

#### Scenario: Click flips it
- **WHEN** the user clicks an unpressed toggle
- **THEN** the owner is asked to press it, and the toggle shows pressed once the owner does

#### Scenario: Disabled toggle
- **WHEN** the user clicks a disabled toggle
- **THEN** the owner is not asked and focus does not move

### Requirement: Context menus
A context menu SHALL open on a secondary pointer press on its target, placed with its top-left corner at the pointer, flipped and clamped to stay inside the window. It SHALL list items, each with a label, an optional shortcut and an optional disabled state, and separators between groups. Opening it SHALL move the highlight to nothing; the first down key highlights the first enabled item.

#### Scenario: Opens at the pointer
- **WHEN** the user presses the secondary button at (200, 40) on a target with a menu
- **THEN** the menu appears with its corner at (200, 40)

#### Scenario: Near the window edge
- **WHEN** the pointer is within a menu's width of the window's right edge
- **THEN** the menu opens to the left of the pointer and stays inside the window

### Requirement: Context menu keys and selection
In an open context menu, up and down SHALL move the highlight through the enabled items without wrapping, home and end to the first and last, and typing printable characters to the next enabled item whose label starts with the typed text. Enter, space and a primary click on an enabled item SHALL select it, tell the owner and close the menu. Moving the pointer over an enabled item SHALL highlight it. A disabled item SHALL be skipped and SHALL NOT be selected.

#### Scenario: Enter selects
- **WHEN** a menu is open, the user presses down twice and enter
- **THEN** the second enabled item is selected and the menu closes

#### Scenario: Disabled item
- **WHEN** the user clicks a disabled item
- **THEN** nothing is selected and the menu stays open

#### Scenario: Release of the opening press
- **WHEN** the user releases the secondary button within 10px of where it was pressed to open the menu
- **THEN** no item is selected and the menu stays open

#### Scenario: One gesture
- **WHEN** the user presses the secondary button to open the menu, moves more than 10px onto an enabled item and releases
- **THEN** that item is selected and the menu closes

### Requirement: Context menu dismissal
Escape SHALL close an open context menu. A pointer press outside it SHALL close it and SHALL NOT reach what is beneath. Closing SHALL return focus to what had it when the menu opened, if that still exists.

#### Scenario: Press outside
- **WHEN** a menu is open and the user presses a button outside it
- **THEN** the menu closes and the button is not activated

#### Scenario: Escape
- **WHEN** a menu is open and the user presses Escape
- **THEN** the menu closes and focus is where it was before

### Requirement: Small icon buttons
Buttons SHALL also come in the sizes icon-small (2rem square) and icon-extra-small (1.5rem square), with the icon scaled to fit, as in shadcn/ui.

#### Scenario: Extra small
- **WHEN** an icon-extra-small button is drawn at the default root text size
- **THEN** it is 24 px square

### Requirement: Dropdown menus
A dropdown menu SHALL open on a primary pointer press on its trigger, or on enter, space or down while the trigger has focus, and SHALL close when the trigger is pressed again. It SHALL be anchored below the trigger, aligned to its start, and flipped and clamped to stay inside the window. Its items, keys, selection, pointer gesture and dismissal SHALL be those of a context menu. A menu taller than the window SHALL scroll.

#### Scenario: Toggle from the trigger
- **WHEN** the user presses a dropdown's trigger twice
- **THEN** the menu opens on the first press and closes on the second

#### Scenario: Press, drag, release
- **WHEN** the user presses the trigger, moves onto the third item and releases
- **THEN** the third item is selected and the menu closes

#### Scenario: Long menu
- **WHEN** a menu has more items than fit in the window
- **THEN** it is as tall as the window allows and scrolls, and the highlight is kept in view

### Requirement: Tab lists
A tab list SHALL hold tab triggers, exactly one of them active, and SHALL ask its owner to activate a trigger on a primary press on it. The list SHALL be one keyboard stop: focus SHALL rest on the active trigger. While it has focus, left and right SHALL move focus to the previous and next enabled trigger and activate it, wrapping at the ends; home and end SHALL move to the first and last. A disabled trigger SHALL be skipped and SHALL NOT activate.

#### Scenario: Arrow activates
- **WHEN** a tab list has focus on its second of four triggers and the user presses right
- **THEN** the third trigger is active and has focus

#### Scenario: Wrap
- **WHEN** focus is on the last trigger and the user presses right
- **THEN** the first trigger is active and has focus

#### Scenario: Disabled trigger
- **WHEN** the next trigger is disabled and the user presses right
- **THEN** the trigger after it is active

### Requirement: Tab trigger additions
A tab trigger SHALL be able to carry a close button, adornments (status dots) and a tooltip, to close on a middle-click, to shrink between a minimum and maximum width and truncate its label, and to be dragged onto another trigger to ask its owner to move it there. A press on a trigger's close button SHALL close and SHALL NOT activate the trigger. These additions to shadcn's behaviour SHALL be listed with their reasons in the crate's documentation.

#### Scenario: Close button
- **WHEN** the user presses a trigger's close button
- **THEN** the owner is asked to close that trigger and the trigger is not activated

#### Scenario: Drag reorder
- **WHEN** the user drags the first trigger onto the third
- **THEN** the owner is asked to move it to the third place and a bar marks the drop target while dragging

#### Scenario: Middle click
- **WHEN** the user middle-clicks a trigger
- **THEN** the owner is asked to close it

### Requirement: Tab list look
A tab list SHALL be drawn as shadcn's default (pill) tab list. It SHALL NOT offer other variants: neither shadcn's `line` nor one of its own.

#### Scenario: Pill list
- **WHEN** a tab list is drawn
- **THEN** its triggers sit inside one rounded rectangle on the muted background, and the active trigger is raised with a shadow

### Requirement: Tab trigger colours
An owner MAY give any trigger its own surface and text colours (its icons take the text colour). A trigger with its own colours SHALL be drawn on its surface in its text colour whether it is active or not, except that while inactive and not hovered the text SHALL be drawn at 60% opacity. A colour the owner did not give SHALL come from the tokens as usual.

#### Scenario: Owner colours
- **WHEN** the owner gives a trigger a surface colour of `#1a1b26` and a text colour of `#c0caf5`
- **THEN** that trigger, while active, is drawn on `#1a1b26` with `#c0caf5` text, and other triggers are unaffected

#### Scenario: Inactive trigger with owner colours
- **WHEN** an inactive, unhovered trigger has the owner colours above
- **THEN** it is drawn on `#1a1b26` with `#c0caf5` text at 60% opacity, and full `#c0caf5` while hovered

### Requirement: Menu item descriptions
A menu item MAY carry a description, drawn in the muted foreground on a second line under its label. Typeahead and the item's accessible name SHALL use the label only.

#### Scenario: Description shown
- **WHEN** a menu item has the label `Shell` and the description `default shell`
- **THEN** the item shows both lines, and typing `s` highlights it

### Requirement: Cards
A card SHALL be a bordered, rounded surface with an optional header row above its content, after shadcn's Card. The header SHALL hold a title, an optional leading adornment (a status dot) and an optional action slot at its end, and be separated from the content by a border line. The content SHALL fill the rest of the card with no padding of its own. A card SHALL NOT know of terminals.

#### Scenario: Header optional
- **WHEN** a card is drawn without a header
- **THEN** its content fills the whole card inside the border

### Requirement: Card colours and ring
A card's surface, text, muted text, border and ring colours SHALL come from its owner, and default to the card, foreground, muted foreground, border and ring tokens. The owner SHALL be able to turn the focus ring on, and the ring SHALL be drawn outside the card's border like a control's.

#### Scenario: Default colours
- **WHEN** a card is drawn without colours from its owner
- **THEN** its surface, text and border are the card, foreground and border tokens

#### Scenario: Owner colours
- **WHEN** the owner gives a card its own surface, text and border colours
- **THEN** the card and its header are drawn in them, whatever the active tokens are

#### Scenario: Ring outside the border
- **WHEN** the owner turns the ring on
- **THEN** a 3-pixel band in the ring colour is drawn just outside the border, taking no layout room

#### Scenario: Owner's ring colour
- **WHEN** a card is drawn inside a theme scope, its owner gives it the window set's ring colour, and turns the ring on
- **THEN** the ring is drawn in the window set's ring colour, not the scope's

### Requirement: Rounded corners over content
A card SHALL keep its rounded corners when its content paints to the corners, by painting the area outside the rounded edge in a surround colour given by its owner, above the content and below the border.

#### Scenario: Content with a square background
- **WHEN** a card's content fills its box with a square background
- **THEN** the card's corners show the surround colour outside the rounded border and none of the content's background

### Requirement: Textareas
A textarea SHALL frame a text area, as defined by `text-input`, as an input frames a text input: the input colour as its border, the ring when focused, the destructive colour when marked invalid, and a press anywhere in the frame focusing the text area.

#### Scenario: Press in the frame
- **WHEN** the user presses in a textarea's padding below its text
- **THEN** the text area has focus, with the cursor at the end of its text

### Requirement: Message scroller
A message scroller SHALL show a list of items of different heights, scrolled to its end when it first shows them. While it is at its end it SHALL stay there as items are added or grow; once scrolled away it SHALL keep the items in view where they are and show a scroll button, which scrolls to the end and follows again. It SHALL lay out only the items in view and near it. It SHALL show a scroll bar at its end side.

#### Scenario: Growing last item
- **WHEN** a message scroller is at its end and its last item grows by ten lines
- **THEN** the end of that item is in view

#### Scenario: Scrolled away
- **WHEN** the user scrolls a message scroller up and an item is added at the end
- **THEN** the items in view don't move, and the scroll button shows

#### Scenario: The item at the top grows
- **WHEN** a message scroller is scrolled away with an item's middle at the view's top, and the owner replaces that item with a taller one
- **THEN** the item's lines in view don't move

#### Scenario: The item at the top shrinks above the view
- **WHEN** a message scroller is scrolled away 400 pixels into an item, and the owner replaces that item with one 100 pixels tall
- **THEN** the item after it is at the view's top

#### Scenario: Items inserted at the start
- **WHEN** a message scroller, at its end or scrolled away with its top row out of view, has items inserted before its first item
- **THEN** the items in view don't move, and the owner learns whether the top row is in view only from the next frame drawn

#### Scenario: Every item measured again
- **WHEN** a message scroller is scrolled away with an item's middle at the view's top, and the owner has every item measured again after their text size doubled
- **THEN** that item is still at the view's top, at the same fraction of its height, and the items above and below have their new heights as they scroll into view

#### Scenario: Dragged away from the end
- **WHEN** a message scroller is at its end and the user drags its scroll bar's thumb up
- **THEN** it is scrolled away: the scroll button shows, and items added at the end don't move the items in view

### Requirement: Messages
A message SHALL show one turn: the person's as one muted bubble at the row's end holding its text and attachments, as wide as its widest line up to 4/5 of the row; the other side's with no bubble, filling the row from its start. A message drawn in parts SHALL give every part the same width and start. It SHALL keep its text's line breaks and wrap long lines, and MAY carry a footer of actions under its content, always shown, as small ghost icon buttons with tooltips.

#### Scenario: Two sides
- **WHEN** a person's message and an agent's message are shown
- **THEN** the person's bubble sits at the end in the muted colours, and the agent's text at the start on no surface

#### Scenario: The other side fills the row
- **WHEN** an agent's message holding a paragraph wider than the row is shown in a row 600 pixels wide
- **THEN** the paragraph wraps at the row's width, with no border or fill around it

#### Scenario: The person's bubble fits its text
- **WHEN** a person's message holding only the word `ok` is shown in a row 600 pixels wide
- **THEN** its bubble is narrower than half the row and sits at the row's end

#### Scenario: Parts of different lengths
- **WHEN** an agent's message is drawn in two parts, the first the word `short` and the second a paragraph wider than the row
- **THEN** both parts start at the row's start, and the paragraph wraps at the row's width

#### Scenario: A short line after a long one
- **WHEN** a person's message holding a paragraph wider than the row, a blank line and the word `ok` is shown in a row 600 pixels wide
- **THEN** it is one bubble 480 pixels wide ending at the row's end, its left edge at the same x beside the paragraph and `ok`

#### Scenario: Actions in the footer
- **WHEN** an agent's message carries a copy action and the pointer is elsewhere
- **THEN** the copy button shows under the message's content

### Requirement: Prompt input
A prompt input SHALL be an input group: its attachments in a top addon, its textarea, and a bottom addon of the owner's tools (an add button, footer items, a context usage) then a round primary submit button; its queue row shows above the group. Its status SHALL be ready (an arrow; disabled while the text is blank), submitted (a spinner, disabled), streaming (a stop square) or disabled. The submit button, or enter, SHALL ask the owner to submit when ready, and the button to stop when streaming.

#### Scenario: Stop while streaming
- **WHEN** a prompt input's status is streaming and the user clicks its button
- **THEN** the owner is asked to stop, not to submit

#### Scenario: Blank text
- **WHEN** a prompt input is ready and its textarea is blank
- **THEN** its submit button is disabled, and enter asks nothing

#### Scenario: One frame
- **WHEN** a prompt input holds an attachment, text and footer items, and its textarea has focus
- **THEN** the attachment, the text, the items and the submit button are inside one border, which shows the ring

### Requirement: Prompt input queue row
Given a queued text, a prompt input SHALL show it above its input group as a small muted item: the text as its title; `queued`, `not sent` and the owner's reason, or a description of "Prompt input text on its way" as its description; then its actions as small ghost icon buttons with tooltips: remove while waiting, send again and discard once not sent. Each button SHALL be a keyboard stop and SHALL ask the owner; the row SHALL never change the textarea's text.

#### Scenario: Queued row
- **WHEN** the owner gives a prompt input queued text `next`
- **THEN** an item above the input group shows `next` and `queued` with a remove button, and pressing the button asks the owner to remove it

#### Scenario: Held row
- **WHEN** the owner gives a prompt input the text `next` as not sent, with the reason `the turn was stopped`
- **THEN** the item shows `next`, `not sent · the turn was stopped`, and send-again and discard buttons, each asking the owner, and the textarea's text is unchanged

### Requirement: Reasoning blocks
A reasoning block SHALL be a collapsible trace line. While its owner says it is running, the line SHALL show a spinner, the title `Thinking` and the running status; otherwise a `circle-check` icon and the title `Thought`. Its content SHALL show below the line, under the trace's border line. The owner SHALL hold whether it is open; a press on the line SHALL ask the owner to flip it. While closed, only the line SHALL show.

#### Scenario: Open on press
- **WHEN** a closed reasoning block's line is pressed
- **THEN** the owner is asked to open it, and once it does the content shows below the line

#### Scenario: Running
- **WHEN** the owner draws a running reasoning block
- **THEN** its line reads `Thinking` beside a spinner, and the title shimmers

### Requirement: Tool rows
A tool row SHALL be a trace line: an icon the owner chooses, a title cut with an ellipsis, an optional summary as its description, and a trace line's status, with no border or badge. A title holding line breaks SHALL be one line, each run of breaks a space, never taller than one line. When the owner says it opens a sheet, it SHALL end in a `chevron-right` icon, and a primary press on it SHALL ask the owner to open its sheet. It SHALL take no focus.

#### Scenario: Long title
- **WHEN** a tool row's title is wider than the row
- **THEN** the title is cut with an ellipsis, and the summary stays whole

#### Scenario: A title of several lines
- **WHEN** a tool row's title holds 10 line feeds
- **THEN** the row is as tall as a row with a one-line title, and its title is one line cut with an ellipsis

#### Scenario: Asked to open
- **WHEN** a tool row that opens a sheet is pressed
- **THEN** the owner is asked to open it, and nothing is drawn below the line

#### Scenario: A row that doesn't open
- **WHEN** the owner doesn't say it opens a sheet
- **THEN** the row shows no `chevron-right`, and a press on it does nothing

#### Scenario: Failed
- **WHEN** the owner gives a tool row the error status
- **THEN** its icon, title and summary are drawn in the destructive colour, with no badge

### Requirement: Confirmations
A requested confirmation SHALL be an outline item at the small size: the owner's icon, a title, an optional description, and a small button per action the owner gives, each a keyboard stop activated by enter, space or a primary click. Once the owner marks it accepted, rejected or cancelled, it SHALL be a trace line: a shield icon, its title and the outcome as its description. The destructive tone SHALL, while requested, draw a warning icon, a tint and a border in the destructive colour.

#### Scenario: Requested
- **WHEN** a confirmation is requested with the `terminal` icon and actions `Allow once` and `Reject`
- **THEN** the `terminal` icon and both buttons show, and pressing space on the focused `Reject` button asks the owner for `Reject`

#### Scenario: Answered
- **WHEN** the owner marks a confirmation accepted with `Allow once`
- **THEN** it is one trace line with `Allow once` as its description and no buttons

#### Scenario: Destructive tone
- **WHEN** a requested confirmation has the destructive tone
- **THEN** it shows the warning icon, the tinted background and the destructive border, and its actions keep the variants the owner gave them

#### Scenario: Destructive tone once answered
- **WHEN** the owner marks a destructive confirmation rejected with `Reject`
- **THEN** it is a trace line in the default colours, with no warning icon, tint or destructive border

### Requirement: Alerts
An alert SHALL be a bordered block with an icon, an optional title and a description, in the default colours or, for the destructive variant, with its title and icon in the destructive colour. It SHALL take no focus.

#### Scenario: Destructive alert
- **WHEN** an alert of the destructive variant is shown
- **THEN** its title and icon are drawn in the destructive colour

#### Scenario: No title
- **WHEN** an alert is given only a description
- **THEN** it shows its icon and the description, with no title line

### Requirement: Responses
A response SHALL draw a list of blocks the owner gives as plain data: paragraphs and headings of styled runs (strong, emphasis, strikethrough, inline code, muted, link), code blocks, bulleted, numbered and task lists (which may nest blocks), quotes, tables and rules. It SHALL interpret no markup of its own, and SHALL take the code font family from its owner.

#### Scenario: Styled runs
- **WHEN** the owner gives a paragraph whose runs are `plain`, `bold` (strong) and `code` (inline code)
- **THEN** `bold` is drawn in a bold weight and `code` in the owner's code font on the muted surface, all on one line

#### Scenario: Nested list
- **WHEN** the owner gives a numbered list starting at 3 whose second item holds a bulleted list
- **THEN** the items are numbered 3 and 4, and the bulleted list is indented under item 4

### Requirement: Response code blocks
A response's code block SHALL be a default code block: its text in the owner's code font, keeping line breaks and spaces, inside a border in the input colour (no fill in a light theme, the input colour at low strength in a dark one), under a header of its label and a small ghost copy button. The label SHALL be one line, cut with an ellipsis when too wide. The copy button SHALL be pointer-only and SHALL give the owner the block's text; the response SHALL NOT write the clipboard.

#### Scenario: Copy button
- **WHEN** the user presses a code block's copy button
- **THEN** the owner is given that block's text, and keyboard focus doesn't move

#### Scenario: A short label inside a message
- **WHEN** a code block labelled `rust` is drawn inside an agent's message in a row 600 pixels wide
- **THEN** the label `rust` shows on one line, as wide as its text, in the block's header

#### Scenario: A label too long for its row
- **WHEN** a code block's label is wider than the room left beside its copy button
- **THEN** the label is one line cut with an ellipsis, and the copy button stays whole

### Requirement: Response links
A response SHALL draw each link run in the link colour, underlined. A press released over the same link SHALL be reported to the owner with the link and the modifiers held. The response SHALL show a pointing hand over a link only while the modifiers the owner names are held. A link with a tooltip SHALL report the pointer coming and going to the owner, and SHALL show its tooltip above the link while the owner names it as open.

#### Scenario: Press on a link
- **WHEN** the user presses and releases on a link run with ctrl held
- **THEN** the owner is told which link, with ctrl among the modifiers

#### Scenario: Release elsewhere
- **WHEN** the user presses on a link, moves off it and releases
- **THEN** nothing is reported

#### Scenario: A link's tooltip
- **WHEN** a link has the tooltip `Docs`, the pointer comes over it, and the owner names it as open
- **THEN** a tooltip reading `Docs` shows above the link

### Requirement: Response tables
A response's table SHALL be drawn as a grid of equal-width columns, one per header cell, with the header row set apart by the border colour and each column aligned as the owner says. A cell's text SHALL wrap within its column, and a row with fewer cells than the header SHALL leave the rest empty.

#### Scenario: Short row
- **WHEN** the owner gives a three-column table whose second row has two cells
- **THEN** that row's third cell is empty and the grid keeps three columns

### Requirement: Prompt input reason action
Given a reason, a prompt input SHALL show it as text at the start of its bottom addon, wrapping at the addon's width, and given action labels, a small outline button for each after it. Each button SHALL be a keyboard stop right after the textarea and SHALL ask the owner when pressed; it SHALL never change the textarea's text. Without a label, no button SHALL show and it SHALL be no stop.

#### Scenario: Action after the reason
- **WHEN** the owner gives a disabled prompt input the reason `the agent has exited` and the action `Continue conversation`, and the user presses Tab in the textarea, then enter
- **THEN** the button has focus after the Tab, the enter asks the owner for the action, and the textarea's text is unchanged

#### Scenario: Action taken away
- **WHEN** the owner takes the action away
- **THEN** no button shows after the reason, and Tab from the textarea doesn't reach one

### Requirement: Text wraps at its container's width
A component's text that may wrap SHALL wrap only at the width its container gives it, whatever the text measured before in the same frame and whatever width the container had in the frame before. A one-line label SHALL stay on one line, giving way with an ellipsis rather than wrapping, and SHALL be cut at the width its row gives it, under the same two conditions.

#### Scenario: Reason line in a narrow input
- **WHEN** a prompt input 240 pixels wide shows the reason `connecting to the terminal server`
- **THEN** the reason wraps at the input's width, its first line holding at least the word `connecting`, and no line holds a single letter

#### Scenario: After the width changes
- **WHEN** a prompt input showing a reason is drawn 600 pixels wide and then, in the next frame, 240 pixels wide
- **THEN** the reason wraps at 240 pixels as it would have had it been drawn at that width first

#### Scenario: A label in a row that narrows
- **WHEN** a card header whose title fits is drawn 600 pixels wide and then, in the next frame, 160 pixels wide
- **THEN** the title is one line cut with an ellipsis inside the header, its actions whole at the header's end, as it would have been had it been drawn at that width first

#### Scenario: A label in a row that widens
- **WHEN** a card header is drawn 160 pixels wide, its title cut, and then, in the next frame, 600 pixels wide
- **THEN** the title shows whole, with no ellipsis

### Requirement: Theme scopes
An owner SHALL be able to draw a part of its view inside a theme scope with a token set of its own. Every component in that part SHALL take its colours from the scope's set while it is laid out, prepainted and painted, including list items laid out only when they come into view. A scope inside another SHALL win inside it. Entering or leaving a scope SHALL NOT redraw or notify anything outside it, and components outside it SHALL keep the window's set.

#### Scenario: Nested scopes
- **WHEN** a button is drawn in a scope of set B inside a scope of set A, and another button in A's scope beside it
- **THEN** the first button is drawn in set B's colours and the second in set A's

#### Scenario: A list item scrolled into view
- **WHEN** a message scroller inside a scope of the dark set is scrolled so that an item comes into view
- **THEN** that item's bubble is drawn in the dark set's colours

#### Scenario: Paint-time colours
- **WHEN** a focused textarea is drawn inside a scope of the dark set with a selection
- **THEN** its cursor and selection are drawn in the dark set's colours

### Requirement: Tooltips and overlays in a theme scope
A tooltip on a component drawn inside a theme scope SHALL be drawn in the scope's token set, at the window's text size. An overlay its owner opens with a token set (a menu, a popover) SHALL be drawn in that set; one opened without a set SHALL be drawn in the window's.

#### Scenario: Tooltip inside a scope
- **WHEN** the pointer rests on a button drawn inside a scope of the dark set while the window's set is the light one
- **THEN** its tooltip is drawn in the dark set's colours and at the window's text size

#### Scenario: Menu with a token set
- **WHEN** an owner opens a context menu with the dark set while the window's set is the light one
- **THEN** the menu's surface, items and highlight are drawn in the dark set's colours

### Requirement: Spinners
A spinner SHALL be a `loader-circle` icon sized like the status dots it stands in for, turned to the step its owner gives, one of 12 steps a turn, so the owner's clock and not the component decides when it moves. It SHALL take no focus and SHALL NOT ask for animation frames itself.

#### Scenario: Owner's step
- **WHEN** an owner draws a spinner at step 3 and then at step 4
- **THEN** the icon is turned a quarter of a turn, then a twelfth of a turn further

#### Scenario: No frames of its own
- **WHEN** a spinner is drawn and its owner gives no new step
- **THEN** nothing redraws the window for it

### Requirement: Shimmering text
A shimmer SHALL draw one line of text in the muted foreground with a lighter band, up to the foreground colour, centred at the position its owner gives, from before the text's start to past its end. Its text SHALL never be dimmer than the muted foreground. It SHALL take no focus and SHALL NOT ask for animation frames itself.

#### Scenario: The band moves with the owner's position
- **WHEN** an owner draws `Working…` with the band at its start, then at its middle
- **THEN** the first characters are the lightest, then the middle ones, and the rest are in the muted foreground

#### Scenario: Outside the text
- **WHEN** the band's position is before the text's start
- **THEN** every character is in the muted foreground

### Requirement: Diff blocks
A diff block SHALL be a code block at the small size showing the file change it is given: a header with the operation's word, the path, the earlier path for a move or copy, and a small copy button that asks the owner to copy; then the lines it is given, as code block lines, with a border line between hunks. It SHALL take no focus and do no diffing of its own.

#### Scenario: Two hunks
- **WHEN** a diff block is given two hunks
- **THEN** a border line separates them

#### Scenario: Copy asked of the owner
- **WHEN** the copy button is clicked
- **THEN** the owner is asked to copy, and the block changes nothing itself

### Requirement: Diff block lines
Each line of a diff block SHALL show a sign column, one line number the owner gives (the new file's, a removed line's the old file's), and its text in the owner's code family: context lines as default code block lines, added lines as added ones and removed lines as removed ones. Its colours SHALL come from the active token set, so it follows a zone's theme scope. Each line SHALL be a whole number of device pixels tall, so consecutive lines meet with no gap or overlap, wrapped or not, at any scale and offset.

#### Scenario: Signs as well as colours
- **WHEN** a diff block draws one added and one removed line
- **THEN** the added line shows `+` on the muted colour and the removed line shows `−` in the destructive colour on a destructive tint

#### Scenario: Line numbers
- **WHEN** a diff block draws a hunk starting at old line 10 and new line 12
- **THEN** its first context line shows 12, and a removed line after it shows 11

#### Scenario: Wrapped lines meet
- **WHEN** a diff block draws 13 added lines, two of them wrapping, at a fractional offset from the window's top
- **THEN** each line's bottom is the next line's top, and no background shows between them

### Requirement: Prompt input suggestions
Given suggestions, a prompt input SHALL show them as a list above its textarea: each row a label, an optional hint and an optional description cut to one line, then an optional badge, with the row the owner names highlighted. The list SHALL take no focus, so typing goes on in the textarea. A primary press on a row SHALL ask the owner to accept it. The owner SHALL hold the rows and the highlight; the prompt input SHALL change neither, nor its text.

#### Scenario: Shown above the text
- **WHEN** the owner gives a prompt input three suggestions with the second highlighted
- **THEN** three rows show above the textarea, the second highlighted, and the textarea keeps focus

#### Scenario: A press asks the owner
- **WHEN** the user presses the third row
- **THEN** the owner is asked to accept the third suggestion, and the text is unchanged until the owner changes it

#### Scenario: Taken away
- **WHEN** the owner gives no suggestions
- **THEN** no list shows

#### Scenario: A badge
- **WHEN** the owner gives two suggestions, the second with the badge `Brindle` and a long description
- **THEN** the second row ends with an outline badge reading `Brindle`, its description cut before the badge, and the first row has none

### Requirement: Prompt input footer items
Given footer items, a prompt input SHALL show them in its bottom addon, after its add button, as small outline buttons each reading its label, muted, then its value (for an on/off item, `On` or `Off`) and a chevron, the first pushed to the addon's end side so the items sit beside the submit button. A primary press on a button SHALL ask the owner, with its key, anchored to the item, so the owner can open its menu there. They SHALL NOT be keyboard stops.

#### Scenario: Items
- **WHEN** the owner gives footer items labelled `Mode`, `Model` and `Effort` with the values `Auto`, `Opus` and `Medium`
- **THEN** the bottom addon shows three buttons reading `Mode Auto`, `Model Opus` and `Effort Medium`, each label muted and each with a chevron, and pressing `Model Opus` asks the owner with that item's key and the button's place

#### Scenario: Tab skips them
- **WHEN** the textarea has focus and the user presses tab
- **THEN** focus doesn't land on a footer item

### Requirement: Revealing an item in a message scroller
The owner SHALL be able to ask a message scroller to reveal an item. An item wholly in view SHALL stay where it is. Otherwise the scroller SHALL scroll the least distance that shows it whole, or its top when it is taller than the view, measured from what the view showed last, and SHALL follow its end again when that shows its end.

#### Scenario: Above the view
- **WHEN** a message scroller is at its end and the owner asks it to reveal an item above the view
- **THEN** that item's top is at the view's top, and the scroll button shows

#### Scenario: Already in view
- **WHEN** the owner asks a message scroller to reveal an item that is wholly in view
- **THEN** nothing in view moves

#### Scenario: The last item
- **WHEN** a message scroller is scrolled away and the owner asks it to reveal its last item, which fits in the view
- **THEN** the last item's end is at the view's bottom, and the scroller follows its end again

### Requirement: Prompt input attachments
Given attachment items, a prompt input SHALL show them in its top addon as small attachments in one row that scrolls sideways: each its media (an icon the owner chooses), a title cut with an ellipsis, an optional description, and a remove action. A primary press on a remove action SHALL ask the owner to remove that item, by its key. The items SHALL NOT be keyboard stops, and a prompt input given none SHALL show no row.

#### Scenario: Items
- **WHEN** the owner gives a prompt input items `cargo test` with the detail `12 KiB` and `main.rs`
- **THEN** the top addon shows both, the first with its detail

#### Scenario: Remove asks the owner
- **WHEN** the user presses the remove action of `main.rs`
- **THEN** the owner is asked to remove that item, and the row is unchanged until the owner changes it

#### Scenario: Tab skips them
- **WHEN** the textarea has focus and the user presses tab
- **THEN** focus doesn't land on an attachment item

### Requirement: Prompt input attachment previews
An attachment item of a prompt input SHALL show, as its media, a small picture the owner gives it, scaled to cover the media's square and cropped to it. An item given a picture that can't be drawn SHALL show its icon. The picture SHALL change nothing else about the item: its title, description and remove action stay, and it is still not a keyboard stop.

#### Scenario: With a picture
- **WHEN** the owner gives an attachment item a picture twice as wide as it is tall
- **THEN** the item's media square is filled by the picture's middle, with its title and description beside it

#### Scenario: A picture that can't be drawn
- **WHEN** the owner gives an attachment item bytes that aren't a picture
- **THEN** the item shows its icon

### Requirement: Plan blocks
A plan block SHALL be a collapsible trace line with the `route` icon, the owner's title cut to one line and a progress count as its description, over content the owner gives, under the trace's border line. The owner SHALL hold whether it is open and running; a primary press on the line SHALL ask the owner to flip it. Closed, only the line SHALL show; open, the content SHALL be no taller than the owner's height and scroll within. It SHALL take no focus.

#### Scenario: Open on press
- **WHEN** a closed plan block's line is pressed
- **THEN** the owner is asked to open it, and once it does the content shows below the line

#### Scenario: A long current step
- **WHEN** the title, holding the current step, is wider than the block
- **THEN** it is cut with an ellipsis, and the progress count stays whole

### Requirement: Plan block dismiss mark
When the owner asks for one, a plan block SHALL show a small ghost dismiss button beside its line, outside the part a press flips. A primary press on it SHALL ask the owner to dismiss the block and SHALL NOT flip it open or closed. The button SHALL take no focus.

#### Scenario: Dismiss doesn't open
- **WHEN** the dismiss button of a closed plan block is pressed
- **THEN** the owner is asked to dismiss, and isn't asked to open it

#### Scenario: No mark
- **WHEN** the owner asks for no dismiss mark
- **THEN** none shows beside the line

### Requirement: Plan items
A plan block's step SHALL be a trace line: `circle-check` when completed, `circle-dot` and running while in progress, `circle` and pending otherwise; and, as Brindle additions, a cancelled step SHALL show `circle-minus` with its text struck through at pending's strength, and a high-priority step an `arrow-up` icon as its description.

#### Scenario: Four statuses
- **WHEN** a plan block draws a pending, an in-progress, a completed and a cancelled step
- **THEN** the four icons differ in shape, not only in colour

#### Scenario: High priority
- **WHEN** a step is given as high priority
- **THEN** an `arrow-up` icon shows after its text, and a step of another priority has none

### Requirement: The reference components follow
`brindle-ui` SHALL take each component's anatomy, sizes, variants and states from one pinned reference: shadcn/ui at a named commit of its source, its Radix base and Vega style, with its AI Elements patterns. Each component's documentation SHALL name, by documentation URL, the component or pattern it follows, or the approved gap it fills and the approving change. A difference SHALL be a toolkit constraint, listed with its cause, or an approved gap; any other is a defect.

#### Scenario: A component names its counterpart
- **WHEN** a component is added to the crate
- **THEN** its documentation names the shadcn/ui component or AI Elements pattern it follows, or the gap and the change that approved it

#### Scenario: An unapproved difference
- **WHEN** a component's padding differs from its counterpart's in the pinned style and no toolkit constraint or approved gap lists it
- **THEN** the difference is a defect

### Requirement: Bubbles
A bubble SHALL hold one turn's content, aligned to the start or the end of its row, in the muted or the ghost variant. A muted bubble SHALL draw its content rounded and padded on the muted colours, as wide as its content up to four fifths of the row; a ghost bubble SHALL draw no surface and no padding and SHALL fill the row.

#### Scenario: Muted at the end
- **WHEN** a muted bubble holding `ok` is drawn at the end of a row 600 pixels wide
- **THEN** it is narrower than half the row, at the row's end, on the muted colour with rounded corners

#### Scenario: Ghost fills the row
- **WHEN** a ghost bubble holding `ok` is drawn at the start of a row 600 pixels wide
- **THEN** its content starts at the row's start with no surface or padding around it, and the bubble is as wide as the row

### Requirement: Trace lines
A trace line SHALL show an icon, a title on one line cut with an ellipsis, and an optional muted description that is never cut. Its status SHALL be none, running (the title shimmers at the owner's position), pending (reduced opacity) or error (destructive colour). A collapsible line SHALL add a chevron that turns while open, and draw its open content below, indented and muted, after a border line. The owner SHALL hold whether it is open; a press on the line SHALL ask the owner to flip it.

#### Scenario: Running
- **WHEN** a trace line titled `Read main.rs` is running
- **THEN** its title shimmers, and the description stays whole

#### Scenario: Error
- **WHEN** a trace line's status is error
- **THEN** its icon, title and description are drawn in the destructive colour

#### Scenario: Open content
- **WHEN** a collapsible trace line's owner opens it
- **THEN** its content shows below the line, indented, with a border line at its start

### Requirement: Attachments
An attachment SHALL show media (an icon, or a picture scaled to cover its square), a title cut with an ellipsis, an optional description, and optional actions, in a rounded, bordered box, at the default or the small size. Its state SHALL be done, uploading or error: uploading shimmers its title, and error draws its border and description in the destructive colour. A press on an action SHALL ask the owner for that action.

#### Scenario: Uploading
- **WHEN** an attachment titled `shot.png` is uploading
- **THEN** its title shimmers

#### Scenario: Remove asks the owner
- **WHEN** the user presses an attachment's remove action
- **THEN** the owner is asked to remove it, and the attachment is unchanged until the owner changes it

### Requirement: Markers
A marker SHALL be one line of muted, small text with an optional icon or spinner, in the default variant or the separator variant (a border line on each side of centred text). It SHALL take no focus.

#### Scenario: Separator
- **WHEN** a separator marker reads `Earlier messages`
- **THEN** the text is centred with a border line on each side

### Requirement: Items
An item SHALL show optional media, a title, an optional description and optional actions in one row, in the outline variant at the small size: a rounded border in the border colour around it. Its actions SHALL be buttons the owner gives, each a keyboard stop.

#### Scenario: An outline item
- **WHEN** an item with a title, a description and two actions is drawn
- **THEN** the title and description sit beside the media, the actions at the row's end, all inside one rounded border

### Requirement: Progress bars
A progress bar SHALL be a thin, fully rounded track in the muted colour with an indicator in the primary colour covering the share its owner gives, from none to all. A share outside that range SHALL be drawn as the nearest end.

#### Scenario: Seven percent
- **WHEN** a progress bar is given 7%
- **THEN** its indicator covers 7% of the track from the start

### Requirement: Hover cards
A hover card SHALL open, anchored to its trigger, once the pointer has rested on the trigger for its open delay, and close once the pointer has left both the trigger and the card for its close delay, on the popover colours with a ring and a shadow. Whether it is open SHALL follow from the pointer's times by a pure rule. It SHALL take no focus and be no keyboard stop; what it shows SHALL also be reachable without it. An open card SHALL take the pointer from what it is drawn over: a press, a hover, a cursor, a tooltip and a wheel turn over it SHALL NOT reach what is under it, and a press on it SHALL NOT move focus.

#### Scenario: Rest and leave
- **WHEN** the pointer rests on a hover card's trigger, then leaves it
- **THEN** the card opens beside the trigger, then closes

#### Scenario: A card over something clickable
- **WHEN** a hover card is open over an element that takes presses, hover styles and the wheel, and the pointer presses, moves and turns the wheel over the card
- **THEN** that element sees none of it, and focus stays where it was; beside the card the element still sees all of it

### Requirement: Input groups
An input group SHALL frame a control (a text area) with addons above or below it inside one border in the input colour, the control drawing no border of its own. The frame SHALL show the ring while its control has focus, and a press in an addon's empty space SHALL focus the control.

#### Scenario: Focus ring on the frame
- **WHEN** the text area inside an input group has focus
- **THEN** the group's frame, which also holds its addons, shows the ring

### Requirement: Code block lines
A code block SHALL be able to mark each of its lines as default, added or removed: an added line SHALL be on the muted colour with a `+` sign, and a removed line on the destructive colour at low strength with a `−` sign in the destructive colour, so colour is never the only cue. A code block SHALL have a default and a small size.

#### Scenario: Added and removed
- **WHEN** a code block draws one added and one removed line
- **THEN** the added line shows `+` on the muted colour, and the removed one `−` in the destructive colour on a destructive tint

### Requirement: Context usage
A context usage SHALL be a hover card whose trigger is a small outline button reading the share of the window used, rounded down, and `context` (`7% context`), or the tokens used, shortened, and `context` when the window's size is 0. Its card SHALL read `Context`, the tokens used and the window's size shortened (`29.8k / 400k`), and, for a size other than 0, a progress bar of the share. A press on the trigger SHALL ask the owner nothing, and it SHALL NOT be a keyboard stop.

#### Scenario: The trigger
- **WHEN** the owner gives a context usage 29754 tokens of 400000
- **THEN** the trigger reads `7% context`

#### Scenario: The card
- **WHEN** the pointer rests on that trigger
- **THEN** a card shows `Context`, `29.8k / 400k` and a progress bar 7% full

#### Scenario: No window size
- **WHEN** the owner gives 9449 tokens of a window of size 0
- **THEN** the trigger reads `9.4k context`, and the card has no progress bar

### Requirement: Context usage additions
A context usage SHALL take, as Brindle additions, a cost, limit sections and a warning look. A cost SHALL be the card's last row, `Cost` and the owner's text. Each limit section SHALL show the owner's line over a progress bar of its share, muted or, when the owner marks it, in the warning colour, between the counts and the cost. With no usage, the trigger SHALL read the owner's fallback text. Given the warning look, the trigger SHALL be drawn in the warning colour.

#### Scenario: A cost
- **WHEN** the owner gives 29754 tokens of 400000 and the cost `$0.20`
- **THEN** the trigger reads `7% context`, and the card ends with `Cost` and `$0.20`

#### Scenario: A cost alone
- **WHEN** the owner gives the cost `$0.25` and no usage
- **THEN** the trigger reads `$0.25`, and the card shows only the cost row

#### Scenario: A limit section
- **WHEN** the owner gives a limit `Week 81% · resets 2d` at 81%, marked
- **THEN** the card shows that line in the warning colour over a bar 81% full

#### Scenario: Warning
- **WHEN** the owner gives the warning look
- **THEN** the trigger is drawn in the warning colour

### Requirement: Brindle additions are marked and listed
A variant, part or option a component has that its counterpart at the pinned reference lacks SHALL be a Brindle addition: named in its component's documentation with the approved gap it comes from, and listed with that gap in the crate's documentation. A component's closed enums SHALL hold only the reference's variants and its listed additions.

#### Scenario: An unlisted variant
- **WHEN** a variant is added to a component's closed enum that the reference lacks and no listed addition names
- **THEN** the architecture test fails, naming it

### Requirement: Radio groups
A radio group SHALL show its owner's items, each a round indicator, a label and an optional description, at most one chosen, the owner holding which. It SHALL be one keyboard stop: focus entering it goes to the chosen item, else the first enabled one; up and left SHALL choose the previous enabled item, down and right the next, wrapping; space SHALL choose the focused item. A disabled item SHALL be dimmed and never chosen. Choosing, by key or press, SHALL ask the owner with the key.

#### Scenario: Arrows choose
- **WHEN** a radio group of `Google`, a disabled `Terminal` and `API Key` has focus on `Google` and the user presses down
- **THEN** the owner is asked to choose `API Key`, which has focus

#### Scenario: Nothing chosen
- **WHEN** a radio group with nothing chosen takes focus from tab
- **THEN** its first enabled item has focus, and nothing is chosen until space or an arrow

### Requirement: Sheets
A sheet SHALL be a modal panel at the end side of its owner's area, or at its start side when its owner asks, as tall as it, over an overlay, with a title, an optional description, a close button and the owner's content, which scrolls within. Escape, the close button and a press on the overlay SHALL ask the owner to close it. It SHALL keep focus inside while open and give focus back, once closed, to what had it before it opened.

#### Scenario: Escape closes
- **WHEN** a sheet is open and the user presses escape
- **THEN** the owner is asked to close it, and once it does focus is back where it was

#### Scenario: A sheet at the start side
- **WHEN** an owner opens a sheet on the left side
- **THEN** the panel is drawn at its area's left edge with its border on its right, and escape still asks the owner to close it

### Requirement: Empty states
An empty state SHALL show, centred in its area, an optional media icon, a title, an optional description and the owner's content (its buttons) under them.

#### Scenario: Title and buttons
- **WHEN** an empty state titled `Choose a conversation` holds two buttons
- **THEN** the title shows above its description, and the buttons under both

### Requirement: Code block show all
As a Brindle addition, a code block SHALL be able to end in a footer holding a small ghost `Show all` button, which asks the owner when pressed and takes no focus.

#### Scenario: Pressed
- **WHEN** the user presses a code block's `Show all`
- **THEN** the owner is asked, and the block changes nothing itself

### Requirement: Marker tones
As Brindle additions, a marker SHALL be able to show an icon before its text and take the destructive tone, which draws its icon and text in the destructive colour, and its content SHALL be able to be a link-style button that asks the owner when pressed and takes no focus.

#### Scenario: Destructive
- **WHEN** a marker with the `circle-alert` icon has the destructive tone
- **THEN** its icon and text are in the destructive colour

### Requirement: Pending prompt input footer items
A footer item the owner gives as pending SHALL be drawn as a disabled control is, at half opacity with no hover, and a press on it SHALL ask the owner nothing. It SHALL keep its place among the other items, and SHALL NOT be a keyboard stop.

#### Scenario: A pending item
- **WHEN** the owner gives a footer item `plan` as pending, and the user presses it
- **THEN** the footer shows `plan` at half opacity, and the owner is asked nothing

#### Scenario: No longer pending
- **WHEN** the owner then gives the same item as not pending, and the user presses it
- **THEN** it is drawn as the other items are, and the owner is asked with its key

### Requirement: A disabled prompt input looks disabled
While its status is disabled, a prompt input SHALL draw its frame, its text area and its bottom row's controls at half opacity, with no caret and no hover, after shadcn's Input Group and Textarea. It SHALL show its reason and the reason's actions at full opacity, in the frame's top addon above the text. The bottom row SHALL NOT hold the reason, so the add button and the footer items keep their places whatever the status.

#### Scenario: Disabled with a reason
- **WHEN** the owner gives the status as disabled with the reason `choose a conversation first`
- **THEN** the text area and the bottom row are at half opacity with no caret, the reason is at full opacity above the text, and the add button sits where it does when the input is ready

#### Scenario: Ready again
- **WHEN** the status then becomes ready
- **THEN** the reason is gone, the frame is drawn at full opacity with the caret, and the add button hasn't moved

### Requirement: Scroll bars
A scroll bar SHALL be a thin vertical track at its area's end side, kept whether or not it shows a thumb, with a fully rounded thumb in the border colour whose length and place give the share of the content in view and where it is. It SHALL show no thumb while the content fits. Dragging the thumb SHALL scroll the content with it, and a press on the track SHALL scroll a page toward the press. It SHALL take no focus.

#### Scenario: A third in view
- **WHEN** a scroll bar's content is three times as tall as its view and scrolled to the end
- **THEN** its thumb is a third of the track long, at the track's bottom

#### Scenario: Drag
- **WHEN** the user drags the thumb from the track's bottom to its top
- **THEN** the content scrolls to its start

#### Scenario: Fits
- **WHEN** the content is shorter than the view
- **THEN** the track is drawn empty, and the content doesn't move sideways

### Requirement: Inline citations
A rich text SHALL be able to hold citations inside its paragraphs, each a run on the secondary colour reading its owner's label, followed by the paragraph's text. A pointer resting on a citation SHALL open a hover card anchored to it with the owner's title, description and target; a press with the link modifiers SHALL ask the owner with the citation's target, as a link does. A citation SHALL take no focus.

#### Scenario: A chip in the sentence
- **WHEN** a paragraph `Routes stream.` holds a citation labelled `nextjs.org` at its end
- **THEN** `nextjs.org` follows the sentence on the secondary colour, in the same line when it fits

#### Scenario: The card
- **WHEN** the pointer rests on that citation, titled `Linking and Navigating`
- **THEN** a card above it shows `Linking and Navigating`, the description and the target, and closes once the pointer has left the citation and the card

#### Scenario: Ctrl-click
- **WHEN** the user ctrl-clicks the citation
- **THEN** the owner is asked with its target, and nothing else happens

### Requirement: Prompt input on/off items
An on/off footer item SHALL be a small outline button reading its label, muted, then `On` or `Off` as its owner says, and a chevron, as a footer item with choices is. A primary press SHALL ask the owner, with its key, anchored to the item, so the owner can open a menu of `On` and `Off` there. The button SHALL change only when the owner redraws it. It SHALL NOT be a keyboard stop.

#### Scenario: An on/off item
- **WHEN** the owner gives an on/off item `Ultracode`, on, and the user presses it
- **THEN** the button reads `Ultracode On` with a chevron, and the owner is asked with the item's key and the button's place

### Requirement: Alert actions
An alert SHALL be able to hold actions the owner gives, drawn as small outline buttons in its action slot, in the owner's order. Each SHALL be a keyboard stop through the focus handle the owner passes, activated by enter, space or a primary press, and SHALL ask the owner for its action by key. An alert with no actions SHALL take no focus, as before.

#### Scenario: Two actions
- **WHEN** an alert is given the actions `Retry` and `New conversation`
- **THEN** it shows two outline small buttons reading `Retry` and `New conversation`, in that order

#### Scenario: A press asks the owner
- **WHEN** the user presses `Retry`
- **THEN** the owner is asked for the `Retry` action, and the alert changes nothing itself

### Requirement: Suggestion buttons
A suggestion row SHALL hold the owner's suggestions as small outline buttons in a row, each reading its suggestion on one line, each run of line breaks a space, the row scrolling sideways when they don't fit. Each SHALL be a keyboard stop through the focus handle the owner passes, activated by enter, space or a primary press, and SHALL ask the owner with its suggestion, changing nothing itself.

#### Scenario: A suggestion
- **WHEN** the owner gives the suggestion `Run the tests`
- **THEN** the row shows one small outline button reading `Run the tests`

#### Scenario: Pressed from the keyboard
- **WHEN** the button has focus and the user presses enter
- **THEN** the owner is asked with `Run the tests`

### Requirement: A menu item's mark
A menu item SHALL be able to show a short mark the owner gives, muted, at the item's end where a shortcut goes, in a shortcut's look. A mark SHALL NOT change what choosing the item does.

#### Scenario: A marked item
- **WHEN** a menu's item `Medium` has the mark `Recommended`
- **THEN** the item reads `Medium` and, at its end, a muted `Recommended`

### Requirement: A footer item's destructive value
A footer item with choices SHALL be able to draw its value in the destructive colour when its owner says so, its label staying muted and its chevron in the button's colour.

#### Scenario: Destructive value
- **WHEN** the owner gives a footer item `Mode` with the value `Bypass Permissions` and the destructive tone
- **THEN** the button reads `Mode` muted and `Bypass Permissions` in the destructive colour

### Requirement: Prompt input suggestion groups
A prompt input's suggestion list SHALL be able to hold groups, each under a muted heading the owner names, as a command list's groups are. The highlight SHALL move across groups as across one list.

#### Scenario: Two groups
- **WHEN** the owner gives two groups, `Commands` with one row and `Skills` with two, highlighting the second row overall
- **THEN** the list shows `Commands` above its row and `Skills` above its two, the first skill row highlighted

### Requirement: Named hit targets
While hit-target recording is on, an element given a name SHALL record, each frame it paints, its name and its painted bounds in logical window pixels, clipped to the region it paints in. An element clipped to nothing SHALL be recorded as hidden. A window's records SHALL describe its last drawn frame only, and SHALL be readable by the app for that window.

#### Scenario: A button's bounds
- **WHEN** recording is on and a window draws a button named `save`
- **THEN** the window's records hold `save` with the bounds the button was painted at, not hidden

#### Scenario: Scrolled out of view
- **WHEN** recording is on and a named row of a scrolled list is drawn above the list's visible region
- **THEN** the row is recorded hidden

#### Scenario: Gone from the next frame
- **WHEN** a named element is drawn in one frame and not in the next
- **THEN** after the next frame the window's records no longer hold its name

### Requirement: Hit-target recording is off unless enabled
Recording SHALL be off until the app enables it. While it is off, a named element SHALL record nothing, and naming an element SHALL change nothing that is laid out, painted or dispatched, on or off.

#### Scenario: Off by default
- **WHEN** the app never enabled recording and a window draws a named button
- **THEN** the window's records are empty

#### Scenario: Naming changes no layout
- **WHEN** a window draws a row of three buttons, once unnamed and once each named, with recording on
- **THEN** each button is painted at the same bounds both times

### Requirement: Hit-target scopes
An element drawn inside a named scope SHALL be recorded as `SCOPE/NAME`, scopes nesting outermost first.

#### Scenario: A zone's controls
- **WHEN** recording is on and a button named `stop` is drawn inside a scope named `2`
- **THEN** the window's records hold `2/stop`

### Requirement: Components name their inner parts
A component whose pressable parts its owner can't reach SHALL take the names of those parts from its owner: a code block's copy button, a response's code blocks' copy buttons, links and citations (a link recorded at its first character's box), a tab list's faces and close buttons, a menu's entries, a command list's rows, and a prompt input's text area and buttons. A modal overlay SHALL record its backdrop as `backdrop`, bounded by the window.

#### Scenario: A link in a response
- **WHEN** recording is on and a response draws a paragraph whose second link its owner names `link:2.0.1`
- **THEN** the window's records hold `link:2.0.1`, and the centre of its bounds lies over a character of that link's text

#### Scenario: An open dialog's backdrop
- **WHEN** recording is on and a dialog is open in a modal overlay
- **THEN** the window's records hold `backdrop` with the window's bounds

#### Scenario: Unnamed parts
- **WHEN** recording is on and a tab list's owner gives no names
- **THEN** none of its faces or close buttons is recorded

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
A select, a combobox, a dropdown menu trigger, a collapsible's trigger (a collapsible's own trigger, or a button, a sidebar group label or a sidebar menu button acting as one) and a collapsible (a tool row, a reasoning block, a chain of thought) SHALL expose whether what they open is expanded or collapsed.

#### Scenario: A select opened
- **WHEN** a select's menu opens
- **THEN** the select's trigger node reads expanded, and reads collapsed again once the menu closes

#### Scenario: A collapsible's trigger
- **WHEN** a closed collapsible's trigger is activated
- **THEN** the trigger node read collapsed before and reads expanded once its owner opens the collapsible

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

### Requirement: Tab trigger label at the maximum width
A tab trigger whose label is too long for its maximum width SHALL be exactly its maximum width, with the label on one line cut with an ellipsis, whatever the label's text, so triggers with long labels line up and don't change width as their labels change.

#### Scenario: Label longer than the maximum
- **WHEN** a trigger's label is wider than the trigger's maximum width, in a list with room for more
- **THEN** the trigger is exactly its maximum width and its label is one line ending in an ellipsis

#### Scenario: Another long label
- **WHEN** that trigger's label changes to another text too long for it
- **THEN** the trigger keeps exactly its maximum width

### Requirement: Chain of thought
A chain of thought SHALL be a collapsible trace line summarising steps, with the steps below it, indented after a border line, as a trace line's open content. Its summary line SHALL take the owner's title, description, status and open state; while running it SHALL show a spinner in place of its icon. A press on it SHALL ask the owner to flip it. It SHALL take no focus.

#### Scenario: Running
- **WHEN** a chain of thought titled `Working…` is running and open with two steps
- **THEN** its title shimmers beside a spinner, and both steps show below it, indented after one border line

#### Scenario: Closed
- **WHEN** its owner closes it
- **THEN** only its summary line shows, its chevron turned back

### Requirement: Steps drawn as list items
A chain of thought's steps SHALL be drawable one per item of a message scroller, each on its own inset, so that consecutive insets join into one border line from the first step to the last.

#### Scenario: Three steps as list items
- **WHEN** three steps are drawn on their own insets as consecutive items of a message scroller
- **THEN** their border lines meet, reading as one line from the first step to the last

### Requirement: A trace line's trailing parts
A trace line's description and trailing icon SHALL follow its title at the line's gap, not the line's far end: the line SHALL be as wide as its parts, up to its row's width, and only its title SHALL be cut when the row is narrower.

#### Scenario: A short title in a wide row
- **WHEN** a trace line titled `Read main.rs` with the description `+12 −3` is drawn in a row 1000 pixels wide
- **THEN** the description starts the line's gap after the title's end, far from the row's end

### Requirement: A message scroller reset to its start
An owner SHALL be able to reset a message scroller to its start: its first item's top at the view's top, scrolled away from its end (showing the scroll button) unless all its items fit, so items that grow or are added don't move the items in view until it is scrolled to its end.

#### Scenario: Reset to its start
- **WHEN** the owner resets a message scroller to its start with items three views tall, and then the last item grows
- **THEN** the first item's top is at the view's top, the scroll button shows, and the items in view don't move

#### Scenario: Scrolled to the end, it follows
- **WHEN** the user then presses the scroll button and the last item grows
- **THEN** the end of that item is in view

### Requirement: Fields
A field SHALL show a label over its control, a muted description under the label when it has one, and its error under the control when it has one. A field set SHALL group fields under a legend. A required field's label SHALL end with a mark that says so, and the control SHALL be named by the label.

#### Scenario: Label, description and error
- **WHEN** a field labelled `Name` with the description `Your full name` holds an input and the error `Required`
- **THEN** `Name` shows above the input, `Your full name` under the label, and `Required` under the input in the destructive colour

#### Scenario: A field set
- **WHEN** a field set with the legend `Targets` holds three checkbox fields
- **THEN** the legend shows above the three fields

### Requirement: Choice previews
As a Brindle addition, a choice preview SHALL lay out its owner's choice list (a radio group or a group of checkboxes) with a card beside it, or below it when its owner says the area is narrow, the card holding the owner's preview content. A radio group SHALL tell its owner which item has keyboard focus as it moves, so the owner can say which item's preview shows.

#### Scenario: Focus moves
- **WHEN** a radio group in a choice preview has focus on `Grid` and the user presses down
- **THEN** the owner is told focus moved to `List`, and the card shows what the owner gives for `List`

#### Scenario: Narrow
- **WHEN** the owner says the area is narrow
- **THEN** the card shows below the choice list

### Requirement: An "Other" row with an inline input
As a Brindle addition, a radio group and a checkbox group SHALL be able to end with an `Other` row holding a text input inline after its label. Typing in the input SHALL choose or check the row. The input SHALL be its own keyboard stop after the group.

#### Scenario: Typing chooses the row
- **WHEN** a radio group with an `Other` row has `Small` chosen and the user types `Huge` in the row's input
- **THEN** the owner is asked to choose `Other`, and the input holds `Huge`

### Requirement: Selectable text in a response
A selectable response SHALL draw the range of each of its texts (paragraphs, headings, list items, quotes, table cells, code) that its owner names as selected: under the glyphs and over the runs' backgrounds, row by row, a row the range goes past drawn to its end. Code line numbers and diff markers SHALL NOT be text. It SHALL keep no selection of its own and SHALL NOT write the clipboard. A single text drawn alone, such as a user message's, SHALL behave the same.

#### Scenario: A selected range
- **WHEN** the owner names bytes 4 to 14 of the paragraph `Run cargo test first` as selected
- **THEN** `cargo test` is drawn on the selection colour and the rest of the paragraph isn't

#### Scenario: A range over a wrapped line
- **WHEN** a paragraph wraps onto three rows and the owner names a range from the first row's middle to the third row's middle as selected
- **THEN** the first row is covered from the range's start to the row's end, the second row whole, and the third from its start to the range's end

#### Scenario: Inline code stays covered
- **WHEN** the owner names a range over the inline code run `cargo` as selected
- **THEN** the selection colour shows over the code run's muted surface, under its glyphs

#### Scenario: Line numbers aren't text
- **WHEN** a numbered code block's whole code is selected
- **THEN** its line numbers aren't drawn selected

### Requirement: Presses on selectable text
Over a selectable text a response SHALL show the text pointer, and SHALL report a primary press to the owner with the text's index in reading order, the offset in that text nearest the pointer, the click count and whether shift was held. A press with the owner's link modifiers held on a link or a citation SHALL act on it instead, and report no press.

#### Scenario: A press reports its place
- **WHEN** the user presses before the `c` of `Run cargo` in the second text of a selectable response
- **THEN** the owner is told text 1, offset 4, one click, no shift

#### Scenario: A link pressed with its modifiers
- **WHEN** the owner's link modifiers are ctrl and the user presses and releases on a link with ctrl held
- **THEN** the owner is told of the link and of no press on the text

### Requirement: A textarea can pass on a copy key with nothing selected
A textarea SHALL copy its selection on its copy keys. Its owner MAY ask it to pass a copy key on to the contexts around it when nothing is selected, so that an outer binding of the same key acts; without that, a copy key with nothing selected SHALL do nothing and go no further. An owner SHALL be able to clear the textarea's selection, keeping its cursor.

#### Scenario: Passed on when empty
- **WHEN** a textarea whose owner asked it to pass copy keys on has no selection, an outer context binds ctrl-c, and the user presses ctrl-c in the textarea
- **THEN** the outer binding acts

#### Scenario: Kept when something is selected
- **WHEN** the same textarea has `word` selected and the user presses ctrl-c
- **THEN** the clipboard holds `word` and the outer binding doesn't act

### Requirement: A message scroller scrolled by its owner during a drag
A message scroller SHALL let its owner scroll it by a distance, keeping its rules for what stays in view, and SHALL let its owner hold it from following its end; while held, items added or growing at the end SHALL NOT move the items in view, and once released it SHALL follow its end again if it was at its end.

#### Scenario: Scrolled by the owner
- **WHEN** a message scroller is scrolled to its top and its owner scrolls it down by 40 pixels
- **THEN** the items in view are 40 pixels higher, and the scroll button shows

#### Scenario: Held from following
- **WHEN** a message scroller is at its end, its owner holds it from following, and an item is added at the end
- **THEN** the items in view don't move until the owner lets it follow again

### Requirement: Ctrl-enter submits a prompt input
Ctrl-enter in a prompt input SHALL ask the owner to submit whenever enter would, whatever an owner does with enter, and while a suggestion list shows. While an input method composes it SHALL NOT ask.

#### Scenario: Ctrl-enter
- **WHEN** a prompt input is ready and holds `hi`, and the user presses ctrl-enter
- **THEN** the owner is asked to submit

#### Scenario: Ctrl-enter when the owner takes enter
- **WHEN** the owner answers enter on `- a` with an edit, and the user presses ctrl-enter
- **THEN** the owner is asked to submit, and the text is unchanged

### Requirement: An owner's edit of the current line
As a Brindle addition, a prompt input's owner SHALL be able to take enter, tab and shift-tab on its text: given the key, the text and the selection, the owner returns one edit (a range, its new text and the cursor), applied as one change, or nothing, and the key then does what it does without an owner. While an input method composes, a suggestion list shows, or the text is read-only, the owner SHALL NOT be asked, so that tab and shift-tab never trap focus.

#### Scenario: The owner's edit
- **WHEN** the owner answers enter on `- a` with the edit inserting `\n- ` at the end, and the user presses enter
- **THEN** the textarea holds `- a\n- ` with the cursor at its end, and the owner is not asked to submit

#### Scenario: The owner declines
- **WHEN** the owner answers tab with nothing, and the user presses tab
- **THEN** focus moves to the next keyboard stop, and the text is unchanged

#### Scenario: Composing
- **WHEN** an input method is composing in the textarea and the user presses enter
- **THEN** the owner is not asked, and the composition takes the key

#### Scenario: A read-only input
- **WHEN** the prompt input is disabled and the user presses tab or shift-tab
- **THEN** the owner is not asked, and focus moves to the next or previous keyboard stop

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

### Requirement: Response table copy buttons
Given an owner that takes table copies, a response SHALL draw two buttons below each table's frame, outside it, `Copy Markdown` and `Copy HTML`, which ask the owner to copy that table in that form. The frame SHALL hold only the table. The buttons SHALL be always shown, take no keyboard focus, and wrap in a table narrower than both. Without such an owner, none SHALL be drawn.

#### Scenario: Asked of the owner
- **WHEN** a response holds two tables and the user presses the second one's `Copy HTML`
- **THEN** the owner is asked once, for the second table, as HTML

#### Scenario: A table drawn in pieces
- **WHEN** a long table is drawn as several pieces
- **THEN** only the last piece has the buttons, below its frame

#### Scenario: Below the frame
- **WHEN** a response holds a table and an owner for table copies
- **THEN** the frame's first row is the table's head, and both buttons lie under the frame, small muted text with no background or border, their text at the frame's left edge

#### Scenario: Under the pointer
- **WHEN** the pointer is over a button
- **THEN** its text is brighter and it has no background

#### Scenario: No owner
- **WHEN** a response is given no owner for table copies
- **THEN** its tables are drawn as before, with no buttons below them

#### Scenario: A narrow zone
- **WHEN** a table is 160 pixels wide
- **THEN** both buttons show whole, one under the other, below the table's frame

### Requirement: Prompt input ghost text
As a Brindle addition, a prompt input SHALL take a predicted text from its owner and show it, in place of its placeholder, while it is editable and holds no text, no composition, and no attachment: faded as the placeholder is, on one line, each run of white space a space, ending in an ellipsis when it doesn't fit, followed by a `Kbd` `Tab`. The textarea SHALL be described by the prediction and its key, and SHALL never hold, copy, or submit it before it is filled in.

#### Scenario: Shown
- **WHEN** the owner gives an empty prompt input the prediction `Run the tests\nthen commit`
- **THEN** the input shows `Run the tests then commit` faded, with a `Tab` hint, and its text is empty

#### Scenario: Hidden by what the input holds
- **WHEN** the user types a character, composes with an input method, or attaches a file
- **THEN** the prediction isn't shown, tab doesn't fill it in, and it shows again once the input is empty

### Requirement: Filling in the ghost text
Tab in a prompt input that shows ghost text SHALL fill the textarea with the whole prediction as one edit, its line breaks kept and its control and bidirectional-reordering characters left out, with the cursor at its end, and SHALL ask the owner nothing. Enter and shift-tab SHALL do what they do on an empty input.

#### Scenario: Filled
- **WHEN** a prompt input shows the prediction `Run the tests\nthen commit` and the user presses tab
- **THEN** its text is `Run the tests\nthen commit`, and the owner is asked nothing

#### Scenario: A second tab
- **WHEN** the prediction shows and the user presses tab twice
- **THEN** the first fills the input, and the second moves focus to the next keyboard stop

### Requirement: Prompt input text on its way
As a Brindle addition, a queue row whose owner offers it SHALL have a small outline `Send now` button before its remove button, with the owner's words for what it does as its tooltip and in its name. A text on its way SHALL be described as `Sending…`, with a remove button only when the owner allows it. A kept text the owner can't call unsent SHALL be described by the owner's words alone, with send-again and discard buttons.

#### Scenario: Send now offered
- **WHEN** the owner offers to send the queued text `next` now, with the words `Stop the turn, then send`
- **THEN** a `Send now` button with that tooltip is before the remove button, and pressing it asks the owner to send it now

#### Scenario: On its way
- **WHEN** the owner gives the text `next` as on its way, with no removal allowed
- **THEN** the item shows `next` and `Sending…`, and has no button

#### Scenario: Kept, perhaps sent
- **WHEN** the owner gives the text `next` as one that may have been sent, with the words `the agent may have received it`
- **THEN** the item shows `next` and `the agent may have received it`, without `not sent`, and send-again and discard buttons

### Requirement: A double click answers a confirmation once
A double click on a requested confirmation's button SHALL ask the owner for that action once, and its second click SHALL ask for nothing, whatever confirmation's button it then lands on. Enter, space, and a press by assistive technology SHALL each ask.

#### Scenario: Another one under the pointer
- **WHEN** the first click of a double click on `Allow once` takes its confirmation out of the list, and another's `Allow once` comes under the pointer
- **THEN** the owner is asked for the first one's `Allow once` alone

#### Scenario: From the keyboard
- **WHEN** a confirmation's button has focus and the person presses enter, then enter again
- **THEN** the owner is asked twice

### Requirement: Scroll Area
The UI crate SHALL have a Scroll Area that draws its content in a view of at most a given height, following the pinned reference's. Its scrollbar SHALL show as long as the content doesn't fit, and content that fits SHALL have none. It SHALL take the wheel's steps until its content is at its end, then leave them to what is around it, and SHALL leave a scroll that was already going on elsewhere alone. While it scrolls it SHALL be a keyboard stop through its owner's handle, with a focus ring.

#### Scenario: Content that fits
- **WHEN** an area at most 100 pixels tall holds content 80 pixels tall
- **THEN** it is 80 pixels tall, has no scrollbar, and is no stop

#### Scenario: At its end
- **WHEN** the wheel scrolls down over an area whose content is at its end
- **THEN** what is around it gets the step

### Requirement: A code block's long code in a Scroll Area
A code block SHALL be able to draw a code longer than a given number of lines, as they wrap, in a Scroll Area of that height, under a title of its owner's that shows while it scrolls. Its copy button SHALL give the whole code.

#### Scenario: A long log
- **WHEN** a block limited to 8 lines holds 312 lines titled `log, 312 lines`
- **THEN** its header reads `log, 312 lines`, 8 lines are in view with a scrollbar, and its copy button gives all 312

### Requirement: Highlighted code blocks
A code block SHALL take, from its owner, highlight spans over its text: each span a range of the text and one of seven token roles (comment, keyword, string, constant, entity, variable, tag). It SHALL draw each span's text in its role's colour from the active token set and the rest in the foreground, in the owner's code font, keeping line breaks and spaces. Spans MAY cover only the start of the text; the rest SHALL be drawn plain. The component SHALL do no tokenizing of its own.

#### Scenario: A keyword and a string
- **WHEN** the owner gives a code block `let s = "x";` with a keyword span over `let` and a string span over `"x"`
- **THEN** `let` is drawn in the keyword colour, `"x"` in the string colour, and the rest in the foreground

#### Scenario: Spans over the start only
- **WHEN** the owner gives a three-line code block with spans covering only its first line
- **THEN** the first line is drawn in its spans' colours and the other two in the foreground

#### Scenario: Recoloured by a theme scope
- **WHEN** a highlighted code block is drawn inside a theme scope of another token set
- **THEN** its spans are drawn in that set's code colours, with no new spans from the owner

### Requirement: Highlights change only colours
Spans that fall outside the text, overlap, are out of order or split a character SHALL be ignored and the text drawn plain. A highlight SHALL change neither the text the copy button gives the owner nor the block's size, padding or line height.

#### Scenario: Bad spans
- **WHEN** the owner gives spans one of which ends past the end of the text
- **THEN** the whole block is drawn in the foreground, as with no spans

#### Scenario: Selecting highlighted code
- **WHEN** a response draws a highlighted code block as selectable text and its owner selects a range of it
- **THEN** the selection is drawn under the same glyphs and records the same text and bounds as it does for the block unhighlighted, and the text is in the same place

#### Scenario: The same copy text
- **WHEN** the user presses the copy button of a highlighted code block
- **THEN** the owner is given exactly the text it would be given with no highlight

### Requirement: Highlighted code block lines
A code block line SHALL take highlight spans over its own text, drawn as a highlighted code block's are, beside its sign and number. An added or removed line SHALL keep its sign, sign colour and background under the colours, so colour is never the only cue, and every line SHALL stay a whole number of device pixels tall. A diff block SHALL take one optional highlight per line it draws and give each to its line.

#### Scenario: A highlighted removed line
- **WHEN** a diff block draws a removed line `-fn a() {}` whose text has a keyword span over `fn`
- **THEN** the line shows `−` in the destructive colour on the destructive tint, and `fn` in the keyword colour

#### Scenario: Wrapped highlighted lines meet
- **WHEN** a diff block draws 13 highlighted added lines, two of them wrapping, at a fractional offset from the window's top
- **THEN** each line's bottom is the next line's top, and no background shows between them

### Requirement: Highlighted code in responses
A response SHALL take one optional highlight per code block it draws, the `n`th in the blocks' document order (nested blocks in lists and quotes included) taking the `n`th, and draw each code block with its highlight. The component set SHALL give owners that order as a function of the blocks, so an owner computes highlights for the blocks the response will draw.

#### Scenario: Two code blocks
- **WHEN** a response draws a paragraph, a code block, a list whose item holds a code block, and a third code block, with three highlights
- **THEN** the first highlight colours the first code block, the second the one in the list, and the third the last

### Requirement: Code token colours in the built-in sets
Each token set SHALL carry a colour for each of the seven code token roles. The built-in neutral light set's SHALL be the reference's `github-light` theme's colours and the neutral dark set's its `github-dark` theme's, except that a colour short of 4.5:1 on a code line's background in that set SHALL be pushed to 4.5:1. The light colours are comment `#6a737d`, keyword `#d73a49`, string `#032f62`, constant `#005cc5`, entity `#6f42c1`, variable `#e36209` and tag `#22863a`.

#### Scenario: The dark colours
- **WHEN** the built-in dark token set's code colours are read before any push
- **THEN** they are comment `#6a737d`, keyword `#f97583`, string `#9ecbff`, constant `#79b8ff`, entity `#b392f0`, variable `#ffab70` and tag `#85e89d`

#### Scenario: Neutral light string
- **WHEN** a highlighted code block is drawn with the built-in light token set active
- **THEN** a string span is drawn in `#032f62`

#### Scenario: Legible on every line background
- **WHEN** the built-in light and dark token sets are checked
- **THEN** each code colour has at least 4.5:1 contrast against the block's backgrounds (over the card, the window's background and a pending permission's tint), the muted colour and the destructive tint of its set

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

### Requirement: A confirmation's long actions wrap
A requested confirmation's action buttons SHALL wrap a label that is wider than the row on as many lines as it takes, up to six, the last cut with an ellipsis, in a button never wider than the row and as tall as its lines. A label that fits on one line SHALL be drawn as before, in the size's height, side by side with the others. A button SHALL be named by its whole label. Whether a label was cut SHALL be what its button drew in its font and width, not a count of characters; the confirmation SHALL then say the label whole in a line of its detail, above what its owner put there (`Option, in full: …`), and give the button a tooltip with its text, wrapped at 20rem and cut at 800 characters. A label that is whole has neither.

#### Scenario: A label wider than the row
- **WHEN** a confirmation 400 pixels wide has the actions `No`, a label of 198 characters, and a label of 5,000
- **THEN** the long labels' buttons are inside the row, the first taller than `No` and the second no more than six lines, and the last action is in the row under them

#### Scenario: Short labels
- **WHEN** a confirmation has the actions `No` and `Yes`
- **THEN** both buttons are as tall as the small size, side by side

#### Scenario: A cut label is said whole
- **WHEN** a confirmation 400 pixels wide has the actions `No`, a label of 198 characters that its button draws whole, and a label of 5,000 characters
- **THEN** its detail has one line, `Option, in full:` and the 5,000 characters, above the buttons, and the first two have none

#### Scenario: A narrow row
- **WHEN** the same confirmation is 170 pixels wide
- **THEN** the label of 198 characters is cut too, and its detail says it whole

### Requirement: Inline attachment tokens
A token in a text area, and a placed attachment in a message's text, SHALL be drawn inline as a compact attachment: its icon and its label, cut with an ellipsis past the line's width, in a rounded box no taller than the text's line, with no remove action. It SHALL wrap as one unit, never split across lines, and its accessible name SHALL be its label.

#### Scenario: In a text area
- **WHEN** a textarea holds `look at ` and a token labelled `pasted text · 300 lines`
- **THEN** the token is drawn after `look at ` as a compact attachment with a text icon and the label `pasted text · 300 lines`

#### Scenario: At a line's end
- **WHEN** a token doesn't fit in what is left of its line
- **THEN** it is drawn whole at the start of the next line

### Requirement: Enter in a submitted prompt input
Enter and ctrl-enter in a prompt input whose status is submitted SHALL ask the owner to submit, as they do while it is ready, so that an owner can remember what comes behind a prompt on its way. The submit button SHALL stay disabled meanwhile. Blank text SHALL ask nothing.

#### Scenario: Enter behind a prompt
- **WHEN** a prompt input's status is submitted, it holds `one two`, and the user presses enter
- **THEN** the owner is asked to submit, and the text is unchanged

#### Scenario: The button
- **WHEN** a prompt input's status is submitted and the user clicks its button
- **THEN** the owner is asked nothing

### Requirement: A menu item that keeps the menu open
A menu item SHALL be able to keep its menu open when chosen: the owner SHALL be told of the choice as of any item, the menu SHALL stay open with focus where it was, and the owner SHALL be able to replace the open menu's entries, naming the item to highlight by its key.

#### Scenario: Chosen from the keyboard
- **WHEN** a keep-open item is highlighted and the user presses enter
- **THEN** the owner is told, the menu is still open, and the item stays highlighted after the owner replaces the entries

#### Scenario: Chosen by the pointer
- **WHEN** the user clicks a keep-open item
- **THEN** the owner is told and the menu is still open

#### Scenario: Another item
- **WHEN** the user chooses an item that doesn't keep the menu open
- **THEN** the menu closes as before

### Requirement: A text area in the code font
A text area SHALL be able to draw its text and placeholder in a code font its owner gives, at the text area's own size, with every other part as without one.

#### Scenario: A filter
- **WHEN** an owner gives a text area the code font and the text `runs("cargo test")`
- **THEN** the text is drawn in that font, and the frame, its padding, and its focus ring are those of any text area

### Requirement: Context usage rows fit the card
A row of a context usage's card SHALL show its name and its value on one line when both fit the card's width, and otherwise the value on a line of its own under the name. No text of a row SHALL pass the card's padding, and the card's width SHALL NOT follow its rows.

#### Scenario: A short limit
- **WHEN** the owner gives the limit `Week` with `81% · resets 2d`
- **THEN** both are on one line, the value at its end

#### Scenario: A long limit
- **WHEN** the owner gives a limit whose name and value together are wider than the card, such as `Gemini Models Week` with `2% · resets 6d` in a wide font
- **THEN** the value is under the name, over the limit's bar, and both are inside the card
