# Spec Delta

## ADDED Requirements

### Requirement: A failure record's actions are keyboard stops
The action buttons of a failure record SHALL be on the zone's keyboard path, after the buttons of pending permission rows and before the stop button, in the agent's order.

#### Scenario: To a failure's actions
- **WHEN** the newest failure record offers `Retry`, no turn runs, nothing is queued, no permission waits, no predicted prompt's button shows, and focus is on the prompt input
- **THEN** tab puts focus on `Retry`

### Requirement: The predicted prompt's button is a keyboard stop
The predicted prompt's button SHALL be on the zone's keyboard path right after the prompt input, before the queue row's buttons, while it shows. Enter or space on it SHALL send it as a press does. The prompt input's placeholder SHALL stay its usual one.

#### Scenario: Tab to the prediction
- **WHEN** the predicted prompt's button `Run the tests` shows and focus is on the prompt input
- **THEN** tab puts focus on the button, and enter then sends `Run the tests` as a prompt

#### Scenario: Back from the prediction
- **WHEN** focus is on the predicted prompt's button and the user presses shift-tab
- **THEN** focus is on the prompt input

### Requirement: Failure records in the conversation
A failure record SHALL be drawn at its place in the conversation as an alert: an error in the destructive variant with the `circle-alert` icon, a warning in the default variant with the `triangle-alert` icon, its title as the alert's title and its details, when it has them, as its description. A later revision SHALL redraw it in place. It SHALL be drawn at every transcript verbosity.

#### Scenario: A usage limit
- **WHEN** the agent reports an error record titled `You've hit your usage limit`
- **THEN** the conversation shows a destructive alert with that title at the record's place

#### Scenario: A retry becomes an error
- **WHEN** a warning record `Retrying Claude, attempt 2 of 10.` is shown and its next revision is an error titled `Claude is overloaded`
- **THEN** the same alert, at the same place, is now destructive and reads `Claude is overloaded`

#### Scenario: Quiet transcript
- **WHEN** `[agent] transcript = "quiet"` and the agent reports a warning record
- **THEN** its alert is drawn

### Requirement: A failure record's actions
While no turn runs and the agent is ready, the conversation's newest failure record SHALL show a button per action it offers, in the agent's order: `Retry` asks the server to send the failed turn's prompt again, and `New conversation` does what the zone's New conversation button does. A login action, an older record and any record while a turn runs SHALL show no button. A refused retry SHALL show its reason on the notice line.

#### Scenario: Retry
- **WHEN** a turn failed with a record offering `retry` and the user presses `Retry`
- **THEN** the conversation shows the failed turn's prompt again as a new user message, and the turn works

#### Scenario: An older record
- **WHEN** two failure records offering `retry` are in the conversation
- **THEN** only the newer shows `Retry`

#### Scenario: Login isn't offered
- **WHEN** a record offers `login` and `retry`
- **THEN** its alert shows `Retry` alone

### Requirement: Compactions in the conversation
A compaction SHALL be one separator marker line at its place: `Compacting conversation…` with a spinner while it runs; `Conversation compacted` and what the agent said of it (a trigger other than manual, tokens before and after, duration, each left out when unknown) once done; `Compaction failed:` and the error, in the destructive tone; or `Compaction cancelled`. With a summary, a press on the line SHALL open it in the zone's sheet.

#### Scenario: Done
- **WHEN** an automatic compaction finished from 180000 to 42000 tokens in 5.3 seconds
- **THEN** its line reads `Conversation compacted · automatic · 180k → 42k tokens · 5.3 s`

#### Scenario: Running
- **WHEN** a compaction is in progress
- **THEN** its line reads `Compacting conversation…` with a spinner

#### Scenario: The summary
- **WHEN** the user presses a completed compaction's line that has a summary
- **THEN** the zone's sheet opens showing the summary

### Requirement: The predicted prompt in the prompt input
While no turn runs, the agent is ready, nothing is queued or held, and the agent has predicted a next prompt, the zone SHALL show the prediction above the prompt input as a small outline button reading it on one line. A press SHALL send the whole prediction as a prompt, leaving the prompt input's text and attachments as they are. With `[agent] prompt_suggestions` off, no button SHALL show.

#### Scenario: After a turn
- **WHEN** a turn ends and the agent predicts `Run the tests`
- **THEN** a button reading `Run the tests` shows above the prompt input

#### Scenario: One press sends it
- **WHEN** that button shows, the prompt input holds `draft`, and the user presses the button
- **THEN** the agent receives `Run the tests` as a prompt, the button goes, and the prompt input still holds `draft`

#### Scenario: While a turn runs
- **WHEN** the session holds a prediction and a turn is working
- **THEN** no predicted prompt's button shows

### Requirement: A permission request's reason
When the agent gives a permission request a description, the pending request SHALL show it as its description, before the tool call's summary when the call has one, the two joined by ` · `.

#### Scenario: A reason and a summary
- **WHEN** the agent asks to run `npm test` with the description `Reason: Needed to verify the change.` for a call whose summary is `exit 1`
- **THEN** the pending request reads `npm test`, with the description `Reason: Needed to verify the change. · exit 1`

#### Scenario: The plan approval's title
- **WHEN** the agent asks to approve a plan with the title `Ready to code?`
- **THEN** the pending request's title reads `Ready to code?`

### Requirement: A change that couldn't be shown
A file change the agent sent as a patch that couldn't be read SHALL be shown in its tool call's detail as text saying the change to that file couldn't be shown, and SHALL NOT be shown as an empty file or as a change with no lines.

#### Scenario: A bad patch
- **WHEN** the agent's edit of `src/a.rs` carries a patch whose counts disagree
- **THEN** the tool call's detail says the change to `src/a.rs` couldn't be shown, and no diff is drawn for it

### Requirement: Tool hints on a tool call's line
A command tool call with a description SHALL show the description as its line's title, its line's description staying the call's summary, and its sheet's header SHALL show the command, in the code font. A command tool call without a description SHALL keep the command as its line's title. An MCP tool call SHALL show the `plug` icon, and a skill's tool call the `sparkles` icon, in place of its kind's icon.

#### Scenario: A described command
- **WHEN** the agent runs `cargo test` described as `Run the tests`, and it exits 0
- **THEN** the line reads `Run the tests` with the description `exit 0`, and the call's sheet is headed `cargo test` in the code font

#### Scenario: A command without a description
- **WHEN** the agent runs `cargo build` with no description, and it exits 0
- **THEN** the line reads `cargo build` with the description `exit 0`

#### Scenario: An MCP call
- **WHEN** the agent calls the MCP tool `create_issue` of server `github`
- **THEN** its line shows the `plug` icon

### Requirement: Skills in the slash command list
When the slash command list holds both commands and skills, it SHALL show them in two groups headed `Commands` and `Skills`, each in the order it would otherwise have. With only one kind, it SHALL show no headings.

#### Scenario: Both kinds
- **WHEN** the agent offers the command `compact` and the skill `review`, and the user types `/`
- **THEN** the list shows `compact` under `Commands` and `review` under `Skills`

#### Scenario: Commands only
- **WHEN** the agent offers only commands
- **THEN** the list shows no headings

### Requirement: Claude's options without a default row
When the agent lists concrete choices for an option and names a recommended one, the option's button SHALL read the current choice and its menu SHALL list the agent's choices with no `Default`.

#### Scenario: Claude's model
- **WHEN** the agent offers the model choices `Opus 5.5`, `Sonnet 5` and `Haiku 4.5`, current `Sonnet 5`, recommending `Sonnet 5`
- **THEN** the model button reads `Sonnet 5`, and its menu lists the three with `Sonnet 5` marked

### Requirement: A recommended choice in an option's menu
When the agent names a recommended choice for an option, that choice's item in the option's menu SHALL read `Recommended`, muted, at the item's end after its name. No other item SHALL read it.

#### Scenario: A recommended effort
- **WHEN** the effort option lists `Low`, `Medium` and `High`, current `High`, recommending `Medium`, and the user opens its menu
- **THEN** the `Medium` item reads `Medium` and a muted `Recommended`, and `High` is marked current

### Requirement: A full access mode
While the current mode's kind is full access, the mode option's button SHALL draw its value in the destructive colour, its label staying muted. Any other mode SHALL be drawn as before.

#### Scenario: Bypassing permissions
- **WHEN** the agent's mode option is current at `Bypass Permissions`, whose kind is full access
- **THEN** the mode button reads `Mode` muted and `Bypass Permissions` in the destructive colour

#### Scenario: Back to a standard mode
- **WHEN** the mode then changes to `Accept Edits`, of the standard kind
- **THEN** the mode button's value is drawn in the button's usual colour
