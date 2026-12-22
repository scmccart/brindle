## ADDED Requirements

### Requirement: A profile that asks for its directory asks before its conversations
`Continue Agent Conversation…` for an agent profile that would ask for its directory in a new tab (see "When an agent profile asks for its directory") SHALL open the directory palette for the profile's host first, with that palette's rows, and SHALL list the conversations of the directory chosen. No agent SHALL be started before a directory is chosen.

#### Scenario: Asked first
- **WHEN** the agent profile `Claude` sets no `cwd`, a shell in `~/src/api` has focus, `~/src/web` is recent, and the user runs Continue Agent Conversation…
- **THEN** the directory palette opens, its title naming `Claude`, listing `~/src/api  active zone`, highlighted, then `~/src/web  recent`, and no agent is started

#### Scenario: The chosen directory's conversations
- **WHEN** that palette is open and the user chooses `~/src/web`
- **THEN** the conversations palette opens, titled with `Claude` and `~/src/web`, listing that directory's conversations

#### Scenario: A profile that always asks
- **WHEN** `Claude` sets `cwd = "~/src"` and `ask_cwd = true`, and the user runs Continue Agent Conversation…
- **THEN** the directory palette opens with `~/src  profile directory` highlighted

#### Scenario: A profile with a directory
- **WHEN** `Claude` sets `cwd = "~/notes"` and no `ask_cwd`, and the user runs Continue Agent Conversation…
- **THEN** no directory palette opens, and the conversations are listed at once

#### Scenario: After choosing the profile
- **WHEN** the config has the agent profiles `Claude`, which asks for its directory, and `Codex`, and the user runs Continue Agent Conversation… and chooses `Claude`
- **THEN** the directory palette for `Claude` opens next, and then its conversations

#### Scenario: Escape
- **WHEN** the directory palette opened for a list and the user presses escape
- **THEN** it closes, no conversation is listed, no agent is started, and focus is back on the zone that had it

#### Scenario: The command's key
- **WHEN** the directory palette opened for a list shows and the user presses the key bound to Continue Agent Conversation…
- **THEN** it closes, as the profile question and the list do, and nothing is listed or started

#### Scenario: A zone's own conversations
- **WHEN** an agent zone of `Claude` in `~/src/api` has focus, and the user runs Agent Conversations… or presses its Conversations… button
- **THEN** no directory palette opens, and the conversations of `~/src/api` are listed

#### Scenario: A directory typed on a remote
- **WHEN** the home directory on `A8` is `/home/u`, the agent profile `A8 Claude` has no `cwd`, and the user runs Continue Agent Conversation…, types `~/src/web`, and presses enter
- **THEN** the conversations palette is titled with `A8 Claude` and `~/src/web`, and the agent that lists is asked to start in `~/src/web`, as typed

#### Scenario: Closed without opening
- **WHEN** the user chose `~/src/web` for a list and closes the list with escape
- **THEN** the recent directories are as they were before

#### Scenario: A split that can't be made
- **WHEN** the user chose `~/src/web` for a list, chooses a conversation and Split Right, and the pane is gone or too small by then
- **THEN** nothing opens, the notice line says so, and the recent directories are as they were before

#### Scenario: A conversation opened
- **WHEN** the user chose `~/src/web` for a list and opens a conversation from it
- **THEN** `~/src/web`, as written, is the most recent directory

#### Scenario: Continued where it was listed
- **WHEN** the home directory on `A8` is `/home/u`, a zone of `A8 Claude` started in `~/src/web` is ready, the user chose `~/src/web` for a list, which that zone's agent gave, chooses a conversation, and then New Tab
- **THEN** the new tab's agent is asked to continue that conversation in `/home/u/src/web`

### Requirement: A directory chosen for a list that is gone
An agent started to list the conversations of a directory chosen in the directory palette SHALL NOT be started anywhere else when that directory isn't one on its host: the conversations palette SHALL say that the agent can't start there, naming the directory and the host, with nothing listed.

#### Scenario: Removed since
- **WHEN** the user chooses the recent directory `/srv/app` on `A8` for a list, and it is removed before the agent starts
- **THEN** the conversations palette says the agent can't start because `/srv/app` isn't a directory on `A8`, and doesn't list the home directory's conversations

### Requirement: Restart Agent and Continue with nothing to continue
Run by a key in an agent zone that has nothing to continue, `agent_continue` SHALL change nothing, and the window's notice line SHALL say why.

#### Scenario: A running agent
- **WHEN** `agent_continue` is bound to a key, and the user presses it in a zone whose agent is running
- **THEN** the agent keeps running, and the notice line says that the agent hasn't ended

#### Scenario: Can't continue
- **WHEN** the user presses that key in a zone whose agent exited and can't continue conversations
- **THEN** nothing starts, and the notice line says that the agent can't continue conversations

### Requirement: A verbatim Windows path is the plain one
On a Windows host a directory written in the verbatim form that `canonicalize` gives (`\\?\C:\x`, `\\?\UNC\server\share\x`) SHALL be the same directory as its plain form (`C:\x`, `\\server\share\x`), in every comparison, record and row, whichever way it came (an agent's `cwd`, a pasted path). A drive's verbatim path typed in the directory palette SHALL be choosable and SHALL be kept as its plain form. A share or another device typed there SHALL still only filter the rows.

#### Scenario: A drive typed verbatim
- **WHEN** on Windows the user types `\\?\C:\Users\u\src` in the directory palette and presses enter
- **THEN** the agent starts in `C:\Users\u\src`

#### Scenario: A share written verbatim
- **WHEN** a zone is in `\\server\share\x` and a list is for `\\?\UNC\server\share\x`
- **THEN** the two are one directory

## MODIFIED Requirements

### Requirement: The conversations palette
`Agent Conversations…`, in an agent zone, SHALL open a palette listing the earlier conversations of that zone's agent profile in that zone's directory. `Continue Agent Conversation…`, in any pane, SHALL do the same for an agent profile: the config's one agent profile, or one chosen first from a list when it has several, and then in the directory chosen for it when the profile asks for one. The palette's title SHALL name the profile and the directory.

#### Scenario: Listed from an agent zone
- **WHEN** an agent zone of profile `Claude` in `~/src/brindle` runs Agent Conversations…, and the agent lists `Fix the upload test` and `Add paging`
- **THEN** the palette is titled with `Claude` and `~/src/brindle`, and lists both

#### Scenario: From a shell
- **WHEN** a shell in `~/src/brindle` has focus, the config has one agent profile `Claude`, which sets `ask_cwd = false`, and the user runs Continue Agent Conversation…
- **THEN** the palette lists `Claude`'s conversations in `~/src/brindle`

#### Scenario: Several agent profiles
- **WHEN** the config has agent profiles `Claude` and `Codex`, neither asking for its directory, and the user runs Continue Agent Conversation… from a shell
- **THEN** a list asks which, and choosing `Codex` lists `Codex`'s conversations

### Requirement: The directory a list is for
The conversations listed SHALL be those of one directory: the one chosen in the directory palette, when the profile asked; an agent zone's own directory; for a terminal pane, its working directory when it runs on the agent profile's host; otherwise the profile's directory, else the home directory on its host. Conversations of other directories SHALL NOT be listed.

#### Scenario: The shell's directory
- **WHEN** a local shell is in `~/src/api` and the user lists the conversations of the local agent profile `Claude`, which sets `ask_cwd = false`
- **THEN** the conversations listed are those of `~/src/api`

#### Scenario: Another host
- **WHEN** a local shell is in `~/src/api` and the user lists the conversations of an agent profile that runs on the SSH host `A8` and sets `ask_cwd = false`
- **THEN** the conversations listed are those of that profile's directory on `A8`, or the home directory there

#### Scenario: A zone whose agent has another home
- **WHEN** the home directory `A8` says is `/home/u`, a ready zone of `A8 Claude` was started in `~/src/web` with `env.HOME = "/data/u"` so that its conversation is in `/data/u/src/web`, and the user lists `/home/u/src/web`
- **THEN** that zone isn't asked for the list: an agent is started for it in `/home/u/src/web`, and the list shows that directory's conversations

#### Scenario: Not told apart
- **WHEN** a zone is written with `~` and its conversation is not known yet, and the host's home is not known either
- **THEN** the zone is not taken to be in a directory written in full, and the list is asked of another agent

### Requirement: Where a chosen conversation opens
A conversation chosen from the palette SHALL open in the pane the palette was opened from when that pane is an agent zone with no agent running (stopped, or still choosing) and the list is of its directory. From any other pane, the palette SHALL ask whether to split the pane to the right, split it down, or open a new tab, and SHALL open the conversation there. Escape at that question SHALL return to the list.

#### Scenario: Into a stopped zone
- **WHEN** an agent zone's agent has exited, and the user chooses a conversation from its list
- **THEN** that zone shows the chosen conversation, its agent starting, and the stopped conversation is no longer shown

#### Scenario: From a shell, split
- **WHEN** a shell has focus and the user chooses a conversation, then Split Right
- **THEN** an agent zone showing that conversation opens to the shell's right, in the same tab

#### Scenario: From a shell, a new tab
- **WHEN** the user chooses a conversation from a shell, then New Tab
- **THEN** a new active tab shows that conversation

#### Scenario: From a running agent
- **WHEN** an agent zone's agent is working and the user chooses another conversation from its list
- **THEN** the palette asks where to open it, and the working zone is left as it is

#### Scenario: Back to the list
- **WHEN** the question shows and the user presses escape
- **THEN** the list shows again, with nothing opened

#### Scenario: Too small to split
- **WHEN** the pane is too small to split
- **THEN** Split Right and Split Down are disabled, and New Tab can be chosen

#### Scenario: A stopped zone in another directory
- **WHEN** a stopped `Claude` zone in `~/src/api` has focus, and the user lists `~/src/web`'s conversations through the directory palette, chooses one, and then New Tab
- **THEN** the conversation opens in a new tab whose zone is in `~/src/web`, and the stopped zone is left as it is

#### Scenario: The same directory written another way
- **WHEN** the home directory on `A8` is `/home/u`, a stopped `A8 Claude` zone was started in `~/src/web`, and the user lists `/home/u/src/web`'s conversations through the directory palette and chooses one
- **THEN** that zone shows the chosen conversation, its agent starting

#### Scenario: A stopped zone whose agent had another home
- **WHEN** the home directory `A8` says is `/home/u`, a stopped `A8 Claude` zone was started in `~/src/web` with `env.HOME = "/data/u"` so that its conversation is in `/data/u/src/web`, and the user lists `/home/u/src/web`'s conversations through the directory palette and chooses one
- **THEN** the palette asks where to open it, and the stopped zone is left as it is

### Requirement: Continuing a conversation
A zone whose agent exited or was lost with a conversation it can continue SHALL show a Continue conversation button, and the `agent_continue` action (Restart Agent and Continue) SHALL do the same. Either SHALL start the zone's agent profile's command again with its current arguments and environment on the same session, or in a new session when the server lost it, and the zone SHALL say the agent is starting until it is ready. Nothing SHALL be continued without the user asking.

#### Scenario: Continue after a crash
- **WHEN** an agent zone's agent exited after one turn, and the user presses Continue conversation
- **THEN** the zone says the agent is starting, then shows the earlier turn, and the prompt input takes a prompt that reaches the agent

#### Scenario: From the palette
- **WHEN** an agent zone's agent exited and the user runs Restart Agent and Continue from the palette
- **THEN** the conversation is continued as from the button

#### Scenario: Never on its own
- **WHEN** an agent zone's agent exits and a minute passes
- **THEN** the agent hasn't been started again

#### Scenario: Replay not shown
- **WHEN** a zone is continued with an agent that offers only `session/load`
- **THEN** the conversation shows the earlier turns once, then a notice that the conversation continued and the agent's replay wasn't shown

#### Scenario: Continued in a new session
- **WHEN** a zone says its session was lost, and the user continues the conversation
- **THEN** the zone shows a new session's conversation, as the agent replayed it, after a notice that it continues an earlier conversation
