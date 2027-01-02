## MODIFIED Requirements

### Requirement: Agent zone status
An agent zone SHALL have one status: `working` (starting, logging in, a turn or the agent's own turn running), `blocked` (a permission, a subagent's included, a question, or a link request waiting, during a login too), `done` (a turn, the agent's own included, ended normally), `error` (a turn refused, limited, or failed; the agent needs a login, failed, or exited), or `idle` (a turn cancelled or stopped included). The zone header's and tab's dots SHALL show it as a program status.

#### Scenario: Blocked in a background tab
- **WHEN** an agent in a background tab asks permission
- **THEN** that tab shows the yellow status dot

#### Scenario: A question in a background tab
- **WHEN** an agent in a background tab asks a question
- **THEN** that tab shows the yellow status dot

#### Scenario: A subagent asks in a background tab
- **WHEN** the turn of an agent in a background tab has ended, and its subagent `Explore` asks permission
- **THEN** that tab shows the yellow status dot, and a notification names `Explore` and what it asks

#### Scenario: Refusal is an error
- **WHEN** an agent ends a turn with the stop reason `refusal`
- **THEN** the zone's status is `error`

#### Scenario: Logging in is working
- **WHEN** the user chooses a login method and the agent hasn't answered yet
- **THEN** the zone's status is `working`

#### Scenario: The agent's own turn
- **WHEN** the agent runs a turn of its own after a late answer, then reports itself idle
- **THEN** the zone's status is `working`, then `done`

#### Scenario: A page to open during a login
- **WHEN** a login runs in a background tab and the agent asks to open a page for it
- **THEN** that tab shows the yellow status dot until the request is answered

## ADDED Requirements

### Requirement: Link request cards
A waiting link request SHALL be shown as a card in the place a question's card would have: the agent's message as its title, a line saying that the agent asks to open the page in the browser, the site, the whole address, and the buttons `Cancel`, `Copy link`, and `Open link`. The address SHALL be shown whole, wrapped and never cut. Brindle SHALL NOT open or load the address before `Open link` is pressed.

#### Scenario: The card
- **WHEN** the agent asks to open `https://mcp.example.com/authorize?state=abc` with the message `Authenticate with MCP server example`
- **THEN** the card shows that message, `mcp.example.com`, the whole address, and the three buttons, and no page is opened

### Requirement: Answering a link request
`Open link` SHALL answer the request and, once the server has taken the answer, open the address with the opener links use. When the server refuses the answer, no page SHALL be opened. `Cancel` SHALL decline it. `Copy link` SHALL put the address on the clipboard and answer nothing. When the opener fails, the window's notice line SHALL say so without the address, and the request SHALL stay opened.

#### Scenario: Open link
- **WHEN** a link request waits and the user presses `Open link`
- **THEN** the agent receives `accept`, and the opener is given the address once

#### Scenario: Copy link
- **WHEN** a link request waits and the user presses `Copy link`
- **THEN** the clipboard holds the address, the agent receives nothing, and the card stays

#### Scenario: Withdrawn as it is pressed
- **WHEN** the agent withdraws a link request just before the user's `Open link` reaches the server
- **THEN** no page is opened, and the row reads `No longer needed`

#### Scenario: The opener fails
- **WHEN** the user presses `Open link` and the opener can't run
- **THEN** the notice line says that the link couldn't be opened, and the row offers `Open again` and `Copy link`

### Requirement: A link request's row
An opened link request SHALL be one row: the message in full, the site, that it was opened and the agent hasn't said it finished, and the buttons `Open again` and `Copy link`, neither of which SHALL send the agent anything. An ended one SHALL be a row of the message, the site, and `Finished`, `Declined`, `Cancelled`, `No longer needed`, or, when the agent never said it finished, `Opened`, with no buttons. No row SHALL say that a sign-in worked.

#### Scenario: Waiting for the agent
- **WHEN** the user has pressed `Open link` for `mcp.example.com`
- **THEN** the row reads `mcp.example.com · Opened, waiting for the agent to finish`, and the prompt input takes prompts as usual

#### Scenario: Finished
- **WHEN** the agent then says the request is complete
- **THEN** the row reads `mcp.example.com · Finished` and has no buttons

#### Scenario: Open again
- **WHEN** the user presses `Open again` on an opened request's row
- **THEN** the opener is given the address again, and the agent receives nothing

### Requirement: Warnings on a link request card
The card SHALL warn when a part of the site's name starts with `xn--`, saying that the name can look like another site's. In a zone whose agent runs on a remote, it SHALL warn when the address, or the callback its `redirect_uri` names, is on `localhost` or another loopback address, naming the port and the remote and saying that this machine may not reach it. `Open link` SHALL stay available with either warning.

#### Scenario: A callback on a remote
- **WHEN** an agent on the remote `A8` asks to open an address whose `redirect_uri` is `http://localhost:33418/callback`
- **THEN** the card warns that the page sends the browser to `localhost:33418` on `A8`, and `Open link` can be pressed

#### Scenario: The same on this machine
- **WHEN** an agent on this machine asks to open the same address
- **THEN** the card shows no warning

#### Scenario: A lookalike name
- **WHEN** the agent asks to open `https://xn--pple-43d.com/`
- **THEN** the card warns about the address's name

### Requirement: Link requests in the zone
A waiting link request SHALL count as a waiting question for its step group, the group's title, the prompt input's placeholder and queue row, and keeping a focused control in view. The zone's dump SHALL name a link request's site and state, and SHALL NOT hold its address.

#### Scenario: A message while it waits
- **WHEN** a link request waits during a turn, nothing is queued, and the user sends `use sqlite`
- **THEN** `use sqlite` is queued, and the queue row says it waits for the answer

#### Scenario: The dump
- **WHEN** a link request for `https://example.com/login?state=abc` waits and the dump is taken
- **THEN** it holds `example.com` and doesn't hold `state=abc`

### Requirement: The keys of a link request
A link request card's buttons SHALL be keyboard stops where a question card's controls are, in the order `Open link`, `Copy link`, `Cancel`, and an opened row's buttons SHALL be stops too. Escape in the card SHALL move focus to the prompt input and answer nothing. A new card SHALL NOT take focus.

#### Scenario: From the keyboard
- **WHEN** a link request waits, nothing is queued, focus is on the prompt input, and the user presses tab and then enter
- **THEN** `Open link` is pressed

#### Scenario: Escape
- **WHEN** focus is on `Copy link` and the user presses escape
- **THEN** focus is on the prompt input, and the request still waits
