## MODIFIED Requirements

### Requirement: Only commands that can be typed are kept
A command whose name is empty, or holds whitespace, a control character or `/`, or starts with `brindle:`, SHALL be left out. At most 256 commands SHALL be kept, with texts bounded as tool call titles are. Typeable commands left out SHALL be said in a `normal` warning saying they can still be typed; commands that can't be typed or read SHALL be counted in one `detail` notice of how many were offered and kept.

#### Scenario: A name with a space
- **WHEN** the agent offers commands `review` and `do thing`
- **THEN** the session's commands are `review` alone

#### Scenario: A name in Brindle's own space
- **WHEN** the agent offers commands `review` and `brindle:model`
- **THEN** the session's commands are `review` alone, and a `detail` notice says 2 were offered and 1 is kept

#### Scenario: Too many commands
- **WHEN** the agent offers 300 commands that can be typed
- **THEN** the first 256 are kept, and a `normal` warning says the last 44 aren't listed and can still be typed

### Requirement: Session options are bounded
At most 32 options SHALL be kept, each with at most 256 choices, with texts bounded as tool call titles are. An option the server can't read, or of a kind it doesn't know, SHALL be left out without losing the others, and counted in one notice of weight `detail`. Options and choices that can be set and are left out, past their counts or for room, SHALL be said in a warning notice of weight `normal`. A select's current choice SHALL always be among its kept choices.

#### Scenario: One unreadable option
- **WHEN** the agent offers three options, the second with no name
- **THEN** the first and third are kept, and a notice says one option couldn't be read

#### Scenario: An option of an unknown kind
- **WHEN** the agent offers an option of type `slider`
- **THEN** it is left out, and the other options are kept

#### Scenario: Too many choices
- **WHEN** the agent offers a model option with 300 choices whose current choice is the 280th
- **THEN** the option keeps 256 choices, the current one among them, and a `normal` warning names the option and says some of its choices aren't listed

### Requirement: A notice's weight
Every notice the terminal server adds to a session's log SHALL carry a weight: `detail` for its own bookkeeping (the count of commands or options that couldn't be typed or read, a permission's options left out or of an unknown kind, a tool call's unreadable content items), else `normal`. A notice SHALL be kept in the log and its checkpoint whatever its weight. A notice that gives no weight SHALL read as `normal`.

#### Scenario: Commands bounded
- **WHEN** the agent offers 112 commands, 12 of which can't be typed, and the server keeps 100
- **THEN** the log gets the notice `the agent offered 112 commands; 100 are kept` with weight `detail`

#### Scenario: Commands left out for room
- **WHEN** the agent offers commands that can be typed and the server can't keep them all
- **THEN** the log gets a warning that names how many aren't listed, with weight `normal`

#### Scenario: A lost line stays normal
- **WHEN** a line from the agent over the size limit is dropped
- **THEN** its notice has weight `normal`

#### Scenario: An older log
- **WHEN** Brindle reads a notice written by a core that gives no weight
- **THEN** it reads the notice as `normal`

## ADDED Requirements

### Requirement: An over-long request from the agent is answered
When a dropped line over 8 MiB holds a JSON-RPC request whose id and method the server can find at its top level, wherever they sit in it, the server SHALL answer it as it answers a request of that method it can't read, its warning notice naming the size: a permission request `cancelled`, a form elicitation declined, a terminal request refused with an error, and a method it doesn't offer with method not found.

#### Scenario: A permission request too long
- **WHEN** during a turn the agent writes a 9 MiB `session/request_permission` line with id 7
- **THEN** the agent receives the outcome `cancelled` for id 7, the log gets a warning that a permission request of that size was answered cancelled, and the turn goes on

#### Scenario: The id after the params
- **WHEN** the agent writes a 9 MiB `session/request_permission` line whose `id` comes after its `params`
- **THEN** the agent receives the outcome `cancelled` for that id

#### Scenario: A form too long
- **WHEN** the agent writes a 9 MiB `elicitation/create` line
- **THEN** the agent receives the action `decline` for it, and the log gets a warning naming the size

#### Scenario: Across a core restart
- **WHEN** the core is killed with SIGKILL while the agent is writing a 9 MiB permission request, and a new core adopts the session before the line ends
- **THEN** the agent receives the outcome `cancelled` for that request once its line ends

### Requirement: An answer the server can't take settles its request
When the agent answers one of the server's own requests in a line over 8 MiB, or in a message whose id the server is waiting on but whose result or error it can't read, that request SHALL settle as one whose answer couldn't be read, saying why: a prompt's turn SHALL end failed, a start SHALL fail, a client's request SHALL get an error, and a set SHALL add a warning. A rewind's SHALL leave the log as it is and say the rewind's outcome is unknown.

#### Scenario: A prompt's answer too long
- **WHEN** the agent answers `session/prompt` in a 9 MiB line
- **THEN** the turn ends failed with a message that the agent's answer was over the 8 MiB limit, and a waiting prompt is held

#### Scenario: An answer that doesn't read
- **WHEN** the agent answers `session/prompt` with its id and both `result` and `error`
- **THEN** the turn ends failed with a message that the agent's answer couldn't be read

#### Scenario: A list's answer too long
- **WHEN** a client asks for the agent's conversations and the agent answers in a 9 MiB line
- **THEN** the client's request gets an error saying the agent's answer was over the 8 MiB limit

#### Scenario: A rewind's answer too long
- **WHEN** a client rewinds the conversation and the agent answers `_session/rewind` in a 9 MiB line
- **THEN** the log keeps its entries, a warning says the rewind's outcome isn't known, and the client's request gets that error

### Requirement: A truncated tail cancels the turn it failed
When a core adopts an agent session whose stored output was truncated while a prompt was out, the server SHALL send `session/cancel` for the conversation after ending the turn failed, and SHALL answer every request waiting on a person as Stop does, so that a request the agent asked in the lost output can't leave it waiting.

#### Scenario: A permission request lost with the tail
- **WHEN** an agent asks for a permission in output that a truncated tail lost during a turn, and a new core adopts the session
- **THEN** the turn ends failed, and the agent receives `session/cancel` for the conversation

#### Scenario: A permission request kept
- **WHEN** a permission request was pending before the lost output, and a new core adopts the session with a truncated tail during the turn
- **THEN** the agent receives `cancelled` for that request, and it is recorded as cancelled

### Requirement: Descriptions are shortened before a command or option is left out
When the commands, or the options, the agent offers don't fit what the server keeps of one list, the server SHALL shorten their descriptions first, the longest first, each to a character boundary ending in `…`, and SHALL leave a command, an option, or a choice out only when the list still doesn't fit with every description empty. Shortening alone SHALL add no notice.

#### Scenario: Long descriptions
- **WHEN** the agent offers 200 commands, each with a 1 KiB description
- **THEN** all 200 commands are kept, their descriptions shortened, and no notice is added

#### Scenario: Short descriptions kept whole
- **WHEN** the agent offers 199 commands with 1 KiB descriptions and one with a 20-byte description, and they don't fit whole
- **THEN** the short description is kept whole and the long ones are shortened

#### Scenario: A long model list
- **WHEN** the agent offers a model option of 200 choices, each with a 1 KiB description
- **THEN** the option is kept with all 200 choices, their descriptions shortened
