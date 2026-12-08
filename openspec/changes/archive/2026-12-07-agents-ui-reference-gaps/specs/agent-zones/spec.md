# Spec Delta

## ADDED Requirements

### Requirement: Text the agent sends on the person's side
User-side text that the agent sends during a live turn SHALL NOT be drawn as the person's message. It SHALL be shown, in its place in the conversation, as one muted marker line indented under the newest tool call, permission request or thought of its turn, or under the turn's user message when there is none. Copy Last Agent Message SHALL NOT copy it. A conversation the agent replays SHALL show its user-side text as the person's messages.

#### Scenario: After a rejected permission
- **WHEN** the user rejects a permission for tool call `Run rm -rf dist`, and the agent then sends the user-side text `[Request interrupted by user for tool use]` in the same turn
- **THEN** a muted line with the `corner-down-right` icon reading that text shows indented under the tool call's line, at the conversation's start side, with no bubble

#### Scenario: Before any tool call
- **WHEN** the agent sends user-side text right after the user's prompt `hi`, before anything else in the turn
- **THEN** the text's marker line shows indented under the user message `hi`, not as a second bubble

#### Scenario: A replayed conversation
- **WHEN** a conversation is continued and the agent replays it, its user-side text included
- **THEN** each replayed user-side text shows as the person's message

### Requirement: A relayed text's line
A relayed text's marker line SHALL be a `corner-down-right` icon and the text cut to one line, each run of line breaks a space. A pointer press on the line SHALL open the whole text in the zone's sheet. The line SHALL add no keyboard stop.

#### Scenario: A long relayed text
- **WHEN** the agent sends user-side text of three lines, wider than the zone
- **THEN** its marker line is one line high, the three lines joined by spaces and cut with an ellipsis, and a press on it opens the zone's sheet holding the three lines whole

### Requirement: Citations in agent messages
A link to a resource that the agent sends inside its message SHALL be shown as a citation in the sentence it follows: a small chip on the secondary colour reading the target's host, or its name when the target has no host. A ctrl-click on the chip SHALL act on its target as on a link. A citation SHALL take no keyboard focus. Copy Last Agent Message SHALL copy each citation as a Markdown link of its name and target.

#### Scenario: A web source
- **WHEN** the agent streams `Next.js streams a route in chunks.` and then a resource link to `https://nextjs.org/docs/app/getting-started/linking-and-navigating` named `Linking and Navigating`
- **THEN** the paragraph ends with a chip reading `nextjs.org`, and no `[link]`

#### Scenario: A file
- **WHEN** the agent's message holds a resource link to `file:///p/src/main.rs` named `main.rs`
- **THEN** the chip reads `main.rs`

#### Scenario: Ctrl-click
- **WHEN** the user ctrl-clicks a citation to `https://example.com/a`
- **THEN** Brindle does what a ctrl-click on a link to `https://example.com/a` does

#### Scenario: In a thought
- **WHEN** a thought holds a resource link
- **THEN** the thought shows `[link]` in its place, as before

### Requirement: A citation's card
A pointer resting on a citation SHALL open a hover card above it showing the citation's title (else the host), its description when it has one, and its target; it SHALL close once the pointer has left the chip and the card. The dump SHALL list every citation, so what the card shows is reachable without it.

#### Scenario: Resting on a citation
- **WHEN** the pointer rests on a citation titled `Linking and Navigating` with the description `How the App Router streams a route.`
- **THEN** a card shows `Linking and Navigating`, that description and the target, and closes once the pointer leaves

### Requirement: A tool call's sheet
A tool call's sheet SHALL be the zone's sheet, titled with the call's title, described by its summary or kind, holding the call's whole detail with nothing cut. Escape, its close button or a press outside it SHALL close it, focus going back where it was.

#### Scenario: A long file change
- **WHEN** a tool call holds a file change of 400 lines and the user presses its line
- **THEN** a sheet titled with the call's title shows all 400 lines, and the conversation is unchanged

#### Scenario: Closed with escape
- **WHEN** a tool call's sheet is open and the user presses escape
- **THEN** the sheet closes, and keyboard focus is back where it was before it opened

### Requirement: Stepping through tool calls from the keyboard
The `agent_previous_tool_call` and `agent_next_tool_call` actions SHALL open tool calls' sheets from the keyboard: with no tool call's sheet open, Previous Tool Call SHALL open the newest call that has a detail; with one open, each SHALL show the call before or after it that has a detail, staying put at either end. The command palette SHALL list both while an agent zone is active, and neither in a terminal zone.

#### Scenario: The newest call
- **WHEN** an agent zone has three tool calls with details, no sheet is open, and the user runs Previous Tool Call
- **THEN** the sheet opens on the third call

#### Scenario: Stepping back
- **WHEN** the third call's sheet is open and the user runs Previous Tool Call twice
- **THEN** the sheet shows the first call, and running it again leaves it there

#### Scenario: Not in a terminal
- **WHEN** a terminal zone is active and the user opens the command palette
- **THEN** neither Previous Tool Call nor Next Tool Call is listed

### Requirement: The conversation's scrollbar
An agent zone's conversation, and a tool call's sheet, SHALL show a scrollbar at its end side while its content is taller than its view. Dragging the thumb SHALL scroll it, and a drag away from the end SHALL stop it following new text, as scrolling up does.

#### Scenario: The scrollbar
- **WHEN** the conversation is three times as tall as the zone and at its end
- **THEN** a scrollbar shows at the conversation's end side, its thumb about a third of its track at the track's bottom

#### Scenario: Dragging the thumb
- **WHEN** the user drags the scrollbar's thumb to the track's top
- **THEN** the conversation shows its first entries, the jump-to-end button shows, and new text no longer moves the view

#### Scenario: Short conversations
- **WHEN** the conversation fits in the zone
- **THEN** no thumb shows

### Requirement: A default choice that resolves
When the agent says which of an option's choices stands for its default and which choice that default resolves to, the zone SHALL NOT offer the stand-in as a choice: the option's menu SHALL leave it out, and while it is current the option's button SHALL read the resolved choice's name and the menu SHALL mark that choice current. When the agent says nothing, or names a choice that isn't offered, the stand-in SHALL show as any choice does.

#### Scenario: Resolved
- **WHEN** the effort option's choices are `Default`, `Low`, `Medium` and `High`, `Default` is current, and the agent says `Default` resolves to `High`
- **THEN** the button reads `Effort` and `High`, and its menu lists `Low`, `Medium` and `High` with `High` marked

#### Scenario: Not resolved
- **WHEN** the agent offers the same choices with `Default` current and says nothing of what it resolves to
- **THEN** the button reads `Effort` and `Default`

#### Scenario: Choosing the shown choice
- **WHEN** `Default` resolves to `High` and is current, and the user chooses `High` from the menu
- **THEN** the menu closes and nothing is asked of the agent

## MODIFIED Requirements

### Requirement: The conversation
An agent zone SHALL show its session's entries in order: user messages and notices as plain text, agent messages and thoughts rendered as Markdown, tool calls and permission requests, and user-side text the agent sent nested under what caused it. Text streamed into an entry SHALL appear in that entry as it arrives. Control characters SHALL NOT be interpreted.

#### Scenario: A turn
- **WHEN** the user sends `hi` and the agent streams `Hel`, `lo` and `!` and ends the turn
- **THEN** the conversation shows a user message `hi` followed by one agent message `Hello!`

#### Scenario: Multi-line text
- **WHEN** the agent's message holds three paragraphs separated by blank lines, the second holding a tab
- **THEN** the message shows three paragraphs, with the tab as whitespace

#### Scenario: The user's text stays as typed
- **WHEN** the user sends `**not bold**`
- **THEN** the user's message shows `**not bold**` with its asterisks

#### Scenario: Text the agent sends on the user's side
- **WHEN** during a turn the agent sends the user-side text `continue`
- **THEN** the conversation shows `continue` on a marker line under the turn's newest line, not as a user message

### Requirement: Tool call rows
A tool call SHALL be one line: an icon for its kind, its title cut to one line, and a summary, with no border or status badge. A title holding line breaks SHALL read as one line, each run of breaks a space. The summary SHALL give the lines added and removed over the call's file changes, and the exit status or signal of its last command output that has one. An update SHALL change the line in place. A line whose call has a detail SHALL show that it opens a sheet.

#### Scenario: Updated in place
- **WHEN** the agent reports tool call `call_1` titled `Read main.rs` as pending, then as completed
- **THEN** the conversation has one line for `call_1`, which shows completed

#### Scenario: A diff's summary
- **WHEN** a tool call holds a file change with 12 added and 3 removed lines
- **THEN** its line shows `+12 −3`, and that it opens in a sheet

#### Scenario: A command's exit
- **WHEN** a tool call's command output ends with exit status 1 and the call completes
- **THEN** its line shows `exit 1`, in the destructive colour

#### Scenario: Nothing to open
- **WHEN** a tool call has no content, no locations, no raw input or result, and a title of one line
- **THEN** its line shows no sign that it opens

#### Scenario: A command of several lines
- **WHEN** the agent reports an `execute` tool call whose title is an 11-line command holding a here-string
- **THEN** its line is one line high, showing the command's lines joined by spaces and cut with an ellipsis at the line's width, and it opens in a sheet

### Requirement: Permission rows
A permission request SHALL be shown as a row with its title and one button per option the agent offers, labelled with the option's name, reject options before allow options, each group in the agent's order. While the request is pending, it SHALL stand in for the tool call it names: that call's line SHALL NOT be shown, and the call's detail SHALL be shown in the request, above its buttons. Choosing an option SHALL send it as the answer. Once answered, the request SHALL leave no row: the tool call's line SHALL show again, with the chosen option, or that the request was cancelled, in its description.

#### Scenario: Reject from the keyboard
- **WHEN** the agent asks `Run cargo test?` with options `Allow once` and `Reject`, the prompt input has focus, nothing is queued, and the user presses tab and then enter
- **THEN** the agent receives `Reject`, and the tool call's line says `Reject` was chosen

#### Scenario: Allow from the keyboard
- **WHEN** the agent asks `Run cargo test?` with options `Allow once` and `Reject`, the prompt input has focus, nothing is queued, and the user presses tab twice and then enter
- **THEN** the agent receives `Allow once`, and the tool call's line says `Allow once` was chosen

#### Scenario: Rejects come first
- **WHEN** the agent asks permission with options `Always allow`, `Allow once` and `Reject`, in that order
- **THEN** the row's buttons read `Reject`, `Always allow`, `Allow once`, in that order

#### Scenario: Reject with the pointer
- **WHEN** a permission row is pending and the user clicks `Reject`
- **THEN** the agent receives `Reject`, and the tool call's line says so

#### Scenario: Cancelled by stopping the turn
- **WHEN** a permission row is pending and the user stops the turn
- **THEN** the request offers no buttons, and the tool call's line says the request was cancelled

#### Scenario: The edit is shown before it is allowed
- **WHEN** the agent reports tool call `Edit main.rs` holding a file change of `/p/main.rs` and asks permission for it
- **THEN** the conversation shows the request with the file change's lines above its buttons, and no separate line for `Edit main.rs`

#### Scenario: Shown even when rows start closed
- **WHEN** the agent asks permission for a tool call that holds a file change, and the user never opened that call's sheet
- **THEN** the request shows the file change above its buttons

#### Scenario: After the answer
- **WHEN** the user allows that request and the tool call goes on running
- **THEN** the conversation shows the line for `Edit main.rs` with `Allow once` in its description, no row for the request, and the file change in the call's sheet when the user opens it

#### Scenario: After the answer, with rows open while they run
- **WHEN** the user opened the call's sheet with the request's `Show all`, closed it, and then allows the request
- **THEN** the conversation shows the call's line with `Allow once`, and a press on it opens the sheet with the file change

#### Scenario: A request naming no tool call
- **WHEN** the agent asks permission without naming a tool call, and the user answers `Allow once`
- **THEN** the row shows its title and buttons alone while pending, and once answered one line with its title and `Allow once`

#### Scenario: Inside the dangerous row
- **WHEN** the agent asks permission for a tool call that holds a file change, in any built-in theme
- **THEN** the file change shows inside the row's destructive border, its added and removed lines on their own colours

#### Scenario: A long turn before the request
- **WHEN** Brindle restores an agent zone whose session waits on a permission request for a tool call with a file change, and more than a page of entries came between the tool call and the request
- **THEN** the permission row shows the file change above its buttons, without the user scrolling up

### Requirement: Pending permission rows look dangerous
While a permission request is pending, its row SHALL be drawn as a destructive item: a warning icon as its media, a background tinted with the zone's destructive colour, a border in that colour, its allow options as destructive buttons and its reject options as outline buttons. Once answered or cancelled, the row SHALL go and the tool call's line SHALL be plain; a request naming no tool call SHALL become one plain line: a shield icon, its title, and the chosen option or that it was cancelled.

#### Scenario: A pending request
- **WHEN** the agent asks `Run cargo test?` with options `Allow once` and `Reject`
- **THEN** the row shows a warning icon, a destructive border and tinted background, `Allow once` as a destructive button and `Reject` as an outline button

#### Scenario: Answered
- **WHEN** the user chooses `Reject` on that row
- **THEN** no warning icon, tint or destructive border remains, and the tool call's line reads its title with `Reject` in its description

### Requirement: The working row
While an agent zone's turn is working, its conversation SHALL end with a muted status row that isn't an entry and isn't copied: `Working…`, and `Stopping…` while a cancel is under way. The row SHALL NOT show while the turn waits on a permission, and SHALL go when the turn ends or fails. Its text SHALL shimmer while it shows.

#### Scenario: Before the first chunk
- **WHEN** the user sends `hi` and the agent hasn't answered yet
- **THEN** the conversation ends with the row `Working…`

#### Scenario: A tool call in progress
- **WHEN** the agent reports tool call `Read main.rs` as in progress
- **THEN** the row still reads `Working…`, and the line of `Read main.rs` shimmers

#### Scenario: Waiting on a permission
- **WHEN** the agent asks permission during the turn
- **THEN** the conversation ends with the permission row and no working row, and the working row comes back once the request is answered and the turn goes on

#### Scenario: Stopping
- **WHEN** the user stops a working turn and the agent hasn't answered the cancel yet
- **THEN** the row reads `Stopping…`

#### Scenario: Gone at the end
- **WHEN** the agent ends the turn
- **THEN** the conversation has no working row

### Requirement: A tool call's status on its line
A tool call's line SHALL show its status: pending or in progress with its title shimmering while the turn works, and dimmed otherwise; completed plain; and failed, or completed with its last command output exiting non-zero or by a signal, in the destructive colour.

#### Scenario: Pending, then completed
- **WHEN** during a working turn the agent reports tool call `Read main.rs` as pending, then as completed
- **THEN** its title shimmers, then its line is plain

#### Scenario: Unfinished after the turn
- **WHEN** a tool call is still pending when its turn ends
- **THEN** its line is dimmed and doesn't shimmer

#### Scenario: A command that failed
- **WHEN** a tool call's command output ends with exit status 1 and the call completes
- **THEN** its line is drawn in the destructive colour, with no badge

### Requirement: Tool call details
A tool call's sheet SHALL show its detail: the whole title, when it has more than one line, in the code font and labelled `command` for an `execute` call and `title` otherwise; then the tool call's content items in the agent's order; then its locations as nested lines, each a path and its line. Raw input and raw result SHALL be shown, as text, only without content items. A text item SHALL be rendered as agent messages are, except in a review row. Where content was left out, the detail SHALL say how much.

#### Scenario: Raw input as the fallback
- **WHEN** a tool call has no content and a raw input holding a patch as text
- **THEN** its sheet shows that text

#### Scenario: Raw input hidden beside content
- **WHEN** a tool call has a file change and a raw input
- **THEN** its sheet shows the file change and not the raw input

#### Scenario: A cut diff says so
- **WHEN** a file change kept its first lines and counts 400 more
- **THEN** its detail ends with a line saying 400 more lines aren't shown

#### Scenario: The whole command
- **WHEN** the user opens the sheet of an `execute` tool call whose title is an 11-line command and whose content is a command output with no command line
- **THEN** the sheet shows the 11 lines as the agent sent them, labelled `command`, above the output

### Requirement: Opening a tool call row
A pointer press on the line of a tool call that has a detail SHALL open its sheet, and a press on another call's line while it is open SHALL show that call instead. A sheet SHALL stay on its call while the call changes. The line SHALL add no keyboard stop. A zone that starts a new session (a continue in a new session, New conversation, or a listed conversation taken in a stopped zone) SHALL close a tool call's sheet it shows.

#### Scenario: Opened with the pointer
- **WHEN** a tool call has a file change and the user presses its line
- **THEN** the file change shows in the zone's sheet

#### Scenario: Open rows survive updates
- **WHEN** a tool call's sheet is open and the agent appends to the call's command output
- **THEN** the sheet stays open and shows the new output

#### Scenario: Tab passes over a detail
- **WHEN** no sheet is open, the prompt input has focus and the user presses tab
- **THEN** focus goes to the zone's next stop, never to a tool call's line

#### Scenario: A new conversation forgets the old rows
- **WHEN** a tool call's sheet is open in a stopped zone and the user starts a new conversation in it
- **THEN** the sheet closes

### Requirement: Command output in the conversation
Command output SHALL be shown as a block in the terminal's font family, labelled with its command line when there is one, with its exit status or signal once known, in its tool call's sheet. While the sheet shows it and its content is at its end, new output SHALL stay in view as it arrives.

#### Scenario: Output as it arrives
- **WHEN** a running `execute` call's sheet is open at its end, and its command prints more lines than the sheet holds
- **THEN** the latest line stays in view

#### Scenario: A failed command
- **WHEN** a command's output ends with exit status 2 and the user opens its tool call's sheet
- **THEN** its block shows the exit status 2

### Requirement: A long tool detail
In a pending permission request, a file change SHALL show its first 16 lines and a command output its last 16; one with more SHALL end in a `Show all` button, which opens the tool call's sheet. A tool call's sheet SHALL show every line it holds.

#### Scenario: A long output
- **WHEN** a pending permission's tool call holds a command output of 40 lines
- **THEN** the request shows the last 16 lines and `Show all`, and pressing `Show all` opens the call's sheet holding all 40 lines

#### Scenario: Closing the sheet
- **WHEN** that sheet is open and the user presses escape
- **THEN** the sheet closes and keyboard focus is back where it was before the sheet opened

### Requirement: One attachment open at a time
An agent zone SHALL show one sheet at a time, an attachment's, a tool call's or a relayed text's: a press on another attachment, tool call line or relayed text's line while one is open SHALL open that one instead.

#### Scenario: Another attachment
- **WHEN** the `cargo test` attachment's sheet is open and the user presses the `main.rs` attachment
- **THEN** the sheet shows `main.rs`

#### Scenario: From an attachment to a tool call
- **WHEN** the `cargo test` attachment's sheet is open and the user presses a tool call's line
- **THEN** the sheet shows that tool call

#### Scenario: From a tool call to a relayed text
- **WHEN** a tool call's sheet is open and the user presses a relayed text's line
- **THEN** the sheet shows that relayed text whole

### Requirement: Scrolling the conversation
The conversation SHALL scroll, and SHALL stay at its end while new text arrives as long as the user is at the end. Scrolling away from the end SHALL keep the view where it is while text arrives or earlier entries are added above, and show a button that jumps to the end; reaching the end again SHALL make it follow again. The wheel, shift-pageup, shift-pagedown and the `agent_scroll_to_bottom` action SHALL scroll it.

#### Scenario: Follows the reply
- **WHEN** the conversation is at its end and the agent streams a reply longer than the zone
- **THEN** the end of the reply stays in view

#### Scenario: Reading back
- **WHEN** the user scrolls up while the agent streams a reply
- **THEN** the lines in view stay put, a jump-to-end button shows, and pressing it shows the end and follows again

#### Scenario: Earlier entries arrive above
- **WHEN** the user has scrolled up to the top of the entries the zone holds, and earlier entries are loaded above them
- **THEN** the lines in view stay put, and the earlier entries are above them

#### Scenario: Reading a code block while it streams
- **WHEN** the agent streams a code block longer than the zone, and the user scrolls up into its middle while it still grows
- **THEN** the lines of the code block in view stay put as more lines arrive below them

#### Scenario: Reading a thought while it streams
- **WHEN** the user has scrolled the middle of a streaming thought to the top of the view
- **THEN** the lines of the thought in view stay put as it grows

#### Scenario: Reading a command's output while it runs
- **WHEN** the user has scrolled the middle of a running command's output to the top of its tool call's sheet
- **THEN** the lines of the output in view stay put as output arrives

#### Scenario: A config reload while reading back
- **WHEN** the user has scrolled up and the config is reloaded, or the settings dialog previews a theme
- **THEN** the lines in view stay put

#### Scenario: A zoom while reading back
- **WHEN** the user has scrolled up and zooms in or out
- **THEN** the entry that was at the top of the view is still at its top, at the same place in its text, and nothing jumps as other entries scroll into view

### Requirement: Session options under the prompt input
An agent zone SHALL show its session's options in the prompt input's bottom row, in the order mode, model, thinking level, model configuration, then the agent's others: an option with choices as a small button reading its name, muted, its current choice's name and a chevron; an on/off option as the same button reading its name, muted, `On` or `Off` and a chevron. It SHALL follow the session's options as they change, and SHALL show none when the session has none. None SHALL be a keyboard stop.

#### Scenario: Shown
- **WHEN** the session's options are a model `Opus`, a mode `Auto` and a thinking level `Medium`, named `Model`, `Mode` and `Effort`
- **THEN** the prompt input's bottom row shows buttons reading `Mode Auto`, `Model Opus` and `Effort Medium`, in that order

#### Scenario: Two defaults told apart
- **WHEN** the session's effort option and agent option, named `Effort` and `Agent`, both have `Default` current and the agent says nothing of what it resolves to
- **THEN** the buttons read `Effort Default` and `Agent Default`

#### Scenario: An option that is on
- **WHEN** the session's on/off option `Ultracode` is on
- **THEN** the bottom row shows a button reading `Ultracode On`, the name muted, with a chevron

#### Scenario: Follows the agent
- **WHEN** the agent reports the mode `Plan` current
- **THEN** the zone shows `Plan` in place of `Auto`

#### Scenario: No options
- **WHEN** the agent offers no options
- **THEN** the prompt input's bottom row shows no option buttons

### Requirement: Choosing a session option
A pointer press on an option's button SHALL open a menu anchored to it, headed by the option's name, listing that option's choices, grouped as the agent grouped them, with the current one marked, and choosing one SHALL ask the server to set it; an on/off option's menu SHALL list `On` and `Off`, the current one marked, and choosing the other SHALL ask for that value. The `agent_options` action SHALL list every option with its current value and lead to the same choices.

#### Scenario: Pick a model with the pointer
- **WHEN** the user presses `Model Opus` in the prompt input and chooses `Sonnet` from the menu that opens under it, headed `Model`
- **THEN** the agent is asked for `Sonnet`, and once it confirms the button reads `Model Sonnet`

#### Scenario: From the keyboard
- **WHEN** the user runs Agent Options… from the command palette, chooses the mode option, and chooses `Plan`
- **THEN** the agent is asked for `Plan`

#### Scenario: A toggle
- **WHEN** the session's `Fast mode` is off, and the user presses its button `Fast mode Off` in the prompt input and chooses `On` from the menu that opens under it, headed `Fast mode`, with `Off` marked
- **THEN** the agent is asked to turn `Fast mode` on, and once it confirms the button reads `Fast mode On`

### Requirement: What isn't a keyboard stop in an agent zone
Conversation lines (relayed text's marker lines among them), copy buttons, attachments, citations, option buttons, the add button, the context usage, the plan and the scrollbar SHALL NOT be keyboard stops; each has an action or a press instead.

#### Scenario: Tab from the prompt
- **WHEN** the prompt input has focus, nothing is queued, pending or running, and the user presses tab
- **THEN** focus stays on the prompt input

### Requirement: Review rows
A `think` tool call whose raw result or raw input is a JSON object holding a `review` object with a `status` string SHALL be shown as a review row: a shield icon, and on its line the review's status in words followed by its risk level when it has one. The raw result's review SHALL win over the raw input's. Its text items SHALL show in its sheet as plain text with their line breaks, labelled `review`. Any other `think` tool call SHALL stay an ordinary tool row.

#### Scenario: An approved review
- **WHEN** the agent reports a `think` tool call `Guardian Review` whose raw input's review is in progress, then completes it with a raw result whose review is `approved` with risk level `low`
- **THEN** its row shows the shield icon and `approved · risk low` on its line, and `done`

#### Scenario: In review
- **WHEN** the agent reports that `think` tool call in progress, its raw input's review `inProgress` with no risk level
- **THEN** its line shows `in review`

#### Scenario: Aborted
- **WHEN** a cancel aborts that review: the agent fails the tool call with no raw input and a raw result whose review is `aborted`
- **THEN** its row keeps the shield icon, shows `aborted` on its line, and `failed`

#### Scenario: The report keeps its lines
- **WHEN** the user opens that review's sheet, its text item reading `Status: Approved`, `Action: exec …` and `Risk: low` on lines of their own
- **THEN** the sheet shows those lines one under another, labelled `review`

#### Scenario: Not a review
- **WHEN** the agent reports a `think` tool call whose raw input has no `review`
- **THEN** its row shows the thinking icon and no review words

## REMOVED Requirements

### Requirement: Tool call rows open while they run
**Reason**: A tool call's detail no longer opens inline; it opens in the zone's sheet on a press or from the keyboard (`A tool call's sheet`), and a sheet that opened on its own mid-turn would take focus from the prompt.
**Migration**: Remove `[agent] tool_details` and `tool_details_when_done` from the config (they are ignored, and the config line names them). Open a call's detail with a press on its line, or Previous Tool Call and Next Tool Call.

### Requirement: Toggling every tool detail
**Reason**: With details in a sheet there is no inline detail to open or close.
**Migration**: Use Previous Tool Call and Next Tool Call to read each call's detail from the keyboard; a keybinding to `toggle_agent_tool_details` is ignored and named on the config line.
