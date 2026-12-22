# command-palette Specification

## Purpose
Make every Brindle command discoverable and runnable by name from a searchable list over the active tab. A command that needs text, such as a new window name, asks for it as a second step.

## Requirements

### Requirement: Opening the command palette
ctrl-shift-p SHALL open the command palette over the active tab. Pressing it again while the palette is open SHALL close it. Only one palette SHALL be open at a time: opening the command palette or the new-tab palette SHALL close whichever one is already open.

#### Scenario: Toggle
- **WHEN** the user presses ctrl-shift-p twice
- **THEN** the palette opens and then closes, and keyboard focus returns to the tab

#### Scenario: Switching palettes
- **WHEN** the new-tab palette is open and the user presses ctrl-shift-p
- **THEN** the new-tab palette closes and the command palette opens

### Requirement: Shortcuts shown
Each listed command that has a keybinding in the focused tab SHALL show that binding, including the user's own overrides. A command without a binding SHALL show none.

#### Scenario: User rebinding
- **WHEN** the config binds `ctrl-alt-r` to `reload_config` and the user opens the palette
- **THEN** "Reload Config" is shown with `ctrl-alt-r`

### Requirement: Filtering and navigation
Typed text SHALL filter the list by a case-insensitive subsequence match on the command name, keeping the order. The text SHALL be edited with a text input, as defined by the `text-input` capability. The palette SHALL be operable with up/down (also ctrl-p / ctrl-n) to move the selection, wrapping from the last row to the first and back, enter to run the selected command, and escape or a click outside to dismiss. Home and end SHALL move the filter's caret, not the selection. Clicking a command SHALL run it.

#### Scenario: Filter and run
- **WHEN** the user opens the palette, types `clrsc` and presses enter
- **THEN** "Clear Scrollback" runs in the active tab

#### Scenario: No match
- **WHEN** the typed text matches no command
- **THEN** the palette says nothing matches, and enter does nothing

#### Scenario: Fix a typo in the filter
- **WHEN** the user types `splt`, presses left once and types `i`
- **THEN** the filter reads `split` and the list shows the commands matching it

#### Scenario: Wrapping
- **WHEN** the last listed command is selected and the user presses down
- **THEN** the first listed command is selected, and up from the first selects the last

#### Scenario: Home and end edit the filter
- **WHEN** the filter holds `split` and the user presses home and then types `x`
- **THEN** the filter reads `xsplit` and the selection is unchanged

### Requirement: Running a command
Running a command SHALL close the palette, return keyboard focus to the tab, and act exactly as the command's keybinding would in that tab.

#### Scenario: Same as the shortcut
- **WHEN** the user runs "Split Terminal Right" from the palette in a tab
- **THEN** the active zone is split, as with its shortcut, and focus moves to the new zone

### Requirement: Sessions palette
The `Attach Session…` command (Linux and Windows) SHALL open a palette listing the detached sessions of the local terminal server and of every remote endpoint Brindle is connected to. The rows SHALL be grouped by endpoint, local first, then remote endpoints in profile order. Within a group they SHALL be newest first. Each row SHALL show the session's title (else its command), its working directory and how long ago it started. Each endpoint Brindle is connecting to, or that is offline, SHALL be listed as a row saying so. An offline endpoint's row SHALL say, on its one line, why its last attempt failed, with the SSH or container engine's own error when there was one. The palette SHALL open without waiting for an endpoint that is slow to answer. Until such an endpoint answers, it SHALL be listed as a row saying its sessions are being listed. Typed text SHALL filter the rows as in the command palette. Once every endpoint has answered, with no detached sessions anywhere the palette SHALL say so, after any endpoint's row. When the rows change while the palette is open, the filter text SHALL be kept, and the highlighted session SHALL stay highlighted while it is listed. Sessions attached to any client SHALL NOT be listed.

#### Scenario: Nothing detached
- **WHEN** every session is attached and the user runs "Attach Session…"
- **THEN** the palette says there are no detached sessions

#### Scenario: Detached Windows session
- **WHEN** on Windows a `--no-restore` launch left a PowerShell session detached, and the user runs "Attach Session…"
- **THEN** the palette lists that session with its title and directory

#### Scenario: Remote host's sessions
- **WHEN** Brindle is connected to `A8`, which has a detached session titled `build`, and the user runs "Attach Session…"
- **THEN** the palette lists `build` under `A8`, after the local sessions

#### Scenario: Offline host
- **WHEN** profile `A8` connects at launch, `A8` can't be reached, and the user runs "Attach Session…"
- **THEN** the palette has a row saying `A8` is offline, and choosing it opens nothing

#### Scenario: Stopped container says why
- **WHEN** a container profile connects at launch, its container is stopped, and the user runs "Attach Session…"
- **THEN** the container's row says it is offline because the container is not running

#### Scenario: Slow host
- **WHEN** Brindle is connected to `A8`, `A8`'s link has gone silent but Brindle hasn't noticed yet, and the user runs "Attach Session…"
- **THEN** the palette opens at once with this machine's sessions and a row saying `A8`'s sessions are being listed, and that row shows `A8` as offline once its listing gives up

#### Scenario: No sessions note comes last
- **WHEN** nothing is detached on this machine, profile `A8` connects at launch, `A8` can't be reached, and the user runs "Attach Session…"
- **THEN** the palette's first row says `A8` is offline, and the row after it says there are no detached sessions

#### Scenario: Highlight kept on a refresh
- **WHEN** the palette lists three local sessions, the user moves the highlight to the second, and then an endpoint's state changes
- **THEN** the second session is still highlighted, and the filter text is unchanged

### Requirement: Sessions palette actions
In the sessions palette, enter SHALL attach the selected session into a new tab after the active tab, and make it active. A remote session's tab SHALL run on the session's endpoint. It SHALL use the first of these profiles that exists:
- the profile it was started with, when that profile targets the endpoint;
- the first profile that targets the endpoint;
- the profile of the first tab on the endpoint;
- the default profile.

`picker_kill` (ctrl-shift-delete) SHALL end the selected session, local or remote, and refresh the list, with the highlight on the row that takes the ended session's place.

#### Scenario: Attach a detached session
- **WHEN** a `--no-restore` launch left a session running `top` detached, and the user runs "Attach Session…" and presses enter on its row
- **THEN** a new active tab shows that `top`, with its screen as it was

#### Scenario: Kill from the palette
- **WHEN** the user selects a session's row and presses ctrl-shift-delete
- **THEN** the session's program ends and its row disappears

#### Scenario: Kill keeps the place
- **WHEN** the palette lists three detached sessions, the user highlights the second and presses ctrl-shift-delete, then presses enter
- **THEN** the second session's program ends, and enter attaches the session that was listed third

#### Scenario: Attach a remote session
- **WHEN** the user presses enter on a row listed under `A8`
- **THEN** a new active tab shows that session, and splitting its zone opens the new zone on `A8`

#### Scenario: Endpoint no profile targets
- **WHEN** no profile targets `old-host`, a tab of profile `Remote` runs on `old-host`, and the user presses enter on a row listed under `old-host`
- **THEN** the new tab has profile `Remote`, and it and its splits run on `old-host`

### Requirement: Commands listed for the active tab
The palette SHALL list the commands that apply to the zone that had focus when it opened, and to its tab, each with a readable name. Commands that do not apply there SHALL NOT be listed. Commands that only work inside a palette, and the "none" action, SHALL NOT be listed. The list SHALL be in a stable order. The `Rename Tab` command SHALL be listed for every tab. The split commands for a kind SHALL be listed only while the config has a profile of that kind.

#### Scenario: Shell tab
- **WHEN** a shell tab is active and the user opens the palette
- **THEN** commands such as "Reload Config", "Clear Scrollback", "Rename Tab" and "Split Terminal Right" are listed, and no command whose name starts with `tmux:` is listed

#### Scenario: Both kinds of split
- **WHEN** the config has a terminal profile and an agent profile, and the user opens the palette in a shell
- **THEN** it lists "Split Terminal Right", "Split Terminal Down", "Split Agent Right", "Split Agent Down", "Split Right With Profile…" and "Split Down With Profile…"

#### Scenario: No agent profile
- **WHEN** the config has no agent profile and the user opens the palette
- **THEN** it lists neither "Split Agent Right" nor "Split Agent Down"

#### Scenario: A mixed tab
- **WHEN** a tab holds a shell and an agent zone, and the palette is opened from the agent zone
- **THEN** it lists the agent zone's commands and not "Clear Scrollback"

### Requirement: Text prompt
A command that needs text SHALL turn the palette into a prompt showing what is asked and, when the command provides one, a pre-filled value. The prompt SHALL be a text input, as defined by the `text-input` capability, with the pre-filled value selected so typing replaces it. Enter SHALL submit the text and escape SHALL cancel without running the command. A command started from its keybinding SHALL open the same prompt directly.

#### Scenario: Rename tab prompt
- **WHEN** the user picks "Rename Tab" in the palette while the active tab is titled `bash`
- **THEN** the palette asks for the new tab title, pre-filled with `bash`

#### Scenario: Prompt cancelled
- **WHEN** the user presses escape in a prompt
- **THEN** the palette closes and the command does not run

#### Scenario: Edit the pre-filled value
- **WHEN** the rename prompt is pre-filled with `bash` and the user presses end and types `-2`
- **THEN** enter renames the tab to `bash-2`

### Requirement: Palette dismissal and focus
Keyboard focus SHALL stay inside an open palette: tab and shift-tab SHALL NOT move it to the tab behind. Escape SHALL dismiss the palette, and a click outside it SHALL dismiss it too. However a palette closes, keyboard focus SHALL return to the tab that had it, except when the closing makes another overlay open.

#### Scenario: Tab stays inside
- **WHEN** the command palette is open and the user presses tab
- **THEN** focus is still in the palette's filter

#### Scenario: Escape returns focus
- **WHEN** the user opens the command palette and presses escape
- **THEN** the palette closes and keyboard focus is on the tab

#### Scenario: Click outside a plain palette
- **WHEN** the new-tab palette is open and the user clicks on the terminal behind it
- **THEN** the palette closes and keyboard focus is on the tab

### Requirement: A failed listing is shown in the sessions palette
When this machine's terminal server can't be listed, the sessions palette SHALL show a disabled row saying that this machine's sessions could not be listed, and why, in place of its sessions. It SHALL NOT say that there are no detached sessions on account of that failure. A row that reports an endpoint's failure SHALL name what was being done, such as listing that endpoint's sessions.

#### Scenario: This machine can't be listed
- **WHEN** this machine's terminal server can't be reached, starting one fails, and the user runs "Attach Session…"
- **THEN** the palette's row for this machine says its sessions could not be listed and why, and no row says there are no detached sessions

### Requirement: A failed kill is shown in the sessions palette
When ending a session from the sessions palette fails, the session's row SHALL stay listed, and a disabled row for its endpoint SHALL say that the session could not be ended, and why, until that endpoint is listed again.

#### Scenario: Kill fails
- **WHEN** the user presses ctrl-shift-delete on a session's row and the terminal server answers that it can't end it
- **THEN** the session's row is still listed, and a row says that session could not be ended, with the server's answer

### Requirement: Agent sessions in the sessions palette
The sessions palette SHALL list detached agent sessions with the terminals of their endpoint, each row marked as an agent with its activity in place of a title, followed by its conversation's title when it has one and by when the agent last said the conversation changed (`updated 5 minutes ago`, `updated yesterday`, or a date) when it said so, and its command and directory. Enter on such a row SHALL attach it as a new agent tab, with the profile "Launch reattaches detached agent sessions" in `session-restore` gives it, and `picker_kill` SHALL end it.

#### Scenario: Attach a detached agent
- **WHEN** an agent session waiting on a permission request is detached, and the user runs "Attach Session…"
- **THEN** its row is marked as an agent that is blocked, and enter on it opens an active agent tab showing the conversation and the pending request

#### Scenario: Kill a detached agent
- **WHEN** the user highlights a detached agent session's row and presses ctrl-shift-delete
- **THEN** the agent ends and its row disappears

#### Scenario: A titled conversation
- **WHEN** a detached agent session's conversation is titled `Build` and its turn ended, and the user runs "Attach Session…"
- **THEN** its row reads `agent · done · Build`, and typing `build` in the palette keeps it listed

#### Scenario: When the conversation changed
- **WHEN** a detached agent session's conversation is titled `Build`, its agent last said it changed on 1970-01-01, and the user runs "Attach Session…"
- **THEN** its row reads `agent · done · Build · updated 1970-01-01`

### Requirement: Conversation commands in the palette
The command palette SHALL list `Agent Conversations…` while an agent zone has focus, and `Continue Agent Conversation…` in every pane while the config has an agent profile. Neither SHALL have a default key. The command that continues the conversation of a zone whose agent stopped SHALL be named `Restart Agent and Continue`, and the palette SHALL list it only in a zone whose agent stopped with a conversation it can continue.

#### Scenario: In a shell
- **WHEN** a shell has focus, the config has an agent profile, and the user opens the command palette
- **THEN** it lists "Continue Agent Conversation…" and not "Agent Conversations…"

#### Scenario: In an agent zone
- **WHEN** an agent zone has focus and the user opens the command palette
- **THEN** it lists "Agent Conversations…" and "Continue Agent Conversation…"

#### Scenario: No agent profile
- **WHEN** the config has no agent profile
- **THEN** the palette lists neither

#### Scenario: A stopped agent's own conversation
- **WHEN** an agent zone's agent exited with a conversation it can continue, and the user opens the command palette
- **THEN** it lists "Restart Agent and Continue", which starts the agent again and continues that zone's conversation

#### Scenario: A running agent
- **WHEN** an agent zone's agent is ready or working, and the user opens the command palette
- **THEN** it doesn't list "Restart Agent and Continue"

#### Scenario: The old name
- **WHEN** an agent zone's agent exited with a conversation it can continue, and the user types `continue` in the command palette
- **THEN** "Restart Agent and Continue" is among the commands listed

### Requirement: Unlock Secrets command
The command palette SHALL offer "Unlock Secrets", which shows the unlock prompt, while secrets are locked and the store holds a Brindle secret. It SHALL also offer it while secrets are unavailable for a reason that can pass; choosing it then checks for the store without a prompt, and prompts only if the store is locked and holds a Brindle secret. It SHALL NOT offer it while secrets are unlocked, the store holds none, the platform has no store, or a prompt shows.

#### Scenario: Offered while the provider is missing
- **WHEN** secrets are unavailable because no Secret Service provider ran, and the user types "unlock" in the command palette
- **THEN** "Unlock Secrets" is listed. Choosing it checks for the store again, and shows its unlock prompt only if the store is there, locked, and holds a Brindle secret

#### Scenario: Offered while locked
- **WHEN** the store holds a Brindle secret, an unlock prompt was dismissed, and the user opens the command palette and types "unlock"
- **THEN** "Unlock Secrets" is listed, and choosing it shows the unlock prompt

#### Scenario: Not offered while unlocked
- **WHEN** secrets are unlocked and the user types "unlock" in the command palette
- **THEN** "Unlock Secrets" is not listed

#### Scenario: Not offered with no secrets set
- **WHEN** the store is locked and holds no Brindle secret, and the user types "unlock" in the command palette
- **THEN** "Unlock Secrets" is not listed
