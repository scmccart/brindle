# session-restore Specification

## Purpose
Bring back the windows and tabs a user had open when Brindle last quit, so a logout, reboot or crash doesn't mean rebuilding the same tabs, zones and directories by hand.

## Requirements

### Requirement: What a launch restores
On a restoring launch with a usable state file, Brindle SHALL open its window with:
- the recorded window's size, maximized if it was maximized;
- the recorded tabs, in order;
- the recorded active tab, as the active tab.

A state file that records several windows (written by earlier versions) SHALL restore as one window: the tabs of every recorded window in order, with the first window's size and active tab.

#### Scenario: Two tabs come back
- **WHEN** Brindle quit with two local tabs, the second active, and the user launches `brindle` again
- **THEN** the window opens with two tabs, and the second tab is active

#### Scenario: Two windows come back
- **WHEN** the state file records two windows with two tabs each
- **THEN** the next launch opens one window with the four tabs, in order, and the first window's active tab is active

### Requirement: Bad state files are ignored
A state file that cannot be read, is not valid, or has a format version Brindle doesn't know SHALL be ignored with a log line naming the file and the problem, and the launch SHALL proceed as if no file existed. A state file that records no windows SHALL also lead to a normal launch.

#### Scenario: Corrupt file
- **WHEN** the state file contains invalid data and the user launches `brindle`
- **THEN** a log line reports the problem, and one window opens with a single default-profile tab

#### Scenario: Newer format
- **WHEN** the state file declares a format version newer than this Brindle understands
- **THEN** it is ignored with a log line, and a normal launch happens

### Requirement: State file location and writes
The state SHALL be stored in `session.toml` in `$BRINDLE_STATE_DIR` when that is set. Otherwise it SHALL be stored in `$XDG_STATE_HOME/brindle/` on Linux, which defaults to `~/.local/state/brindle/`, and on Windows in `%LOCALAPPDATA%\brindle\`, or in `%LOCALAPPDATA%\brindle\state-elevated\` for an elevated Brindle, a directory only Administrators and SYSTEM can change. When none of these can be found, Brindle SHALL run on its own, neither restoring, reattaching nor writing state, and the window SHALL say why. Every write SHALL replace the file in one step, so an interrupted write never leaves a partial file. The file SHALL be written within a few seconds of a change to the recorded windows, tabs or directories, and again when Brindle quits. A state that can't be serialized SHALL NOT be written: the file SHALL keep what it last held, with one log line naming the problem.

#### Scenario: Crash after a change
- **WHEN** the user opens a tab, waits a few seconds, and Brindle is then killed
- **THEN** the next plain launch restores the new tab

#### Scenario: Override for tests
- **WHEN** `BRINDLE_STATE_DIR=/tmp/s` is set
- **THEN** the state is read from and written to `/tmp/s/session.toml`, and nothing under `~/.local/state` is touched

#### Scenario: State on Windows
- **WHEN** Brindle runs on Windows with restore on and `BRINDLE_STATE_DIR` unset
- **THEN** the state is written to `%LOCALAPPDATA%\brindle\session.toml`, and nothing under `%USERPROFILE%\.local` is created

#### Scenario: Directory comes back on Windows
- **WHEN** a Windows tab's PowerShell, with Brindle's integration script loaded, was in `C:\src` when Brindle quit
- **THEN** after a plain launch that tab's shell starts in `C:\src`

#### Scenario: A state that can't be serialized keeps the file
- **WHEN** a tab's shell changes into a directory whose name isn't valid UTF-8, so the recorded state can't be serialized, and stays there for a minute
- **THEN** `session.toml` still holds what was last written, not an empty file, and the log has one line naming the problem, not one per check

#### Scenario: Quitting while the state can't be serialized
- **WHEN** Brindle quits while a tab's directory still can't be serialized
- **THEN** the quit leaves `session.toml` as it was last written, and the next plain launch restores from that file

#### Scenario: Writes resume once the state serializes
- **WHEN** a tab's shell has been in a directory whose name isn't valid UTF-8 and then changes to `/tmp`
- **THEN** within a few seconds `session.toml` is written with the current windows and tabs, that tab recorded in `/tmp`

#### Scenario: No state directory
- **WHEN** on Linux `BRINDLE_STATE_DIR`, `XDG_STATE_HOME` and `HOME` are unset, the user has no home directory, and Brindle starts in `/tmp`
- **THEN** the window opens with a default tab and says the session can't be saved, and nothing is written to `/tmp`

#### Scenario: Elevated state on Windows
- **WHEN** Brindle runs elevated on Windows with restore on and `BRINDLE_STATE_DIR` unset
- **THEN** its state is in `%LOCALAPPDATA%\brindle\state-elevated\session.toml`, and an unelevated Brindle's `session.toml` is untouched

### Requirement: One process owns the state
Only one Brindle process at a time SHALL own the session state: the instance, which records and restores it and reattaches detached sessions. A launch while an instance runs SHALL hand its request to the instance, as defined by "A launch goes to the running Brindle" in `command-line`, and exit. A launch with debug options (`--send`, `--action`, `--dump-screen-after`, `--latency-log`, `--latency-bench`) while an instance runs SHALL instead run on its own, and SHALL neither restore, reattach, nor write the state file, and SHALL log that it doesn't.

#### Scenario: Second instance
- **WHEN** Brindle is running with three tabs and the user launches `brindle` again
- **THEN** no second window opens, the running window is raised, and its tabs are not duplicated

#### Scenario: Debug run beside the instance
- **WHEN** Brindle is running and a test runs `brindle --dump-screen-after 3`
- **THEN** a separate window opens with a single default-profile tab and exits after the dump, and the running Brindle's state file is unchanged

### Requirement: Remote endpoint identity
A recorded tab or zone on a remote SHALL store the remote's name. Restore SHALL reuse its recorded directories only when the current profile names the same remote. A recorded zone with a session SHALL be attached on its recorded remote, with that remote's current keys, whatever the profile now names; when no remote has that name, the zone SHALL say so and start nothing. A remote recorded by an earlier build as its target SHALL be read as none, the rest of the file kept.

#### Scenario: Remote's host changes
- **WHEN** a tab recorded `/srv/app` for profile `Remote` on remote `lab` without a session record, and `[remotes.lab]`'s host was changed from `old-host` to `new-host`
- **THEN** restore starts on `new-host` in `/srv/app`

#### Scenario: SSH profile changes host
- **WHEN** a tab recorded `/srv/old` for profile `Remote` on remote `lab` without a session record, and the profile now names remote `b9` and sets `cwd = "/home/new"`
- **THEN** restore starts on `b9` in `/home/new` and never sends `/srv/old`

#### Scenario: Existing local state
- **WHEN** an older state file has no endpoint identity and resolves to a local profile
- **THEN** its local directory is restored under the existing local-directory fallback rules

#### Scenario: Recorded session on the old host
- **WHEN** a zone of profile `Remote` recorded a session on remote `lab`, the profile now names `b9`, and the session is still detached on `lab`
- **THEN** after a launch the zone shows that session from `lab`

#### Scenario: Recorded remote renamed
- **WHEN** a zone recorded a session on remote `lab`, and `lab` was renamed to `lab2` before the launch
- **THEN** after the launch the zone says remote `lab` isn't defined in the config, nothing is started or attached, and the zone isn't recorded again

#### Scenario: Recorded by an earlier build
- **WHEN** the state file records a tab's remote as a target table, as builds before named remotes did
- **THEN** the file loads, and the tab restores as its profile says, its recorded directories not reused

### Requirement: Restore is always on
Brindle SHALL always record its window and tabs and restore them when it starts as the instance (see "One process owns the state"). No config setting SHALL turn this off; `--no-restore` (see `command-line`) skips it for one launch, and `BRINDLE_STATE_DIR` points it elsewhere.

#### Scenario: Default config
- **WHEN** the config is empty and the user quits Brindle with three tabs, two of them split
- **THEN** the next launch opens the window with the same three tabs and splits, each zone showing its program as it was

#### Scenario: Skipped once
- **WHEN** the user quits with three tabs and runs `brindle --no-restore`
- **THEN** the window opens with a single default-profile tab, and the three tabs' sessions stay detached

### Requirement: Quitting keeps the state
When Brindle quits, including by closing its window, the window and tabs open at that moment SHALL be kept. When the last tab closes or exits, so the window closes with no tabs, the recorded state SHALL be empty.

#### Scenario: Window closed with its tabs
- **WHEN** the user closes the window with its close button while it has three tabs
- **THEN** the next launch restores the three tabs

#### Scenario: Last tab exits
- **WHEN** the only tab runs `exit`, so Brindle quits
- **THEN** the next launch opens a single default-profile tab

### Requirement: Restored zones get their sessions back
Each recorded zone, local on Linux and Windows or remote, SHALL record which terminal server session it showed. On a restoring launch whose listing of this machine's terminal server answered (see "Launch reattaches detached terminals"), a local zone whose recorded session is still running and detached SHALL be attached to it, showing its screen and scrollback, without bells or notifications from the replayed output. A local zone whose recorded session is gone, attached elsewhere, or not the recorded one (the server was restarted in between and reused its id) SHALL NOT be restored: its split's sibling takes its place, a tab with no zone left SHALL NOT be restored, and a launch left with nothing to restore SHALL open one default-profile tab. When that listing failed, nothing tells a lost session from a live one, so no local zone SHALL be dropped: each local zone with a session record SHALL start its profile's program in its recorded directory, and its recorded session, if it still runs, SHALL stay detached. A recorded zone without a session record SHALL restore as "Local tabs restore their profile, zones and directory" says.

A remote zone with a session record SHALL be restored without waiting for its endpoint. It SHALL show that it is connecting, and attach once its endpoint answers. If the session is gone, attached elsewhere or not the recorded one, the zone SHALL say so and stay open until the user closes it. A zone that only shows such a message SHALL NOT be recorded.

A reattached session, local or remote, SHALL take its zone's size once the zone is laid out, whatever size it was detached at. Until then (its tab is in the background), the zone's terminal SHALL keep the session's own size, so the replay and what the program draws meanwhile land as the program drew them, not clipped to the default grid.

#### Scenario: Programs survive a quit
- **WHEN** a tab runs `htop`, and the user quits and relaunches
- **THEN** the restored tab shows the same `htop` process, with the same pid

#### Scenario: Programs survive a quit on Windows
- **WHEN** a Windows tab runs `ping -t localhost`, and the user quits and relaunches
- **THEN** the restored tab shows the same `ping` process, with the same pid, and its earlier output in the scrollback

#### Scenario: Programs survive a crash
- **WHEN** Brindle is killed with SIGKILL while a split tab's zones run `vim` and a shell with scrollback
- **THEN** the next launch restores the split with `vim` running and the shell's scrollback intact

#### Scenario: Session gone from a split
- **WHEN** one zone of a two-zone tab had its program ended with `brindle-remote kill` before the relaunch
- **THEN** the tab is restored with only the other zone, reattached

#### Scenario: Every session gone
- **WHEN** Brindle quit with two local tabs and `brindle-remote stop` ended their sessions before the relaunch
- **THEN** the next launch opens one default-profile tab, and neither recorded tab comes back

#### Scenario: Reused id
- **WHEN** the server stopped after Brindle quit, and a new server gave the recorded id to a different session
- **THEN** the zone is not restored, and that other session opens as its own tab

#### Scenario: Server not listed at launch
- **WHEN** Brindle quit with a local tab in `/tmp` whose session stayed detached, and the next launch can't list this machine's terminal server
- **THEN** the tab is restored with a new shell in `/tmp`, and the recorded session is still running and detached

#### Scenario: Remote programs survive a quit
- **WHEN** a split SSH tab on `A8` runs `htop` and a shell, and the user quits and relaunches
- **THEN** the restored tab shows the same `htop` and shell processes on `A8`, with their pids and scrollback

#### Scenario: A remote session reattached into a window of another size takes the window's size
- **WHEN** an SSH tab's shell on `A8` was detached at 113×32, and the relaunch lays the restored tab out at 95×24
- **THEN** `stty size` in the tab says `24 95`

#### Scenario: A remote session reattached in a background tab keeps its own size until shown
- **WHEN** Brindle quit with a local tab active and an SSH tab on `A8` whose program, 113 columns wide, draws at column 90 after the relaunch reattaches it, while the local tab is still the one shown
- **THEN** switching to the SSH tab shows the drawing at column 90, not clipped at column 80

#### Scenario: Remote host unreachable at launch
- **WHEN** Brindle quit with a tab on `A8`, and `A8` can't be reached at the next launch
- **THEN** the window opens at once with that tab saying it is connecting, and the tab shows its session once `A8` can be reached

#### Scenario: Remote session gone
- **WHEN** a recorded zone's session on `A8` was ended before the relaunch
- **THEN** the zone says its session on `A8` has ended, and the next saved state doesn't record it

### Requirement: Launch reattaches detached terminals
On every restoring launch, Brindle SHALL attach every detached local terminal server session it doesn't restore into a zone, each as a new tab, in the order the sessions were started. Each tab SHALL use the profile its session was started with, or the default profile when that profile is gone or isn't local. The same SHALL happen for each remote endpoint the launch connects to: the endpoints of restored remote zones and of profiles that connect at launch. When such an endpoint first connects during the launch, its detached sessions SHALL open as new tabs at the end of the strip. Each SHALL use the first of these profiles that exists: the profile it was started with, when that profile targets the endpoint; the first profile that targets the endpoint; the profile of the first tab on the endpoint; the default profile. It SHALL run on that endpoint, whatever its profile targets. Brindle SHALL stop waiting for an endpoint's first connection once the window has no tab on it, unless a profile connects to it at launch; that endpoint's sessions SHALL then not be attached this way. Local or remote, a session whose owner left without detaching it less than 5 minutes earlier SHALL NOT be attached this way, since its owner may be reconnecting; it stays in the sessions palette. The active tab SHALL stay the one the launch would otherwise make active. Replayed output SHALL raise no bells or notifications.

Sessions attached this way whose layouts name one tab (see "Brindle records each tab with its sessions") SHALL open together as that tab: its split tree without the zones whose sessions aren't attached this way (a split's sibling takes a missing zone's place), its recorded active zone focused, or its first zone when that one is missing, and its manual title. The tab SHALL use the profile its active zone's session gives it by the rules above. Tabs recorded by the same Brindle SHALL keep their recorded order, together at the place of the oldest session among them; a session without a usable layout SHALL open as a tab of its own.

A restoring launch SHALL list this machine's terminal server's sessions once before its window opens, without starting a server. The window SHALL open once that listing has answered or failed, and SHALL show the tabs and active tab these rules give for that answer, whether it came at once or late. When the listing fails, no detached session of this machine SHALL open as a tab this way, a log line SHALL name the failure, and those sessions SHALL stay detached; remote endpoints SHALL be swept as above.

#### Scenario: Session left by a skipped launch
- **WHEN** a session is detached because the last launch was `--no-restore`, and the user quits and launches `brindle`
- **THEN** the window shows the recorded tabs, the recorded active tab still active, followed by a tab showing that session

#### Scenario: No bell from the replay
- **WHEN** a detached session's output contained a bell before the launch
- **THEN** reattaching it marks no bell on its tab and sends no notification

#### Scenario: Session started on the host itself
- **WHEN** profile `A8` connects at launch, and a Brindle running on `A8` left a session detached there
- **THEN** that session opens as a tab with profile `A8`, after the restored tabs, and the active tab doesn't change

#### Scenario: Session started from another machine
- **WHEN** Brindle on Windows quit, leaving a session detached on `A8`, and Brindle is then launched on `A8` itself
- **THEN** the `A8` launch attaches that session as a tab with its default profile

#### Scenario: Owner reconnecting
- **WHEN** Brindle on Windows has a tab on `A8`, its connection dropped a minute ago, and Brindle is launched on `A8` itself
- **THEN** the `A8` launch doesn't attach that session, and Brindle on Windows gets it back when it reconnects

#### Scenario: Endpoint no profile targets
- **WHEN** profile `Remote` now targets `new-host`, a restored zone of `Remote` attaches its recorded session on `old-host`, no profile targets `old-host`, and `old-host` has another detached session with no owner
- **THEN** that session opens as a tab with profile `Remote`, and its zone and its splits run on `old-host`

#### Scenario: Restored tab closed before its host answers
- **WHEN** a launch restored a tab on `A8`, `A8` can't be reached, no profile connects to `A8` at launch, and the user closes that tab
- **THEN** Brindle stops connecting to `A8`, and `A8`'s detached sessions don't open as tabs when `A8` can be reached later in that run

#### Scenario: Splits come back without the state file
- **WHEN** Brindle quit with a tab split into two zones, and Brindle is launched with another state directory against the same terminal server
- **THEN** the launch opens one tab with both sessions in the recorded split, the recorded active zone focused

#### Scenario: Splits of a skipped launch's tabs
- **WHEN** Brindle quit with a split tab titled `logs`, then a `--no-restore` launch quit with one other tab, which replaced the state file's record
- **THEN** the next launch restores that other tab, followed by one tab titled `logs` with both zones in their split

#### Scenario: Splits from another machine
- **WHEN** Brindle on Windows quit with a split tab on `A8`, and Brindle on `A8` launches with profile `A8` connecting at launch
- **THEN** the `A8` launch opens one tab with both sessions in their split

#### Scenario: One session of a split ended
- **WHEN** a split tab's sessions were detached with its layout, and one of them was ended with `brindle-remote kill` before the next launch
- **THEN** the other session opens as a single-zone tab

#### Scenario: Splits after a crash
- **WHEN** Brindle was killed with SIGKILL with a split tab, and more than 5 minutes later Brindle is launched with another state directory against the same terminal server
- **THEN** the launch opens one tab with both sessions in their split

#### Scenario: One session of a split attached elsewhere
- **WHEN** one session of a recorded split was attached through the sessions palette by another Brindle that still shows it
- **THEN** the launch opens the other session as a single-zone tab

#### Scenario: Slow listing
- **WHEN** Brindle quit with a tab whose session stayed detached, a `--no-restore` launch then left another session detached, and at the next launch this machine's terminal server takes 3 seconds to answer the listing
- **THEN** the window opens once the server has answered, showing the recorded tab, still active, followed by a tab showing the other session, as when the server answers at once

#### Scenario: Listing fails
- **WHEN** a session is detached because the last launch was `--no-restore`, and the next launch can't list this machine's terminal server
- **THEN** the window shows the recorded tabs and no tab for that session, the log names the failure, and a later launch whose listing answers opens that session as a tab

### Requirement: Local tabs restore their profile, zones and directory
A restored local tab SHALL restore its recorded zone split tree, with each zone running that zone's recorded profile in that zone's recorded working directory, and focus the tab's recorded active zone. Each zone's recorded directory SHALL be the working directory of that zone's foreground process, the same directory a new tab or split would inherit. A recorded local tab without a split tree SHALL restore as a single zone in the tab's recorded working directory. When a recorded local tab has a manual title, that title SHALL be restored with the tab. A zone with a recorded terminal server session SHALL instead be attached to that session, or not restored, as defined by "Restored zones get their sessions back".

#### Scenario: Directory comes back
- **WHEN** a zone without a session record (in a state file from an earlier version) was in `/srv/www` when Brindle quit
- **THEN** after a launch that zone's new shell starts in `/srv/www`

#### Scenario: Split zone tree comes back
- **WHEN** a local tab was split right, with the left zone in `/srv/api` and the focused right zone in `/srv/web`, when Brindle quit
- **THEN** after a launch the tab opens with two side-by-side zones in `/srv/api` and `/srv/web`, and the right zone is focused

#### Scenario: Manual title comes back
- **WHEN** a local tab has manual title `server` when Brindle quits
- **THEN** after a launch that tab is restored with title `server`

#### Scenario: Each zone's profile comes back
- **WHEN** a tab was split into a zone of profile `Shell` and a zone of profile `Work`, neither with a session record, when Brindle quit
- **THEN** after a launch the first zone runs `Shell`'s program and the second `Work`'s

### Requirement: Commands and messages are not restored
A tab that was opened with a command (`brindle terminal -e`, or the config editor tab) SHALL come back as its profile's program in the recorded directory, without the command. Tabs that only show a message, such as a failed connection, SHALL NOT be recorded.

#### Scenario: Command tab
- **WHEN** Brindle was started with `brindle terminal -e htop` in `~/src` and then quit
- **THEN** after a plain launch the tab runs the default profile's shell in `~/src`, not htop

#### Scenario: Message tab
- **WHEN** the only other tab showed a connection failure message when Brindle quit
- **THEN** that tab is not restored

### Requirement: Restoring falls back to defaults
Restoring SHALL succeed even when the recorded state no longer matches the system:
- a zone's missing profile SHALL be replaced by the default profile, and that zone SHALL say, in one dim line, that its recorded profile is gone and which profile it uses, after any replay of its screen;
- a missing directory for a tab or zone SHALL be replaced by the profile's own directory, else the home directory.

#### Scenario: Profile removed from the config
- **WHEN** a recorded tab's profile `Work` has been removed from the config
- **THEN** the tab is restored with the default profile in its recorded directory, and says that profile `Work` is gone and the default profile is used

#### Scenario: Directory deleted
- **WHEN** a recorded tab's or zone's directory has been deleted since Brindle quit
- **THEN** that terminal is restored in the home directory (for a profile without its own directory)

#### Scenario: One zone's profile removed
- **WHEN** a recorded tab holds a zone of profile `Shell` and a zone of profile `Work`, and `Work` has been removed from the config
- **THEN** only the second zone says that profile `Work` is gone, and the first is restored as `Shell`

### Requirement: Old tmux records are skipped
A state file written by a version that had tmux support MAY contain tmux entries (`kind = "tmux"`). Restoring SHALL skip them without an error, SHALL restore the other entries as usual, and SHALL NOT write such entries again.

#### Scenario: State file with a tmux entry
- **WHEN** the state file records a local tab, a `kind = "tmux"` entry for session `work`, and another local tab
- **THEN** after a launch the window shows the two local tabs in order, nothing attaches to tmux, and the next saved state has no tmux entry

#### Scenario: Only tmux entries
- **WHEN** the state file records only `kind = "tmux"` entries
- **THEN** after a launch the window opens with the default profile's tab, as it does with no state file

### Requirement: Brindle records each tab with its sessions
Brindle SHALL keep each tab's layout with its sessions, local or remote: the split tree with its sessions as leaves, the active zone, the manual title and the tab's place among the tabs. While it runs, a change SHALL reach a server that speaks protocol 3 within about 2 seconds. When it quits and leaves a tab's sessions detached, it SHALL send the layout with each. Zones without a running session SHALL be left out, their sibling taking their place.

#### Scenario: Split tab detached with its layout
- **WHEN** a tab split into two zones runs two shells and the user quits Brindle
- **THEN** `brindle-remote list` shows both sessions detached, each with a layout naming both sessions

#### Scenario: Split recorded while running
- **WHEN** the user splits a tab into two zones and Brindle is killed with SIGKILL 3 seconds later
- **THEN** `brindle-remote list` shows both sessions with a layout naming both sessions

#### Scenario: Layout follows a change
- **WHEN** the user closes one zone of a two-zone tab while Brindle runs
- **THEN** within about 2 seconds the other zone's session is listed with a layout of that zone alone

#### Scenario: Zone showing only a message
- **WHEN** a two-zone tab's one zone shows only a failed attach's message and the user quits Brindle
- **THEN** the other zone's session is detached with a layout of that zone alone

### Requirement: Restored agent zones get their sessions back
An agent zone SHALL be recorded and restored as a terminal zone is ("Restored zones get their sessions back"), attaching its recorded agent session and showing the newest page of its conversation, earlier entries loading as the user scrolls up to them. When the listing failed, a recorded agent zone SHALL start a new agent session of its profile in its recorded directory. A recorded zone whose listed session is of another kind than its recorded profile now is SHALL be restored as what the session is, a terminal zone for a terminal session and an agent zone for an agent session, under the profile a launch's sweep would give that session.

#### Scenario: Agent survives a quit
- **WHEN** an agent zone has a finished turn, and the user quits and relaunches
- **THEN** the restored tab shows the same agent session, with the same pid and the whole conversation

#### Scenario: A long conversation comes back as a page
- **WHEN** an agent zone's conversation holds 2 MiB of entries, and the user quits and relaunches
- **THEN** the restored tab shows the same agent session with its newest entries and an "Earlier messages" item above them, and scrolling up shows the rest

#### Scenario: Agent split comes back
- **WHEN** an agent tab split into two agent zones is quit and relaunched
- **THEN** the tab comes back with both agent zones in their split, each showing its own conversation

#### Scenario: Kind changed under a recorded zone
- **WHEN** a recorded shell zone's profile was changed to `type = "agent"` before the relaunch, and its recorded terminal session still runs
- **THEN** the zone comes back in its tab as a terminal zone showing that session, under a terminal profile, and no agent zone shows it

### Requirement: Launch reattaches detached agent sessions
A launch SHALL attach detached agent sessions as it attaches detached terminals ("Launch reattaches detached terminals"), each as an agent zone, grouped by their recorded layouts with the terminal sessions those layouts name. An agent session's zone SHALL use, of the profiles the terminal rules allow, the first that is an agent profile, else the profile those rules give.

#### Scenario: Agent left by a skipped launch
- **WHEN** a `--no-restore` launch left an agent session of profile `Agent` detached, and the user quits and launches `brindle`
- **THEN** the window shows the recorded tabs followed by an agent tab of profile `Agent` showing that session's conversation

#### Scenario: Agent profile gone
- **WHEN** a detached agent session's profile has been deleted, and the config has another agent profile `Other`
- **THEN** the launch attaches it as an agent tab of profile `Other`

#### Scenario: No agent profile at all
- **WHEN** a detached agent session is attached at launch and the config has no agent profile
- **THEN** it opens as an agent zone of the default profile, showing its conversation; an agent split of it does nothing, and a terminal split opens a shell beside it

### Requirement: Agent zones whose agent ended are not restored
An agent zone whose agent has exited or was lost SHALL NOT be recorded for session restore, even while its session is kept for continuing. Quitting SHALL leave no such session on the terminal server, and the next launch SHALL NOT bring the zone back; its tab's other zones are recorded as usual.

#### Scenario: Quit with an exited agent
- **WHEN** an agent zone's agent has exited with a conversation that could be continued, and the user quits and relaunches
- **THEN** the zone isn't restored, and `brindle-remote list` doesn't show its session

#### Scenario: Split tab with an exited agent
- **WHEN** a tab holds a running agent zone beside one whose agent exited, and the user quits and relaunches
- **THEN** the tab comes back with the running agent's zone alone

### Requirement: Each zone's profile and host are recorded
The session state SHALL record, for every zone of a tab, the profile it runs and, when it runs on a remote host, that host. A restored zone SHALL run its own recorded profile and attach or start on its own recorded host, whatever the other zones of its tab use. Zones on different hosts SHALL be restored independently: one whose host can't be reached SHALL say so, as a restored remote tab does, and SHALL NOT delay or change the others.

#### Scenario: A mixed tab comes back
- **WHEN** a tab holds a shell of profile `Shell` and an agent zone of profile `Claude`, each with a running session, and the user quits and relaunches
- **THEN** the tab comes back with both zones in their split, the shell showing its screen and the agent zone its conversation

#### Scenario: Two hosts come back
- **WHEN** a tab holds a local shell and a shell on `A8`, and the user quits and relaunches
- **THEN** the tab comes back with both zones, each attached to its session where it ran

#### Scenario: One host is unreachable
- **WHEN** that tab is restored while `A8` can't be reached
- **THEN** the local zone shows its shell at once, and the `A8` zone says it can't reach `A8`

### Requirement: State files from before per-zone profiles
A state file written before zones recorded their own profiles SHALL restore as it did: every zone of a recorded tab SHALL take the tab's recorded profile and host. The state file's format version SHALL NOT change, and the tab's recorded profile and host SHALL be its active zone's, so that an earlier Brindle reading a newer file still restores the tab.

#### Scenario: An earlier state file
- **WHEN** the state file was written by a version before this one, recording a tab of profile `Work` split into two zones
- **THEN** after a launch the tab comes back with both zones of profile `Work`

#### Scenario: Read by an earlier version
- **WHEN** this version records a tab whose active zone is of profile `Claude`, and its file is read back
- **THEN** the tab's own recorded profile is `Claude`

### Requirement: Swept tabs hold both kinds
A tab opened from a recorded layout by a launch's sweep SHALL hold every session the layout names that the sweep attaches, terminal and agent alike. Each zone SHALL use the profile its own session gives it by the rules of "Launch reattaches detached terminals" and "Launch reattaches detached agent sessions"; where those rules name the profile of the first tab on an endpoint, it SHALL be the profile of the first zone on it.

#### Scenario: A mixed split comes back without the state file
- **WHEN** Brindle quit with a tab split into a shell and an agent zone on this machine, and Brindle is launched with another state directory against the same terminal server
- **THEN** the launch opens one tab with both sessions in the recorded split, the shell as a terminal zone and the agent as an agent zone

#### Scenario: Each zone's own profile
- **WHEN** a swept layout names a shell started with profile `Work` and an agent started with profile `Claude`
- **THEN** the tab's terminal zone is of `Work` and its agent zone of `Claude`

### Requirement: A swept layout groups one terminal server's sessions
A launch's sweep SHALL group into a tab only the sessions of the terminal server it is sweeping. A recorded layout whose zones ran on several hosts SHALL open as one tab for each host swept, each without the zones that ran elsewhere, a split's sibling taking a missing zone's place.

#### Scenario: A tab that spanned hosts
- **WHEN** Brindle quit with a tab holding a local shell and a shell on `A8`, and Brindle is launched with another state directory, with profile `A8` connecting at launch
- **THEN** the launch opens a tab with the local shell, and, once `A8` answers, a tab with the `A8` shell

#### Scenario: Restored whole from the state file
- **WHEN** that Brindle is launched with its own state directory instead
- **THEN** one tab comes back with both shells in their split

### Requirement: Choosing agents are not restored
An agent zone whose agent is still choosing SHALL NOT be recorded for session restore, and quitting SHALL end its session; its tab's other zones are recorded as usual. An agent started only to list conversations SHALL be ended when its palette closes, when the window closes and when Brindle quits, and SHALL never be attached as a tab by a later launch.

#### Scenario: Quit while choosing
- **WHEN** a tab's one zone is choosing, and the user quits and relaunches
- **THEN** that tab isn't restored, and no agent session is listed for it

#### Scenario: Quit with a list open
- **WHEN** Brindle started an agent to list conversations, and the user quits with the palette still open
- **THEN** no agent session of that agent is left on the terminal server

#### Scenario: Chosen, then quit
- **WHEN** a zone chose a conversation, its agent is ready, and the user quits and relaunches
- **THEN** the zone comes back showing that conversation, as any agent zone does

### Requirement: Recent agent directories are kept
The recent agent directories SHALL be kept in `recent-dirs.toml` in the state directory, beside `session.toml`, read by the instance when it starts and written only by the instance, within a few seconds of a change and when it quits, each write replacing the file in one step. `--no-restore` SHALL NOT skip them. With no state directory they SHALL last for the run only.

#### Scenario: Kept across a relaunch
- **WHEN** the user opens an agent in `~/src/api` from the palette, quits, and launches `brindle --no-restore`
- **THEN** the palette of a local agent profile lists `~/src/api` as recent

#### Scenario: A debug run beside the instance
- **WHEN** Brindle runs, and a test runs `brindle --dump-screen-after 3` that opens an agent in `/tmp/x` from the palette
- **THEN** `recent-dirs.toml` doesn't list `/tmp/x`

### Requirement: A recent-directories file that can't be used
A `recent-dirs.toml` that can't be read or isn't valid SHALL be ignored with a log line naming the file and the problem, the palette offering no recent directory, and the next write SHALL replace it. One whose format version is newer than Brindle knows SHALL be neither read nor replaced. A host whose recorded remote target can't be read SHALL be left out, the rest of the file kept.

#### Scenario: Corrupt file
- **WHEN** `recent-dirs.toml` holds invalid data and the user opens an agent profile with no `cwd`
- **THEN** a log line names the file and the problem, the palette lists no recent directory, and after the agent opens the file is valid and lists its directory

#### Scenario: Newer format
- **WHEN** `recent-dirs.toml` declares a format version newer than this Brindle reads, and the user opens an agent from the palette
- **THEN** a log line says so, no recent directory is listed, and the file is unchanged

### Requirement: The agent options file
Option values Brindle keeps for agents SHALL be kept in `agent-options.toml` in the state directory, beside `session.toml`, read by the instance when it starts and written only by the instance, within a few seconds of a change and when it quits, each write replacing the file in one step and keeping the parts of the file it doesn't know. `--no-restore` SHALL NOT skip it. With no state directory the values SHALL last for the run only.

#### Scenario: Kept across a relaunch
- **WHEN** profile `Claude` remembers its options, the user chooses the model `opus` in one of its zones, quits, and launches `brindle --no-restore`
- **THEN** a new tab of `Claude` is started with the starting value `model` `opus`

#### Scenario: A debug run beside the instance
- **WHEN** Brindle runs, and a test runs `brindle --dump-screen-after 3` whose `Claude` zone has the model changed to `opus`
- **THEN** `agent-options.toml` doesn't record `opus` for `Claude`

### Requirement: An agent options file that can't be used
An `agent-options.toml` that can't be read or isn't valid SHALL be ignored with a log line naming the file and the problem, and the next write SHALL replace it. One whose format version is newer than Brindle knows SHALL be neither read nor replaced. An entry that can't be read SHALL be left out, the rest of the file kept.

#### Scenario: Corrupt file
- **WHEN** `agent-options.toml` holds invalid data, and the user opens a remembering profile's tab
- **THEN** a log line names the file and the problem, the tab starts with the profile's values alone, and the next change the user chooses leaves a valid file

#### Scenario: Newer format
- **WHEN** `agent-options.toml` declares a format version newer than this Brindle reads
- **THEN** a log line says so, no remembered value is used, and the file is unchanged

### Requirement: Conversations' option values are kept
The option values Brindle keeps for conversations SHALL be kept in the agent options file (see "The agent options file"), for the 128 conversations whose values changed most recently, each by its host and conversation id. They SHALL outlast the conversation's tab, a quit and a reboot. A conversation's entry that can't be read SHALL be left out, the rest of the file kept.

#### Scenario: Kept across a reboot
- **WHEN** a conversation had the model `sonnet`, Brindle quit, the machine rebooted, and the user continues the conversation from the conversations palette
- **THEN** the new session brings the model `sonnet` for it

#### Scenario: The oldest dropped
- **WHEN** Brindle keeps values for 128 conversations, and a 129th conversation's values change
- **THEN** the conversation whose values changed longest ago is no longer kept

### Requirement: The settings tab is not restored
The recorded session SHALL NOT include the settings tab. The next launch SHALL restore the other tabs in their order, and a session whose only tab was the settings tab SHALL restore as a session with no tabs does.

#### Scenario: Restart with settings open
- **WHEN** the window has the tabs `Shell`, Settings and `Work`, and the user quits and starts Brindle again
- **THEN** the window restores `Shell` and `Work`, and no settings tab
