# background-indicator Specification

## Purpose

Show on the desktop that this machine's terminal server is running sessions no Brindle window shows, how many terminals and agents they are and whether an agent waits for the user, and let the user open them or end them from there.

## Requirements

### Requirement: The indicator shows background sessions
While this machine's terminal server has a session in the background, Brindle SHALL show an indicator; otherwise it SHALL show none. A session is in the background when no client is attached to it and either it was detached explicitly or its last client left at least 10 s earlier. Each server directory SHALL have at most one indicator, and an elevated Brindle's server on Windows none.

#### Scenario: Quit with local tabs
- **WHEN** Brindle has two local tabs and the user quits it
- **THEN** within a few seconds the indicator shows two terminals in the background

#### Scenario: Relaunch
- **WHEN** the indicator shows, and the user launches Brindle, which reattaches every background session
- **THEN** within a few seconds the indicator is no longer shown

#### Scenario: Brindle ends without quitting
- **WHEN** Brindle has a local tab and is killed with SIGKILL, or ended with `taskkill /F` on Windows
- **THEN** about 10 s later the indicator shows one terminal in the background

#### Scenario: A client reconnecting
- **WHEN** the core restarts while Brindle has local tabs open, and Brindle reconnects within the reconnect grace period
- **THEN** the indicator is not shown at any time

#### Scenario: Two servers
- **WHEN** two Brindles run with different `BRINDLE_SERVER_DIR`s, and each quits leaving a session
- **THEN** two indicators show, one for each server

#### Scenario: Elevated Brindle
- **WHEN** an elevated Brindle on Windows quits leaving a local session
- **THEN** no indicator shows for the elevated server

### Requirement: The indicator counts terminals and agents
The indicator SHALL say how many background sessions are terminals and how many are agents, and how many of those agents wait for a permission. While one does, the indicator SHALL look different from its usual look, and SHALL return to it once none does.

#### Scenario: Terminals and an agent
- **WHEN** two terminal sessions and one agent session are in the background
- **THEN** the indicator's tooltip reads `Brindle: 2 terminals and 1 agent in the background`

#### Scenario: An agent waits
- **WHEN** a background agent session's agent asks for a permission
- **THEN** within a few seconds the indicator shows its attention look, and its tooltip adds `1 agent needs you`

#### Scenario: Answered
- **WHEN** the user opens Brindle on that session and answers the permission, and quits again
- **THEN** the indicator shows its usual look

### Requirement: The indicator's form on each platform
On Windows the indicator SHALL be an icon in the taskbar's notification area. On Linux it SHALL be a StatusNotifierItem on the session bus, shown as active while sessions are in the background and as needing attention while an agent waits, and as passive while none is in the background.

#### Scenario: Windows
- **WHEN** a session goes to the background on Windows
- **THEN** a Brindle icon is in the notification area, shown or in its overflow as the user's taskbar settings place it

#### Scenario: KDE Plasma
- **WHEN** a session goes to the background in a Plasma session
- **THEN** a Brindle icon is in the system tray, and a press on it opens its menu or Brindle as the panel does for other items

### Requirement: A notification where Linux has no tray
On Linux, when no StatusNotifierItem host is registered on the session bus, the indicator SHALL instead send a desktop notification when sessions go to the background and again when a background agent starts waiting for a permission, saying what the tooltip would. Clicking it SHALL open Brindle. It SHALL be closed once nothing is in the background. With neither a host nor a notification service, nothing SHALL be shown.

#### Scenario: GNOME without the extension
- **WHEN** Brindle quits leaving a session in a GNOME session without the AppIndicator extension
- **THEN** a notification says one terminal is in the background, and clicking it opens Brindle, which reattaches the session

#### Scenario: Nothing left in the background
- **WHEN** that notification is still listed, and the user relaunches Brindle
- **THEN** the notification is withdrawn

### Requirement: The indicator's menu
The indicator's menu SHALL offer Open Brindle, which launches Brindle as a plain launch does (attaching the detached sessions, or raising a running Brindle), then one item per background session, at most 20 and then one that opens Brindle, each naming the session's title or command, and for an agent its activity. Choosing a session's item SHALL open a tab attached to it, as `brindle --attach ID` does.

#### Scenario: Open Brindle
- **WHEN** two terminals are in the background and no Brindle runs, and the user chooses Open Brindle
- **THEN** Brindle opens with both sessions attached, and the indicator is no longer shown

#### Scenario: One session
- **WHEN** a background session runs `htop`, and the user chooses its item while a Brindle window is open
- **THEN** that window opens a tab attached to the `htop` session

#### Scenario: A session that changed under the menu
- **WHEN** the session an item names has ended, or its id now belongs to another session, by the time the user chooses it
- **THEN** no tab opens, and the menu is rebuilt from the server's current sessions

### Requirement: Ending background sessions from the indicator
The menu SHALL end with a destructive item that opens a submenu holding one confirming item. When every session is in the background, it SHALL stop the terminal server as `brindle-remote stop` does, naming how many sessions end. Otherwise it SHALL end only the background sessions, naming how many, and leave attached ones running.

#### Scenario: Stop the server
- **WHEN** three sessions are in the background and none is attached, and the user chooses `Stop Terminal Server`, then `End 3 Sessions and Stop`
- **THEN** every session's program is hung up, the server exits, and the indicator is gone

#### Scenario: Some sessions attached
- **WHEN** Brindle has one local tab open and two sessions are in the background, and the user chooses `End 2 Background Sessions`, then its confirming item
- **THEN** the two background sessions end, the open tab keeps running, and the indicator is no longer shown

#### Scenario: Not confirmed
- **WHEN** the user opens the destructive submenu and dismisses the menu
- **THEN** no session ends

### Requirement: The indicator never holds the server
The indicator SHALL NOT start a terminal server, start or attach a session, or keep an unused server running. It SHALL be a client of the server with no sessions of its own, and its process SHALL exit once the server has no sessions.

#### Scenario: Last session ends
- **WHEN** the indicator shows one background terminal, and its program exits
- **THEN** the indicator's process exits, and the core and holders exit within a few seconds after it

#### Scenario: No server
- **WHEN** the indicator's process is started while no server runs
- **THEN** it exits without starting one

### Requirement: The indicator's process outlives Brindle
Brindle SHALL ensure the indicator's process runs whenever a local session starts or is attached in it, without waiting for it. The process SHALL run detached from Brindle, as the server's roles do, so Brindle's exit, crash or ended process tree doesn't end it. A start while one runs SHALL leave exactly one running.

#### Scenario: Process tree ended
- **WHEN** Brindle has a local tab and its process tree is ended with `taskkill /T /F` on Windows, or its app scope is stopped on Linux
- **THEN** the indicator's process keeps running and shows the session

#### Scenario: Many tabs
- **WHEN** the user opens five local tabs
- **THEN** exactly one indicator process runs

### Requirement: The indicator across server restarts
When the core restarts or is upgraded, the indicator SHALL keep showing what it showed until it reaches the next core, without starting one. When no core is reachable for 15 s, its process SHALL exit, and Brindle SHALL start one again at its next local session.

#### Scenario: Core killed
- **WHEN** the indicator shows two background sessions, and the core is killed and its holder starts a new one
- **THEN** the indicator shows two background sessions throughout

#### Scenario: Server stopped elsewhere
- **WHEN** the indicator shows, and the user runs `brindle-remote stop`
- **THEN** within 15 s the indicator is gone and its process has exited

#### Scenario: Upgrade
- **WHEN** an indicator of version N shows a background session, and a Brindle of version N+1 starts and upgrades the core
- **THEN** the indicator keeps working against the new core until it exits, and the session is attached in the new Brindle

### Requirement: Failed indicator actions are reported
When an action chosen from the indicator fails (Brindle can't be started, a session can't be ended, the server can't be stopped), the indicator SHALL say so in a desktop notification naming the action and its cause.

#### Scenario: Brindle missing
- **WHEN** the Brindle executable the indicator was started from has been removed, and the user chooses Open Brindle
- **THEN** a notification says Brindle couldn't be opened, naming the path and the error

### Requirement: The indicator's icon follows the panel's theme
On Windows the icon SHALL be a monochrome glyph, light on a dark taskbar and dark on a light one, changing when the taskbar's theme changes. On Linux the item SHALL name a symbolic icon the panel recolours, found in the icon theme when `--install-desktop` installed it and otherwise in a directory the indicator names to the panel. The attention look SHALL add a mark to the glyph in both themes.

#### Scenario: Taskbar theme changes
- **WHEN** the indicator shows on a dark Windows taskbar, and the user switches Windows to the light theme
- **THEN** the icon becomes the dark glyph without restarting

#### Scenario: Not installed on Linux
- **WHEN** `brindle --install-desktop` was never run, and a session goes to the background in Plasma
- **THEN** the tray shows the indicator's glyph in the panel's text colour, not a generic icon

### Requirement: The indicator leaves the install replaceable on Windows
On Windows the indicator SHALL NOT run from the installed `brindle.exe`. It SHALL run from a copy at a path that stays the same across releases, so replacing or removing the installed files while it runs succeeds, and Windows keeps whether the user chose to show the icon.

#### Scenario: Upgrade while the indicator shows
- **WHEN** Brindle has quit with local sessions left running, the indicator shows, and WinGet upgrades Brindle
- **THEN** the upgrade succeeds, and the next launch reattaches those sessions through the new version

### Requirement: The indicator's test stand-in
When `BRINDLE_TRAY_LOG` names a file, the indicator SHALL show no icon and send no notification, and SHALL instead append a line to that file each time what it shows changes: `shown`, its counts and its tooltip, followed by one line per menu item; `hidden`; and `exit` with its reason, as its process exits.

#### Scenario: Quit and relaunch
- **WHEN** Brindle runs with `BRINDLE_TRAY_LOG` set and one local tab, quits, and is launched again
- **THEN** the file has a `shown terminals=1 agents=0 attention=0` line with its menu lines, then a `hidden` line

#### Scenario: Server stopped
- **WHEN** the file's last line is a `shown` line, and the user runs `brindle-remote stop`
- **THEN** the file's last line becomes an `exit` line naming why
