## MODIFIED Requirements

### Requirement: Components follow shadcn and Radix behaviour
Where a component has a shadcn/ui counterpart (built on Radix), its keyboard and pointer behaviour SHALL match that counterpart's at the pinned reference. Every difference SHALL be listed in the crate's documentation as a toolkit constraint, naming the fact that forces it, or a gap the user approved, naming the approving change; any other is a defect. An app SHALL NOT add keys to a component's behaviour; a behaviour shadcn lacks is proposed to the user as a gap first.

#### Scenario: Closed select trigger keys
- **WHEN** a select has focus with its menu closed
- **THEN** enter, space, up and down open the menu on the selected option, and left, right, home and end do nothing

#### Scenario: A difference is documented
- **WHEN** a component differs from its shadcn counterpart
- **THEN** the crate's documentation lists the difference, its kind, and the toolkit fact or the approving change

### Requirement: Messages
A message SHALL show one turn: the person's as a muted bubble at the row's end, as wide as its text up to four fifths of the row; the other side's with no bubble, starting at the row's start and filling its width on no surface. A message drawn in parts SHALL give every part the same width and start. It SHALL keep its text's line breaks and wrap long lines, and MAY carry actions in a footer under its content, always shown, as small ghost icon buttons with tooltips.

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

### Requirement: Reasoning blocks
A reasoning block SHALL be a collapsible trace line. While its owner says it is running, the line SHALL show a spinner, the title `Thinking` and the running status; otherwise a `circle-check` icon and the title `Thought`. Its content SHALL show below the line, under the trace's border line. The owner SHALL hold whether it is open; a press on the line SHALL ask the owner to flip it. While closed, only the line SHALL show.

#### Scenario: Open on press
- **WHEN** a closed reasoning block's line is pressed
- **THEN** the owner is asked to open it, and once it does the content shows below the line

#### Scenario: Running
- **WHEN** the owner draws a running reasoning block
- **THEN** its line reads `Thinking` beside a spinner, and the title shimmers

### Requirement: Tool rows
A tool row SHALL be a trace line: an icon the owner chooses, a title cut with an ellipsis, an optional summary as its description, and a trace line's status, with no border or badge. A title holding line breaks SHALL be one line, each run of breaks a space, never taller than one line. When the owner says it opens, it SHALL be a collapsible trace line whose press asks the owner to flip it; the owner holds that state and draws the content. It SHALL take no focus.

#### Scenario: Long title
- **WHEN** a tool row's title is wider than the row
- **THEN** the title is cut with an ellipsis, and the summary stays whole

#### Scenario: A title of several lines
- **WHEN** a tool row's title holds 10 line feeds
- **THEN** the row is as tall as a row with a one-line title, and its title is one line cut with an ellipsis

#### Scenario: Asked to open
- **WHEN** a closed tool row that opens is pressed
- **THEN** the owner is asked to open it, and nothing is drawn below the line until the owner does

#### Scenario: A row that doesn't open
- **WHEN** the owner gives no open state
- **THEN** the row shows no chevron, and a press on it does nothing

#### Scenario: Failed
- **WHEN** the owner gives a tool row the error status
- **THEN** its icon, title and summary are drawn in the destructive colour, with no badge

### Requirement: Confirmations
A requested confirmation SHALL be an outline item at the small size: an icon, a title, an optional description, and a small button per action the owner gives, each a keyboard stop activated by enter, space or a primary click. Once the owner marks it accepted, rejected or cancelled, it SHALL be a trace line: a shield icon, its title and the outcome as its description. The destructive tone SHALL, while requested, draw a warning icon, a tint and a border in the destructive colour.

#### Scenario: Requested
- **WHEN** a confirmation is requested with actions `Allow once` and `Reject`
- **THEN** both buttons show, and pressing space on the focused `Reject` button asks the owner for `Reject`

#### Scenario: Answered
- **WHEN** the owner marks a confirmation accepted with `Allow once`
- **THEN** it is one trace line with `Allow once` as its description and no buttons

#### Scenario: Destructive tone
- **WHEN** a requested confirmation has the destructive tone
- **THEN** it shows the warning icon, the tinted background and the destructive border, and its actions keep the variants the owner gave them

#### Scenario: Destructive tone once answered
- **WHEN** the owner marks a destructive confirmation rejected with `Reject`
- **THEN** it is a trace line in the default colours, with no warning icon, tint or destructive border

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

### Requirement: Prompt input footer items
Given footer items, a prompt input SHALL show them in its bottom addon, after its add button, as small outline buttons each reading its value and a chevron, or, for an item given as on/off, a small outline toggle reading its name, pressed while on, the first pushed to the addon's end side so the items sit beside the submit button. A primary press on an item SHALL ask the owner, with its key, anchored to the item, so the owner can open its menu there. They SHALL NOT be keyboard stops.

#### Scenario: Items
- **WHEN** the owner gives footer items `Auto`, `Opus` and `Medium`
- **THEN** the bottom addon shows three buttons reading `Auto`, `Opus` and `Medium`, each with a chevron, and pressing `Opus` asks the owner with that item's key and the button's place

#### Scenario: Tab skips them
- **WHEN** the textarea has focus and the user presses tab
- **THEN** focus doesn't land on a footer item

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

## ADDED Requirements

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
A hover card SHALL open, anchored to its trigger, once the pointer has rested on the trigger for its open delay, and close once the pointer has left both the trigger and the card for its close delay, on the popover colours with a ring and a shadow. Whether it is open SHALL follow from the pointer's times by a pure rule. It SHALL take no focus and be no keyboard stop; what it shows SHALL also be reachable without it.

#### Scenario: Rest and leave
- **WHEN** the pointer rests on a hover card's trigger, then leaves it
- **THEN** the card opens beside the trigger, then closes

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
A sheet SHALL be a modal panel at the end side of its owner's area, as tall as it, over an overlay, with a title, an optional description, a close button and the owner's content, which scrolls within. Escape, the close button and a press on the overlay SHALL ask the owner to close it. It SHALL keep focus inside while open and give focus back, once closed, to what had it before it opened.

#### Scenario: Escape closes
- **WHEN** a sheet is open and the user presses escape
- **THEN** the owner is asked to close it, and once it does focus is back where it was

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

## MODIFIED Requirements

### Requirement: Prompt input queue row
Given a queued text, a prompt input SHALL show it above its input group as a small muted item: the text as its title and, as its description, `queued`, or `not sent` and the owner's reason; then its actions as small ghost icon buttons with tooltips: remove while waiting, send again and discard once not sent. Each button SHALL be a keyboard stop and SHALL ask the owner; the row SHALL never change the textarea's text.

#### Scenario: Queued row
- **WHEN** the owner gives a prompt input queued text `next`
- **THEN** an item above the input group shows `next` and `queued` with a remove button, and pressing the button asks the owner to remove it

#### Scenario: Held row
- **WHEN** the owner gives a prompt input the text `next` as not sent, with the reason `the turn was stopped`
- **THEN** the item shows `next`, `not sent · the turn was stopped`, and send-again and discard buttons, each asking the owner, and the textarea's text is unchanged

### Requirement: Prompt input reason action
Given a reason, a prompt input SHALL show it as text at the start of its bottom addon, wrapping at the addon's width, and given action labels, a small outline button for each after it. Each button SHALL be a keyboard stop right after the textarea and SHALL ask the owner when pressed; it SHALL never change the textarea's text. Without a label, no button SHALL show and it SHALL be no stop.

#### Scenario: Action after the reason
- **WHEN** the owner gives a disabled prompt input the reason `the agent has exited` and the action `Continue conversation`, and the user presses Tab in the textarea, then enter
- **THEN** the button has focus after the Tab, the enter asks the owner for the action, and the textarea's text is unchanged

#### Scenario: Action taken away
- **WHEN** the owner takes the action away
- **THEN** no button shows after the reason, and Tab from the textarea doesn't reach one

### Requirement: Prompt input suggestions
Given suggestions, a prompt input SHALL show them as a command list in a popover anchored above its input group: each row a label, an optional hint and an optional description cut to one line, with the row the owner names highlighted. The list SHALL take no focus, so typing goes on in the textarea. A primary press on a row SHALL ask the owner to accept it. The owner SHALL hold the rows and the highlight; the prompt input SHALL change neither, nor its text.

#### Scenario: Shown above the text
- **WHEN** the owner gives a prompt input three suggestions with the second highlighted
- **THEN** three rows show in a popover above the input group, the second highlighted, and the textarea keeps focus

#### Scenario: A press asks the owner
- **WHEN** the user presses the third row
- **THEN** the owner is asked to accept the third suggestion, and the text is unchanged until the owner changes it

#### Scenario: Taken away
- **WHEN** the owner gives no suggestions
- **THEN** no list shows

### Requirement: Plan items
A plan block's step SHALL be a trace line: `circle-check` when completed, `circle-dot` and running while in progress, `circle` and pending otherwise; and, as Brindle additions, a cancelled step SHALL show `circle-minus` with its text struck through at pending's strength, and a high-priority step an `arrow-up` icon as its description.

#### Scenario: Four statuses
- **WHEN** a plan block draws a pending, an in-progress, a completed and a cancelled step
- **THEN** the four icons differ in shape, not only in colour

#### Scenario: High priority
- **WHEN** a step is given as high priority
- **THEN** an `arrow-up` icon shows after its text, and a step of another priority has none

### Requirement: Alerts
An alert SHALL be a bordered block with an icon, an optional title and a description, in the default colours or, for the destructive variant, with its title and icon in the destructive colour. It SHALL take no focus.

#### Scenario: Destructive alert
- **WHEN** an alert of the destructive variant is shown
- **THEN** its title and icon are drawn in the destructive colour

#### Scenario: No title
- **WHEN** an alert is given only a description
- **THEN** it shows its icon and the description, with no title line

## RENAMED Requirements

- FROM: `### Requirement: Loaders`
- TO: `### Requirement: Spinners`

## MODIFIED Requirements

### Requirement: Spinners
A spinner SHALL be a `loader-circle` icon sized like the status dots it stands in for, turned to the step its owner gives, one of 12 steps a turn, so the owner's clock and not the component decides when it moves. It SHALL take no focus and SHALL NOT ask for animation frames itself.

#### Scenario: Owner's step
- **WHEN** an owner draws a spinner at step 3 and then at step 4
- **THEN** the icon is turned a quarter of a turn, then a twelfth of a turn further

#### Scenario: No frames of its own
- **WHEN** a spinner is drawn and its owner gives no new step
- **THEN** nothing redraws the window for it

## REMOVED Requirements

### Requirement: Prompt input footer note
**Reason**: AI Elements' Prompt Input shows context usage through the Context pattern, a hover card trigger beside the options, not a text note at the footer's end.
**Migration**: Owners give the prompt input a context usage (the Context usage requirement); the cost and the limits move into its card and the warning look onto its trigger (Context usage additions).

### Requirement: Confirmation action descriptions
**Reason**: The login row, the only owner of described and stacked actions, is a questionnaire (a radio group and a submit button, gap G1 of `agents-ui-ai-elements`).
**Migration**: Owners list choices with descriptions in a Radio group and follow it with one button.
