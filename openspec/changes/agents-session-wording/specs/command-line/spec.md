# Spec Delta

## MODIFIED Requirements

### Requirement: Continuing a conversation from the command line
Under `agent`, Brindle SHALL also accept `-c/--continue`, which opens the agent tab on the last session the profile's agent had in the launch's directory, and `-r/--resume`, which opens it on the list of that agent's sessions there. Either MAY be given with `-d` and with `-p`, whose prompt SHALL be sent once the chosen session's agent is ready. `-c` and `-r` together, either under `terminal`, and either given twice SHALL print usage and exit with status 2.

#### Scenario: Continue the last
- **WHEN** the agent has sessions in `~/src/brindle`, the newest titled `Add paging`, and the user runs `brindle agent Claude -c` in a shell there
- **THEN** an agent tab opens showing `Add paging`, with no list shown

#### Scenario: Choose from the list
- **WHEN** the user runs `brindle agent Claude -r` in `~/src/brindle`
- **THEN** an agent tab opens with the list of `Claude`'s sessions in `~/src/brindle`, and the one chosen is shown in that tab

#### Scenario: The list dismissed
- **WHEN** that list is closed with escape
- **THEN** the tab stays, choosing, and offers Sessions… and New session

#### Scenario: With a directory and a prompt
- **WHEN** the user runs `brindle agent Claude -c -d ~/src/api -p 'run the tests'`
- **THEN** the last session in `~/src/api` is continued, and receives `run the tests` once its agent is ready

#### Scenario: Both flags
- **WHEN** the user runs `brindle agent Claude -c -r`
- **THEN** Brindle prints usage naming the options and exits with status 2, opening nothing

### Requirement: Continue with nothing to continue
`brindle agent … -c` in a directory where the agent has no earlier session SHALL open the agent tab choosing, saying that there is no earlier session in that directory, with New session offered. It SHALL NOT start a new session on its own. The same SHALL hold, with its reason, when the agent can't list its sessions.

#### Scenario: Nothing to continue
- **WHEN** the agent has no session in `~/src/new` and the user runs `brindle agent Claude -c` there
- **THEN** the tab opens saying there is no earlier session in `~/src/new`, no session is started, and New session starts one

#### Scenario: An agent that can't list
- **WHEN** the profile's agent doesn't offer a list and the user runs `brindle agent Fake -c`
- **THEN** the tab opens saying the agent can't list sessions, with New session offered

### Requirement: Conversations in the dump
The dump SHALL give a choosing agent's state as `choosing`. An open sessions palette SHALL print `--- palette conversations profile="…" dir="…" state=starting|listing|listed|empty|failed more=yes|no`, then its rows as palette rows print, a row of a session a zone shows ending in `open`; the question of where to open SHALL print as a palette list of its rows.

#### Scenario: A listed palette
- **WHEN** the sessions palette shows two sessions, one of them open in a zone, and the dump is taken
- **THEN** it holds the `--- palette conversations` line with `state=listed`, then the two rows, the second ending in `open`

#### Scenario: A choosing zone
- **WHEN** `brindle agent Fake -c --dump-screen-after 3` runs against a fake agent with no sessions
- **THEN** the dump's agent line has `state=choosing`, and its prompt line's reason says there is no earlier session in the directory

### Requirement: Driving the conversations palettes
The choosing screen's buttons SHALL be focus stops named `conversations` and `new` in the dump's focus line. `--wait-for` SHALL match the sessions palette's lines, and the list actions SHALL drive the sessions palette and the question of where to open.

#### Scenario: Driving a choice
- **WHEN** a run uses `--action agent_continue_session`, waits for `state=listed`, then `--action list_confirm` twice
- **THEN** the first session is opened where the question's first row says

### Requirement: An agent zone's start in the dump
While an agent zone shows its start's steps, `--dump-screen-after` SHALL print after its `--- agent` line one `--- startup step=connecting|launching|opening|continuing|applying state=done|running "LABEL"` line per step shown, in order, and one `--- pending-option key="KEY" value="VALUE"` line per pending starting option, in the profile's order. The `--- prompt` line's status SHALL be `starting` while the input takes typing before the agent is ready. `--wait-for` SHALL match those lines.

#### Scenario: Steps in the dump
- **WHEN** Brindle runs `brindle agent Fake --dump-screen-after 2` against a fake ACP agent that waits before answering `session/new`
- **THEN** the dump has `--- startup step=connecting state=done`, `--- startup step=launching state=done` and `--- startup step=opening state=running "Opening a new conversation"`, in that order, and `--- prompt status=starting`

#### Scenario: Pending options in the dump
- **WHEN** profile `Fake` sets `options = { mode = "plan" }` and the dump is taken before the agent answers `session/new`
- **THEN** the dump has `--- pending-option key="mode" value="plan"`, and no `--- option` line

#### Scenario: Ready
- **WHEN** the agent is ready and the dump is taken
- **THEN** the dump has no `--- startup` or `--- pending-option` line, and its `--- prompt` line has `status=ready`

#### Scenario: Typed while starting, in the dump
- **WHEN** Brindle runs `brindle agent Fake --send early --key enter --dump-screen-after 2` against a fake ACP agent that waits before answering `initialize`
- **THEN** the dump has `--- queued waiting "early"`, a `--- startup` line with `step=launching state=running`, and `--- prompt status=starting`
