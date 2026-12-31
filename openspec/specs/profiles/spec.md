# profiles Specification

## Purpose
Let users define named launch configurations (command, directory, environment and look) and open a tab from any of them quickly.

## Requirements

### Requirement: Profile definition
A profile SHALL be able to set:
- a name;
- a command and its arguments. The default on Linux is `$SHELL`, then `/bin/sh`. On Windows it is `pwsh.exe` when it is on `PATH`, then `powershell.exe`, then `%COMSPEC%`, then `cmd.exe`;
- a working directory, with `~` expanded;
- environment variables;
- a theme;
- a font size.

There SHALL always be at least one profile; a "Shell" profile is created when the config defines none. Profiles without a name SHALL be named `Profile N`. A profile that still sets `tmux`, `tmux_session` or `tmux_args` (settings of earlier versions) SHALL load, with those keys ignored and a warning logged for each.

#### Scenario: No profiles configured
- **WHEN** the config defines no profiles
- **THEN** a single "Shell" profile running the user's shell is available

#### Scenario: Default shell on Windows
- **WHEN** a profile sets no command on a Windows machine that has PowerShell 7 installed
- **THEN** its tabs run `pwsh.exe`

#### Scenario: Windows without PowerShell 7
- **WHEN** a profile sets no command and `pwsh.exe` is not on `PATH`
- **THEN** its tabs run `powershell.exe`

#### Scenario: Arguments with spaces on Windows
- **WHEN** a Windows profile sets `command = "pwsh.exe"` and `args = ["-NoExit", "-Command", "Set-Location 'C:\My Files'"]`
- **THEN** the program receives exactly three arguments, the last one with its spaces intact

#### Scenario: Old tmux settings are ignored
- **WHEN** a profile `work` sets `tmux = "plain"`, `tmux_session = "work"` and `tmux_args = ["-L", "w"]`, and no command
- **THEN** the config loads, the log has a warning for each of the three keys, and a tab of `work` runs the default shell, not tmux

#### Scenario: Running tmux as a command
- **WHEN** a profile sets `command = "tmux"` and `args = ["new-session", "-A", "-s", "main"]`
- **THEN** its tabs run that command in an ordinary terminal, as they would any program

### Requirement: Default profile
New tabs SHALL use the profile named by `default_profile`, matched case-insensitively. If no profile has that name, the first profile SHALL be used.

#### Scenario: Case-insensitive default
- **WHEN** `default_profile = "work"` and a profile is named `Work`
- **THEN** ctrl-shift-t opens a `Work` tab

### Requirement: Direct profile shortcuts
ctrl-alt-N SHALL open a tab with the Nth profile, for N from 1 to 9. When the config has fewer than N profiles, ctrl-alt-N, and a profile chosen from a menu or picker that the config no longer has, SHALL open a message tab saying there is no such profile and how many the config has.

#### Scenario: Second profile
- **WHEN** the user presses ctrl-alt-2
- **THEN** a tab opens using the second profile

#### Scenario: No fifth profile
- **WHEN** the config has three profiles and the user presses ctrl-alt-5
- **THEN** a message tab opens saying there is no profile 5 and that the config has three

### Requirement: Per-profile appearance
A profile's theme and font size SHALL apply to its zones only, and SHALL update when the config is reloaded.

#### Scenario: Themed profile
- **WHEN** a profile sets `theme = "tokyo-night"`
- **THEN** its tabs use Tokyo Night colors and other tabs keep the default theme

#### Scenario: Themed profile in a mixed tab
- **WHEN** a tab holds a zone of a profile that sets `theme = "tokyo-night"` beside a zone of a profile that sets none
- **THEN** the first zone uses Tokyo Night colors and the second keeps the default theme

### Requirement: Renamed profiles keep their tabs
When a profile is renamed from the settings dialog, every open zone of that profile, in every tab and window, SHALL follow the new name. Later changes to the profile SHALL reach those zones on reload. A rename made by editing the config file directly SHALL leave such zones on their previous settings until they are closed.

#### Scenario: Edit after rename
- **WHEN** a tab uses profile `Work`, the user renames it to `Job` in the dialog, and then sets `Job`'s theme to `tokyo-night` and saves
- **THEN** the tab shows `tokyo-night`

#### Scenario: Rename with a mixed tab open
- **WHEN** a tab holds a zone of `Work` and a zone of `Shell`, and the user renames `Work` to `Job` in the dialog
- **THEN** the first zone follows `Job`, and the second stays `Shell`

### Requirement: Remote target
A profile MAY name one remote Linux endpoint with `remote = "<name>"`, a remote defined under `[remotes.<name>]` with the keys `remote-connections` defines ("A remote's keys"). A profile's `remote` SHALL only be a name; an inline `remote = { … }` table SHALL NOT be read, and the profile SHALL NOT run locally in its place ("A profile whose remote can't be used"). The profile's command, arguments, working directory, environment, theme, and font size SHALL otherwise retain their local meanings on that endpoint.

#### Scenario: SSH config alias
- **WHEN** `[remotes.A8]` sets `type = "ssh"` and `host = "A8"`, and a profile sets `remote = "A8"`
- **THEN** Brindle invokes OpenSSH using `A8`, so the user's SSH configuration, agent, proxy, and host-key policy apply

#### Scenario: Existing container
- **WHEN** `[remotes.devbox]` sets `type = "container"` and `container = "devbox"`, and a profile sets `remote = "devbox"`
- **THEN** Brindle opens the profile in the already-running `devbox` through `docker exec` and does not create or start a container

#### Scenario: Connect at launch
- **WHEN** `[remotes.devbox]` sets `type = "container"`, `container = "devbox"` and `connect_at_launch = true`
- **THEN** Brindle connects to `devbox` at launch, and still does not start it when it is stopped

#### Scenario: An inline table
- **WHEN** a profile sets `remote = { type = "ssh", host = "A8" }`
- **THEN** its launches are refused with the reason in the tab, and nothing runs on this machine or on `A8`

### Requirement: Profile menu
The strip's `⌄` button SHALL open a dropdown menu listing every profile in configuration order, each item showing the profile's name, the picker's description under it and, for the first nine, its ctrl-alt-N shortcut. After the profiles come a separator and a "Settings" item showing the settings dialog's shortcut. Pressing `⌄` again, escape or a click outside SHALL close the menu. Typing SHALL jump to the item whose label starts with the text; filtering is the picker's job.

#### Scenario: Shortcuts shown
- **WHEN** the menu opens with three profiles
- **THEN** its items show ctrl-alt-1, ctrl-alt-2 and ctrl-alt-3 at their right edge

#### Scenario: Settings last
- **WHEN** the menu opens with two profiles
- **THEN** it lists the two profiles, a separator, then "Settings" with the shortcut the command palette shows for Open Settings

### Requirement: New-tab profile picker
ctrl-shift-space SHALL open the new-tab palette, a picker listing every profile with a short description of what it runs. Pressing ctrl-shift-space again while it is open SHALL close it. The list SHALL be filtered by a case-insensitive subsequence match on the typed text. The picker SHALL be operable with:
- up/down (also ctrl-p / ctrl-n) to move;
- enter to open the profile;
- escape or a click outside to dismiss.

Profiles SHALL NOT be listed in the command palette. The `open_profile_picker` action name SHALL keep opening this picker from user keybindings.

#### Scenario: Filter and open
- **WHEN** the user opens the picker, types `wk` and presses enter
- **THEN** a tab opens with the first profile whose name contains `w` then `k`, such as `Work`

#### Scenario: Existing keybinding keeps working
- **WHEN** the config binds `ctrl-shift-p` to `open_profile_picker`
- **THEN** ctrl-shift-p opens the new-tab palette instead of the command palette

### Requirement: Opening a profile from the menu
Choosing an item in the profile menu SHALL open that profile exactly as choosing it in the picker does.

#### Scenario: Open a profile
- **WHEN** the user presses `⌄` and chooses the second profile
- **THEN** a tab opens with the second profile, as ctrl-alt-2 would open it

#### Scenario: Toggle
- **WHEN** the menu is open and the user presses `⌄`
- **THEN** the menu closes

#### Scenario: Keyboard path
- **WHEN** the config binds a key to `open_profile_menu`
- **THEN** the key opens the menu below the `⌄` button

### Requirement: Settings from the profile menu
Choosing "Settings" in the profile menu SHALL open settings as its shortcut does: the window's settings tab, opened after the active tab when there is none and otherwise made active, with keyboard focus in it. When the settings tab closes while it was the active tab, keyboard focus SHALL return to the tab that was active before it opened, when that is still open.

#### Scenario: Open settings from the menu
- **WHEN** the user presses `⌄` and chooses "Settings"
- **THEN** the menu closes, the settings tab opens after the active tab on its first section with keyboard focus, and the window has one tab more than before

#### Scenario: Keyboard path to Settings
- **WHEN** the profile menu is open and the user presses end, then enter
- **THEN** the settings tab opens

#### Scenario: Focus comes back
- **WHEN** the user opens settings from the profile menu and then closes the settings tab
- **THEN** the tab that was active before is active again and keyboard focus is on its terminal, and escape in the settings tab's first list closed nothing

### Requirement: Agent profiles
A profile SHALL be able to set `type`: `"terminal"` (the default) or `"agent"`. An agent profile runs its command as an ACP agent in an agent zone (see `agent-zones`) instead of a terminal. It SHALL name a command; one that doesn't is a config error naming the profile. Its arguments, directory, environment, theme, font size and remote target SHALL keep their meaning. Any other `type` value is a config error.

#### Scenario: Agent profile
- **WHEN** a profile sets `type = "agent"`, `command = "agent-acp"` and `args = ["--stdio"]`
- **THEN** opening it opens an agent zone whose agent runs `agent-acp --stdio`

#### Scenario: No command
- **WHEN** a profile named `Agent` sets `type = "agent"` and no command
- **THEN** the config line reports that the agent profile `Agent` needs a command, and Brindle starts with the default settings

#### Scenario: Unknown type
- **WHEN** a profile sets `type = "chat"`
- **THEN** the config line reports the profile's `type` as invalid, naming `terminal` and `agent`

#### Scenario: Terminal by default
- **WHEN** a profile sets no `type`
- **THEN** its tabs are terminals, as before

### Requirement: Agent profile description
The description the picker and the profile menu show for an agent profile SHALL read `agent · <command>`, after its remote target when it has one.

#### Scenario: Local agent
- **WHEN** an agent profile runs `agent-acp`
- **THEN** its picker row and menu item read `agent · agent-acp`

#### Scenario: Remote agent
- **WHEN** an agent profile on SSH host `A8` runs `agent-acp`
- **THEN** its description reads `ssh:A8 · agent · agent-acp`

### Requirement: A remote's attachments directory
A remote under `[remotes.<name>]`, of either kind, SHALL accept an optional `attachments_dir`: the directory on that host where the text attached to an agent's prompts is kept. An agent profile on a remote that sets none SHALL keep attached text under that host's own cache directory. This machine's `[agent] attachments_dir` SHALL NOT be used for a remote, since a path belongs to one machine.

#### Scenario: Set for a host
- **WHEN** `[remotes.A8]` sets `type = "ssh"`, `host = "A8"` and `attachments_dir = "/data/brindle"`, an agent profile sets `remote = "A8"`, and the user sends a prompt with an attached text
- **THEN** the text is kept under `/data/brindle/` on `A8`

#### Scenario: Not set for a host
- **WHEN** an agent profile's remote sets no `attachments_dir`, and this machine's config sets `attachments_dir = "/home/me/agent-files"` under `[agent]`
- **THEN** that profile's attached text is kept under the remote user's cache directory on the host, and nothing is written to `/home/me/agent-files` there

### Requirement: A remote's attachments directory is not part of its endpoint
A remote's `attachments_dir` SHALL NOT be part of the endpoint, which is the remote's name: changing it SHALL keep the remote's identity and its connection, and the session state SHALL NOT record it. A terminal profile's remote MAY set it, and it SHALL change nothing for that profile.

#### Scenario: One connection
- **WHEN** a terminal tab on remote `A8` is open, the user changes `[remotes.A8]`'s `attachments_dir`, and opens an agent profile naming `A8`
- **THEN** the agent's zone and the terminal tab share one connection to `A8`

#### Scenario: Changed under one name
- **WHEN** an agent zone of `Claude` on remote `A8` was open at quit with a session, and `[remotes.A8]`'s `attachments_dir` is changed before the next launch
- **THEN** the next launch attaches the zone's session on `A8`

#### Scenario: On a terminal profile
- **WHEN** a terminal profile's remote sets `attachments_dir`
- **THEN** the config is valid, and the key changes nothing for that profile's tabs

### Requirement: Starting options of an agent profile
An agent profile SHALL be able to set `options`, a table naming the agent's session options (see `agent-sessions`) with string or `true`/`false` values, which each new conversation of the profile starts with. Another type SHALL be a config error at its line; over 32 entries, an empty key, or a key or string over 1 KiB or holding a control character, a config error naming the profile. On a terminal profile `options` SHALL be ignored, and the config line SHALL say so.

#### Scenario: Starting options
- **WHEN** an agent profile sets `options = { mode = "plan", model = "sonnet" }` and the user opens it
- **THEN** its agent session is started with the starting values `mode` `plan` and `model` `sonnet`

#### Scenario: A value of the wrong type
- **WHEN** an agent profile named `Agent` sets `options = { model = 3 }`
- **THEN** the config line reports an error at that `options` line, saying a value is a string or true/false, and Brindle starts with the default settings

#### Scenario: On a terminal profile
- **WHEN** a terminal profile named `work` sets `options = { mode = "plan" }`
- **THEN** the config loads, and the config line says `profile "work": options is ignored: only an agent profile takes it`

#### Scenario: Continued tabs
- **WHEN** an agent profile sets `options`, and the user continues one of its conversations
- **THEN** the agent session gets no starting values set

### Requirement: An agent profile says whether its agent may run commands
An agent profile SHALL accept `terminals`, a boolean, `true` by default. While it is `true`, the profile's agent is offered the terminal server's terminal methods, so it can have commands run on its host as its user, outside any sandbox the agent applies itself; with `false` it is offered none. `terminals` on a terminal profile SHALL be a config error naming the profile.

#### Scenario: Terminals by default
- **WHEN** an agent profile sets no `terminals` and is opened
- **THEN** its agent is offered the terminal methods

#### Scenario: Terminals turned off
- **WHEN** an agent profile sets `terminals = false` and is opened
- **THEN** its agent is offered no terminal methods, and a `terminal/create` it sends is refused

#### Scenario: Terminals on a terminal profile
- **WHEN** a terminal profile named `Shell` sets `terminals = false`
- **THEN** the config line reports that `terminals` applies only to agent profiles, naming `Shell`, and Brindle starts with the default settings

#### Scenario: A continued conversation
- **WHEN** an agent profile sets `terminals = false`, its agent exits and the user continues the conversation
- **THEN** the agent started again is offered no terminal methods

### Requirement: An edit doesn't restart an agent profile's zones
When an agent profile changes while zones of it are open, from the settings dialog or in the config file, each of those zones SHALL keep its running agent, its session, its endpoint and its conversation. The profile's theme and font size SHALL apply to those zones at once, and a rename from the settings dialog SHALL be followed by them (see "Per-profile appearance" and "Renamed profiles keep their tabs").

#### Scenario: Arguments changed under a running agent
- **WHEN** an agent zone of `Agent` is ready, and the user changes `Agent`'s arguments and saves
- **THEN** the zone's agent keeps running on its session, with its conversation

#### Scenario: Font size changed
- **WHEN** an agent zone of `Agent` is open, and the user sets `Agent`'s font size to 18 and saves
- **THEN** the zone's conversation and prompt input draw at size 18

### Requirement: Which agents an agent profile's edit reaches
An agent profile's changed command, arguments, environment, `terminals` or `share_process` SHALL apply to each agent of the profile started afterwards: a new zone or a split, a stopped zone's New conversation, and Continue conversation of an agent that ended. Such an agent SHALL NOT join an agent process started before the change. A changed directory SHALL apply to new zones, since a continued conversation runs in its own. Changed starting `options` SHALL apply to new conversations only.

#### Scenario: A split after an edit
- **WHEN** an agent zone of `Agent` is ready, and the user changes `Agent`'s arguments, saves and splits the zone
- **THEN** the new zone runs the agent with the new arguments, in an agent process of its own, and the first zone keeps its agent

#### Scenario: Continue after an edit
- **WHEN** an agent zone's agent has exited, the user changes its profile's environment, and then presses Continue conversation
- **THEN** the agent is started again with the new environment, continuing the conversation

#### Scenario: Starting options added while a zone is open
- **WHEN** an agent zone of `Claude` is ready, and the user adds the starting option `mode` `plan` to `Claude` and saves
- **THEN** the zone's options are as they were, and a new tab of `Claude` starts its conversation in plan mode

### Requirement: An agent profile's remote target edit reaches new tabs
A changed remote target of an agent profile, whether the profile names another remote or the remote it names is edited, SHALL apply to new tabs of the profile. An open zone, and its splits of the same profile, SHALL stay on the endpoint the zone runs on.

#### Scenario: Remote target changed
- **WHEN** an agent zone of `Claude` runs on SSH host `A8` through remote `lab`, and the user changes `Claude`'s remote to `b9`, whose host is `B9`, and saves
- **THEN** the zone stays on `A8`, a split of it of `Claude` runs on `A8`, and a new tab of `Claude` runs on `B9`

#### Scenario: The named remote edited
- **WHEN** an agent zone of `Claude` runs on remote `lab`, whose host is `A8`, and the user changes `[remotes.lab]`'s host to `B9` in the Remotes section and saves
- **THEN** the zone stays on `A8`, and a new tab of `Claude` runs on `B9`

### Requirement: An agent profile can remember the options chosen in it
An agent profile SHALL accept `remember_options`, a boolean, `false` by default. While it is `true`, each new conversation of the profile SHALL start with the option values last chosen in the profile's conversations, over the profile's `options` for the same key, ignoring ASCII case. A `brindle agent -o` value SHALL win over both. Another type SHALL be a config error at its line; on a terminal profile the key SHALL be ignored, and the config line SHALL say so.

#### Scenario: The last model chosen
- **WHEN** profile `Claude` sets `remember_options = true` and `options = { model = "sonnet" }`, the user changes the model to `opus` in one of its conversations and the agent shows `opus` current, and the user then opens a new tab of `Claude`
- **THEN** its agent session is started with the starting value `model` `opus`

#### Scenario: Off by default
- **WHEN** profile `Claude` sets no `remember_options`, the user changes the model to `opus` in one of its conversations, and then opens a new tab of `Claude`
- **THEN** its agent session is started with the profile's starting values alone

#### Scenario: The command line wins
- **WHEN** profile `Claude` remembers the model `opus`, and the user runs `brindle agent Claude -o model=haiku`
- **THEN** its agent session is started with the starting value `model` `haiku`

#### Scenario: On a terminal profile
- **WHEN** a terminal profile named `work` sets `remember_options = true`
- **THEN** the config loads, and the config line says `profile "work": remember_options is ignored: only an agent profile takes it`

### Requirement: What an agent profile remembers
A remembering profile SHALL remember a value only when the person changed it in one of the profile's zones in this Brindle and the agent then showed it current. Changes the agent made itself, starting values, values set back on a continue or carried by a clear, and changes from another client SHALL NOT be remembered. The values SHALL be this machine's, kept across restarts, and SHALL follow a rename made in the settings dialog.

#### Scenario: The agent's own change
- **WHEN** profile `Claude` remembers its options, and the agent changes its own mode to `plan` in a conversation
- **THEN** a new tab of `Claude` gets no starting value for the mode from that change

#### Scenario: A refused change
- **WHEN** the user sets the model to `opus` in a remembering profile's zone, and the agent refuses it
- **THEN** a new tab of the profile gets no starting value `model` `opus`

#### Scenario: Renamed in the settings dialog
- **WHEN** profile `Claude` remembers the model `opus`, and the user renames it to `Claude Code` in the settings dialog
- **THEN** a new tab of `Claude Code` is started with the starting value `model` `opus`

#### Scenario: Continued conversations
- **WHEN** profile `Claude` remembers the mode `plan`, and the user continues one of its conversations whose mode was `default`
- **THEN** the continued conversation gets no starting value from the remembered mode

### Requirement: An agent profile says whether its zones share an agent process
An agent profile SHALL accept `share_process`, a boolean, `true` by default. While it is `true`, the profile's zones on one host share one agent process when they would start it the same way; with `false` each of its zones runs its own agent process, a fork's zone included, so an agent that won't load a fork another of its processes holds (Codex) can't continue the fork while the source's agent runs. `share_process` on a terminal profile SHALL be a config error naming the profile.

#### Scenario: Sharing by default
- **WHEN** an agent profile sets no `share_process`, and two of its zones are opened
- **THEN** both zones' sessions are listed with the same agent pid

#### Scenario: Sharing turned off
- **WHEN** an agent profile sets `share_process = false`, and two of its zones are opened
- **THEN** the two zones' sessions are listed with different agent pids

#### Scenario: share_process on a terminal profile
- **WHEN** a terminal profile named `Shell` sets `share_process = false`
- **THEN** the config line reports that `share_process` applies only to agent profiles, naming `Shell`, and Brindle starts with the default settings

### Requirement: A profile says whether it asks for its directory
A profile SHALL take an optional `ask_cwd`. With `ask_cwd = true`, every new zone of the profile opened from a window that has a tab, a tab or a split, SHALL first ask for its directory in the directory palette, even when the profile sets a `cwd`. With `ask_cwd = false`, no zone of the profile SHALL ask. Without it, an agent profile SHALL ask as `agent-zones` says and a terminal profile SHALL NOT ask.

#### Scenario: A terminal profile that asks
- **WHEN** the terminal profile `Project` sets `ask_cwd = true` and `cwd = "~/src"`, and the user opens it from the profile menu
- **THEN** the directory palette opens with `~/src  profile directory` highlighted, and no tab opens until a directory is chosen

#### Scenario: An agent profile that never asks
- **WHEN** the agent profile `Claude` sets `ask_cwd = false` and no `cwd`, and the user presses its ctrl-alt-N shortcut
- **THEN** no directory palette opens, and a tab opens whose agent session starts in its default directory

#### Scenario: Unset on a terminal profile
- **WHEN** the terminal profile `Shell` sets no `ask_cwd`, and the user opens it from the new-tab palette
- **THEN** no directory palette opens, as before

### Requirement: A profile's secret mappings
A profile SHALL accept a `secrets` table mapping environment variable names to secret names (see `secrets`). A value that isn't a string, or that isn't a valid secret name, SHALL be a config error naming the variable, and so SHALL a variable name that is empty or holds `=` or a NUL. Its mappings SHALL apply to every program the profile starts, terminal or agent, local or remote, over the global and remote scopes. A changed `secrets` table SHALL apply to programs started afterwards, as a changed `env` does.

#### Scenario: Agent profile secret
- **WHEN** the agent profile `codex` sets `secrets = { OPENAI_API_KEY = "openai" }`, and the user opens an agent zone of it
- **THEN** the agent's environment has `OPENAI_API_KEY` set to `openai`'s value

#### Scenario: Changed mapping applies to new starts
- **WHEN** a tab of `codex` runs, and the user changes its profile's mapping to `openai-2` and opens a split
- **THEN** the split's program gets `openai-2`'s value, and the first program keeps its environment

#### Scenario: Value instead of a name
- **WHEN** the profile `codex` sets `secrets = { OPENAI_API_KEY = { value = "sk-1" } }`
- **THEN** the config line reports an error naming `OPENAI_API_KEY` in the profile `codex`

### Requirement: An agent profile says how its agent is paid for
An agent profile SHALL accept `billing`, one of `auto`, `subscription` and `api`, `auto` by default. With `auto`, how the agent is paid for SHALL be what it reports of its login, and unknown when it reports nothing; with `subscription` or `api`, it SHALL be that, whatever the agent reports. Brindle SHALL NOT read environment variables or credential files to decide it.

#### Scenario: Automatic
- **WHEN** an agent profile sets no `billing` and its agent reports an API key login
- **THEN** its costs are counted as billed

#### Scenario: Set by the profile
- **WHEN** an agent profile sets `billing = "subscription"` and its agent reports nothing of its login
- **THEN** its costs are counted as subscription cost

#### Scenario: An API key in the environment
- **WHEN** an agent profile's environment sets `ANTHROPIC_API_KEY`, sets no `billing`, and its agent reports nothing of its login
- **THEN** its costs are counted as of unknown payment

### Requirement: A billing setting that isn't one
`billing` with a value other than `auto`, `subscription` or `api` SHALL be reported on the config line, naming the profile, and read as `auto`; on a terminal profile it SHALL be reported as ignored. Neither SHALL stop the config loading.

#### Scenario: Another value
- **WHEN** an agent profile named `Claude` sets `billing = "free"`
- **THEN** the config line reports that `billing` must be `auto`, `subscription` or `api`, naming `Claude`, the rest of the config loads, and `Claude`'s costs follow what its agent reports

#### Scenario: On a terminal profile
- **WHEN** a terminal profile named `Shell` sets `billing = "api"`
- **THEN** the config line reports that `billing` is ignored, as only an agent profile takes it, naming `Shell`

### Requirement: An agent profile says whether its agents get Brindle's tools
An agent profile SHALL accept `brindle_tools`, a boolean, `true` by default. With `false`, its sessions SHALL be given no MCP server by Brindle. A change SHALL apply to each agent started and each conversation continued afterwards, on this computer and on remotes. `brindle_tools` on a terminal profile SHALL be a config error naming the profile.

#### Scenario: On by default
- **WHEN** an agent profile sets no `brindle_tools` and a zone of it is opened
- **THEN** its agent is given Brindle's MCP server

#### Scenario: Turned off
- **WHEN** an agent profile sets `brindle_tools = false` and a zone of it is opened
- **THEN** its agent's `session/new` names no MCP servers

#### Scenario: Two profiles
- **WHEN** profile `Claude` sets nothing and profile `Work` sets `brindle_tools = false`
- **THEN** zones of `Claude` get the server and zones of `Work` don't

#### Scenario: On a terminal profile
- **WHEN** a terminal profile named `Shell` sets `brindle_tools = false`
- **THEN** the config line reports that `brindle_tools` applies only to agent profiles, naming `Shell`, and Brindle starts with the default settings

### Requirement: An agent profile's permission rules
An agent profile SHALL accept `[[profiles.rules]]`, a list of permission rules of the same form as `[[agent.rules]]`. A session of the profile SHALL have both lists, and neither SHALL replace the other. `rules` on a terminal profile SHALL be ignored and named on the config line. A write of the profile from the settings dialog, and moving it there, SHALL keep its rules, and give them to no other profile.

#### Scenario: Both lists
- **WHEN** `[[agent.rules]]` denies `mentions("sudo")`, the profile `Claude` allows `runs("make")`, and its agent asks to run `make` and then `sudo make`
- **THEN** the first is allowed and the second denied

#### Scenario: Another profile
- **WHEN** only the profile `Claude` allows `runs("make")`, and an agent of the profile `Codex` asks to run `make`
- **THEN** the request is shown to the user

#### Scenario: A profile taken out of the config
- **WHEN** a session of the profile `Claude` runs, and the user removes that profile from the config
- **THEN** no rule allows a request of that session any more

#### Scenario: Edited in settings
- **WHEN** the user changes the theme of a profile with two rules in the settings dialog
- **THEN** the file still has both rules, with their comments

### Requirement: Permission rules of agent profiles that share a name
When several agent profiles have one name and any of them has permission rules, the config line SHALL name them, and no rule SHALL allow a request of a session that knows its profile by that name.

#### Scenario: Two profiles of one name
- **WHEN** two agent profiles are named `Claude`, one of them has a rule, and a session of either is attached
- **THEN** the config line names them, and the session's next request that the rule would have allowed is shown to the user
