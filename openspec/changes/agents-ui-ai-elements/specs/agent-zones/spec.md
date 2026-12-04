## RENAMED Requirements

- FROM: `### Requirement: An agent message is one bubble`
- TO: `### Requirement: An agent message has no bubble`

## MODIFIED Requirements

### Requirement: An agent message has no bubble
An agent message SHALL be drawn with no bubble around it: its text starts at the conversation's start and wraps at the conversation's width, however many Markdown blocks it holds. A user message SHALL be a bubble in the muted colours at the conversation's end, as wide as its text up to four fifths of the conversation's width.

#### Scenario: A short paragraph above a long one
- **WHEN** the agent's message is `Hi.`, a blank line, and a paragraph longer than the zone is wide
- **THEN** `Hi.` and the paragraph start at the same left edge with no surface or border around them, and the paragraph wraps at the conversation's width

#### Scenario: A code block in a message
- **WHEN** the agent's message is a sentence followed by a fenced code block labelled `rust`
- **THEN** the sentence is plain text at the conversation's start, the code block below it is framed as a code block, and the label `rust` shows on one line in its header

#### Scenario: A short user message
- **WHEN** the user sends `hi`
- **THEN** the user's bubble is as wide as `hi` and its padding, at the conversation's end, on the muted colour

### Requirement: Thoughts
A thought SHALL be shown as a collapsible line: while its text is still streaming, a spinner and `Thinking`, shimmering; once done, a check and `Thought`. It SHALL be open while its text is still streaming and closed once another entry follows it, its text shown under the line. The user SHALL be able to open or close a thought with a pointer press on its line, and every thought of the zone with the `toggle_agent_thoughts` action.

#### Scenario: Closed after the reply
- **WHEN** the agent streams a thought, then a message
- **THEN** the thought shows only its line, reading `Thought`, once the message starts, and pressing the line shows its text

#### Scenario: While streaming
- **WHEN** the agent is streaming a thought
- **THEN** its line reads `Thinking` beside a spinner, and its text shows below it

### Requirement: Tool call rows
A tool call SHALL be one line: an icon for its kind, its title cut to one line, and a summary, with no border or status badge. A title holding line breaks SHALL read as one line, each run of breaks a space. The summary SHALL give the lines added and removed over the call's file changes, and the exit status or signal of its last command output that has one. An update SHALL change the line in place. A line whose call has a detail SHALL show that it opens, and whether it is open.

#### Scenario: Updated in place
- **WHEN** the agent reports tool call `call_1` titled `Read main.rs` as pending, then as completed
- **THEN** the conversation has one line for `call_1`, which shows completed

#### Scenario: A diff's summary
- **WHEN** a tool call holds a file change with 12 added and 3 removed lines
- **THEN** its line shows `+12 −3`, and that it can be opened

#### Scenario: A command's exit
- **WHEN** a tool call's command output ends with exit status 1 and the call completes
- **THEN** its line shows `exit 1`, in the destructive colour

#### Scenario: Nothing to open
- **WHEN** a tool call has no content, no locations, no raw input or result, and a title of one line
- **THEN** its line shows no sign that it opens

#### Scenario: A command of several lines
- **WHEN** the agent reports an `execute` tool call whose title is an 11-line command holding a here-string
- **THEN** its line is one line high, showing the command's lines joined by spaces and cut with an ellipsis at the line's width, and it can be opened

### Requirement: Copying from the conversation
The `copy_last_agent_message` action SHALL copy the latest agent message's Markdown source to the clipboard. Each agent message SHALL show a copy button under it, which copies that message's Markdown source. Paste SHALL insert into the prompt input.

#### Scenario: Copy the reply
- **WHEN** the agent's last message is `Hello!` and the user runs `Copy Last Agent Message` from the command palette
- **THEN** the clipboard holds `Hello!`

#### Scenario: Copy keeps the Markdown
- **WHEN** the agent's last message is `Run **cargo test** first` and the user runs `Copy Last Agent Message`
- **THEN** the clipboard holds `Run **cargo test** first`, asterisks included

#### Scenario: The button shows without the pointer
- **WHEN** the agent's message `Hello!` is shown and the pointer is outside the zone
- **THEN** a copy button shows under the message

### Requirement: Pending permission rows look dangerous
While a permission request is pending, its row SHALL be drawn as a destructive item: a warning icon as its media, a background tinted with the zone's destructive colour, a border in that colour, its allow options as destructive buttons and its reject options as outline buttons. Once answered or cancelled, the row SHALL be one line in the conversation's plain style, as a tool call's line: a shield icon, the request's title, and the chosen option or that it was cancelled.

#### Scenario: A pending request
- **WHEN** the agent asks `Run cargo test?` with options `Allow once` and `Reject`
- **THEN** the row shows a warning icon, a destructive border and tinted background, `Allow once` as a destructive button and `Reject` as an outline button

#### Scenario: Answered
- **WHEN** the user chooses `Reject` on that row
- **THEN** the row is one line reading `Run cargo test?` and `Reject`, with no warning icon, tint or destructive border

### Requirement: Session options under the prompt input
An agent zone SHALL show its session's options in the prompt input's bottom row, in the order mode, model, thinking level, model configuration, then the agent's others: an option with choices as a small button reading its current choice's name, with a chevron; an on/off option as a small toggle reading its name, pressed while it is on. It SHALL follow the session's options as they change, and SHALL show none when the session has none. The buttons SHALL NOT be keyboard stops.

#### Scenario: Shown
- **WHEN** the session's options are a model `Opus`, a mode `Auto` and a thinking level `Medium`
- **THEN** the prompt input's bottom row shows buttons reading `Auto`, `Opus` and `Medium`, in that order

#### Scenario: Follows the agent
- **WHEN** the agent reports the mode `Plan` current
- **THEN** the zone shows `Plan` in place of `Auto`

#### Scenario: No options
- **WHEN** the agent offers no options
- **THEN** the prompt input's bottom row shows no option buttons

### Requirement: Choosing a session option
A pointer press on an option's button SHALL open a menu anchored to it listing that option's choices, grouped as the agent grouped them, with the current one marked, and choosing one SHALL ask the server to set it; a press on an on/off option SHALL ask for the other value. The `agent_options` action SHALL list every option with its current value and lead to the same choices.

#### Scenario: Pick a model with the pointer
- **WHEN** the user presses `Opus` in the prompt input and chooses `Sonnet` from the menu that opens under it
- **THEN** the agent is asked for `Sonnet`, and once it confirms the button reads `Sonnet`

#### Scenario: From the keyboard
- **WHEN** the user runs Agent Options… from the command palette, chooses the mode option, and chooses `Plan`
- **THEN** the agent is asked for `Plan`

#### Scenario: A toggle
- **WHEN** the session's `Fast mode` is off and the user presses its toggle, which isn't pressed, in the prompt input
- **THEN** the agent is asked to turn `Fast mode` on, and once it confirms the toggle is pressed

### Requirement: Context usage under the prompt input
An agent zone whose conversation has a usage SHALL show it in the prompt input's bottom row, after its options, as a small button reading the share of the window used, rounded down, and `context`; resting the pointer on it SHALL show a card with `Context`, the tokens used and the window's size, shortened, and a bar of the share. It SHALL follow the usage, keep it while the agent is stopped, and show nothing without one. A press SHALL change nothing, and it SHALL NOT be a keyboard stop.

#### Scenario: Shown
- **WHEN** the conversation's usage is 29754 tokens of 400000
- **THEN** the prompt input's bottom row shows `7% context` after its options, and resting the pointer on it shows `Context`, `29.8k / 400k` and a bar 7% full

#### Scenario: Follows the agent
- **WHEN** the agent then reports 52000 tokens of 400000
- **THEN** the zone shows `13% context`

#### Scenario: No usage
- **WHEN** the agent has sent no usage
- **THEN** nothing about usage shows in the prompt input

#### Scenario: No window size
- **WHEN** the conversation's usage is 9449 tokens of a window of size 0
- **THEN** the zone shows `9.4k context`, and its card shows no bar

#### Scenario: Not a stop
- **WHEN** the prompt input has focus and the user presses tab
- **THEN** focus doesn't land on the usage

### Requirement: The session's cost under the prompt input
An agent zone whose conversation has a cost SHALL show it as the last row of the context usage's card, `Cost` and the amount; with no usage, the context usage's button SHALL read the amount alone and its card hold only what else it has: US dollars as `$` and the amount rounded to the cent, a positive amount under half a cent as `<$0.01`, and any other currency as the amount to two decimals and the currency's code. The cost SHALL NOT change whether the usage is marked nearly full.

#### Scenario: Beside the usage
- **WHEN** the conversation's usage is 43983 tokens of 1000000 and its cost 0.2040919 USD
- **THEN** the zone shows `4% context`, and resting the pointer on it shows a card ending in `Cost` and `$0.20`

#### Scenario: Alone
- **WHEN** the conversation has a cost of 0.25 USD and no usage
- **THEN** the zone shows `$0.25`

#### Scenario: Another currency
- **WHEN** the conversation's cost is 0.2 EUR and it has no usage
- **THEN** the zone shows `0.20 EUR`

### Requirement: A nearly full context window is marked
The context usage's button SHALL be drawn in the theme's warning colour once 80% or more of the window is used, or while the account's limit nearest its end is marked, and as the option buttons are otherwise or when the window's size is 0 and no limit is marked.

#### Scenario: Nearly full
- **WHEN** the conversation's usage is 340000 tokens of 400000
- **THEN** the zone shows `85% context` in the warning colour

#### Scenario: Just under
- **WHEN** the conversation's usage is 319999 tokens of 400000
- **THEN** the zone shows `79% context`, drawn as the option buttons are

#### Scenario: A limit near its end
- **WHEN** the conversation's usage is 29754 tokens of 400000 and the account's `seven_day` window is at 0.85
- **THEN** the zone shows `7% context` in the warning colour

### Requirement: The plan above the prompt input
While its session has a plan, an agent zone SHALL show it between the conversation and the prompt input, in view as the conversation scrolls. Closed, a checklist plan SHALL be one line: `Plan: ` and the text of the item in progress, else of the first pending one (`Plan` alone with neither), and `D of T done`. A Markdown plan's line SHALL be its first heading, else its first line. It SHALL follow the plan as the agent changes it, and go when the session has no plan.

#### Scenario: Shown while working
- **WHEN** the agent reports a plan of seven items with three completed and `Run the tests` in progress
- **THEN** a line above the prompt input reads `Plan: Run the tests` and `3 of 7 done`

#### Scenario: Stays in view
- **WHEN** the agent then streams a reply longer than the zone
- **THEN** the plan's line is still in view above the prompt input

#### Scenario: Follows the agent
- **WHEN** the agent reports `Run the tests` completed and `Fix the lint` in progress
- **THEN** the line reads `Plan: Fix the lint` and `4 of 7 done`

#### Scenario: No plan
- **WHEN** the session has no plan
- **THEN** nothing shows between the conversation and the prompt input for one

### Requirement: The account's limits under the prompt input
An agent zone whose conversation holds Claude's `_claude/rateLimit` with a window it can show SHALL show each such window as a section of the context usage's card, after the context's counts and before the cost: `5h` for `five_hour`, `Week` for `seven_day`, else the name as sent, then the share used rounded down and `resets` with the time to its reset, over a bar of the share, the window nearest its limit first. It SHALL follow the conversation and stay while the agent is stopped.

#### Scenario: Shown
- **WHEN** the conversation's usage is 29754 tokens of 400000, its cost 0.20 USD, and `_claude/rateLimit` holds `five_hour` at 0.17 resetting in 3 hours 20 minutes and `seven_day` at 0.81 resetting in 2 days 5 hours
- **THEN** the zone shows `7% context`, and its card shows the context's counts, then `Week 81% · resets 2d` and `5h 17% · resets 3h`, each over a bar, then `Cost` and `$0.20`

#### Scenario: The nearer window changes
- **WHEN** the agent then sends `_claude/rateLimit` with `five_hour` at 0.92 resetting in 40 minutes and `seven_day` at 0.85
- **THEN** the card's first limit section reads `5h 92% · resets 40m`

#### Scenario: No usage or cost
- **WHEN** the conversation holds `_claude/rateLimit` with `seven_day` at 0.5 resetting in 3 days, and no usage or cost
- **THEN** the zone shows `Week 50%`, and its card `Week 50% · resets 3d`

#### Scenario: No limits
- **WHEN** the agent has sent no `_claude/rateLimit`
- **THEN** the card shows no limit section

### Requirement: A limit near its end is marked
A limit section SHALL be drawn in the theme's warning colour when its window's status is other than `allowed` or 80% or more of it is used, and muted otherwise; the context usage's button SHALL be in the warning colour while the window nearest its limit is. The context's counts and each window SHALL each follow their own rule.

#### Scenario: Claude warns
- **WHEN** the shown window is `seven_day` at 0.77 with status `allowed_warning`
- **THEN** its section `Week 77% · resets …` is in the warning colour, and so is the context usage's button

#### Scenario: Nearly used
- **WHEN** the shown window is `five_hour` at 0.8 with status `allowed`
- **THEN** `5h 80% · resets …` is in the warning colour

#### Scenario: Apart from the context
- **WHEN** the conversation's usage is 29754 tokens of 400000 and the shown window warns
- **THEN** the card's `29.8k / 400k` stays as it is, and only the limit's section is in the warning colour

### Requirement: A reached limit says so
When a window's status is `rejected`, its section SHALL show its name and `limit reached` in place of its share, with its reset, in the warning colour, and its bar full.

#### Scenario: Reached
- **WHEN** the shown window is `five_hour` at 1.0 with status `rejected`, resetting in 2 hours 10 minutes
- **THEN** the card shows `5h limit reached · resets 2h` in the warning colour

### Requirement: Choosing a login method
When the agent needs a login and offers methods, the zone's login row SHALL list them as one single-choice group, a row per method in the agent's order, each its name with its description as plain text under it; a method Brindle can't run SHALL be a disabled row with why as its description. Nothing SHALL be chosen or focused for the user. A `Log in` button SHALL follow the group, available once a method is chosen, and pressing it SHALL start the chosen method's login. The row SHALL NOT time out.

#### Scenario: Two methods
- **WHEN** the fake ACP agent offers `Log in with Google` and `API Key` (described `Use an API key`) and answers `session/new` with an authentication error
- **THEN** the zone shows a row `Log in with Google`, then a row `API Key` with `Use an API key`, neither chosen, a `Log in` button that isn't available, and the prompt input keeps keyboard focus

#### Scenario: Chosen from the keyboard
- **WHEN** the login row shows and the user presses tab until the group has focus, which puts it on `Log in with Google`, presses space, then tab and enter
- **THEN** the agent receives `authenticate` for that method, and the zone says it is logging in with `Log in with Google`

#### Scenario: A withheld method
- **WHEN** the agent offers a terminal method Brindle withholds and an agent method
- **THEN** the terminal method's row is disabled with the reason under its name, and the arrows pass over it

#### Scenario: Description with backticks
- **WHEN** a method's description is ``Run `claude /login` in the terminal``
- **THEN** the row shows that text with its backticks, unformatted

### Requirement: Logging in from the zone
While a login runs, the zone's login row SHALL show a spinner and say the agent is logging in, naming the method, keep the conversation readable and the prompt input unavailable, and offer a "Cancel login" button. When the login succeeds the zone SHALL become usable again without being reopened; when it fails, the zone SHALL show the agent's error and the methods again, none chosen.

#### Scenario: Login succeeds
- **WHEN** the user chooses a method and the fake ACP agent answers `authenticate` and `session/new` successfully
- **THEN** the login row is gone, the prompt input takes prompts, and the zone's status is no longer `error`

#### Scenario: Login fails
- **WHEN** the user chooses a method and the agent answers `authenticate` with an error whose message is `browser login timed out`
- **THEN** the zone says the agent needs a login, shows `browser login timed out`, and shows the methods again

### Requirement: Cancelling a login
The "Cancel login" button SHALL cancel the running login and bring back the methods, none chosen, with the message the zone showed before. Closing the zone SHALL always be possible while a login runs, and SHALL end the agent.

#### Scenario: Cancel
- **WHEN** a login is running and the user presses "Cancel login"
- **THEN** the zone shows the methods again, and a later answer from the agent to that login changes nothing

#### Scenario: Close while logging in
- **WHEN** a login is running and the user presses ctrl-shift-x
- **THEN** the zone closes without asking, and its agent ends

### Requirement: Keyboard path through an agent zone
An agent zone SHALL be operable from the keyboard alone. Tab and shift-tab SHALL move focus among the prompt input, the queue row's buttons while it shows, the login row's method group and its `Log in` button, or its "Cancel login" button while a login runs, the buttons of pending permission rows, and the stop button while a turn runs, in that order and wrapping, and SHALL NOT leave the zone. Keyboard focus SHALL go to the prompt input when the zone is focused.

#### Scenario: Back to the prompt
- **WHEN** focus is on a permission row's last button and the user presses tab with no turn's stop button shown
- **THEN** focus is on the prompt input

#### Scenario: To the login row
- **WHEN** the login row shows two methods, nothing is queued, and focus is on the prompt input
- **THEN** tab puts focus on the group's first method, and tab again on `Log in`

### Requirement: The prompt's reason line fits its zone
An agent zone's reason (why the prompt is disabled, such as `connecting to the terminal server`) SHALL show at the start of the prompt input's bottom row, before the reason's buttons, and SHALL wrap at the zone's width, in a zone of any width the tab allows and from the first frame after a split; the row's other parts SHALL go to a line of their own when they don't fit beside it.

#### Scenario: Connecting after a split
- **WHEN** an agent zone is split and the new agent zone shows `connecting to the terminal server` in its prompt input's bottom row
- **THEN** the text reads across the zone on as few lines as the zone's width allows, not one letter or one word per line

### Requirement: Tool call details
An open tool call row SHALL show its detail below its line: the whole title, when it has more than one line, in the code font and labelled `command` for an `execute` call and `title` otherwise; then the tool call's content items in the agent's order; then its locations as nested lines, each a path and its line. Raw input and raw result SHALL be shown, as text, only without content items. A text item SHALL be rendered as agent messages are, except in a review row. Where content was left out, the detail SHALL say how much.

#### Scenario: Raw input as the fallback
- **WHEN** a tool call has no content and a raw input holding a patch as text
- **THEN** its open row shows that text

#### Scenario: Raw input hidden beside content
- **WHEN** a tool call has a file change and a raw input
- **THEN** its open row shows the file change and not the raw input

#### Scenario: A cut diff says so
- **WHEN** a file change kept its first lines and counts 400 more
- **THEN** its detail ends with a line saying 400 more lines aren't shown

#### Scenario: The whole command
- **WHEN** the user opens the row of an `execute` tool call whose title is an 11-line command and whose content is a command output with no command line
- **THEN** the detail shows the 11 lines as the agent sent them, labelled `command`, above the output

### Requirement: Diffs in the conversation
A file change SHALL be shown with its operation and path, the path it came from for a move or copy, and its hunks' lines in the terminal's font family, each line with a sign (none for context, `+` for added, `−` for removed) and one line number (the new file's, a removed line's the old file's), added lines on the muted colour and removed lines on a tint of the destructive colour. A file change with no hunks SHALL show its operation and path alone.

#### Scenario: A modified file
- **WHEN** an open tool call row holds a `modify` of `/p/main.rs` with one removed and one added line among context
- **THEN** the row shows `/p/main.rs`, the removed line with `−`, the added line with `+`, and the context lines with no sign, each with its line number

#### Scenario: A change with no lines
- **WHEN** a tool call holds a `modify` of `/p/a.rs` with no hunks
- **THEN** its detail shows that `/p/a.rs` was modified, and no lines

### Requirement: The choosing screen
An agent zone whose agent is choosing SHALL show, in the conversation's place, an empty state: an icon, `Choose a conversation`, the reason it holds (that a conversation is to be chosen or a new one started, or why not), and Conversations…, which opens the list for the zone, and New conversation, which starts one in the zone. An agent that can't list SHALL be offered New conversation alone, with that reason. The buttons SHALL be the zone's stops right after the prompt input.

#### Scenario: Choose from the screen
- **WHEN** a zone is choosing and the user presses Conversations… and chooses a conversation
- **THEN** the zone shows that conversation, and its prompt input takes a prompt once the agent is ready

#### Scenario: A new conversation
- **WHEN** a zone is choosing and the user presses New conversation
- **THEN** the agent starts a new conversation in the zone, as a newly opened agent zone has

#### Scenario: The list dismissed
- **WHEN** a choosing zone's list is closed with escape
- **THEN** the zone is still choosing, with both buttons

#### Scenario: Keyboard
- **WHEN** a zone is choosing and the user presses tab from its prompt input
- **THEN** focus reaches Conversations… and then New conversation

### Requirement: Attachments in the conversation
A user message SHALL list its attachments under its text, each as an attachment: a link with its name and its path, a text attachment with its name and size, an image with its name, type and size. They SHALL add no keyboard stop. A waiting or held prompt's row SHALL say how many attachments it has.

#### Scenario: Shown with the message
- **WHEN** the user sends `why?` with a text attachment `cargo test` and a link to `src/main.rs`
- **THEN** the user message shows `why?`, an attachment `cargo test` with its size, and `src/main.rs`

### Requirement: Opening a text attachment
A pointer press on a text attachment SHALL open a sheet over the zone, titled with its name, and fetch its text from the server, showing it in the sheet in the terminal's font family; until it arrives the sheet SHALL show that it is loading. Escape, its close button, a press outside it or a second press on the attachment SHALL close it, focus going to the attachment's row, which the press focused. When the server no longer keeps the text, the sheet SHALL say so. An agent zone SHALL hold the text of the open attachment only.

#### Scenario: Opened
- **WHEN** the user presses the `cargo test` attachment
- **THEN** a sheet titled `cargo test` shows it is loading, then the attached output

#### Scenario: Closed with escape
- **WHEN** that sheet is open and the user presses escape
- **THEN** the sheet closes, and the attachment's row has keyboard focus

#### Scenario: After a relaunch
- **WHEN** Brindle is quit and launched again, and the user opens the same attachment in the restored zone
- **THEN** the same output shows

#### Scenario: No longer kept
- **WHEN** the server can't read the attachment's text any more and the user presses it
- **THEN** the sheet says the text is no longer kept

#### Scenario: A queued prompt
- **WHEN** a prompt with two attachments waits in the queue
- **THEN** its row above the prompt input says it has 2 attachments

### Requirement: Opening an image in the conversation
In the conversation an image attachment SHALL show its name, type and size. A pointer press SHALL open a sheet, as for a text attachment, and fetch the image, showing how much has arrived, then the image, scaled whole into the sheet. When the server no longer keeps the image, or its bytes can't be drawn, the sheet SHALL say so. An agent zone SHALL hold only the image of the open attachment, and SHALL draw only images the user attached.

#### Scenario: Opened
- **WHEN** the user presses the attachment of an image they sent
- **THEN** a sheet shows the image arriving, then the image

#### Scenario: After a relaunch
- **WHEN** Brindle is quit and launched again, and the user opens the same attachment in the restored zone
- **THEN** the same image shows

#### Scenario: An agent's image is not drawn
- **WHEN** an agent's message holds a Markdown image
- **THEN** it is named, as before, and never fetched or drawn

### Requirement: Opening a long text attachment
Opening a text attachment longer than 256 KiB SHALL fetch and show its first 256 KiB in the sheet, with a line saying how long the whole is.

#### Scenario: A 3 MiB log
- **WHEN** the user opens a 3 MiB text attachment
- **THEN** its sheet shows the first 256 KiB, with a line saying the attachment is 3 MiB

## ADDED Requirements

### Requirement: The context usage's button without a usage
With neither a usage nor a cost, while the account's limits show, the context usage's button SHALL read the nearest window's name and share, as `Week 50%`. The limits SHALL take no press or focus.

#### Scenario: Limits alone
- **WHEN** the conversation holds `_claude/rateLimit` with `seven_day` at 0.5 resetting in 3 days, and no usage or cost
- **THEN** the button reads `Week 50%`

### Requirement: The login methods from the keyboard
The login row's method group SHALL be one keyboard stop: up and down SHALL move to and choose the previous or next enabled method, wrapping, and space SHALL choose the focused one.

#### Scenario: Down from the first
- **WHEN** the group has focus on `Log in with Google`, followed by `API Key`, and the user presses down
- **THEN** `API Key` is chosen and has focus

### Requirement: What isn't a keyboard stop in an agent zone
Conversation lines, copy buttons, attachments, option buttons, the add button, the context usage and the plan SHALL NOT be keyboard stops; each has an action or a press instead.

#### Scenario: Tab from the prompt
- **WHEN** the prompt input has focus, nothing is queued, pending or running, and the user presses tab
- **THEN** focus stays on the prompt input

### Requirement: A long tool detail
A file change SHALL show its first 16 lines and a command output its last 16; one with more SHALL end in a `Show all` button, which opens a sheet over the zone holding the whole item. Escape, its close button or a press outside it SHALL close the sheet, focus going back where it was.

#### Scenario: A long output
- **WHEN** an open tool call row holds a command output of 40 lines
- **THEN** its detail shows the last 16 lines and `Show all`, and pressing `Show all` opens a sheet holding all 40 lines

#### Scenario: Closing the sheet
- **WHEN** that sheet is open and the user presses escape
- **THEN** the sheet closes and the prompt input has keyboard focus

### Requirement: One attachment open at a time
An agent zone SHALL show one attachment's sheet at a time: a press on another attachment while one is open SHALL open that one instead.

#### Scenario: Another attachment
- **WHEN** the `cargo test` attachment's sheet is open and the user presses the `main.rs` attachment
- **THEN** the sheet shows `main.rs`

### Requirement: Notices in the conversation
A notice SHALL be one muted, small line in the conversation with an icon for its level: `info` for information, `triangle-alert` for a warning, and `circle-alert` for an error, an error's line in the destructive colour. A notice SHALL take no focus.

#### Scenario: An error notice
- **WHEN** the agent's turn fails and the zone adds an error notice
- **THEN** its line shows the `circle-alert` icon and is in the destructive colour

#### Scenario: Information
- **WHEN** the zone adds a notice that the conversation continues an earlier one
- **THEN** its line shows the `info` icon, muted

### Requirement: Lines above the conversation
The reconnecting banner and a profile's or an endpoint's notes SHALL each show above the conversation as an alert with no title, its text as the description, in the default colours.

#### Scenario: Reconnecting
- **WHEN** an agent zone's endpoint link is down
- **THEN** an alert above the conversation says the zone is reconnecting

### Requirement: A failed fetch of earlier messages is pressable
When fetching earlier entries failed, the "Earlier messages" item SHALL read that the earlier messages couldn't be loaded and why, as a link-style button in the destructive colour that asks again when pressed, and SHALL take no focus.

#### Scenario: Pressed after a failure
- **WHEN** the item says the earlier messages couldn't be loaded, and the user presses it
- **THEN** the zone asks for the earlier entries again, and the item shows its spinner

### Requirement: A tool call's status on its line
A tool call's line SHALL show its status: pending dimmed; in progress with its title shimmering while the turn works, and dimmed otherwise; completed plain; and failed, or completed with its last command output exiting non-zero or by a signal, in the destructive colour.

#### Scenario: Pending, then completed
- **WHEN** the agent reports tool call `Read main.rs` as pending, then as completed
- **THEN** its line is dimmed, then plain

#### Scenario: A command that failed
- **WHEN** a tool call's command output ends with exit status 1 and the call completes
- **THEN** its line is drawn in the destructive colour, with no badge

### Requirement: The prompt input's add button
An agent zone's prompt input SHALL show an add button at the start of its bottom row. A pointer press on it SHALL open a menu anchored to it holding Attach File… and Paste Image, each running that action for the zone as the command palette does. The button SHALL NOT be a keyboard stop, and a press on it SHALL leave keyboard focus in the prompt input once the menu closes.

#### Scenario: Attach a file from the menu
- **WHEN** the user presses the add button and chooses Attach File…
- **THEN** Attach File… runs for that zone, as if run from the command palette

#### Scenario: Tab passes over it
- **WHEN** the prompt input has focus and the user presses tab
- **THEN** focus doesn't land on the add button
