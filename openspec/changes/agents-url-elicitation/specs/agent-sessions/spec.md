## MODIFIED Requirements

### Requirement: The server answers the agent's requests
The server SHALL answer every request the agent sends, once, even when the core restarts or is upgraded between reading it and the agent's next message. A request for a method the server did not offer (file system, terminal when not offered, or any other) SHALL get JSON-RPC error `-32601`. Permission, terminal, and elicitation requests SHALL be answered only as the requirements on each say, those on forms and link requests included. A notification the server does not know SHALL be ignored.

#### Scenario: File read refused
- **WHEN** the agent sends `fs/read_text_file`
- **THEN** it receives error `-32601` for that request id, and the session carries on

#### Scenario: Terminal refused when not offered
- **WHEN** the agent of a session started without terminals allowed sends `terminal/create`
- **THEN** it receives error `-32601` for that request id, nothing is run, and the session carries on

#### Scenario: Unknown notification
- **WHEN** the agent sends a notification `_vendor/ping`
- **THEN** nothing is added to the transcript and the session carries on

#### Scenario: Refused request across a core restart
- **WHEN** the agent sends `fs/read_text_file` with id 7, and the core is killed with SIGKILL right after it answers, before anything else happens in the session
- **THEN** after a new core adopts the session, the agent has received exactly one answer for id 7, error `-32601`

#### Scenario: A form is not refused
- **WHEN** the agent sends `elicitation/create` in form mode for its session
- **THEN** it receives no error, and the request waits as a question in the log

### Requirement: The server offers form elicitation
In every agent session's `initialize` the server SHALL declare `clientCapabilities.elicitation` with `form` and `url` each set to an empty object. The rest of `initialize` SHALL be as without it.

#### Scenario: Initialize declares forms
- **WHEN** a client starts an agent session running the fake ACP agent
- **THEN** the agent receives `initialize` with `clientCapabilities.elicitation` equal to `{"form":{},"url":{}}`

### Requirement: Unoffered elicitations are refused
An elicitation in a mode Brindle doesn't know SHALL get JSON-RPC error `-32602` with a message naming the modes Brindle offers. An elicitation scoped to a request rather than a session SHALL get error `-32601`, except a URL-mode one for the login in progress (see "A login's link request"). An elicitation whose params don't read SHALL get error `-32602`, with a notice. None of those refused SHALL add a question or a link request.

#### Scenario: URL mode
- **WHEN** the agent sends `elicitation/create` with mode `url` for its session and an address Brindle opens
- **THEN** it receives no error, and the request waits as a link request in the log

#### Scenario: An unknown mode
- **WHEN** the agent sends `elicitation/create` with mode `voice` for its session
- **THEN** it receives error `-32602`, and the log holds no question and no link request

#### Scenario: Request-scoped
- **WHEN** the agent sends `elicitation/create` in form mode scoped to a request id
- **THEN** it receives error `-32601`, and the log holds no question

#### Scenario: A URL request for no login
- **WHEN** the agent sends `elicitation/create` in URL mode scoped to a request id that isn't a login in progress
- **THEN** it receives one error `-32601`, and no session's log holds a link request

## ADDED Requirements

### Requirement: Link requests wait for the person's answer
A URL-mode elicitation for the agent's session SHALL be added to the log as a link request and mark the turn blocked, as a form does. The server SHALL answer it `accept` with no content when an attached client opens it, and `decline` when the client declines it. It SHALL otherwise answer it only as "A link request ends" says, never by a timeout. With no client attached it SHALL wait, however long.

#### Scenario: Opened by the client
- **WHEN** the agent asks to open `https://example.com/login` during a turn, and the attached client opens it
- **THEN** the agent receives the action `accept` with no content, the link request is recorded as opened, and the turn is working again

#### Scenario: Declined by the client
- **WHEN** a link request waits and the client declines it
- **THEN** the agent receives the action `decline`, and the link request is recorded as declined

#### Scenario: No client attached
- **WHEN** the agent asks to open a page in a detached session and no client attaches for a minute
- **THEN** the agent has received no answer, and the session is listed as blocked

#### Scenario: The wrong kind of answer
- **WHEN** a client submits values to a waiting link request, or opens a waiting form
- **THEN** it gets an error, the agent receives nothing, and the request still waits

#### Scenario: Opened twice
- **WHEN** a client opens a link request that is already opened
- **THEN** it gets an error, and the agent receives nothing more

### Requirement: An opened link request
An opened link request SHALL NOT block the session. It SHALL stay opened until the agent sends `elicitation/complete` with its elicitation id, which records it as finished, and SHALL have no timeout. Stopping the turn SHALL leave it opened. When the agent exits or is hung up, when the session's ACP handling fails, or when more than 16 are opened (the oldest one then), it SHALL be recorded as unconfirmed. An `elicitation/complete` for an id the session doesn't hold SHALL change nothing.

#### Scenario: Finished
- **WHEN** a link request with elicitation id `e1` is opened and the agent sends `elicitation/complete` for `e1`
- **THEN** it is recorded as finished, and nothing is written to the agent

#### Scenario: Never finished
- **WHEN** a link request is opened, and the agent ends its turn and sends no `elicitation/complete`
- **THEN** the turn ends as usual, the session isn't blocked, and the link request stays opened

#### Scenario: An unknown id
- **WHEN** the agent sends `elicitation/complete` for an id no link request has
- **THEN** the log is unchanged

#### Scenario: The agent exits
- **WHEN** a link request is opened and the agent process exits
- **THEN** it is recorded as unconfirmed

### Requirement: A link request ends
A waiting link request SHALL be answered `cancel` in every case in which a waiting form is, and recorded as a form then is, as cancelled or as withdrawn. The cap of 16 requests waiting SHALL count link requests too. When `elicitation/complete` comes for a waiting link request, it SHALL be recorded as finished and answered `cancel`, once.

#### Scenario: Finished before it was answered
- **WHEN** a link request with elicitation id `e1` waits as request id 9, and the agent sends `elicitation/complete` for `e1` and then `$/cancel_request` for id 9
- **THEN** it is recorded as finished, and the agent receives one answer for id 9, the action `cancel`

#### Scenario: Stopped
- **WHEN** a link request waits and the client cancels the turn
- **THEN** the agent receives the action `cancel` for it, and it is recorded as cancelled

### Requirement: The link request record
A link request SHALL hold its message, its site, its state, the tool call it names when the log holds that call, and its address until it ends. An ended one SHALL NOT keep its address.

#### Scenario: No address kept
- **WHEN** a link request for `https://example.com/login?state=abc` has finished, and a client attaches
- **THEN** its replay holds the site `example.com` and doesn't hold `state=abc`

### Requirement: An elicitation id is used once at a time
A URL-mode elicitation whose elicitation id a link request waiting or opened in the session already has SHALL get JSON-RPC error `-32602`.

#### Scenario: A repeated id
- **WHEN** a link request with elicitation id `e1` waits and the agent sends another with `e1`
- **THEN** the second gets error `-32602`, and the first still waits

### Requirement: Addresses Brindle opens
A link request SHALL be taken only when its address is `https`, or `http` with the host `localhost`, `[::1]`, or an address in `127.0.0.0/8` written as four plain numbers. One with another scheme, a user name or password, a character outside ASCII, a space, a control character, a backslash, a malformed host or port, or more than 8 KiB SHALL be answered `decline` at once, with a notice saying why, and SHALL NOT add a link request. The notice SHALL NOT hold the address.

#### Scenario: Plain http elsewhere
- **WHEN** the agent asks to open `http://example.com/login`
- **THEN** it receives the action `decline`, and the log holds a notice saying that the address isn't secure, and no link request

#### Scenario: Plain http on this machine
- **WHEN** the agent asks to open `http://localhost:8080/login`
- **THEN** the log holds a waiting link request with the site `localhost:8080`

#### Scenario: A name before the host
- **WHEN** the agent asks to open `https://bank.example@evil.example/`
- **THEN** it receives the action `decline`, and no link request is added

#### Scenario: Another scheme
- **WHEN** the agent asks to open `file:///etc/passwd`
- **THEN** it receives the action `decline`, and the log holds a notice naming the scheme `file`

### Requirement: A login's link request
A URL-mode elicitation scoped to the `authenticate` request in progress SHALL be added as a link request and wait as one for the session does. While it waits the session SHALL be listed as `blocked`; otherwise a login in progress is listed as before. When the login is cancelled or ends, one still waiting SHALL be answered `cancel` and recorded as cancelled, and one opened SHALL be recorded as unconfirmed.

#### Scenario: A device code
- **WHEN** a login is in progress, the agent sends a URL-mode elicitation scoped to it with the message `Enter this code: ABCD`, the client opens it, and the agent then sends `elicitation/complete` and answers `authenticate`
- **THEN** the agent received the action `accept`, the link request is recorded as finished, and the session goes on as after any login

#### Scenario: Login cancelled
- **WHEN** a login's link request waits and the client cancels the login
- **THEN** the agent receives the action `cancel` for it, the link request is recorded as cancelled, and the login methods are offered again

#### Scenario: Two sessions of one agent process
- **WHEN** two sessions share an agent process, and a URL-mode elicitation comes for the first one's login
- **THEN** only the first session's log holds it, and the agent receives one answer

### Requirement: Link requests survive a restart
Waiting and opened link requests SHALL be kept across a core restart, an upgrade, and a Brindle crash, and each SHALL be answered once.

#### Scenario: Opened after a core restart
- **WHEN** a link request waits, the core is killed with SIGKILL, a new core adopts the session, and a client opens the link request
- **THEN** the agent receives one answer, the action `accept`

#### Scenario: Finished after a core restart
- **WHEN** a link request with elicitation id `e1` is opened, the core is killed with SIGKILL, a new core adopts the session, and the agent sends `elicitation/complete` for `e1`
- **THEN** the link request is recorded as finished
