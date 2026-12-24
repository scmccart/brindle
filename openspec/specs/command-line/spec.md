# command-line Specification

## Purpose
Let users and scripts launch Brindle with a specific profile, command or directory, and give developers non-interactive hooks to drive and inspect a running instance for automated testing.

## Requirements

### Requirement: Launch options
Brindle SHALL accept:
- `terminal [PROFILE]`, the subcommand that asks for a terminal tab, with PROFILE matched case-insensitively against the config's profile names, and under it:
  - `-d/--working-directory <DIR>`;
  - `-e/--command <CMD> [ARGS]...`, which runs CMD instead of the profile's program and takes every argument after it, so it comes last;
- `agent [PROFILE]`, the subcommand that asks for an agent tab, with PROFILE matched as under `terminal`, and under it:
  - `-d/--working-directory <DIR>`; without it the agent starts in the profile's `cwd`, else in the working directory of the `brindle agent` command;
  - `-p/--prompt <PROMPT>`, a first prompt, sent once the agent is ready (see `agent-zones`' "A launch's first prompt"); `-p -` reads it from standard input (see "A first prompt from standard input");
  - `-c/--continue`, which continues the agent's last conversation in that directory, and `-r/--resume`, which opens the list of its conversations there (see "Continuing a conversation from the command line");
- `--config <FILE>`;
- `--no-restore`, which skips session restore for this launch;
- `--attach <ID>` (Linux and Windows), which opens a tab attached to the detached terminal server session `ID`, an agent tab for an agent session. When the terminal server's sessions can't be listed, that tab's message SHALL say so, and SHALL NOT say that session `ID` doesn't exist. It SHALL NOT be combined with a subcommand.

PROFILE, `-d`, `-p`, `-c` and `-r` MAY come in any order after their subcommand, and before `-e`. An unknown argument, an option given without the value it takes (`-e` without a command included), a value an option can't use, a blank PROMPT, a PROMPT over 256 KiB of UTF-8, `-p`, `-c` or `-r` under `terminal`, `-e` under `agent`, a second PROFILE, `-p`, `-c` or `-r`, `-c` with `-r`, and `--attach` given with a subcommand SHALL print usage, naming the option or argument, and exit with status 2.

A PROFILE that names no profile SHALL be refused, by the Brindle that would open the tab and against the config it runs with, with an error naming PROFILE and listing the profile names, and the launch SHALL exit with status 2 without opening a window or a tab, whether it would become the running Brindle or hand its request to one. When that config has an error and Brindle runs on the default config, the names listed SHALL be the default config's, and the error SHALL say the config has an error. No launch SHALL fall back to another profile for an unknown name.

#### Scenario: Run a command
- **WHEN** the user runs `brindle terminal -e htop`
- **THEN** a tab running htop opens and becomes active, and when htop exits its tab closes

#### Scenario: Profile, directory and command
- **WHEN** the user runs `brindle terminal -d /srv Work -e htop`
- **THEN** an active tab of the `Work` profile runs htop in `/srv`

#### Scenario: A profile named like a subcommand
- **WHEN** the config has a profile named `terminal` and the user runs `brindle terminal terminal`
- **THEN** an active tab of the `terminal` profile opens

#### Scenario: Agent with a directory and a prompt
- **WHEN** `Agent` is an agent profile and the user runs `brindle agent Agent -d ~/src -p 'run the tests'`
- **THEN** an active agent tab opens whose agent session starts in `~/src`, and `run the tests` is sent once the agent is ready

#### Scenario: Agent in the command's directory
- **WHEN** `Agent` sets no `cwd` and the user runs `brindle agent Agent` in a shell in `~/src/brindle`
- **THEN** the agent session starts in `~/src/brindle`

#### Scenario: A command for an agent
- **WHEN** the user runs `brindle agent Agent -e other-acp`
- **THEN** Brindle prints usage naming `-e`, saying an agent runs its profile's command, and exits with status 2 without opening a window

#### Scenario: Continue under the terminal subcommand
- **WHEN** the user runs `brindle terminal Work -c`
- **THEN** Brindle prints usage naming `-c` and exits with status 2, without opening a window

#### Scenario: Attach a session
- **WHEN** `brindle-remote list` shows a detached session 7 running `htop`, and the user runs `brindle --attach 7`
- **THEN** an active tab shows that `htop`, and the session is no longer detached

#### Scenario: Attach an agent session
- **WHEN** `brindle-remote list` shows a detached agent session 8, and the user runs `brindle --attach 8`
- **THEN** an active agent tab shows its conversation

#### Scenario: Attach a missing session
- **WHEN** the user runs `brindle --attach 99` and there is no session 99, or it is attached elsewhere
- **THEN** an active tab's message names session 99 and the reason

#### Scenario: Attach when the server can't be listed
- **WHEN** the user runs `brindle --attach 7` and Brindle can't list the terminal server's sessions
- **THEN** an active tab's message says the terminal server's sessions could not be listed

#### Scenario: Attach with a subcommand
- **WHEN** the user runs `brindle terminal Work --attach 7`
- **THEN** Brindle prints usage naming `--attach` and exits with status 2, without opening a window

#### Scenario: Unknown profile
- **WHEN** the config has profiles `Shell` and `Work`, and the user runs `brindle terminal wrk`
- **THEN** Brindle prints that no profile is named `wrk` and that the profiles are `Shell` and `Work`, and exits with status 2 without opening a window

#### Scenario: Unknown agent profile
- **WHEN** the config has profiles `Shell` and `Agent`, and the user runs `brindle agent agnt`
- **THEN** Brindle prints that no profile is named `agnt` and that the profiles are `Shell` and `Agent`, and exits with status 2 without opening a window

#### Scenario: Unknown profile while Brindle runs
- **WHEN** Brindle runs with two tabs and profiles `Shell` and `Work`, and the user runs `brindle terminal wrk` in a shell
- **THEN** the launch prints that no profile is named `wrk`, listing `Shell` and `Work`, and exits with status 2, and the window still has two tabs

#### Scenario: Profile added while Brindle runs
- **WHEN** Brindle runs, the user adds a profile `Logs` to the config, Brindle reloads it, and the user runs `brindle terminal Logs`
- **THEN** the window gains an active tab of the `Logs` profile

#### Scenario: Unknown profile with a broken config
- **WHEN** the config file has a syntax error, so Brindle runs on the default config, and the user runs `brindle terminal Work`
- **THEN** Brindle prints that no profile is named `Work`, that the config has an error, and the default config's profile names, and exits with status 2 without opening a window

#### Scenario: Matched without regard to case
- **WHEN** the config has a profile `Work` and the user runs `brindle terminal wORK`
- **THEN** an active tab of the `Work` profile opens

#### Scenario: Two profiles
- **WHEN** the user runs `brindle terminal Work Shell`
- **THEN** Brindle prints usage naming `Shell` and exits with status 2, without opening a window

#### Scenario: Option without its value
- **WHEN** the user runs `brindle terminal -d`, `brindle agent -p`, or `brindle --dump-screen-after soon`
- **THEN** Brindle prints usage naming the option and exits with status 2, without opening a window

### Requirement: Informational options
`--help`, `--version`, `--list-actions` (every bindable action name), `--list-themes` (the built-in themes), `--export-ui-tokens` (the built-in themes' UI tokens as CSS) and `--shell-integration <bash|zsh|fish|pwsh>` (that shell's integration script) SHALL print their output and exit without opening a window. `--shell-integration` with a missing or unsupported shell SHALL print an error naming the supported shells and exit with status 2.

`--export-ui-tokens` SHALL print, for each built-in theme, a CSS rule setting shadcn/ui's custom properties (`--background`, `--foreground`, `--card`, `--card-foreground`, `--popover`, `--popover-foreground`, `--primary`, `--primary-foreground`, `--secondary`, `--secondary-foreground`, `--muted`, `--muted-foreground`, `--accent`, `--accent-foreground`, `--destructive`, `--destructive-foreground`, `--border`, `--input`, `--ring`, `--radius`) to the tokens Brindle's chrome draws with in that theme, and the theme's terminal colours (`--terminal-background`, `--terminal-foreground`, `--terminal-cursor`, `--terminal-selection`, `--terminal-ansi-0` to `--terminal-ansi-15`). Each rule SHALL match `[data-theme="NAME"]`; the `brindle-light` rule SHALL also match `:root` and the `brindle-dark` rule `.dark`, and the `.dark` rule SHALL come after the `:root` rule.

#### Scenario: List actions
- **WHEN** the user runs `brindle --list-actions`
- **THEN** each bindable action name is printed, including `activate_tab_<N>` and `new_tab_with_profile_<N>`

#### Scenario: Print a shell script
- **WHEN** the user runs `brindle --shell-integration zsh`
- **THEN** the zsh integration script is printed and the process exits 0 without opening a window

#### Scenario: Print the PowerShell script
- **WHEN** the user runs `brindle --shell-integration pwsh`
- **THEN** the PowerShell integration script is printed and the process exits 0 without opening a window

#### Scenario: Export UI tokens
- **WHEN** the user runs `brindle --export-ui-tokens`
- **THEN** a CSS rule per built-in theme is printed, `brindle-dark`'s setting `--primary` to its accent `#e6a756`, and the process exits 0 without opening a window

### Requirement: Debug automation hooks
For automated testing, Brindle SHALL support repeatable `--send <TEXT>`, `--action <NAME>`, `--hover <POS>`, `--click <POS>`, `--find <TEXT>` and `--wait-for <TEXT>` steps. Steps SHALL run in command-line order, one second apart, against the window's active tab. `--step-interval <SECONDS>` SHALL space them that many seconds apart instead, with half that interval before the first step, and SHALL be rejected with a usage error unless it is a positive number:
- `--send` text is typed as user input, and `\r`, `\n`, `\t` and `\e` are unescaped. While a text input has keyboard focus (in a palette, the settings dialog or the find bar), the text SHALL be inserted into that input at its cursor instead of being sent to the terminal, with control characters dropped;
- `--action` runs a named action;
- `--hover` moves the mouse over a cell of the active terminal, and `--click` presses and releases the left button there. `--press` presses the left button on a cell and holds it, so a later `--hover` drags, and `--release` releases the held button over a cell. `POS` is `COL,ROW` (zero-based cells), optionally prefixed with modifiers such as `ctrl-` or `ctrl-shift-`, which are held for the step;
- `--find` opens the find bar on the active terminal with TEXT as its query, as if the user had typed it;
- `--wait-for` holds the steps after it until the active terminal's visible screen text, with its lines joined by line breaks, contains TEXT, unescaped as for `--send`. After 30 step intervals without it (30 seconds at the default interval), Brindle SHALL log a warning, record the wait as timed out, and run the remaining steps.

`--dump-screen-after <SECONDS>` SHALL print every tab title, the active terminal's size and modes, the active terminal's grid geometry (the window-pixel origin of its first cell, its cell width and line height, and the window's scale factor), the link under the mouse while hover feedback is showing, the active terminal's selected text when there is a selection, one `--- status` line per program status record of the active terminal (root first, then by id: `state=` always, then `id=`, `kind=`, `progress=`, `app=`, `title=` and `msg=` when set, strings quoted), and its visible screen text, then quit. When the active tab is a local tab with two or more zones, the dump SHALL also print a `--- zones count=N active=ID` line followed by one `--- zone id=ID rect=X,Y,W,H kind=KIND profile="NAME"[ host="…"][ active]` line per zone in tree order (with normalized `[0, 1]` coordinates, and the zone's kind, profile and remote host as "Zone kinds and profiles in the dump" defines them) before the active terminal's screen text. While a text input has focus, the dump SHALL also print that input's text, cursor offset and selection. When the active terminal's find bar is open, the dump SHALL also include a line with its query, options, match count and the current match's position on screen. For each `--wait-for` step that timed out, the dump SHALL print a `--- wait-for timeout "TEXT"` line (TEXT escaped onto one line), and for a `--wait-for` step still waiting when the dump is taken, a `--- wait-for pending "TEXT"` line, so a dump that shows an unexpected screen says which wait failed. These hooks SHALL NOT use synthetic OS-level input.

#### Scenario: Scripted check
- **WHEN** Brindle runs with `--send 'echo hi\r' --dump-screen-after 3`
- **THEN** stdout contains the tab list, a screen header, a grid geometry line, and a line `hi`, and the process exits

#### Scenario: Grid geometry for pixel checks
- **WHEN** Brindle runs with `--send 'printf "\e[41m \e[0m"\r' --dump-screen-after 3`, and the window is captured before it quits
- **THEN** the red cell in the capture sits at the dumped origin, offset by the cell size for its row and column and scaled by the dumped scale factor

#### Scenario: Unknown action
- **WHEN** an `--action` step names an action that does not exist
- **THEN** an error is logged and the remaining steps still run

#### Scenario: Typing into the palette
- **WHEN** Brindle runs with `--action open_command_palette --send 'splt' --action text_input_left --send 'i' --dump-screen-after 5`
- **THEN** the dump shows the focused input holding `split` with the cursor after `i`, and nothing was typed into the terminal

#### Scenario: Hovering a link
- **WHEN** the screen shows `https://example.com` at row 0 and Brindle runs with `--hover ctrl-3,0 --dump-screen-after 3`
- **THEN** the dump has a line `--- link https://example.com`

#### Scenario: Clicking a link
- **WHEN** `BRINDLE_LINK_OPENER` names a script that records its argument and Brindle runs with `--click ctrl-3,0` over that URL
- **THEN** the script records `https://example.com`

#### Scenario: Malformed position
- **WHEN** a `--hover` or `--click` step's position cannot be parsed
- **THEN** an error is logged and the remaining steps still run

#### Scenario: Selection in the dump
- **WHEN** Brindle runs with `--action select_all --dump-screen-after 3`
- **THEN** the dump contains a selection line with the selected text, escaped onto one line

#### Scenario: Scripted search
- **WHEN** Brindle runs with `--send 'echo needle\r' --find needle --dump-screen-after 4`
- **THEN** stdout contains a find line with query `needle`, a match count of at least one, and the current match's row and column

#### Scenario: Stretched steps
- **WHEN** Brindle runs with `--step-interval 2 --send 'a' --send 'b' --dump-screen-after 4`
- **THEN** the dump shows `a` typed but not `b`, because the steps are due about 3 and 5 seconds after launch

#### Scenario: Waiting for the screen
- **WHEN** a slow shell shows its first prompt `MYPROMPT>` four seconds after launch, and Brindle runs with `--wait-for 'MYPROMPT>' --send 'cd /tmp\r' --dump-screen-after 8`
- **THEN** `cd /tmp` is typed at that prompt, about a second after it appears, rather than before the shell is ready

#### Scenario: The wait scales with the interval
- **WHEN** Brindle runs with `--step-interval 2 --wait-for 'NEVER' --send 'x'`, and `NEVER` never appears
- **THEN** `x` is typed about 61 seconds after launch (one second before the first step, then 60 seconds of waiting), not about 31

#### Scenario: A timed-out wait in the dump
- **WHEN** Brindle runs with `--step-interval 0.1 --wait-for 'NEVER' --dump-screen-after 6`, and `NEVER` never appears
- **THEN** the dump contains the line `--- wait-for timeout "NEVER"`

#### Scenario: A pending wait in the dump
- **WHEN** Brindle runs with `--wait-for 'NEVER' --dump-screen-after 3`, and `NEVER` never appears
- **THEN** the dump contains the line `--- wait-for pending "NEVER"`, and a dump with no `--wait-for` step prints neither line

#### Scenario: Invalid interval
- **WHEN** Brindle runs with `--step-interval 0`
- **THEN** it prints a usage error and exits without opening a window

#### Scenario: Status records in the dump
- **WHEN** Brindle runs with `--send 'printf "\e]7501;state=blocked:kind=auth:app=brew\e\\"\r' --dump-screen-after 3`
- **THEN** stdout contains the line `--- status state=blocked kind=auth app="brew"`

#### Scenario: Zones in the dump
- **WHEN** Brindle runs in a local tab of profile `Shell` with `--action split_terminal_right --dump-screen-after 3`
- **THEN** stdout contains `--- zones count=2 active=2`, `--- zone id=1 rect=0,0,0.5,1 kind=terminal profile="Shell"` and `--- zone id=2 rect=0.5,0,0.5,1 kind=terminal profile="Shell" active`, and a single-zone local tab prints no `--- zones` line

### Requirement: Latency log
`--latency-log <FILE>` SHALL time every keystroke a terminal tab receives, whether typed or from `--latency-bench`, and append one JSON line per keystroke to FILE: the key, and the milliseconds until the program's output arrived, until that output was painted, and until the next frame began. On quit, Brindle SHALL print a summary to stderr. Without the option, no timing SHALL be recorded. If writing FILE fails, Brindle SHALL stop writing it and keep timing, and the summary SHALL say that the log stopped early, naming the file and the error.

#### Scenario: Typed keys are logged
- **WHEN** Brindle runs with `--latency-log /tmp/lat.jsonl` and the user types `ls` at a shell prompt
- **THEN** `/tmp/lat.jsonl` gains two lines, each with the key and non-decreasing `output_ms`, `paint_ms` and `frame_ms` values

#### Scenario: Keystroke without output
- **WHEN** a logged keystroke produces no output within one second (for example, a key the program ignores)
- **THEN** its line is written with `"timeout": true` and no stage times, and it counts as a timeout in the summary

#### Scenario: Disabled by default
- **WHEN** Brindle runs without `--latency-log` or `--latency-bench`
- **THEN** no latency file is written and nothing about latency is printed

#### Scenario: Log can't be written
- **WHEN** Brindle runs with `--latency-log` naming a file on a full disk, and keys are typed
- **THEN** on quit the summary still counts every key, and says the log stopped early, naming the file and the write error

### Requirement: Desktop install options
Brindle SHALL accept `--install-desktop` and `--uninstall-desktop`, with an optional `--prefix <DIR>`, as defined by the `desktop-integration` capability. Like the informational options, they SHALL do their work and exit without opening a window or connecting to a display. They SHALL exit with status 0 on success. A file that cannot be written or removed SHALL produce an error naming the path and a non-zero exit. `--prefix` without one of these options SHALL be rejected as a usage error.

#### Scenario: Headless install
- **WHEN** `brindle --install-desktop` runs over SSH with no display
- **THEN** the files are installed and the process exits 0 without trying to open a window

#### Scenario: Unwritable target
- **WHEN** `brindle --install-desktop --prefix /usr` runs without write access
- **THEN** an error naming the path that could not be written is printed, and the exit status is non-zero

#### Scenario: Stray prefix
- **WHEN** the user runs `brindle --prefix /usr/local`
- **THEN** usage is printed and the exit status is 2

### Requirement: Notification log for tests
When the environment variable `BRINDLE_NOTIFY_LOG` names a file, Brindle SHALL append each notification it would show to that file instead of sending it to the desktop, one line per notification: the source (`bell`, `osc9`, `osc777`, `osc7501` or `agent`), the title and the body, separated by tabs. Lines SHALL be appended in the order the notifications were sent. Writing them SHALL NOT hold up the window, and every line SHALL be in the file by the time Brindle has exited, even if it quits right after the notification, for example from `--dump-screen-after`.

#### Scenario: Logged notification
- **WHEN** Brindle runs with `BRINDLE_NOTIFY_LOG=/tmp/n.log`, `notifications.when = "always"`, and `--send 'printf "\033]9;hi\a"\r'`
- **THEN** `/tmp/n.log` contains a line `osc9<TAB><tab title><TAB>hi` and no desktop notification appears

#### Scenario: Quit right after notifications
- **WHEN** Brindle runs as `brindle terminal -e sh -c 'printf "\033]9;one\a\033]777;notify;t;two\a"'` with `BRINDLE_NOTIFY_LOG=/tmp/n.log` and `notifications.when = "always"`, so its only tab's program sends two notifications and exits, which quits Brindle
- **THEN** once the process has exited, `/tmp/n.log` holds the `osc9` line for `one` followed by the `osc777` line for `two`

#### Scenario: Logged agent notification
- **WHEN** Brindle runs with `BRINDLE_NOTIFY_LOG=/tmp/n.log` and `notifications.when = "always"`, and an agent named `Fake Agent` ends a turn normally
- **THEN** `/tmp/n.log` contains a line `agent<TAB>Fake Agent — <tab title><TAB>Done`

### Requirement: Console output on Windows
When Brindle is started from a console on Windows, its informational output, usage errors and `--dump-screen-after` output SHALL appear in that console, or in the file or pipe its output is redirected to. Closing that console, or pressing ctrl-c in it, SHALL NOT close Brindle's windows.

#### Scenario: Version from PowerShell
- **WHEN** the user runs `brindle --version` in PowerShell
- **THEN** the version is printed in that PowerShell window

#### Scenario: Launching console closes
- **WHEN** the user runs `brindle` from PowerShell, then presses ctrl-c in that PowerShell and closes its window
- **THEN** Brindle's window stays open and keeps working

#### Scenario: Redirected output
- **WHEN** a test runs `brindle --dump-screen-after 2 > dump.txt` on Windows
- **THEN** `dump.txt` contains the screen dump

### Requirement: Terminal server directory for tests
When the environment variable `BRINDLE_SERVER_DIR` is set and not empty, Brindle and `brindle-remote` SHALL use it as the terminal server's directory, as defined by the `terminal-server` capability, on Linux and on Windows. Programs in tabs inherit it, so `brindle-remote` commands run in a tab manage that same server.

#### Scenario: Isolated server
- **WHEN** a test runs Brindle with `BRINDLE_SERVER_DIR=/tmp/case-1`
- **THEN** its local tabs run in a server whose socket is in `/tmp/case-1`, and the user's own server is not touched

#### Scenario: Isolated server on Windows
- **WHEN** a test runs Brindle on Windows with `BRINDLE_SERVER_DIR=C:\Temp\case-1`
- **THEN** its local tabs run in a server whose lock and log files are in `C:\Temp\case-1`, and the user's own server is not touched

#### Scenario: Managing from a tab
- **WHEN** the user runs `brindle-remote list` in a local tab
- **THEN** it lists the sessions of the server that tab runs in, that tab's own session included

### Requirement: A launch restores, then opens what it asks for
A launch that becomes the instance (see `session-restore`'s "One process owns the state") SHALL restore the recorded session and reattach detached sessions, as defined by `session-restore`, unless it has `--no-restore`. It SHALL then open what it asks for as the active tab: `brindle terminal` a new terminal tab with its profile, directory and command, `brindle agent` a new agent tab with its profile, directory and first prompt, `--attach` a tab attached to that session. A launch with none of them SHALL open no further tab, or one tab of the default profile, whatever its kind, when nothing was restored. The debug options (`--send`, `--action`, `--dump-screen-after`) act on the active tab after this.

#### Scenario: Profile launch
- **WHEN** Brindle quit with two tabs, and the user runs `brindle terminal Work`
- **THEN** the window shows the two restored tabs and an active tab with the `Work` profile

#### Scenario: Terminal without a profile
- **WHEN** Brindle quit with two tabs, and the user runs `brindle terminal`
- **THEN** the window shows the two restored tabs and an active tab with the default profile

#### Scenario: Agent launch
- **WHEN** Brindle quit with two tabs, and the user runs `brindle agent Agent`
- **THEN** the window shows the two restored tabs and an active agent tab of `Agent`

#### Scenario: Plain launch
- **WHEN** Brindle quit with two tabs, and the user runs `brindle`
- **THEN** the window shows the two restored tabs and no other tab

#### Scenario: Skip once
- **WHEN** the user runs `brindle --no-restore`
- **THEN** the window opens with a single default-profile tab

#### Scenario: Agent as the default profile
- **WHEN** the default profile is the agent profile `Agent` and the user runs `brindle --no-restore`
- **THEN** the window opens with a single agent tab of `Agent`

### Requirement: A launch goes to the running Brindle
A launch without debug options while an instance runs (one with the same state directory) SHALL send its request to the instance and exit with status 0 once the instance has accepted it. The instance SHALL raise its window and open what the launch asked for, as "A launch restores, then opens what it asks for" says, without restoring again; a `brindle terminal -e` command SHALL start in the launching process's working directory, as SHALL a `brindle agent` launch's agent when neither `-d` nor its profile sets a directory, and a `brindle agent -p` prompt, read by the launching process, SHALL be sent by the instance once that agent is ready. When the instance doesn't accept the request within 5 seconds, the launch SHALL print why and exit with status 1. The request channel SHALL be reachable only by the same user. Before sending anything, the launch SHALL check that the instance runs as the same user and, on Windows, at the same integrity level, and SHALL give it no right to act as the launching user; otherwise it SHALL send nothing, print why and exit with status 1. On Windows, a launch with no console that gives up (refused, or not accepted within 5 seconds) SHALL also show why in a message box. On Windows an elevated and an unelevated Brindle have different default state directories, so each is its own instance: a launch at either level, while a Brindle at the other runs, opens its own window, and the integrity check is reached only when `BRINDLE_STATE_DIR` names one directory for both.

#### Scenario: Second plain launch
- **WHEN** Brindle runs with two tabs and the user launches `brindle` from the desktop
- **THEN** the window is raised, it still has two tabs, and no second window opens

#### Scenario: New tab from a shell
- **WHEN** Brindle runs with two tabs and the user runs `brindle terminal` in a shell
- **THEN** the `brindle` command exits, and Brindle's window gains a third, active tab with the default profile

#### Scenario: Command from a shell
- **WHEN** Brindle runs and the user runs `brindle terminal -e htop` in a shell in `/srv`
- **THEN** the `brindle` command exits, and Brindle's window gains an active tab running htop in `/srv`

#### Scenario: Agent with a prompt from a shell
- **WHEN** Brindle runs and the user runs `brindle agent Agent -p 'run the tests'` in a shell in `~/src/brindle`, and `Agent` sets no `cwd`
- **THEN** the `brindle` command exits without waiting for the agent, and Brindle's window gains an active agent tab in `~/src/brindle` that sends `run the tests` once the agent is ready

#### Scenario: Attach from a shell
- **WHEN** Brindle runs, session 7 is detached, and the user runs `brindle --attach 7`
- **THEN** Brindle's window gains an active tab showing session 7

#### Scenario: Pipe served by someone else on Windows
- **WHEN** another account's process has created the instance pipe's name, and the user runs `brindle terminal -e pwsh`
- **THEN** the launch sends nothing to that process, prints that the pipe's server is not this user's Brindle, and exits with status 1

#### Scenario: Elevated launch beside an unelevated Brindle on Windows
- **WHEN** an unelevated Brindle runs, and the user starts `brindle` elevated without `BRINDLE_STATE_DIR`
- **THEN** a second, elevated window opens with the elevated Brindle's own session, and the unelevated window is unchanged

#### Scenario: Unelevated launch beside an elevated Brindle on Windows
- **WHEN** an elevated Brindle runs, and the user starts `brindle` unelevated from the Start Menu without `BRINDLE_STATE_DIR`
- **THEN** an unelevated window opens with the unelevated Brindle's own session, the elevated window is unchanged, and no message box shows

#### Scenario: Shared state directory across levels on Windows
- **WHEN** an unelevated Brindle runs with `BRINDLE_STATE_DIR=C:\s`, and the user starts `brindle` elevated with the same `BRINDLE_STATE_DIR`
- **THEN** the elevated launch sends nothing, says that the running Brindle is at another integrity level, and exits with status 1

#### Scenario: Refused launch from the Start Menu
- **WHEN** a launch with no console is refused by the check above
- **THEN** a message box says why before the launch exits with status 1

### Requirement: Latency benchmark samples
`--latency-bench <N>` SHALL type N keystrokes into the active tab after all `--send`/`--action` steps, alternating `x` and Backspace. Each keystroke SHALL go through the same key handling as a real key press, without synthetic OS-level input, and SHALL wait until its output is painted or one second passes, plus a randomized gap, before the next. Brindle SHALL then print a summary to stdout and quit.

#### Scenario: Benchmark in a shell
- **WHEN** Brindle runs with `--latency-bench 200` in a shell tab
- **THEN** stdout contains a `--- latency samples=200 timeouts=T` line followed by one line each for `output`, `paint` and `frame`, giving min, p50, p95, p99 and max in milliseconds, and the process exits

#### Scenario: Combined with the screen dump
- **WHEN** Brindle runs with both `--latency-bench` and `--dump-screen-after`
- **THEN** whichever finishes first prints its output and the process quits

### Requirement: No console window for Windows launches
On Windows, starting Brindle from the Start Menu, Explorer or a shortcut SHALL NOT open a console window. Programs Brindle starts outside a tab, such as the link opener, SHALL NOT open console windows either.

#### Scenario: Start Menu launch
- **WHEN** the user starts Brindle from the Start Menu
- **THEN** only Brindle's window opens, with no console window beside it

### Requirement: Terminal server helper override
When `BRINDLE_SERVER_HELPER` is set and not empty, Brindle SHALL use the file it names as the local terminal server's `brindle-remote`, on Linux and on Windows. Without it, Brindle SHALL look beside its own executable, and on Linux SHALL first honour `BRINDLE_REMOTE_AGENT`. On Windows, `BRINDLE_REMOTE_AGENT` SHALL keep naming only the Linux helper that remote profiles deploy.

#### Scenario: Override on Windows
- **WHEN** Brindle runs on Windows with `BRINDLE_SERVER_HELPER=C:\build\brindle-remote.exe` and `BRINDLE_REMOTE_AGENT` naming a Linux helper
- **THEN** local tabs run in a server started from a copy of `C:\build\brindle-remote.exe`, and remote profiles deploy the Linux helper

#### Scenario: Override names nothing
- **WHEN** `BRINDLE_SERVER_HELPER` names a file that doesn't exist and the user opens a local tab
- **THEN** the tab shows an error naming `BRINDLE_SERVER_HELPER` and the path

### Requirement: Debug steps are checked before the run
An `--action` naming no action, a `--key` that isn't a keystroke Brindle can parse, and a pointer step's position that is neither `COL,ROW` nor `@NAME[+FX,FY]` with known modifiers (an unknown kind of name, malformed arguments, or fractions that aren't two numbers from 0 to 1) SHALL be refused as usage errors naming the step, before any window opens, as `--step-interval` and `--modality` values are.

#### Scenario: Misspelled action
- **WHEN** Brindle runs with `--action split_zone_rihgt --dump-screen-after 3`
- **THEN** it prints usage naming `split_zone_rihgt` and exits with status 2, without opening a window

#### Scenario: Malformed right-click position
- **WHEN** Brindle runs with `--right-click 3 --dump-screen-after 3`
- **THEN** it prints usage naming `--right-click` and `3` and exits with status 2, without opening a window

#### Scenario: Misspelled element name
- **WHEN** Brindle runs with `--click @copy-mesage:1 --dump-screen-after 3`
- **THEN** it prints usage naming `--click` and `copy-mesage` and exits with status 2, without opening a window

#### Scenario: A fraction out of range
- **WHEN** Brindle runs with `--click @tab:0+2,0 --dump-screen-after 3`
- **THEN** it prints usage naming `--click` and `2` and exits with status 2, without opening a window

### Requirement: The dump shows the config line
When the window shows a config line (a config error, or values used in place of what the file says), `--dump-screen-after` SHALL print it as one `--- config TEXT` line, TEXT escaped onto one line, and SHALL print no `--- config` line when the window shows none.

#### Scenario: Unknown theme in the dump
- **WHEN** the config sets `theme = "tokyonight"` and Brindle runs with `--dump-screen-after 3`
- **THEN** stdout has a `--- config` line naming `tokyonight` and `brindle-dark`

### Requirement: Right-click debug step
Brindle SHALL support a repeatable `--right-click <POS>` debug step that presses and releases the right mouse button at POS, through the window's own input dispatch, as `--click` does for the left button. `POS` SHALL take the same forms as `--click`'s, modifiers included, and the step SHALL run in order with the other steps. It SHALL NOT use synthetic OS-level input.

#### Scenario: Paste with a right-click step
- **WHEN** the config sets `right_click = "paste"`, the clipboard holds `echo hi`, and Brindle runs with `--right-click 0,0 --send '\r' --dump-screen-after 4` in a shell tab with no text selected
- **THEN** the dump shows a line `hi`

#### Scenario: Right-click step over a selection
- **WHEN** the config sets `right_click = "paste"`, the clipboard holds `echo hi`, and Brindle runs with `--action select_all --right-click 0,0 --dump-screen-after 3` in a shell tab
- **THEN** the dump has a `--- selection` line, and no `echo hi` was typed at the prompt

#### Scenario: Shift held for the step
- **WHEN** a program has turned on SGR mouse reporting and Brindle runs with `--right-click shift-5,1`
- **THEN** the program receives no mouse report for the step

#### Scenario: Right-clicking a tab face
- **WHEN** a window has two tabs, the second active, and Brindle runs with `--right-click @tab:0 --dump-screen-after 3`
- **THEN** the dump shows the tab menu open and the second tab still active

### Requirement: Fault switch listing
`brindle --list-fault-switches` and, where the helper has server roles (Linux and Windows), `brindle-remote --list-fault-switches` SHALL print the `BRINDLE_TEST_*` fault switches that build honours, one name per line, and exit with status 0 without opening a window or starting a server role. A build without fault switches, such as a release build, SHALL print nothing and exit with status 0. `--version` output SHALL NOT change.

#### Scenario: Debug build of Brindle
- **WHEN** a debug build runs `brindle --list-fault-switches`
- **THEN** it prints `BRINDLE_TEST_SINK_PANIC` and `BRINDLE_TEST_LAUNCH_LISTING`, each on its own line, and exits 0

#### Scenario: Debug build of the helper
- **WHEN** a debug build runs `brindle-remote --list-fault-switches`
- **THEN** it prints `BRINDLE_TEST_HOLDER_PANIC`, `BRINDLE_TEST_FEED_PANIC` and `BRINDLE_TEST_ACP_PANIC`, each on its own line, and exits 0

#### Scenario: Release build
- **WHEN** a release build runs `brindle --list-fault-switches` or `brindle-remote --list-fault-switches`
- **THEN** it prints nothing and exits 0

#### Scenario: Extra arguments to the helper
- **WHEN** `brindle-remote --list-fault-switches extra` runs
- **THEN** it prints an error saying the option takes no arguments and exits with a failure status

### Requirement: The flat launch options are removed
`-p/--profile`, and `-d/--working-directory` and `-e/--command` given without a subcommand, SHALL be refused as usage errors (status 2, before any window opens) that name the option and say what to type instead: `brindle terminal PROFILE`, `brindle terminal -d DIR` or `brindle terminal -e COMMAND`. `-p` and `--profile` after `terminal` SHALL be refused the same way, saying to name the profile directly.

#### Scenario: Old profile option
- **WHEN** the user runs `brindle -p work`
- **THEN** Brindle prints that `-p` was removed and to run `brindle terminal work`, and exits with status 2 without opening a window

#### Scenario: Old command option
- **WHEN** the user runs `brindle -e htop`
- **THEN** Brindle prints that `-e` now belongs to `brindle terminal` and to run `brindle terminal -e htop`, and exits with status 2 without opening a window

#### Scenario: Profile option under the subcommand
- **WHEN** the user runs `brindle terminal -p work`
- **THEN** Brindle prints that the profile is named directly, as `brindle terminal work`, and exits with status 2 without opening a window

#### Scenario: Old options while Brindle runs
- **WHEN** Brindle runs and the user runs `brindle -d /srv` in a shell
- **THEN** the launch prints the usage error and exits with status 2, and the running window gains no tab

### Requirement: Usage errors without a console on Windows
On Windows, a launch refused with a usage error that has no console to print to, such as one from a shortcut or the Run dialog, SHALL also show the error in a message box before it exits with status 2.

#### Scenario: Old option in a shortcut
- **WHEN** a Windows shortcut runs `brindle.exe -p work`
- **THEN** a message box says `-p` was removed and to use `brindle terminal work`, and no window opens

### Requirement: Options around the subcommand
The first argument that is neither an option nor an option's value SHALL be the subcommand, and any other such word in its place SHALL be refused as a usage error that names it and points at `brindle terminal`. `--config`, `--no-restore`, the debug, informational and desktop install options SHALL work before or after the subcommand, and with none.

#### Scenario: Debug options after the subcommand
- **WHEN** the user runs `brindle terminal Shell --no-restore --send 'echo hi\r' --dump-screen-after 3`
- **THEN** the dump shows a `Shell` tab with `hi` on its screen

#### Scenario: Options before the subcommand
- **WHEN** the user runs `brindle --no-restore --send 'echo hi\r' --dump-screen-after 3 terminal Shell`
- **THEN** the dump shows the same as with the options after the subcommand

#### Scenario: Debug options inside a command
- **WHEN** the user runs `brindle terminal -e printf '%s\n' --send`
- **THEN** the tab's program prints `--send`, and no step runs

#### Scenario: A profile name without the subcommand
- **WHEN** the user runs `brindle work`
- **THEN** Brindle prints usage naming `work` and suggesting `brindle terminal work`, and exits with status 2 without opening a window

#### Scenario: Informational option after the subcommand
- **WHEN** the user runs `brindle terminal --version`
- **THEN** the version is printed and the process exits 0 without opening a window

### Requirement: A launch's profile has its subcommand's kind
A profile named under a subcommand SHALL be of that subcommand's kind: a terminal profile under `terminal`, an agent profile under `agent`. Otherwise the launch SHALL be refused as a usage error naming the profile, its kind and the subcommand that opens it, with status 2 and nothing opened, checked as an unknown name is (see "Launch options"). A subcommand that names no profile SHALL use the default profile when it is of the subcommand's kind, else the first profile of that kind in the config; when the config has none, the launch SHALL be refused the same way, saying no profile of that kind exists.

#### Scenario: Terminal profile under the terminal subcommand
- **WHEN** the config has profiles `Shell` and `Work` and the user runs `brindle terminal Work`
- **THEN** an active terminal tab of the `Work` profile opens

#### Scenario: Unknown name under the terminal subcommand
- **WHEN** no profile is named `wrk` and the user runs `brindle terminal wrk`
- **THEN** the launch is refused for the unknown name, with status 2, and no tab opens

#### Scenario: Agent profile under the terminal subcommand
- **WHEN** `Agent` is an agent profile and the user runs `brindle terminal Agent`
- **THEN** Brindle prints that `Agent` is an agent profile, opened with `brindle agent Agent`, and exits with status 2 without opening a window

#### Scenario: Terminal profile under the agent subcommand
- **WHEN** `Shell` is a terminal profile and the user runs `brindle agent Shell`
- **THEN** Brindle prints that `Shell` is a terminal profile, opened with `brindle terminal Shell`, and exits with status 2 without opening a window

#### Scenario: Wrong kind while Brindle runs
- **WHEN** Brindle runs and the user runs `brindle agent Shell` in a shell, and `Shell` is a terminal profile
- **THEN** the launch prints that `Shell` is a terminal profile and exits with status 2, and the window gains no tab

#### Scenario: Agent without a profile, default is a terminal
- **WHEN** the default profile is `Shell`, the config's first agent profile is `Agent`, and the user runs `brindle agent`
- **THEN** an active agent tab of `Agent` opens

#### Scenario: Terminal without a profile, default is an agent
- **WHEN** the default profile is the agent profile `Agent`, the config's first terminal profile is `Shell`, and the user runs `brindle terminal`
- **THEN** an active terminal tab of `Shell` opens

#### Scenario: No agent profile
- **WHEN** the config has no agent profile and the user runs `brindle agent`
- **THEN** Brindle prints that the config has no agent profile and exits with status 2 without opening a window

### Requirement: The hand-off across versions
A running Brindle SHALL take launches from older and newer versions: a request naming a profile, directory or command, with no kind or the terminal kind, SHALL open a terminal tab; a request of the agent kind SHALL open an agent tab with the profile, directory and prompt it carries in its own agent fields; and a request naming a kind of tab it can't open SHALL be refused with nothing opened, the launch printing why and exiting with status 1. An agent request SHALL carry nothing in the fields a terminal request uses. A refusal for an unknown or wrong-kind profile, or for a missing profile of the kind, SHALL make a launch of this version exit with status 2. A plain launch's request SHALL stay as older versions read it.

#### Scenario: Older launch, newer Brindle
- **WHEN** a Brindle of this version runs and an older `brindle -p Work` launch hands it its request
- **THEN** the window gains an active tab with the `Work` profile

#### Scenario: Newer launch, older Brindle
- **WHEN** a Brindle from before `agents-launch-commands` runs and the user runs `brindle terminal Work -e htop` with this version
- **THEN** the older window gains an active `Work` tab running htop

#### Scenario: A kind the running Brindle can't open
- **WHEN** a Brindle of this version runs and a launch hands it a request for a kind of tab it doesn't know
- **THEN** it opens nothing and answers why, and the launch prints that answer and exits with status 1

#### Scenario: Unknown name, older Brindle
- **WHEN** a Brindle from before `agents-launch-commands` runs and the user runs `brindle terminal wrk` with this version, and no profile is named `wrk`
- **THEN** the older window opens its default profile with its dim line naming `wrk`, as it always has, and the launch exits with status 0

#### Scenario: Agent launch, Brindle without agent tabs
- **WHEN** a Brindle of `agents-launch-commands` but not of this change runs, and the user runs `brindle agent Agent` with this version
- **THEN** the running Brindle opens nothing and answers that it can't open agent tabs, and the launch prints that and exits with status 1

#### Scenario: Agent launch, Brindle before the subcommands
- **WHEN** a Brindle from before `agents-launch-commands` runs, and the user runs `brindle agent Agent -p hi` with this version
- **THEN** the older window is raised and opens no tab

### Requirement: The hand-off request's size
A running Brindle SHALL read a launch's request up to 1 MiB, its line ending included. A launch whose request would be larger SHALL send nothing, print that the launch is too large to hand to the running Brindle, naming the limit, and exit with status 1. A running Brindle that reads 1 MiB without the line's end SHALL open nothing and answer that the request is over the limit.

#### Scenario: Oversized launch
- **WHEN** Brindle runs and a launch's command and arguments encode to more than 1 MiB
- **THEN** the launch sends nothing, prints that it is too large for the running Brindle's 1 MiB limit, and exits with status 1, and the window gains no tab

#### Scenario: Oversized request from another program
- **WHEN** a process of the same user writes 2 MiB without a line end to the running Brindle's launch socket
- **THEN** Brindle opens nothing and answers that the request is over its 1 MiB limit

### Requirement: A first prompt from standard input
`brindle agent … -p -` SHALL read the first prompt from the launching process's standard input, to its end, before any hand-off or window. Standard input that is a terminal or absent, empty or blank, not UTF-8, or over 256 KiB SHALL be refused as a usage error (status 2) saying which, with nothing opened. A launch handed to a running Brindle whose request would then exceed that Brindle's 1 MiB request limit SHALL send nothing and exit with status 1, as any oversized launch does.

#### Scenario: Prompt from a file
- **WHEN** `task.md` holds 200 KiB of text and the user runs `brindle agent Agent -p - < task.md`
- **THEN** an agent tab opens and sends the text of `task.md` once the agent is ready

#### Scenario: Standard input is a terminal
- **WHEN** the user runs `brindle agent Agent -p -` in an interactive shell with nothing redirected
- **THEN** Brindle prints that `-p -` reads standard input, which is a terminal, and exits with status 2 without waiting for input or opening a window

#### Scenario: Too long
- **WHEN** the user pipes 300 KiB into `brindle agent Agent -p -`
- **THEN** Brindle prints that the prompt is over the 256 KiB limit and exits with status 2 without opening a window

#### Scenario: Not UTF-8
- **WHEN** the user redirects a file holding bytes that aren't UTF-8 into `brindle agent Agent -p -`
- **THEN** Brindle prints that the prompt isn't UTF-8 and exits with status 2 without opening a window

#### Scenario: Piped on Windows
- **WHEN** on Windows the user runs `Get-Content -Raw task.md | brindle agent Agent -p -` in PowerShell, or `brindle agent Agent -p - < task.md` in cmd
- **THEN** an agent tab opens and sends the text of `task.md` once the agent is ready

### Requirement: Debug hooks in an agent zone
When the active zone is an agent zone, `--dump-screen-after` SHALL print, in place of the terminal's lines, a `--- agent` line (zone, state, name, turn, activity, status), a `--- entry` line per entry the zone holds, in order (id, kind, fields, text on one line), a `--- working` line while the working row shows (its text), a `--- queued` line while the slot holds a prompt (waiting, or held and why), a `--- conversation` line (the count of entries the zone holds, at the end or away, the earlier entries not yet loaded as a count, `loading` or `none`, and a failed fetch's reason) and a `--- prompt` line (status, refusal). A permission's `--- entry` line SHALL list its options in the agent's order. `--wait-for` SHALL match those lines.

#### Scenario: A turn in the dump
- **WHEN** Brindle runs `brindle agent Fake -p hi --wait-for 'Hello!' --dump-screen-after 2` against a fake ACP agent that answers `Hello!`
- **THEN** the dump has `--- entry 1 user "hi"` and `--- entry 2 agent "Hello!"`, a `--- agent` line with `turn=ended:end_turn activity=done`, and no `--- working` line

#### Scenario: A pending permission in the dump
- **WHEN** the fake ACP agent asks permission with options `allow-once` and `reject-once`, and the dump is taken
- **THEN** the permission's `--- entry` line names both options and says it is pending

#### Scenario: A held prompt in the dump
- **WHEN** `next` was queued, the user stopped the turn, and the dump is taken
- **THEN** the dump has `--- queued held reason=cancelled "next"`

#### Scenario: Working in the dump
- **WHEN** the fake ACP agent has the prompt `hi`, reports tool call `Read main.rs` as in progress and waits, and the dump is taken
- **THEN** the dump has `--- working "Working…"` after the entry lines

#### Scenario: Earlier entries in the dump
- **WHEN** an agent zone shows the newest page of a conversation with 300 entries before it, and the dump is taken
- **THEN** the dump has `--- entry` lines only for the entries the zone holds, and its `--- conversation` line has `earlier=300`

#### Scenario: A short conversation in the dump
- **WHEN** the dump is taken of an agent zone whose whole log fits in one page, at its end
- **THEN** its `--- conversation` line reads `entries=N at=end earlier=none`, so waits and checks on `conversation entries=N` and `entries=N at=end` still match

#### Scenario: Waiting for earlier entries
- **WHEN** Brindle scrolls an agent zone to its top with `--key shift-pageup` steps, then runs `--wait-for 'earlier=none'`
- **THEN** the later steps run once the zone holds the session's whole log

### Requirement: Driving an agent zone
`--send` SHALL type into the agent zone's prompt input, as into any focused text input. `--key` SHALL press keys there (enter sends, shift-enter adds a line, escape stops a turn, tab fills in ghost text, else moves among the zone's stops), and `--action` SHALL run the agent actions. The `--- focus` line SHALL report `agent stop=NAME`, NAME being `prompt`, `queued:send-now`, `queued:remove`, `queued:send-again`, `queued:discard`, `permission:<entry>:<option>` or `stop`.

#### Scenario: Focus on an option
- **WHEN** permission request entry 3 with options `allow-once` and `reject-once` is pending, nothing is queued, the prompt input has focus, and Brindle runs `--key tab --dump-screen-after 2`
- **THEN** the dump's focus line reads `--- focus agent stop=permission:3:reject-once modality=keyboard`

#### Scenario: Answer from the keyboard
- **WHEN** the same request is pending and Brindle runs `--key tab --key enter --dump-screen-after 2`
- **THEN** the dump's permission entry says `reject-once` was chosen

#### Scenario: Allow from the keyboard
- **WHEN** the same request is pending and Brindle runs `--key tab --key tab --key enter --dump-screen-after 2`
- **THEN** the dump's permission entry says `allow-once` was chosen

#### Scenario: Send a held prompt from the keyboard
- **WHEN** `next` is held, no turn runs, the prompt input has focus, and Brindle runs `--key tab --key enter --dump-screen-after 2`
- **THEN** the dump has no `--- queued` line and an entry `user "next"`

#### Scenario: Focus on Send now
- **WHEN** a turn runs, `next` is queued with `Send now` offered, the prompt input has focus, and Brindle runs `--key tab --dump-screen-after 2`
- **THEN** the dump's focus line reads `--- focus agent stop=queued:send-now modality=keyboard`

### Requirement: Driving the close confirmation
While the close confirmation is open, `--dump-screen-after` SHALL print a `--- confirm close` line naming the zones it would close and their agents' statuses, and the `--- focus` line SHALL report `confirm stop=cancel` or `confirm stop=close`. `--key` SHALL drive it as real keys do.

#### Scenario: Confirmation in the dump
- **WHEN** zone 1's agent is running a turn and Brindle runs `--action close_zone --dump-screen-after 2`
- **THEN** the dump has a `--- confirm close` line naming zone 1 as `working`, and `--- focus confirm stop=cancel modality=keyboard`

### Requirement: Rendered blocks in the dump
In an agent zone's dump, each agent message's and thought's `--- entry` line SHALL keep its Markdown source and SHALL be followed by one `--- block entry=N part=K kind=KIND "TEXT"` line per top-level block, in order: KIND is `paragraph`, `heading:L`, `code` or `code:LANG`, `list`, `quote`, `table` or `rule`, and TEXT the block's shown text escaped onto one line. A top-level table or list SHALL be one line however long it is, and K SHALL count top-level blocks. `--wait-for` SHALL match them.

#### Scenario: A fence in the dump
- **WHEN** entry 2, an agent message, is `Try:` then a blank line and a fence opened with three backticks and `rust` holding `fn main() {}`, and the dump is taken
- **THEN** the dump has `--- block entry=2 part=0 kind=paragraph "Try:"` and `--- block entry=2 part=1 kind=code:rust "fn main() {}\n"` right after entry 2's line

#### Scenario: User messages have no blocks
- **WHEN** entry 1 is the user's message `**hi**` and the dump is taken
- **THEN** the dump has `--- entry 1 user "**hi**"` and no `--- block entry=1` line

#### Scenario: A long table is one block
- **WHEN** entry 2, an agent message, is `Rows:`, a blank line, and a two-column table with header `| n | sq |` and 120 body rows `| 1 | 1 |` to `| 120 | 14400 |`, followed by a blank line and `Done.`, and the dump is taken
- **THEN** the dump has `--- block entry=2 part=1 kind=table` with the header and all 120 rows in order, one per line, and then `--- block entry=2 part=2 kind=paragraph "Done."`

### Requirement: Links in the dump
Each link in a block SHALL add, after that block's line and in order, a `--- link entry=N part=K target="URI" text="TEXT" action=ACTION` line, ACTION being what a ctrl-click would do on this platform: `open`, `confirm`, or `refuse:no-scheme`, `refuse:scheme`, `refuse:other-host` or `refuse:no-drive`. `--wait-for` SHALL match them.

#### Scenario: Three links
- **WHEN** entry 2's text is `[docs](https://example.com) <mailto:a@example.com> [x](javascript:void)` and the dump is taken
- **THEN** the dump has, after its paragraph's block line, link lines for `https://example.com` with `action=open`, `mailto:a@example.com` with `action=confirm`, and `javascript:void` with `action=refuse:scheme`

### Requirement: Driving the link confirmation
While the link confirmation is open, `--dump-screen-after` SHALL print a `--- confirm link "URI"` line, and the `--- focus` line SHALL report `confirm stop=cancel` or `confirm stop=open`. `--key` SHALL drive it as real keys do.

#### Scenario: Confirmation in the dump
- **WHEN** the user has ctrl-clicked a `mailto:` link in an agent message and the dump is taken
- **THEN** the dump has `--- confirm link "mailto:dev@example.com"` and `--- focus confirm stop=cancel modality=pointer`

### Requirement: Spinners and motion in the dump
`--dump-screen-after` SHALL print `--- spinner tab=N` for each tab whose face shows a spinner, numbered as the tab lines, then `--- spinner zone=ID` for each zone of the active tab whose header shows one when it has two or more zones, and a `--- motion running` or `--- motion stopped` line saying whether the window's motion clock runs.

#### Scenario: A working agent
- **WHEN** the only tab is an agent zone whose turn is working, and the dump is taken
- **THEN** the dump has `--- spinner tab=1` and `--- motion running`

#### Scenario: Nothing working
- **WHEN** the agent's turn has ended, and the dump is taken
- **THEN** the dump has no `--- spinner` line, and has `--- motion stopped`

### Requirement: Tool call rows in the dump
In an agent zone's dump, a tool call's `--- entry` line SHALL say, after its status and before its title, whether its detail shows (`open=yes` while the zone's sheet shows it, `open=no`, `open=permission` while a pending permission request shows its detail, or `open=none` when it has nothing to open) and how many content items it holds (`items=N`).

#### Scenario: A running tool call
- **WHEN** the fake ACP agent reports a tool call with one diff as in progress, and the dump is taken
- **THEN** the tool call's `--- entry` line has `open=no items=1`

#### Scenario: A running tool call with rows open while they run
- **WHEN** the fake ACP agent reports a tool call with one diff as in progress, Brindle runs `--action agent_previous_tool_call` to open its sheet, and the dump is taken
- **THEN** the tool call's `--- entry` line has `open=yes items=1`

#### Scenario: A finished tool call
- **WHEN** the fake ACP agent then reports that tool call as completed, with no sheet open, and the dump is taken
- **THEN** the tool call's `--- entry` line has `open=no items=1`

### Requirement: Tool call counts and summaries in the dump
A tool call's `--- entry` line SHALL give, after `items=N`, the number of items it left out past its bounds (`more=M`), then its row's summary (`summary="…"`), each only when there is one.

#### Scenario: A row's summary
- **WHEN** the fake ACP agent reports a tool call whose one diff replaces one line, and the dump is taken
- **THEN** the tool call's `--- entry` line has `items=1 summary="+1 −1"` before its title

#### Scenario: Items left out
- **WHEN** the fake ACP agent reports a tool call with 40 text items, and the dump is taken
- **THEN** the tool call's `--- entry` line has `items=32 more=8`

#### Scenario: A row with no summary
- **WHEN** the fake ACP agent reports a tool call with no content, and the dump is taken
- **THEN** the tool call's `--- entry` line has `open=none items=0` followed by its title, with no `more=` or `summary=` field

### Requirement: Permission details in the dump
A pending permission request's `--- entry` line SHALL say, after its outcome, how many parts its row shows above the buttons (`detail=N`, the line above a command counting as one), then only what the row shows: the command (`command="…"`), that it can't be read or isn't there, that there are no details, its directory when it isn't the session's, and other parameters. An answered request's line has none.

#### Scenario: A pending permission's detail
- **WHEN** the fake ACP agent asks permission for a tool call that holds one file change, and the dump is taken
- **THEN** the permission's `--- entry` line has `detail=` with a count above zero after `outcome=pending`, and the tool call's line has `open=permission`

#### Scenario: A command
- **WHEN** the agent asks permission titled `Run command?` for a call whose raw input's command is `npm publish`, and the dump is taken
- **THEN** the permission's `--- entry` line has `detail=2` and `command="npm publish"` and ends with `"Run command?"`

#### Scenario: A subagent's request in the main conversation
- **WHEN** subagent `Explore` asks permission titled `Run command?` for a call whose raw input's command is `npm publish`, and the dump is taken with the main conversation shown
- **THEN** the request's `--- ask` line has `command="npm publish"` after its options, in the same words as a `--- entry` line's

#### Scenario: A permission with nothing to show
- **WHEN** the fake ACP agent asks permission `Write a file` for a tool call with no content, and the dump is taken
- **THEN** the permission's `--- entry` line ends with `outcome=pending detail=1 details=none "Write a file"`, and the tool call's line has `open=none items=0`

### Requirement: Tool call content in the dump
After a tool call's `--- entry` line, whether its row is open or closed, the dump SHALL print a `--- item` line per content item (the entry, the item's index, its kind and that kind's fields), a `--- hunk` line per hunk after its diff's line, a `--- location` line per location, and a `--- raw` line for each raw value the detail shows. Every text SHALL be escaped onto one line, and `--wait-for` SHALL match these lines.

#### Scenario: A diff in the dump
- **WHEN** the fake ACP agent reports a tool call whose diff of `/p/main.rs` replaces `old();` with `new();`, and the dump is taken
- **THEN** the dump has a line `--- item entry=N index=0 kind=diff op=modify path="/p/main.rs" added=1 removed=1 omitted=0` and a `--- hunk` line whose text holds `-    old();` and `+    new();`

#### Scenario: Command output in the dump
- **WHEN** the fake ACP agent reports a command `cargo test` whose output is `ok\n` with exit status 0
- **THEN** the dump has `--- item entry=N index=0 kind=output command="cargo test" exit=0 omitted=0 "ok\n"`

#### Scenario: Output with no command line
- **WHEN** the fake ACP agent reports a command's output `/p\n` with exit status 0 and no command line, as Codex does
- **THEN** the dump has `--- item entry=N index=0 kind=output exit=0 omitted=0 "/p\n"`, with no `command=` field

#### Scenario: Waiting for content
- **WHEN** Brindle runs with `--wait-for 'kind=diff'` against a fake ACP agent that sends a diff after a delay
- **THEN** the later steps run once the diff has arrived

#### Scenario: Raw input only as the fallback
- **WHEN** a tool call has a file change and a raw input
- **THEN** the dump has no `--- raw` line for it

### Requirement: Zone kinds and profiles in the dump
Each `--- zone` line of `--dump-screen-after` SHALL say, after the zone's rectangle, its kind (`kind=terminal` or `kind=agent`) and its profile's name (`profile="NAME"`, escaped onto the line), and `host="…"` when the zone runs on a remote host, before `active`. The palette that asks which profile a split runs SHALL print as any palette list does and be driven by the same list actions.

#### Scenario: A mixed tab's zone lines
- **WHEN** a tab holds a shell of profile `Shell` and a focused agent zone of profile `Claude`, and the dump is taken
- **THEN** it has a line `--- zone id=1 rect=… kind=terminal profile="Shell"` and a line `--- zone id=2 rect=… kind=agent profile="Claude" active`

#### Scenario: A remote zone
- **WHEN** one zone of the active tab runs on the SSH host `A8`
- **THEN** its zone line holds `host=` naming `A8`, and the local zones' lines hold no `host=`

#### Scenario: Driving the profile question
- **WHEN** a run uses `--action split_agent_right` with two agent profiles, then `--action list_down` and `--action list_confirm`
- **THEN** the dump shows a new agent zone of the second agent profile

### Requirement: Continuing a conversation from the command line
Under `agent`, Brindle SHALL also accept `-c/--continue`, which opens the agent tab on the last conversation the profile's agent had in the launch's directory, and `-r/--resume`, which opens it on the list of that agent's conversations there. Either MAY be given with `-d` and with `-p`, whose prompt SHALL be sent once the chosen conversation's agent is ready. `-c` and `-r` together, either under `terminal`, and either given twice SHALL print usage and exit with status 2.

#### Scenario: Continue the last
- **WHEN** the agent has conversations in `~/src/brindle`, the newest titled `Add paging`, and the user runs `brindle agent Claude -c` in a shell there
- **THEN** an agent tab opens showing `Add paging`, with no list shown

#### Scenario: Choose from the list
- **WHEN** the user runs `brindle agent Claude -r` in `~/src/brindle`
- **THEN** an agent tab opens with the list of `Claude`'s conversations in `~/src/brindle`, and the one chosen is shown in that tab

#### Scenario: The list dismissed
- **WHEN** that list is closed with escape
- **THEN** the tab stays, choosing, and offers Conversations… and New conversation

#### Scenario: With a directory and a prompt
- **WHEN** the user runs `brindle agent Claude -c -d ~/src/api -p 'run the tests'`
- **THEN** the last conversation in `~/src/api` is continued, and receives `run the tests` once its agent is ready

#### Scenario: Both flags
- **WHEN** the user runs `brindle agent Claude -c -r`
- **THEN** Brindle prints usage naming the options and exits with status 2, opening nothing

### Requirement: Continue with nothing to continue
`brindle agent … -c` in a directory where the agent has no earlier conversation SHALL open the agent tab choosing, saying that there is no earlier conversation in that directory, with New conversation offered. It SHALL NOT start a new conversation on its own. The same SHALL hold, with its reason, when the agent can't list its conversations.

#### Scenario: Nothing to continue
- **WHEN** the agent has no conversation in `~/src/new` and the user runs `brindle agent Claude -c` there
- **THEN** the tab opens saying there is no earlier conversation in `~/src/new`, no conversation is started, and New conversation starts one

#### Scenario: An agent that can't list
- **WHEN** the profile's agent doesn't offer a list and the user runs `brindle agent Fake -c`
- **THEN** the tab opens saying the agent can't list conversations, with New conversation offered

### Requirement: A continuing launch handed to an older Brindle
A `brindle agent` launch with `-c` or `-r` that is handed to a running Brindle from before these options SHALL NOT open a new conversation in their place: the launch SHALL print that the running Brindle is older and can't continue a conversation, and exit with status 1.

#### Scenario: An older Brindle runs
- **WHEN** a Brindle from before this change runs, and the user runs `brindle agent Claude -c` with this version
- **THEN** no tab opens, the launch says the running Brindle can't continue a conversation, and exits with status 1

### Requirement: Conversations in the dump
The dump SHALL give a choosing agent's state as `choosing`. An open conversations palette SHALL print `--- palette conversations profile="…" dir="…" state=starting|listing|listed|empty|failed more=yes|no`, then its rows as palette rows print, a row of a conversation a zone shows ending in `open`; the question of where to open SHALL print as a palette list of its rows.

#### Scenario: A listed palette
- **WHEN** the conversations palette shows two conversations, one of them open in a zone, and the dump is taken
- **THEN** it holds the `--- palette conversations` line with `state=listed`, then the two rows, the second ending in `open`

#### Scenario: A choosing zone
- **WHEN** `brindle agent Fake -c --dump-screen-after 3` runs against a fake agent with no conversations
- **THEN** the dump's agent line has `state=choosing`, and its prompt line's reason says there is no earlier conversation in the directory

### Requirement: Driving the conversations palettes
The choosing screen's buttons SHALL be focus stops named `conversations` and `new` in the dump's focus line. `--wait-for` SHALL match the conversations palette's lines, and the list actions SHALL drive the conversations palette and the question of where to open.

#### Scenario: Driving a choice
- **WHEN** a run uses `--action agent_continue_conversation`, waits for `state=listed`, then `--action list_confirm` twice
- **THEN** the first conversation is opened where the question's first row says

### Requirement: Commands and options in the dump
In an agent zone's dump, after the `--- agent` line, the dump SHALL print a `--- commands count=N` line when the session has commands, and one `--- option` line per session option in the order the zone shows them (its id, category, kind, current value, name, and the number of choices for an option with choices, then, when the agent says which choice stands for its default and what it resolves to, `default="CHOICE" resolves="VALUE"`). `--wait-for` SHALL match these lines.

#### Scenario: Options in the dump
- **WHEN** the fake ACP agent offers a mode option with five choices and `auto` current, and the dump is taken
- **THEN** the dump has `--- option id="mode" category=mode kind=select current="auto" name="Mode" choices=5`

#### Scenario: A toggle in the dump
- **WHEN** the fake ACP agent offers an on/off option `Fast mode` of category `speed` that is off
- **THEN** the dump has `--- option id="fast" category=other:speed kind=toggle current=off name="Fast mode"`

#### Scenario: A default that resolves
- **WHEN** the effort option's `default` choice is current and the agent says it resolves to `high`, and the dump is taken
- **THEN** the option's line ends `choices=4 default="default" resolves="high"`

#### Scenario: Waiting for a change
- **WHEN** Brindle runs `--action agent_next_mode --wait-for 'current="plan"'` against a fake ACP agent that confirms the mode `plan`
- **THEN** the later steps run once the option has changed

### Requirement: The command list in the dump
While the slash command list shows, the dump SHALL print after the `--- prompt` line a `--- completion` line with the typed word and the highlighted row's index, and the option command when the list shows an option's choices, then one row per listed command or choice as palette rows are printed. `--key` SHALL drive the list as real keys do.

#### Scenario: The list in the dump
- **WHEN** the fake ACP agent offers `compact` and `context`, and Brindle runs `--send '/co' --dump-screen-after 2`
- **THEN** the dump has `--- completion query="co" highlighted=0` followed by a row for `/compact` and a row for `/context`

#### Scenario: An option's choices in the dump
- **WHEN** the fake ACP agent offers a model option with choices `Opus` and `Sonnet`, and Brindle runs `--send '/model so' --dump-screen-after 2`
- **THEN** the dump has `--- completion command="model" query="so" highlighted=0` followed by a row for `Sonnet`

#### Scenario: An option set by its command
- **WHEN** Brindle then runs `--key enter --wait-for 'current="sonnet"'` and the fake agent confirms
- **THEN** the dump's model option line has `current="sonnet"`, and no user entry holds `/model`

#### Scenario: Accepted with a key
- **WHEN** Brindle runs `--send '/co' --key down --key enter --dump-screen-after 2`
- **THEN** the dump's input line shows the text `/context `, and no `--- completion` line

### Requirement: Attachments in the dump
In an agent zone's dump, a user message's `--- entry` line SHALL say how many attachments it has (`attachments=N`) when it has any, followed by one `--- attached` line each: the entry, the index, the kind, and a link's path and name, or a text's id, name, size and its row's state (`closed`, `loading`, `shown` with its text, or `gone`). Texts SHALL be escaped onto one line, and `--wait-for` SHALL match these lines.

#### Scenario: A kept text
- **WHEN** the user sent a prompt with a 3-byte text attachment named `cargo test`, and the dump is taken
- **THEN** the dump has a line `--- attached entry=N index=0 kind=text id=1 name="cargo test" bytes=3 state=closed`

#### Scenario: A sent attachment
- **WHEN** the user sent `why?` with a link to `src/main.rs`, and the dump is taken
- **THEN** the dump has a user entry line with `attachments=1` and a line `--- attached entry=N index=0 kind=link path="src/main.rs" name="main.rs"`

### Requirement: Waiting attachments in the dump
Before the `--- prompt` line, an agent zone's dump SHALL print one `--- draft` line per attachment waiting in the prompt input, with its index, kind, a link's path and name, or a text's name, its size and its text. A `--- queued` line SHALL say how many attachments its prompt has (`attachments=N`) when it has any. `--wait-for` SHALL match these lines.

#### Scenario: A draft
- **WHEN** a text attachment named `cargo test` holding `ok\n` waits in the prompt input, and the dump is taken
- **THEN** the dump has `--- draft index=0 kind=text name="cargo test" bytes=3 "ok\n"`

#### Scenario: A queued prompt
- **WHEN** a prompt `next` with one attachment waits in the queue, and the dump is taken
- **THEN** the dump has `--- queued waiting attachments=1 "next"`

### Requirement: Driving attachments
`--action` SHALL run `agent_attach_file`, whose path prompt takes `--send` and is confirmed with `picker_confirm`, `agent_clear_attachments`, and, in a terminal zone, `send_last_output_to_agent`, whose list of agent zones is driven with the list actions. After that action the dump SHALL be the agent zone's, since it is then the active one.

#### Scenario: Output to an agent, end to end
- **WHEN** Brindle runs with a terminal tab and an agent tab, runs `printf 'one\ntwo\n'` in the terminal, waits for the prompt, and runs `--action send_last_output_to_agent --dump-screen-after 2`
- **THEN** the dump is the agent zone's, with a `--- draft` line of kind `text` whose text holds `one` and `two`, and its focus line reads `agent stop=prompt`

#### Scenario: Attach a file by path
- **WHEN** Brindle runs `--action agent_attach_file --send 'src/main.rs' --action picker_confirm --dump-screen-after 2` in an agent zone
- **THEN** the dump has `--- draft index=0 kind=link path="src/main.rs" name="main.rs"`

### Requirement: Reviews in the dump
A review row's `--- entry` line SHALL give, after its summary, ` review=` and the review's status (`in_progress`, `approved`, `aborted`, or `other:NAME` for another word), then ` risk=` and the risk level when the review has one. Another tool call's line SHALL carry neither field.

#### Scenario: An approved review
- **WHEN** the fake ACP agent completes a `think` tool call `Guardian Review` with a raw result whose review is `approved` with risk level `low`, and the dump is taken
- **THEN** the tool call's `--- entry` line has `summary="approved · risk low" review=approved risk=low "Guardian Review"`

#### Scenario: A review in progress
- **WHEN** the fake ACP agent reports that tool call in progress, its raw input's review `inProgress` with no risk level, and the dump is taken
- **THEN** the tool call's `--- entry` line has `review=in_progress` and no `risk=`

#### Scenario: A review a stop aborted
- **WHEN** the user presses escape while that review runs, and the fake ACP agent fails the tool call with no raw input and a raw result whose review is `aborted`, then ends the turn `cancelled`
- **THEN** the tool call's `--- entry` line has `status=failed`, `summary="aborted" review=aborted` and no `risk=`

### Requirement: Images in the dump
In an agent zone's dump, an image attachment's `--- attached` and `--- draft` lines SHALL give its kind as `image`, its type (`png`, `jpeg`, `gif` or `webp`), its name and its size, and never its bytes; an `--- attached` line SHALL also give its row's state (`closed`, `loading`, `shown`, `gone` or `undrawable`). While a prompt's attachments are being sent, the `--- prompt` line SHALL read `status=sending` with the bytes sent and the total. `--wait-for` SHALL match these lines.

#### Scenario: A draft image
- **WHEN** a 200 KiB PNG named `shot.png` waits in the prompt input, and the dump is taken
- **THEN** the dump has `--- draft index=0 kind=image type=png name="shot.png" bytes=204800`

#### Scenario: A sent image
- **WHEN** the user sent a prompt with that image, and the dump is taken
- **THEN** the dump has a line `--- attached entry=N index=0 kind=image id=1 type=png name="shot.png" bytes=204800 state=closed`

### Requirement: Attaching a file from the command line
`--attach-file PATH` SHALL be a debug step that attaches the file to the active agent zone's prompt as if it had been dropped there, so a case can attach an image without a pointer. A path that can't be read SHALL be a usage error at launch, naming the option, and the step SHALL do nothing in a terminal zone but say so in the dump.

#### Scenario: An image attached by a step
- **WHEN** Brindle runs `--attach-file shot.png --dump-screen-after 2` in an agent zone, `shot.png` being a PNG
- **THEN** the dump has a `--- draft` line of kind `image` and type `png`

#### Scenario: A file that isn't there
- **WHEN** Brindle is launched with `--attach-file /nonexistent`
- **THEN** it exits with status 2 before any window opens, naming `--attach-file`

### Requirement: Usage in the dump
In an agent zone's dump, while its conversation has a usage or a cost, the dump SHALL print `--- usage[ used=N size=N percent=P|none][ cost=AMOUNT currency="C"] level=normal|high label="TEXT"` after the `--- option` lines and before the first `--- entry` line: the tokens used and the window's size, the share (`none` for a size of 0), the cost as the agent sent it, whether it is nearly full, and the context usage button's text. `--wait-for` SHALL match it.

#### Scenario: Usage in the dump
- **WHEN** the fake ACP agent reports 29754 tokens of 400000, and the dump is taken
- **THEN** the dump has `--- usage used=29754 size=400000 percent=7 level=normal label="7% context"`

#### Scenario: Waiting for a full window
- **WHEN** Brindle runs `--wait-for 'level=high'` against a fake ACP agent that later reports 340000 tokens of 400000
- **THEN** the later steps run once the usage is marked nearly full

#### Scenario: No usage
- **WHEN** the agent has sent no usage, and the dump is taken
- **THEN** the dump has no `--- usage` line

### Requirement: The session's details in the dump
While an agent zone's conversation holds anything else its agent said of the session, the dump SHALL print `--- session-info[ updated="TIME"][ info=JSON][ usage=JSON][ omitted=N]` right after the `--- usage` line's place: the time the agent last said the conversation changed, every other key of its `session_info_update`s and of its `usage_update`s as compact JSON with each object's keys in order, and how many keys were left out. `--wait-for` SHALL match it.

#### Scenario: A cost and the session's details
- **WHEN** the fake ACP agent reports 29754 tokens of 400000 at 0.25 USD with `_meta` `{"_claude/model": "m"}`, then a `session_info_update` with `updatedAt` `2026-11-28T19:05:19.463Z`, and the dump is taken
- **THEN** the dump has `--- usage used=29754 size=400000 percent=7 cost=0.25 currency="USD" level=normal label="7% context"` followed by `--- session-info updated="2026-11-28T19:05:19.463Z" usage={"_meta":{"_claude/model":"m"}}`

### Requirement: Plans in the dump
An agent zone's dump SHALL print a `--- plan` line per plan before the conversation's entries, after the session's commands, options, usage and session info: its id, its kind, whether plans show open, and its progress and current step, or its title, path and text. A checklist's line SHALL be followed by a `--- plan-item` line per item, open or closed. Texts SHALL be escaped onto one line, and `--wait-for` SHALL match these lines.

#### Scenario: A Markdown plan in the dump
- **WHEN** the fake ACP agent reports a plan `design` as Markdown `# Migration` and a line below it, with the path `/p/PLAN.md`, and the dump is taken
- **THEN** the dump has `--- plan id="design" kind=markdown open=no title="Migration" path="/p/PLAN.md"` followed by the text, escaped, and no `--- plan-item` line for it

#### Scenario: A checklist in the dump
- **WHEN** the fake ACP agent reports an unnamed plan of two items, `Read the test` completed and `Fix it` in progress, and the dump is taken
- **THEN** the dump has `--- plan id="" kind=items done=1 total=2 open=no current="Fix it"`, then `--- plan-item plan="" index=0 status=completed priority=medium "Read the test"` and `--- plan-item plan="" index=1 status=in-progress priority=medium "Fix it"`

#### Scenario: Waiting for the plan to finish
- **WHEN** Brindle runs with `--wait-for 'done=2 total=2'` against a fake ACP agent that completes both items after a delay
- **THEN** the later steps run once both are completed

#### Scenario: Dismissed by an action
- **WHEN** Brindle runs `--action agent_dismiss_plan --dump-screen-after 2` while a plan shows
- **THEN** the dump has no `--- plan` line

#### Scenario: Opened by an action
- **WHEN** Brindle runs `--action toggle_agent_plan --dump-screen-after 2` while a plan shows
- **THEN** the plan's line has `open=yes`

### Requirement: Limits in the dump
While an agent zone's conversation holds limits it can read, the dump SHALL print `--- limits level=normal|high[ label="TEXT"][ overage=STATUS][ using-overage=yes|no][ overage-reason="…"]` after the `--- usage` line's place and before `--- session-info`: whether the limit is marked, the text shown under the prompt input (none when no window shows), and the overage state as the agent sent it. `--wait-for` SHALL match it.

#### Scenario: Limits and overage
- **WHEN** the fake ACP agent sends `_claude/rateLimit` with `overageStatus` `rejected`, `overageDisabledReason` `org_level_disabled`, `isUsingOverage` false, and `unifiedWindows` holding `five_hour` at 0.17 and `seven_day` at 0.81 with status `allowed_warning`, resetting in 2 days 5 hours, and the dump is taken
- **THEN** the dump has `--- limits level=high label="Week 81% · resets 2d" overage=rejected using-overage=no overage-reason="org_level_disabled"`

#### Scenario: Every window has reset
- **WHEN** every window the agent sent has a reset time in the past, and the dump is taken
- **THEN** the `--- limits` line has no `label`

#### Scenario: No limits
- **WHEN** the agent has sent no `_claude/rateLimit`, and the dump is taken
- **THEN** the dump has no `--- limits` line

### Requirement: Each limit in the dump
After the `--- limits` line, the dump SHALL print one `--- limit window=NAME[ minutes=M] percent=P|none resets=EPOCH|none status=allowed|warning|rejected|other:NAME[ shown][ expired]` per window it read, in the order the agent sent them: the window's name as sent, its length in minutes when the agent said it, its share rounded down, its reset in epoch seconds, its status (`allowed_warning` as `warning`), `shown` on the window under the prompt input, and `expired` once its reset has passed.

#### Scenario: Two windows
- **WHEN** the agent sends the limits of "Limits and overage", and the dump is taken
- **THEN** the dump has a `--- limit window=five_hour percent=17 …` line with `status=allowed`, then a `--- limit window=seven_day percent=81 …` line ending `status=warning shown`

#### Scenario: Expired
- **WHEN** every window the agent sent has a reset time in the past, and the dump is taken
- **THEN** each `--- limit` line ends with `expired`

#### Scenario: Codex's windows
- **WHEN** the conversation holds Codex's `rate_limits` with `primary` at 42 over 300 minutes and `secondary` at 81 over 10080 minutes, both resetting later, and the dump is taken
- **THEN** the dump has `--- limits level=high label="Week 81% · resets 2d"`, then a `--- limit window=primary minutes=300 percent=42 …` line with `status=allowed`, then a `--- limit window=secondary minutes=10080 percent=81 …` line ending `status=allowed shown`

### Requirement: Waiting for a line of the dump
Brindle SHALL support a repeatable `--wait-for-dump <TEXT>` step, which holds the steps after it until the dump `--dump-screen-after` would print at that moment, without its wait lines, contains TEXT, unescaped as for `--send`. It SHALL otherwise behave as `--wait-for` does: the same limit, warning and timeout. The dump SHALL print `--- wait-for-dump timeout "TEXT"` for each that timed out and `--- wait-for-dump pending "TEXT"` for each still waiting.

#### Scenario: Waiting for the palette
- **WHEN** Brindle runs with `--action open_command_palette --wait-for-dump '--- focus palette' --send 'split' --dump-screen-after 6`
- **THEN** the dump's input line holds `split`, and nothing was typed into the terminal

#### Scenario: A line that never shows
- **WHEN** Brindle runs with `--step-interval 0.1 --wait-for-dump 'NEVER' --dump-screen-after 6`
- **THEN** the dump contains the line `--- wait-for-dump timeout "NEVER"` and no `--- wait-for timeout` line

### Requirement: A run dumps as soon as its texts show
`--dump-when <TEXT>`, repeatable, SHALL make `--dump-screen-after <SECONDS>` the latest time for the dump rather than its time. Once the last step has run, Brindle SHALL print the dump and quit as soon as it contains every `--dump-when` TEXT, unescaped as for `--send`, and the dump printed SHALL be the one that matched. A run without `--dump-when` SHALL dump as "Debug automation hooks" says.

#### Scenario: Dumped when ready
- **WHEN** Brindle runs with `--send 'echo ready-$((1+1))\r' --dump-when 'ready-2' --dump-screen-after 20`
- **THEN** the dump shows `ready-2` and has no `--- dump-when` line, and Brindle has exited before 20 seconds have passed

#### Scenario: Not before the last step
- **WHEN** Brindle runs with `--action open_command_palette --key escape --dump-when '--- focus terminal' --dump-screen-after 10`
- **THEN** the dump shows no palette and focus on the terminal: it was taken after escape closed the palette, although focus was on the terminal before the first step too

#### Scenario: Every text must show
- **WHEN** Brindle runs with `--send 'echo a-$((1+1))\r' --send 'echo b-$((2+2))\r' --dump-when 'a-2' --dump-when 'b-4' --dump-screen-after 20`
- **THEN** the dump shows both `a-2` and `b-4`

### Requirement: A dump text that doesn't show by the deadline
When the deadline comes before every `--dump-when` TEXT has shown after the last step, Brindle SHALL print the dump then, as it would without `--dump-when`, followed by one `--- dump-when timeout "TEXT"` line (TEXT escaped onto one line) for each TEXT the dump doesn't contain, after the wait lines.

#### Scenario: A text that never shows
- **WHEN** Brindle runs with `--dump-when 'NEVER' --dump-screen-after 3`
- **THEN** the dump is printed about 3 seconds after the window opens, and its last line is `--- dump-when timeout "NEVER"`

#### Scenario: Steps still running at the deadline
- **WHEN** Brindle runs with `--wait-for 'NEVER' --dump-when 'NEVER' --dump-screen-after 3`
- **THEN** the dump has the line `--- wait-for pending "NEVER"`, followed by `--- dump-when timeout "NEVER"`

### Requirement: Ready pacing
A run with `--dump-when` SHALL be ready-paced. A `--wait-for` or `--wait-for-dump` step SHALL start looking as soon as the step before it has run, or when the window opens if it is the first step, and the step after a wait SHALL run as soon as the wait ends, found or timed out. Every other step SHALL keep the step interval after the step before it, and a first step that isn't a wait the usual one and a half intervals.

#### Scenario: A step after a wait runs at once
- **WHEN** Brindle runs with `--step-interval 10 --wait-for-dump '--- screen ' --send 'echo fast-$((2+2))\r' --dump-when 'fast-4' --dump-screen-after 8`
- **THEN** the dump shows `fast-4`, although at the interval's spacing the `--send` would be due 25 seconds after the window opens

#### Scenario: Plain steps keep the interval
- **WHEN** Brindle runs with `--step-interval 10 --wait-for-dump '--- screen ' --send 'echo one-$((0+1))\r' --send 'echo two-$((1+1))\r' --dump-when 'one-1' --dump-screen-after 8`
- **THEN** the dump, taken at the deadline, shows `one-1` and not `two-2`, since the second `--send` is due 10 seconds after the first

### Requirement: A stale wait is logged
In a ready-paced run, Brindle SHALL log a warning naming each wait step, and each `--dump-when` TEXT, whose text already showed just before the last step before it that isn't a wait ran: such a wait can't tell that step's effect, and with no interval before the next step it would let that step run too early.

#### Scenario: A wait for what was already there
- **WHEN** Brindle runs with `--send 'echo mark-$((3+3))\r' --wait-for 'mark-6' --send 'true\r' --wait-for 'mark-6' --dump-when 'mark-6' --dump-screen-after 10`
- **THEN** its log has a warning naming the second `--wait-for` and one naming the `--dump-when`, and none for the first `--wait-for`

### Requirement: Ready-paced runs are checked before the run
`--dump-when` without `--dump-screen-after`, or with `--latency-bench`, SHALL be refused as a usage error naming `--dump-when`, before any window opens, as the other debug steps are.

#### Scenario: No deadline
- **WHEN** Brindle runs with `--dump-when ready` and no `--dump-screen-after`
- **THEN** it prints usage naming `--dump-when` and exits with status 2, without opening a window

#### Scenario: With the latency benchmark
- **WHEN** Brindle runs with `--latency-bench 10 --dump-when ready --dump-screen-after 5`
- **THEN** it prints usage naming `--dump-when` and exits with status 2, without opening a window

### Requirement: Hidden notices in the dump
The screen dump of an agent zone SHALL list only the notices the zone draws. A drawn `detail` notice's line SHALL say `weight=detail`. When the zone hides one or more notices, the dump SHALL add one line `--- notices-hidden count=N`.

#### Scenario: One hidden
- **WHEN** an agent zone at `normal` holds one `detail` notice and one `normal` one, and its screen is dumped
- **THEN** the dump lists the `normal` notice and has the line `--- notices-hidden count=1`

#### Scenario: Shown with its weight
- **WHEN** the same zone is dumped after Toggle Detail Notices
- **THEN** the dump lists both notices, the `detail` one with `weight=detail`, and has no `notices-hidden` line

### Requirement: A launch from the command line never asks for a directory
`brindle agent` SHALL open its tab without the directory palette, whether it opens the window or is handed to the running Brindle: in `-d`, else the profile's `cwd`, else the directory the command runs in, as before; on a remote profile with neither `-d` nor a `cwd`, in the home directory there.

#### Scenario: Handed to the running Brindle
- **WHEN** Brindle runs, `Agent` sets no `cwd`, and the user runs `brindle agent Agent` in a shell in `~/src/brindle`
- **THEN** a tab opens at once whose agent session starts in `~/src/brindle`, and no directory palette opens

#### Scenario: A remote profile
- **WHEN** the SSH agent profile `A8 Claude` sets no `cwd` and the user runs `brindle agent 'A8 Claude'`
- **THEN** a tab opens whose agent session starts in the home directory on `A8`, and no directory palette opens

### Requirement: The directory palette in the dump
An open directory palette SHALL print in `--dump-screen-after` as `--- palette directory profile="…"[ host="…"] lookups=offered|not-offered|unreachable typed=none|checking|dir|missing|unchecked[ partial]`, `host` as a zone line names a remote host, followed by its rows as a palette list prints them, each row `label  detail`. `--wait-for` SHALL match these lines.

#### Scenario: Dumped
- **WHEN** the local agent profile `Fake` sets no `cwd`, the active shell is in `/tmp/w`, the user opens `Fake` from its shortcut, types `/tmp/w/s`, and `/tmp/w` holds the folder `src`, with `--dump-screen-after 3`
- **THEN** the dump holds `--- palette directory profile="Fake" lookups=offered typed=missing`, then the palette list line, then the rows `/tmp/w/s  not found` and `/tmp/w/src`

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

### Requirement: Relayed text in the dump
In an agent zone's dump, user-side text the agent sent during a live turn SHALL have its own entry kind, `--- entry N relayed[ after=M] open=yes|no "TEXT"`, `M` the entry it is nested under when there is one, `open=yes` while the zone's sheet shows it, and TEXT the whole text on one line. `--wait-for` SHALL match it.

#### Scenario: After a tool call
- **WHEN** the fake ACP agent reports tool call 3 and then sends the user-side text `continue` in the same turn, and the dump is taken
- **THEN** the dump has `--- entry 4 relayed after=3 open=no "continue"`, and no `--- entry 4 user` line

#### Scenario: A relayed text's sheet
- **WHEN** the user has pressed that relayed text's line, and the dump is taken
- **THEN** the dump has `--- entry 4 relayed after=3 open=yes "continue"`

### Requirement: Citations in the dump
Each citation in a rendered block SHALL add, after that block's line and its link lines, a `--- citation entry=N part=K target="URI" text="LABEL"[ title="…"][ description="…"] action=ACTION` line, ACTION as a link's. `--wait-for` SHALL match it.

#### Scenario: A web source
- **WHEN** entry 2 ends its paragraph with a resource link to `https://docs.rs/gpui` titled `gpui`, and the dump is taken
- **THEN** the dump has, after that paragraph's block line, `--- citation entry=2 part=0 target="https://docs.rs/gpui" text="docs.rs" title="gpui" action=open`

### Requirement: Failure records in the dump
In an agent zone's dump, a failure entry SHALL be a `--- entry N failure` line with its severity, category, revision, the actions its alert shows, its reason when it has one, and its title, followed by its details on a `--- failure-details` line when it has them.

#### Scenario: A rate limit
- **WHEN** the agent reports an error record `limit` revision 2 offering `retry`, titled `Rate limited`, no turn runs, and the dump is taken
- **THEN** the dump has `--- entry N failure severity=error category=limit revision=2 actions=retry "Rate limited"`

### Requirement: Compactions in the dump
In an agent zone's dump, a compaction entry SHALL be a `--- entry N compaction` line with its status, its trigger, tokens before and after and duration when known, its error when it failed, and its summary's length in bytes.

#### Scenario: A compaction
- **WHEN** an automatic compaction completed from 180000 to 42000 tokens in 5300 ms with a 900-byte summary, and the dump is taken
- **THEN** the dump has `--- entry N compaction status=completed trigger=automatic before=180000 after=42000 took=5300 summary=900`

### Requirement: The predicted prompt in the dump
In an agent zone's dump, a `--- suggestion "TEXT"` line SHALL follow the `--- prompt` line while the prompt input has the predicted prompt to show as ghost text, also while a draft hides it, TEXT the whole prediction.

#### Scenario: A prediction shown
- **WHEN** no turn runs, the agent predicted `Run the tests`, and the dump is taken
- **THEN** the dump has `--- suggestion "Run the tests"`

#### Scenario: No button while a turn runs
- **WHEN** the session holds a prediction, a turn is working, and the dump is taken
- **THEN** the dump has no `--- suggestion` line

### Requirement: AIR fields on option, tool, permission and command lines
In an agent zone's dump, an option's `--- option` line SHALL add ` recommended="VALUE"` when the agent recommends a choice, a tool call's `--- entry` line SHALL add ` hint=command|mcp|skill` when it has a hint and, for a command's, ` command-title="…"`, its title staying the call's own, a permission's SHALL add ` description="…"` when it has one, and the `--- commands` line SHALL add ` skills=N` when some commands are skills.

#### Scenario: A recommended model
- **WHEN** the agent's model option recommends `sonnet`, and the dump is taken
- **THEN** its `--- option` line has `recommended="sonnet"`

#### Scenario: An MCP call
- **WHEN** the agent reports an MCP tool call, and the dump is taken
- **THEN** its `--- entry` line has `hint=mcp`

#### Scenario: A described command
- **WHEN** the agent runs `cargo test` described as `Run the tests`, and the dump is taken
- **THEN** its `--- entry` line has `hint=command command-title="Run the tests"` and ends with `"cargo test"`

### Requirement: Pointer steps on window elements
The pointer steps (`--hover`, `--click`, `--right-click`, `--double-click`, `--press`, `--release`) SHALL take `POS` as a terminal cell, `[MODS-]COL,ROW`, or a window element, `[MODS-]@NAME[+FX,FY]`. An element step SHALL press the element painted under NAME in the last drawn frame, at fractions FX,FY of its bounds (each from 0 to 1, the centre by default). Neither form SHALL use synthetic OS-level input.

#### Scenario: Pressing a tab face
- **WHEN** a window has two tabs, the second active, and Brindle runs with `--click @tab:0 --dump-screen-after 3`
- **THEN** the dump shows the first tab active

#### Scenario: Pressing near an element's corner
- **WHEN** the close confirmation is open and Brindle runs with `--click @backdrop+0.02,0.02`
- **THEN** the press lands on the backdrop near the window's top left corner, outside the dialog, and the confirmation closes without closing the zone

#### Scenario: Modifiers on an element step
- **WHEN** an agent message's first part holds an `https` link, `BRINDLE_LINK_OPENER` names a script that records its argument, and Brindle runs with `--click ctrl-@link:2.0.0`
- **THEN** the script records the link's target, and the same step without `ctrl-` records nothing

### Requirement: Double-click debug step
Brindle SHALL support a repeatable `--double-click <POS>` step that presses and releases the left button twice at POS, the second press and release with a click count of 2, as a real double-click arrives. `POS` SHALL take either form.

#### Scenario: Double-clicking a profile row
- **WHEN** the settings dialog shows the Profiles list with a terminal profile `Shell`, and Brindle runs with `--double-click @settings-row:Shell --dump-screen-after 3`
- **THEN** the dump's `--- settings` line shows `mode=editor name=Shell`

#### Scenario: Double-clicking a word in a terminal
- **WHEN** the active terminal shows `hello world` on row 0 and Brindle runs with `--double-click 1,0 --dump-screen-after 3`
- **THEN** the dump's selection line holds `hello`

### Requirement: Window element names
Element names SHALL number things as the dump numbers them. The window's names SHALL be `tab:N` and `tab-close:N` (N the tab's place, as the tab lines count), `new-tab`, `profile-menu` (the strip's `⌄`), `menu-item:N` (N as an open menu's `highlighted=N` counts, separators included), `palette-row:N` (N as a palette's `highlighted=N` counts), and `zone:ID`, `zone-header:ID`, `zone-split-right:ID`, `zone-split-down:ID` and `zone-close:ID`.

#### Scenario: Opening a profile from the profile menu
- **WHEN** the config has profiles `Shell` and `Fake`, and Brindle runs with `--click @profile-menu --wait-for-dump '--- menu' --click @menu-item:1 --dump-screen-after 4`, where the menu lists `Fake` at entry 1
- **THEN** the dump shows a new tab of profile `Fake`, active

#### Scenario: Pressing a zone's header button
- **WHEN** the active tab has two zones with ids 1 and 2, each an idle shell, and Brindle runs with `--click @zone-close:2 --dump-screen-after 3`
- **THEN** the dump has no `--- zones` line and shows zone 1's screen

### Requirement: Agent zone control names
An agent zone's controls SHALL be named by the words its focus stops print on the dump's focus line, such as `prompt`, `stop`, `continue`, `queued:send-now`, `queued:remove`, `login:ID`, `permission:N:OPTION`, `failure:N:ACTION`, `sheet:close` and `attachment:N:I`, and its scroll-to-bottom button, Earlier row, and prompt input's `+`, submit and option buttons `scroll-to-bottom`, `earlier`, `prompt-add`, `submit` and `option:ID` (ID as the `--- option` lines print it).

#### Scenario: Answering a permission by a press
- **WHEN** an agent zone shows a pending permission at entry 3 with an option `allow-once`, and Brindle runs with `--click @permission:3:allow-once --dump-screen-after 3`
- **THEN** the dump's entry line for 3 reads `outcome=selected:allow-once`

#### Scenario: A press on the stop button
- **WHEN** an agent zone's turn is working, and Brindle runs with `--click @stop`
- **THEN** the turn ends as cancelled, as it does on escape

#### Scenario: A message's copy button
- **WHEN** an agent zone shows agent message 2, and Brindle runs with `--click @copy-message:2 --action text_input_paste --dump-screen-after 4`
- **THEN** the dump's `--- input` line holds message 2's Markdown source

#### Scenario: Sending a queued message now by a press
- **WHEN** an agent zone's turn runs with `next` queued and `Send now` offered, and Brindle runs with `--click @queued:send-now`
- **THEN** `next` is sent as a press of `Send now` sends it

### Requirement: Agent zone entry names
An agent zone's entries SHALL be named `entry:N`, `copy-message:N`, `thought:N`, `tool:N` (a tool call's line) and `steps:N` (a step group's summary), N as the entry lines number them, and a part's items `copy-code:N.P.K`, `copy-table-md:N.P.K`, `copy-table-html:N.P.K`, `link:N.P.K` and `citation:N.P.K`, as the `--- block`, `--- link` and `--- citation` lines number them, K from 0 in their order.

#### Scenario: A thought's trigger
- **WHEN** an agent zone shows thought 2 closed, and Brindle runs with `--click @thought:2 --dump-screen-after 3`
- **THEN** the dump's entry line for 2 reads `thought open=true`

#### Scenario: A code block's copy button
- **WHEN** agent message 2's second part is a code block, and Brindle runs with `--click @copy-code:2.1.0 --action text_input_paste --dump-screen-after 4`
- **THEN** the dump's `--- input` line holds that block's code exactly

#### Scenario: A table's copy button
- **WHEN** agent message 2's first part is a table, and Brindle runs with `--click @copy-table-md:2.0.0 --action text_input_paste --dump-screen-after 4`
- **THEN** the dump's `--- input` line holds that table's Markdown

### Requirement: Confirmation element names
The close and link confirmations' buttons SHALL be named as their focus stops are, `confirm:cancel`, `confirm:close` and `confirm:open`, and an open modal's backdrop `backdrop`, whose bounds are the window's.

#### Scenario: Opening a link from its confirmation
- **WHEN** `BRINDLE_LINK_OPENER` records its argument, the link confirmation shows `mailto:dev@example.com`, and Brindle runs with `--click @confirm:open`
- **THEN** the script records `mailto:dev@example.com`, and focus returns to the agent zone's prompt

### Requirement: Agent zone names resolve in the active zone
An agent zone's names SHALL take an optional zone, `ZONE/NAME` (such as `@2/stop`). A name SHALL resolve to the one element painted under it in the zone it names, else in the active zone, else the only one painted in the window.

#### Scenario: Two agent zones
- **WHEN** a tab has agent zones 1 and 2, both working, zone 2 active, and Brindle runs with `--click @1/stop`
- **THEN** zone 1's turn is cancelled and zone 2's keeps working

#### Scenario: Unqualified in the active zone
- **WHEN** the same tab runs `--click @stop`
- **THEN** zone 2's turn is cancelled and zone 1's keeps working

### Requirement: How a pointer step presses
Both forms SHALL be delivered through the window's own input dispatch and hit-testing, as real pointer input is, with a frame drawn before each event. A cell SHALL be pressed at its centre in the active terminal. Modifiers SHALL change before the step's first event; a hover SHALL keep them held until a later step changes them, and a click, double-click or release SHALL let them go after. A press SHALL set focus and pointer modality only where a real one does.

#### Scenario: A link under a press with a frame between
- **WHEN** an agent message's link is pressed with `--click ctrl-@link:2.0.0`
- **THEN** the link opens, which needs the frame drawn after the press before the release

#### Scenario: Pointer modality from a press
- **WHEN** an agent zone and a terminal zone share a tab, the terminal active, and Brindle runs with `--click @zone:1` on the agent zone, with no `--modality` step
- **THEN** the dump's focus line reads `--- focus agent stop=prompt modality=pointer`

#### Scenario: A held press drags
- **WHEN** a shell shows two lines, and Brindle runs with `--press 0,0 --hover 4,1 --release 4,1 --dump-screen-after 4`
- **THEN** the dump's selection line holds the text from the first line's start to the second line's fifth cell

#### Scenario: A cell under an overlay
- **WHEN** the close confirmation is open over a terminal, and Brindle runs with `--click 3,3`
- **THEN** the press lands on the backdrop, as a real one would, and the terminal gets no press

### Requirement: Pointer steps that press nothing
A pointer step that finds nothing to press SHALL press nothing, let the remaining steps run, and add `--- pointer-step missed "POS" reason=absent|hidden|ambiguous|no-terminal` to the dump after the wait lines: no element painted under the name, one painted but scrolled out of view, more than one with no zone to choose, or a cell with no terminal painted in the active zone. A run with no miss SHALL print no such line.

#### Scenario: A name not painted
- **WHEN** no confirmation is open and Brindle runs with `--click @confirm:cancel --dump-screen-after 3`
- **THEN** the dump has `--- pointer-step missed "@confirm:cancel" reason=absent`, and the window is unchanged

#### Scenario: A cell in an agent zone
- **WHEN** the active zone is an agent zone and Brindle runs with `--click 3,1 --dump-screen-after 3`
- **THEN** the dump has `--- pointer-step missed "3,1" reason=no-terminal`

### Requirement: Painted targets in the dump
In a run with an element step, `--dump-screen-after` SHALL print one `--- hit NAME rect=X,Y,W,H[ hidden]` line per element named in the last drawn frame (logical window pixels, rounded, sorted by name), before the motion line. A run with no element step SHALL print none.

#### Scenario: Hit lines with an element step
- **WHEN** Brindle runs with two tabs and `--hover @tab:1 --dump-screen-after 3`
- **THEN** the dump has `--- hit tab:0 rect=…` and `--- hit tab:1 rect=…` lines before its `--- motion` line

#### Scenario: No hit lines without one
- **WHEN** Brindle runs with `--click 0,0 --dump-screen-after 3`
- **THEN** the dump has no `--- hit` line

### Requirement: Held presses are checked before the run
A `--release` with no `--press` held before it, and a `--press` while one is held, SHALL be refused as usage errors naming the step, before any window opens.

#### Scenario: A release with nothing held
- **WHEN** Brindle runs with `--release @tab:0 --dump-screen-after 3`
- **THEN** it prints usage naming `--release` and exits with status 2, without opening a window

#### Scenario: A second press while one is held
- **WHEN** Brindle runs with `--press 0,0 --press @tab:1 --dump-screen-after 3`
- **THEN** it prints usage naming `--press` and `@tab:1` and exits with status 2, without opening a window

### Requirement: Desktop directory for tests
When `BRINDLE_TEST_DESKTOP_DIR` is set and not empty, `--install-desktop` and `--uninstall-desktop` without `--prefix`, and a running Brindle's launcher icons, SHALL use that directory in place of the user's data directory on Linux and of the Start Menu Programs folder on Windows, and SHALL leave the toasts' registration alone. It injects no fault, so release builds honour it too.

#### Scenario: Isolated install on Linux
- **WHEN** a test runs `brindle --install-desktop` with `BRINDLE_TEST_DESKTOP_DIR=/tmp/case-1/desktop`
- **THEN** the entry and icon are written under `/tmp/case-1/desktop/applications/` and `/tmp/case-1/desktop/icons/`, and nothing under `~/.local/share` changes

#### Scenario: Isolated shortcut on Windows
- **WHEN** a test runs `brindle --install-desktop` with `BRINDLE_TEST_DESKTOP_DIR=C:\Temp\case-1\desktop`
- **THEN** `Brindle.lnk` is written in `C:\Temp\case-1\desktop`, the user's Start Menu is unchanged, and Brindle's notification registration is untouched

#### Scenario: Isolated run
- **WHEN** an end-to-end case runs Brindle with a theme of its own
- **THEN** the user's shortcut, installed icon and toast icon are unchanged

### Requirement: The dump shows the app icon
`--dump-screen-after` SHALL print one `--- icon` line before the `--- motion` line: `kind=shipped` or `kind=themed tile=#TOP,#BOTTOM coat=#TOP,#MIDDLE,#BOTTOM` for the window's icon, then `window=exe|themed|pending|none|failed` (`none` where windows take the desktop entry's icon), then `launcher=updated|unchanged|pending|skipped:not-installed|skipped:elevated|skipped:not-instance|failed` for the config theme's launcher icons.

#### Scenario: Themed window
- **WHEN** Brindle runs on Windows with a custom global theme whose accent is `#5f87d7` and `--dump-screen-after 3`
- **THEN** stdout has an `--- icon kind=themed` line whose coat's middle colour is `#5f87d7`, with `window=themed`

#### Scenario: Linux without an install
- **WHEN** Brindle runs on Linux with `BRINDLE_TEST_DESKTOP_DIR` naming an empty directory and `--dump-screen-after 3`
- **THEN** its `--- icon` line ends `window=none launcher=skipped:not-installed`

#### Scenario: Default theme
- **WHEN** Brindle runs with `theme = "brindle-dark"` and `--dump-screen-after 3`
- **THEN** its `--- icon` line starts `--- icon kind=shipped`

### Requirement: Message phases in the dump
In an agent zone's dump, an agent message's `--- entry` line SHALL name its phase when it has one, as `phase=commentary` or `phase=final_answer` after the word `agent`, and, for a commentary message the zone draws as a step, `step=yes` and whether the sheet shows it (`open=yes` or `open=no`). A message with no phase SHALL be dumped as before. `--wait-for` SHALL match these lines.

#### Scenario: Commentary in the dump
- **WHEN** the fake ACP agent streams `Checking.` as commentary during a working turn, and the dump is taken
- **THEN** the dump has `--- entry 2 agent phase=commentary step=yes open=no "Checking."`

#### Scenario: No phase in the dump
- **WHEN** the fake ACP agent answers `Hello!` with no phase, and the dump is taken
- **THEN** the dump has `--- entry 2 agent "Hello!"`

### Requirement: Commands that set an option in the dump
In an agent zone's dump, the `--- commands` line SHALL end with `sets=N` when N of the session's commands set an option that the session has, and the `--- completion` block's row of such a command SHALL end with `(On)` while the option holds the command's value, as a row of Brindle's own command ends with `(Brindle)`.

#### Scenario: Codex's plan command
- **WHEN** the fake ACP agent offers `plan`, which sets its option `collaboration_mode` to `plan`, and `compact`, and the dump is taken
- **THEN** the dump's commands line reads `--- commands count=2 sets=1`

#### Scenario: On in the list
- **WHEN** the collaboration mode is `plan`, and Brindle runs `--send '/pl' --dump-screen-after 2`
- **THEN** the `--- completion` block's row for `/plan` ends with `(On)`

### Requirement: What the server read in the dump
While an agent zone's conversation holds anything the server read of it from the agent's own files, the `--- session-info` line SHALL print it as ` files=JSON` after its `usage=` field's place and before `omitted=`: by source, as compact JSON with each object's keys in order. The line SHALL be printed for it even when the agent said nothing else of the session.

#### Scenario: What the server read
- **WHEN** the conversation holds Codex's `rate_limits` with `plan_type` `plus` and `credits` `{"has_credits": false, "unlimited": false, "balance": null}`, and the dump is taken
- **THEN** the `--- session-info` line has `files={"codex":{"rate_limits":{…,"plan_type":"plus",…},"timestamp":"…"}}`, holding the credits as read

#### Scenario: Nothing read
- **WHEN** the agent isn't Codex, and the dump is taken
- **THEN** the `--- session-info` line, when there is one, has no `files=`

### Requirement: Copilot's credits in the dump
While an agent zone shows Copilot's AI credits, the dump's `--- usage` line SHALL be printed even with no usage or cost, and SHALL carry ` credits=NANO`, the summed credits in nano-units, after the cost's place and before `level=`. Its `label` SHALL be the context usage button's text, as for a usage or a cost.

#### Scenario: Copilot's credits alone
- **WHEN** the conversation has no usage and holds Copilot's credits of 1250000000 from 2 records, and the dump is taken
- **THEN** the dump has `--- usage credits=1250000000 level=normal label="1.25 AI credits"`, and its `--- session-info` line's `files=` holds the `copilot` sums as read

#### Scenario: With the usage
- **WHEN** the conversation's usage is 29754 tokens of 400000 and it holds Copilot's credits of 1250000000, and the dump is taken
- **THEN** the dump has `--- usage used=29754 size=400000 percent=7 credits=1250000000 level=normal label="7% context"`

#### Scenario: Not Copilot
- **WHEN** the agent isn't Copilot, and the dump is taken
- **THEN** no `--- usage` line has `credits=`

### Requirement: Starting values on the command line
Under `agent`, Brindle SHALL accept `-o/--option KEY=VALUE`, any number of times and in any order with PROFILE, `-d` and `-p`: a starting value for the new conversation the launch opens, KEY named as a profile's `options` key. VALUE `true` or `false` SHALL be an on/off value, any other a text. A launch's value SHALL replace the profile's for the same key, ignoring ASCII case, and SHALL be set after the profile's others.

#### Scenario: A one-off model
- **WHEN** profile `Claude` sets `options = { mode = "plan", model = "sonnet" }`, and the user runs `brindle agent Claude -o model=opus -p 'review this'`
- **THEN** an active agent tab of `Claude` opens whose agent session is started with the starting values `mode` `plan` and `model` `opus`, and `review this` is sent once they are set

#### Scenario: An on/off value
- **WHEN** the user runs `brindle agent Claude -o fast=true`
- **THEN** the agent session is started with the on value for `fast`, as the profile's `fast = true` would give

#### Scenario: Keys compared without case
- **WHEN** profile `Claude` sets `options = { model = "sonnet" }`, and the user runs `brindle agent Claude -o Model=haiku`
- **THEN** the agent session is started with the one starting value `Model` `haiku`

### Requirement: Command-line starting values that can't be used
These SHALL print usage naming the option and exit with status 2, opening no window: a value with no `=`; an empty KEY or VALUE; a KEY or VALUE over 1 KiB or holding a control character; a KEY given twice, ignoring ASCII case; over 32 values; `-o` under `terminal`, with no subcommand, or with `-c` or `-r`.

#### Scenario: No equals sign
- **WHEN** the user runs `brindle agent Claude -o plan`
- **THEN** Brindle prints usage naming `-o` and saying a value is KEY=VALUE, and exits with status 2 without opening a window

#### Scenario: With a continue
- **WHEN** the user runs `brindle agent Claude -c -o model=opus`
- **THEN** Brindle prints usage naming `-o` and saying a continued conversation keeps its own values, and exits with status 2 without opening a window

#### Scenario: Under the terminal subcommand
- **WHEN** the user runs `brindle terminal Work -o mode=plan`
- **THEN** Brindle prints usage saying `-o` belongs to `brindle agent`, and exits with status 2 without opening a window

### Requirement: Too many starting values with the profile's
A launch whose `-o` values and its profile's `options` together name more than 32 keys SHALL be refused by the Brindle that would open the tab, against its own config, as an unknown profile is: with status 2 and nothing opened.

#### Scenario: Too many with the profile's
- **WHEN** profile `Claude` sets 30 starting options, and the user runs `brindle agent Claude` with three `-o` values naming other keys
- **THEN** the launch prints that a conversation takes at most 32 starting values, and exits with status 2 without opening a tab

### Requirement: A launch's starting values handed to a running Brindle
A `brindle agent` launch with `-o` handed to a running Brindle SHALL carry its values, which that Brindle SHALL use for the tab it opens. A running Brindle from before `-o` SHALL NOT open a tab without them: the launch SHALL print that the running Brindle is older and can't take `--option` values, and exit with status 1.

#### Scenario: Handed to this version
- **WHEN** Brindle runs, and the user runs `brindle agent Claude -o mode=plan` in a shell
- **THEN** the `brindle` command exits, and Brindle's window gains an active agent tab of `Claude` started with the starting value `mode` `plan`

#### Scenario: Handed to an older Brindle
- **WHEN** a Brindle from before this change runs, and the user runs `brindle agent Claude -o mode=plan` with this version
- **THEN** no tab opens, the launch prints that the running Brindle is older and can't take `--option` values, and exits with status 1

### Requirement: Agent zone text names
An agent zone's selectable texts (a paragraph, a heading, a list item's text, a quote's text, a table cell, a code block's code) SHALL be named `text:N.P.K`, N and P as the `--- block` lines number entries and parts, and K from 0 in reading order within the part. A thought's texts SHALL be numbered as part 0 of its entry, and a user message's part P's text as `text:N.P.0`.

#### Scenario: Selecting a paragraph by its name
- **WHEN** agent message 2's first part is the paragraph `Hello there`, and Brindle runs with `--press @text:2.0.0+0,0.5 --release @text:2.0.0+1,0.5 --dump-screen-after 3`
- **THEN** the dump has `--- agent-selection from=2.0.0:0 to=2.0.0:11 "Hello there"`

### Requirement: The conversation's selection in the dump
While text is selected in an agent zone's conversation, its dump SHALL print, after the entry lines, `--- agent-selection from=N.P.K:B to=N.P.K:B[ dragging] "TEXT"`: the selection's start and end in reading order, each as the text's name `N.P.K` (as `text:N.P.K` numbers it) and a byte offset B in that text, ` dragging` while the drag is held, and TEXT what `Copy` would give, escaped onto one line. With nothing selected it SHALL print no such line. `--wait-for` SHALL match it.

#### Scenario: A selection across two parts of a message
- **WHEN** entry 2 is the agent's message of the paragraphs `Hi there` and `Bye`, and the user has dragged from before `Hi` to after `Bye`
- **THEN** the dump has `--- agent-selection from=2.0.0:0 to=2.1.0:3 "Hi there\n\nBye"`

#### Scenario: A double-clicked word
- **WHEN** agent message 2's first part is the paragraph `Hello there`, and Brindle runs with `--double-click @text:2.0.0+0.1,0.5 --dump-screen-after 3`
- **THEN** the dump has `--- agent-selection from=2.0.0:0 to=2.0.0:5 "Hello"`

#### Scenario: No selection
- **WHEN** nothing is selected in the conversation and the dump is taken
- **THEN** the dump has no `--- agent-selection` line

### Requirement: Settings tab element names
The settings tab's controls SHALL be named `settings-section:NAME` (a section by its name), `settings-row:NAME` (a list's row by the profile's or theme's name) and `settings-field:LABEL`, LABEL the word its `--- focus settings stop=` and `field=` print for that control, such as `Edit`, `Add option` or `option 1 remove`. `--dump-screen-after` SHALL print the `--- settings` line while the settings tab is the active tab.

#### Scenario: Closing the settings tab
- **WHEN** the settings tab shows a profile's editor, and Brindle runs with `--action close_tab --dump-screen-after 3`
- **THEN** the dump has no `--- settings` line, and the tab that was active before settings opened is active

#### Scenario: Another tab active
- **WHEN** the settings tab is open but a terminal tab is active, and Brindle runs with `--dump-screen-after 3`
- **THEN** the dump has no `--- settings` line

### Requirement: The secret subcommand
Brindle SHALL accept `secret set NAME`, `secret rm NAME` and `secret list`, which open no window and act on the store directly when they can without a prompt. `set` SHALL read the value from standard input to its end, dropping one trailing newline, and refuse a terminal or empty standard input. `list` SHALL print names only, one per line. `rm` of a name not in the store SHALL succeed.

#### Scenario: Set from a pipe
- **WHEN** the user runs `pass show openai | brindle secret set openai` while the store is open
- **THEN** the store holds the value for `openai`, without its trailing newline, and Brindle exits with status 0

#### Scenario: Interactive standard input refused
- **WHEN** the user runs `brindle secret set openai` in a terminal without redirecting standard input
- **THEN** Brindle exits with status 2 and says the value is read from standard input, for example `brindle secret set openai < file`, and nothing is stored

#### Scenario: A value as an argument
- **WHEN** the user runs `brindle secret set openai sk-123`
- **THEN** Brindle exits with status 2, says `set` takes the value only from standard input, and nothing is stored

#### Scenario: List
- **WHEN** the store holds `github` and `openai`, and the user runs `brindle secret list`
- **THEN** Brindle prints `github` and `openai`, one per line, and no value

### Requirement: The secret subcommand without a store
The `secret` subcommands SHALL NOT show an unlock prompt or search a locked Linux keyring. When the store is locked to them, `set`, `rm` and a `list` that can't read names SHALL send their request over the single-instance pipe to the running instance, which carries it out only while unlocked; otherwise they SHALL exit 1 saying "secrets are locked; unlock them in Brindle". With no store, they SHALL exit 1 with the reason. The value SHALL NOT appear in debug output.

#### Scenario: No store
- **WHEN** no Secret Service provider runs on Linux, and the user runs `brindle secret list`
- **THEN** Brindle exits with status 1 and says the secret store isn't available and why

#### Scenario: Locked with Brindle unlocked
- **WHEN** the store is locked to new processes (on Windows, always), a running Brindle has its secrets unlocked, and the user runs `pass show openai | brindle secret set openai`
- **THEN** no prompt appears, the running Brindle stores the value, and the command exits with status 0

#### Scenario: Locked everywhere
- **WHEN** the store is locked, the running Brindle's secrets are locked too, and a script runs `brindle secret rm openai`
- **THEN** no prompt appears, nothing is removed, and the command exits with status 1 saying secrets are locked and to unlock them in Brindle

#### Scenario: List while locked
- **WHEN** the Windows store is locked and holds `github`, and an agent runs `brindle secret list`
- **THEN** no prompt appears, and Brindle prints `github`

#### Scenario: List while a Linux keyring is locked
- **WHEN** the Linux keyring is locked and holds `github`, and an agent runs `brindle secret list`
- **THEN** no prompt appears and the keyring isn't searched; a running Brindle with its secrets unlocked lists its names and the command prints `github`; otherwise the command exits with status 1 saying secrets are locked and to unlock them in Brindle

### Requirement: A message sent now in the dump
In an agent zone's dump, a `--- send-now how=steer|stop` line SHALL follow the `--- queued waiting` line while its `Send now` button shows, saying what it does. A message on its way SHALL read `--- queued sending how=steering|stopping remove=no|remove|discard "TEXT"`, `remove` naming its row's button, and a held one the agent may have `reason=unconfirmed`. A user message a running turn took SHALL add ` steered=yes` to its entry line. `--wait-for` SHALL match these lines.

#### Scenario: Offered
- **WHEN** an agent without steering works, `next` is queued, and the dump is taken
- **THEN** the dump has `--- queued waiting "next"` followed by `--- send-now how=stop`

#### Scenario: With the agent
- **WHEN** `next` was given to the running turn, the agent hasn't answered, and the dump is taken
- **THEN** the dump has `--- queued sending how=steering remove=no "next"` and no `--- send-now` line

#### Scenario: Taken by the turn
- **WHEN** the running turn took `next` as entry 3, and the dump is taken
- **THEN** the dump has `--- entry 3 user steered=yes "next"` and no `--- queued` line

### Requirement: A request that lost something in the dump
When all that a pending permission request's row says is that something of it is missing, its line in the dump SHALL have `details=incomplete`. When the row shows a tool call that can't be read as it was sent, the line SHALL have `details=unread`.

#### Scenario: A call that isn't held
- **WHEN** a pending permission names a tool call that the zone doesn't hold, and the dump is taken
- **THEN** its line has `details=incomplete`, and not `details=none`

### Requirement: The UI token export carries the code colours
`--export-ui-tokens` SHALL also set, in each built-in theme's rule, the seven colours of a highlighted code block's roles (`--code-comment`, `--code-keyword`, `--code-string`, `--code-constant`, `--code-entity`, `--code-variable`, `--code-tag`), as Brindle's window set draws them in that theme.

#### Scenario: Export the code colours
- **WHEN** the user runs `brindle --export-ui-tokens`
- **THEN** every built-in theme's rule sets the seven `--code-*` colours, and the process exits 0 without opening a window

### Requirement: Sent files in the dump
In an agent zone's dump, a sent-files entry's `--- entry` line SHALL give its kind as `sent`, how many files it holds, `state=looking|looked`, and its caption when it has one, followed by one `--- sent` line for each file with its entry, index, name, path, and its size, `why=missing|not-a-file|unreadable|network|too-slow|hidden`, or `looking` while it is still to be looked at. `--wait-for` SHALL match these lines.

#### Scenario: A file and a missing one
- **WHEN** a conversation loaded again holds a call that sent `/p/a.png`, of 2048 bytes, and `/p/gone.png`, which is gone, and the dump is taken
- **THEN** the dump has `--- sent entry=N index=0 name="a.png" path="/p/a.png" bytes=2048` and `--- sent entry=N index=1 name="gone.png" path="/p/gone.png" why=missing`

### Requirement: Pressing a sent file's row
The pointer steps SHALL take a sent file's row as `@sent:ENTRY.INDEX`.

#### Scenario: A click on a row
- **WHEN** `BRINDLE_FOLDER_OPENER` records its argument, entry 4 holds the sent file `/p/report.pdf`, and Brindle runs with `--click @sent:4.0`
- **THEN** the program was run once, with `/p/report.pdf`

### Requirement: Brindle's own approval in the dump
In an agent zone's dump, the `--- entry` line of a tool call whose permission Brindle answered SHALL add `allowed-by=brindle`.

#### Scenario: Allowed by Brindle
- **WHEN** Brindle allowed a call of its own `send_files`, and the dump is taken
- **THEN** that call's `--- entry` line has `allowed-by=brindle`, and the dump has no pending permission

### Requirement: Sent pictures in the dump
In an agent zone's dump, a sent image's `--- sent` line SHALL add its type, its dimensions, and its thumbnail's state (`waiting`, `loading`, `shown`, or `failed`), and the line of a file being shown in its folder SHALL add `showing=downloading|failed`. No line SHALL hold a file's bytes. `--wait-for` SHALL match these lines.

#### Scenario: A thumbnail
- **WHEN** an agent sent `a.png`, a PNG of 640 by 480 pixels, its thumbnail shows, and the dump is taken
- **THEN** its `--- sent` line has `type=png width=640 height=480 thumbnail=shown`

### Requirement: The image view in the dump
While an agent zone's image view is open, the dump SHALL print `--- image-view entry=N index=N at=N of=N state=loading|shown|failed name="NAME"`. The pointer steps SHALL take a thumbnail as `@sent:ENTRY.INDEX`, and the view's buttons as `@image-view:previous`, `@image-view:next`, `@image-view:show`, and `@image-view:close`.

#### Scenario: The view is open
- **WHEN** the user opened the second of three sent images, `b.png`, and the dump is taken once it shows
- **THEN** the dump has a line `--- image-view entry=N index=1 at=2 of=3 state=shown name="b.png"`
