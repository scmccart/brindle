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
An agent zone SHALL show its session's options in the prompt input's bottom row as small buttons reading their current values, each with a chevron: for an option with choices the current choice's name, for an on/off option its name and `on` or `off`, in the order mode, model, thinking level, model configuration, then the agent's others. It SHALL follow the session's options as they change, and SHALL show none when the session has none. The buttons SHALL NOT be keyboard stops.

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
- **WHEN** the user presses `Fast mode off` in the prompt input
- **THEN** the agent is asked to turn `Fast mode` on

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
An agent zone whose conversation has a cost SHALL show it on the context usage's button after the share, separated by ` · `, or alone on the button, opening no card, when there is no usage: US dollars as `$` and the amount rounded to the cent, a positive amount under half a cent as `<$0.01`, and any other currency as the amount to two decimals and the currency's code. The cost SHALL NOT change whether the usage is marked nearly full.

#### Scenario: Beside the usage
- **WHEN** the conversation's usage is 43983 tokens of 1000000 and its cost 0.2040919 USD
- **THEN** the zone shows `4% context · $0.20`

#### Scenario: Alone
- **WHEN** the conversation has a cost of 0.25 USD and no usage
- **THEN** the zone shows `$0.25`

#### Scenario: Another currency
- **WHEN** the conversation's cost is 0.2 EUR and it has no usage
- **THEN** the zone shows `0.20 EUR`

### Requirement: A nearly full context window is marked
The context usage's button SHALL be drawn in the theme's warning colour once 80% or more of the window is used, and as the option buttons are below that or when the window's size is 0.

#### Scenario: Nearly full
- **WHEN** the conversation's usage is 340000 tokens of 400000
- **THEN** the zone shows `85% context` in the warning colour

#### Scenario: Just under
- **WHEN** the conversation's usage is 319999 tokens of 400000
- **THEN** the zone shows `79% context`, drawn as the option buttons are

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

## ADDED Requirements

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
