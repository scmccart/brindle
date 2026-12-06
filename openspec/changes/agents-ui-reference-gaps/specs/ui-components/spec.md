# Spec Delta

## ADDED Requirements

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

## MODIFIED Requirements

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

### Requirement: Prompt input footer items
Given footer items, a prompt input SHALL show them in its bottom addon, after its add button, as small outline buttons each reading its label, muted, then its value (for an on/off item, `On` or `Off`) and a chevron, the first pushed to the addon's end side so the items sit beside the submit button. A primary press on a button SHALL ask the owner, with its key, anchored to the item, so the owner can open its menu there. They SHALL NOT be keyboard stops.

#### Scenario: Items
- **WHEN** the owner gives footer items labelled `Mode`, `Model` and `Effort` with the values `Auto`, `Opus` and `Medium`
- **THEN** the bottom addon shows three buttons reading `Mode Auto`, `Model Opus` and `Effort Medium`, each label muted and each with a chevron, and pressing `Model Opus` asks the owner with that item's key and the button's place

#### Scenario: Tab skips them
- **WHEN** the textarea has focus and the user presses tab
- **THEN** focus doesn't land on a footer item
