# remote-connections Specification

## Purpose
Run profiles on a remote Linux host over SSH or inside an existing Docker or Podman container, with the same tabs, zones, titles, directories, and notifications as a local profile.

## Requirements

### Requirement: Remote target profile configuration
The config SHALL define remotes under `[remotes.<name>]`, each either an SSH host or a container with the keys of "A remote's keys", and a profile SHALL name one with `remote = "<name>"`. A profile's `remote` SHALL only be a name: an inline `remote = { … }` table SHALL NOT be read as a remote, and SHALL be handled as "A profile whose remote can't be used" says.

#### Scenario: SSH remote profile
- **WHEN** the config has `[remotes.A8]` with `type = "ssh"` and `host = "A8"`, and a profile sets `remote = "A8"`
- **THEN** launching tabs with this profile connects to the remote host `A8` over SSH

#### Scenario: Container remote profile
- **WHEN** the config has `[remotes.box]` with `type = "container"`, `engine = "docker"` and `container = "my-box"`, and a profile sets `remote = "box"`
- **THEN** launching tabs with this profile executes inside the `my-box` container via `docker exec`

#### Scenario: Eager SSH profile
- **WHEN** `[remotes.A8]` sets `type = "ssh"`, `host = "A8"` and `connect_at_launch = true`
- **THEN** the config loads, and Brindle connects to `A8` at launch

#### Scenario: An inline table
- **WHEN** a profile is configured with `remote = { type = "ssh", host = "A8" }`
- **THEN** launching tabs with this profile connects nowhere and runs nothing on this machine, and each tab says the inline remote table is no longer read

#### Scenario: Several profiles on one remote
- **WHEN** the profiles `A8 shell` and `Claude on A8` both set `remote = "A8"`, and the user changes `[remotes.A8]`'s `port` to `2222`
- **THEN** new tabs of both profiles connect to `A8` on port 2222

### Requirement: Remote PTY lifecycle and I/O parity
A remote terminal session SHALL provide bidirectional PTY stream forwarding, resizing, and child exit notification with parity to local PTY sessions.
- Input typed into the terminal SHALL be transmitted to the remote PTY.
- Output from the remote PTY SHALL be streamed to the local terminal grid.
- Grid resizing SHALL be transmitted to the remote PTY via window size updates (`TIOCSWINSZ`).
- Termination of the remote shell or process SHALL trigger terminal exit locally.

#### Scenario: Interactive shell input and output
- **WHEN** the user types `echo hello` in a remote tab
- **THEN** the remote PTY receives the input and the terminal grid displays `hello`

#### Scenario: Window resizing
- **WHEN** the user resizes a remote terminal window to 120 columns and 40 rows
- **THEN** the remote PTY updates its terminal dimensions to 120x40

### Requirement: Process tracking and automatic titles
Remote Linux sessions SHALL report the remote foreground process name from `/proc` to Brindle's title refresh loop, matching local title behavior. The host SHALL report the name when it changes. Brindle SHALL NOT ask each remote tab's host for it every refresh.

#### Scenario: Remote command execution title
- **WHEN** the user executes `htop` in a remote tab
- **THEN** the tab title updates to display `htop`

#### Scenario: Idle tabs cost nothing
- **WHEN** ten remote tabs on one host sit idle, with no output and no input
- **THEN** Brindle sends that host nothing but the connection's heartbeat

### Requirement: Current working directory tracking
Remote sessions SHALL track the remote working directory through `/proc/<pid>/cwd`, reported by the host when it changes, and through OSC 7 reports. When splitting a zone or launching a new tab from an active remote zone, a new session on the same host SHALL inherit the remote directory.

#### Scenario: Remote zone split inherits remote CWD
- **WHEN** the user is in `/var/log` on a remote host and triggers `Split Terminal Right`
- **THEN** the newly opened split zone launches in `/var/log` on the same remote host

### Requirement: Passthrough of notifications and program status
Remote sessions SHALL pass through OSC 9, OSC 777, and OSC 7501 sequences intact in the output stream so that desktop notifications, bell indicators, and program status dots function identically to local tabs.

#### Scenario: Remote desktop notification
- **WHEN** a remote command prints `ESC ] 9 ; build complete BEL`
- **THEN** Brindle triggers a desktop notification for that tab

### Requirement: Remote tabs run in the host's terminal server
A remote tab's program SHALL run in a session of the terminal server on its host or in its container, for the user the profile connects as, as defined by the `terminal-server` capability. Brindle SHALL reach that server through `brindle-remote relay` started over SSH or the container engine's `exec`, and SHALL start the server there when none runs.

#### Scenario: Server on the host
- **WHEN** no Brindle server runs for user `ubuntu` on host `A8`, and the user opens an SSH tab for `ubuntu@A8`
- **THEN** a core and a holder run on `A8` as `ubuntu`, the tab's shell is the holder's child, and `brindle-remote list` run on `A8` lists the tab's session

### Requirement: Remote programs get the endpoint's environment
A remote program SHALL get its endpoint's environment with the profile's variables over it. Over SSH, a program Brindle runs directly (a profile's command, an agent, a login zone's program, an agent started again) SHALL get the user's login shell's environment, and a session with no command SHALL run the login shell with the SSH environment. In a container, programs SHALL get the `exec` environment. A missing working directory SHALL become the user's home there.

#### Scenario: Missing directory
- **WHEN** a restored remote zone recorded `/srv/old`, which no longer exists on its host
- **THEN** its new shell starts in the user's home directory on that host

#### Scenario: Host environment
- **WHEN** `ubuntu`'s environment over SSH on `A8` has `LANG=en_GB.UTF-8`, the profile sets `env = { FOO = "1" }`, and the user runs `env` in a new tab
- **THEN** the output has `LANG=en_GB.UTF-8` and `FOO=1`, and no variable that exists only in Brindle's own environment

#### Scenario: A command gets the login shell's environment
- **WHEN** `~/.profile` on `A8` adds `~/.local/bin` to `PATH` and exports `EDITOR=vim`, `agy` is installed only in `~/.local/bin`, and the user opens an agent profile on `A8` whose command is `agy acp`
- **THEN** the agent starts, and its environment has `EDITOR=vim` and a `PATH` that includes `~/.local/bin`

#### Scenario: Interactive startup files count
- **WHEN** `~/.bashrc` on `A8` loads nvm below its "not interactive, return" guard, and a terminal profile on `A8` runs `node --version`
- **THEN** the version printed is nvm's Node

#### Scenario: An agent started again gets a fresh start's environment
- **WHEN** an agent on `A8` is started again in its session, after a terminal login or by Continue conversation
- **THEN** it runs with the same `HOME`, `USER`, `PATH` and login variables as the same profile's agent in a new tab, and it doesn't fail for want of `HOME`

#### Scenario: A login shell session builds on the SSH environment
- **WHEN** `~/.profile` on `A8` prepends `~/.local/bin` to `PATH`, and the user opens a terminal profile on `A8` with no command and runs `echo $PATH`
- **THEN** `~/.local/bin` appears in it once

#### Scenario: The profile's variables win
- **WHEN** `~/.profile` on `A8` exports `MODEL=large`, and an agent profile on `A8` sets `env = { MODEL = "small" }`
- **THEN** the agent runs with `MODEL=small`

#### Scenario: A container keeps its image's environment
- **WHEN** a container's image sets `PATH` to include `/usr/local/go/bin`, its `/etc/profile` resets `PATH`, and a container profile runs `go version`
- **THEN** `go` is found, and nothing from `/etc/profile` or `~/.profile` is in the program's environment

#### Scenario: A container with no HOME
- **WHEN** a container's `exec` sets no `HOME` for the profile's user, whose passwd entry has home `/home/dev` and shell `/bin/bash`
- **THEN** a program run there has `HOME=/home/dev`, `USER` and `LOGNAME` set to the user's name, and `SHELL=/bin/bash`

### Requirement: One connection per host
Brindle SHALL keep at most one connection to each remote, identified by its name ("A remote's name is its endpoint") and shared by all of that remote's tabs and zones. Opening a tab or splitting a zone on a remote already connected SHALL NOT start another SSH or exec connection. A connection SHALL end once no terminal uses it, unless its remote connects at launch, and closed terminals SHALL keep it as "A closed terminal's connection" says.

#### Scenario: Splits share the connection
- **WHEN** an SSH tab on remote `A8` is split twice
- **THEN** Brindle runs one `ssh` process for `A8`, and the three zones' sessions are listed on `A8`'s server

#### Scenario: Last tab closed
- **WHEN** the only tab on remote `A8` is closed, and `A8` doesn't connect at launch
- **THEN** Brindle's `ssh` process for `A8` exits within a few seconds

#### Scenario: Closed while the host is unreachable
- **WHEN** the only tab on remote `A8`, whose program is running, is closed while `A8` can't be reached, `A8` doesn't connect at launch, and `A8` can be reached again two minutes later
- **THEN** the tab's program on `A8` ends, and Brindle's `ssh` process for `A8` exits within a few seconds after that

#### Scenario: Host gone for good
- **WHEN** the only tab on remote `A8`, whose program is running, is closed while `A8` can't be reached, `A8` doesn't connect at launch, and `A8` never comes back
- **THEN** Brindle stops trying to connect to `A8` about 5 minutes after the close, its log names the session it couldn't end, and "Attach Session…" no longer lists `A8`

#### Scenario: Restored tab closed before its host answers
- **WHEN** a restored tab on remote `A8` is connecting because `A8` can't be reached, `A8` doesn't connect at launch, and the user closes that tab
- **THEN** Brindle stops trying to connect to `A8` within a few seconds, and the session the tab was attaching stays detached on `A8`

### Requirement: The helper is deployed once per build
Brindle SHALL copy its Linux `brindle-remote` to an endpoint only when the endpoint doesn't already have that exact build, cached by version and digest (on an SSH host under the user's `~/.cache/brindle/`). Connecting to an endpoint whose cache is current SHALL take one SSH or exec connection: the relay's own.

#### Scenario: Warm SSH connect
- **WHEN** host `A8` already has this build's helper cached, and the user opens the first `A8` tab of a launch
- **THEN** Brindle starts exactly one `ssh` process for it

### Requirement: The container helper is shared and protected
In a container, the helper SHALL be cached in a root-owned directory that other container users can't write, and reused by every connection to that container for the same build. Brindle SHALL refuse to run a cached helper whose file or directory isn't root-owned, or is a symbolic link.

#### Scenario: Container helper kept
- **WHEN** the user opens a tab in container `devbox`, closes it, and opens another
- **THEN** the helper is copied into `devbox` once, and the second tab's relay runs the same copy

#### Scenario: Directory taken in a container
- **WHEN** another container user has already created the directory the helper would be cached in
- **THEN** the tab shows an error naming that directory, and Brindle runs nothing from it

### Requirement: Remote terminals persist
Remote terminals SHALL follow the same lifetime rules as local terminals:
- quitting Brindle, or Brindle ending without quitting, leaves them running detached on their host, except `-e` command terminals;
- closing a remote zone or tab ends its program. When its host can't be reached, the program ends once the host can be reached again within 5 minutes of the close. After that it is left as if Brindle had ended without quitting (see "One connection per host"). A zone or tab closed before its session was attached in this run, such as a restored one whose host can't be reached, leaves that session detached;
- detached remote sessions can be attached again with their screens.

#### Scenario: Quit with a remote tab
- **WHEN** an SSH tab on `A8` runs `htop` and the user quits Brindle
- **THEN** `htop` keeps running on `A8`, and `brindle-remote list` there shows its session as detached

#### Scenario: Close a remote zone
- **WHEN** a container zone runs `sleep 1000` and the user closes the zone
- **THEN** the `sleep` process in the container is gone within a few seconds

#### Scenario: Closed while the host is away too long
- **WHEN** an SSH tab on `A8` runs `sleep 1000`, the user closes it while `A8` can't be reached, and `A8` can be reached again only 10 minutes later
- **THEN** the `sleep` is still running on `A8`, and `brindle-remote list` there shows its session as detached

### Requirement: Lost connections reconnect
Brindle SHALL notice a remote connection that has gone silent, even when the transport never closes, within about half a minute. It SHALL then show that the connection was lost in each of that endpoint's terminals, and reconnect with growing pauses (at most 30 s apart) for as long as any terminal uses the endpoint. Where Brindle reports the loss (each terminal's line, its log, and the endpoint's row in the sessions palette), it SHALL say what ended the link:
- the SSH or container engine process exiting, with its exit status and what it wrote, or that its exit status couldn't be read, and why;
- nothing arriving within Brindle's own limit;
- or the far end closing the link.

#### Scenario: Network drop
- **WHEN** the network to `A8` is cut for two minutes while a tab there runs `htop`, and then restored
- **THEN** the tab says the connection was lost and why, and within 30 s of the restore it shows `htop` again, with the same pid

#### Scenario: ssh gives up
- **WHEN** the network to `A8` is cut, and `ssh` exits because its keepalives go unanswered
- **THEN** Brindle's log and the tab's line say the connection to `A8` ended because `ssh` exited, with its exit status and anything it wrote, and neither says that the terminal server closed the connection

#### Scenario: Silent link
- **WHEN** the link to `A8` delivers nothing for Brindle's limit, while `ssh` keeps running
- **THEN** Brindle's log and the tab's line say that nothing was read from `A8` in that time, and the `ssh` process is ended

### Requirement: Sessions come back after a reconnect
On reconnecting, every session Brindle still owns on that endpoint SHALL come back with its replay, then live output. Input typed while disconnected SHALL be delivered after the reconnect, unless refused under the input bound. A session SHALL be shown as lost only when the reconnected endpoint no longer has it. The endpoint SHALL count as having it only when it lists the session's id with the session's key. An attach cut off by the drop SHALL NOT be answered with a different session.

#### Scenario: Typing while disconnected
- **WHEN** the user types `ls` and enter in a remote tab while its connection is down
- **THEN** after the reconnect the shell runs `ls` once

#### Scenario: Session ended while disconnected
- **WHEN** a remote session's program is ended with `brindle-remote kill` on its host while Brindle is disconnected from that host
- **THEN** after the reconnect the tab says the session was lost, and stays open

#### Scenario: Id given to another session while disconnected
- **WHEN** `A8` reboots while Brindle is disconnected from it, and before Brindle reconnects another Brindle opens a tab on `A8` whose session gets the same id as a tab's session here
- **THEN** after the reconnect the tab here says the session was lost and stays open, and the other Brindle's tab keeps running, unaffected

#### Scenario: Attach cut off, id given to another session
- **WHEN** the user attaches a detached session on `A8` from "Attach Session…", the connection drops before its screen arrives, and when Brindle reconnects `A8` lists that id for a different session with no client
- **THEN** the new tab says `A8` no longer has the session, and shows nothing of the other session, which stays detached

### Requirement: The host notices a vanished client
A relay that hears nothing from Brindle for a bounded idle limit (60 s) SHALL end, so the host's server treats the client as gone. Brindle SHALL send a heartbeat while the connection is otherwise idle. A client that is merely slow to read output SHALL NOT be treated as vanished.

#### Scenario: Network cut without a clean close
- **WHEN** the connection to `A8` is cut so that `A8` never sees it close
- **THEN** the relay on `A8` exits within the idle limit plus a few seconds, and the client's `detach` sessions are listed as detached

#### Scenario: Idle connection stays
- **WHEN** a remote tab sits idle for longer than the idle limit with Brindle running
- **THEN** the session is still attached and accepts input

#### Scenario: Slow reader during heavy output
- **WHEN** Brindle stops reading a remote connection for longer than the idle limit while a remote program floods output
- **THEN** the relay doesn't end, and output resumes when Brindle reads again

### Requirement: Command sessions survive short drops
A remote `-e` command terminal's session SHALL NOT end when its connection drops, if Brindle reconnects within 5 minutes of the host noticing the drop. It SHALL end if Brindle doesn't reconnect in that time.

#### Scenario: Short drop
- **WHEN** a tab opened with `brindle terminal A8 -e htop` loses its connection for one minute
- **THEN** after the reconnect the tab shows the same `htop` process

#### Scenario: Brindle crashed
- **WHEN** Brindle is killed with SIGKILL while that tab runs `htop`
- **THEN** `htop` on `A8` ends within about 6 minutes, and isn't listed after that

### Requirement: Connecting at launch
At launch, Brindle SHALL connect in the background to the endpoint of every `[remotes.<name>]` with `connect_at_launch = true`, whether or not a profile names it, and keep those connections for as long as it runs. Connecting SHALL NOT delay the window or block input to other tabs. An endpoint it can't connect to SHALL be retried as "An eager endpoint that can't be reached" says.

#### Scenario: Host reachable
- **WHEN** remote `A8` connects at launch and `A8` has a detached session running `htop`
- **THEN** shortly after the window opens, a tab shows that `htop`

#### Scenario: Host unreachable
- **WHEN** remote `A8` connects at launch and `A8` can't be reached
- **THEN** the window opens as quickly as without the remote, and "Attach Session…" shows `A8` as offline

#### Scenario: Container stopped
- **WHEN** a container remote connects at launch and its container is stopped
- **THEN** the container stays stopped, and "Attach Session…" shows it as offline

#### Scenario: Server refuses
- **WHEN** remote `A8` connects at launch, and `A8`'s terminal server refuses this Brindle until that server exits
- **THEN** "Attach Session…" shows `A8` as offline with the refusal meanwhile, and within a minute of the refusing server exiting Brindle is connected to `A8`, without a tab being opened there

#### Scenario: A remote no profile names
- **WHEN** `[remotes.builder]` sets `connect_at_launch = true` and no profile sets `remote = "builder"`
- **THEN** Brindle connects to `builder` at launch, and "Attach Session…" lists its detached sessions

### Requirement: A tab stays on its host
A tab's zones SHALL keep running on the target and connection the tab was opened on when its profile names another remote or its remote's keys change. Splitting one of its zones SHALL start the new session on that same target. New tabs of the profile SHALL use the remote it names, with that remote's current keys.

#### Scenario: Profile moved to another host
- **WHEN** a tab of profile `Remote` runs on remote `lab`, whose host is `old-host`, `[remotes.lab]`'s host is changed to `new-host`, and the user splits the tab's zone
- **THEN** the new zone runs on `old-host`, and a new tab of `Remote` runs on `new-host`

### Requirement: Input waiting to reach a session is bounded
Input waits in Brindle while its session starts and while its connection is down or slow. Input typed into a tab while 4 MiB or more of that tab's earlier input is waiting SHALL NOT be sent, then or later, until less than 1 MiB is waiting. The first input refused after input was last taken SHALL make the tab say that input was not sent and why. Input taken before the bound was reached SHALL still be delivered, in order.

#### Scenario: Input past the bound while disconnected
- **WHEN** a remote tab's connection is down, more than 4 MiB of input pasted into it is waiting to be sent, and the user then types `pwd` and enter
- **THEN** the tab says, once, that input was not sent, and after the reconnect the pasted input reaches the shell and `pwd` never does

#### Scenario: Input taken again once the backlog drains
- **WHEN** input was refused in a tab because 4 MiB was waiting, the connection comes back, and less than 1 MiB of that tab's input is still waiting when the user types `pwd` and enter
- **THEN** the shell runs `pwd` once

#### Scenario: A large paste while connected
- **WHEN** a tab's connection is up, less than 4 MiB of its input is waiting, and the user pastes 6 MiB
- **THEN** the whole paste reaches the program, and the tab says nothing about refused input

### Requirement: An endpoint's session sizes are bounded
Brindle SHALL use a session size that an endpoint lists only when it is within Brindle's grid limits, from 10 columns and 1 row up to 2048 columns and 1024 rows. A listed size outside them SHALL count as no size, so the session's tab starts at the default size and takes the size of its zone once laid out. No grid Brindle creates or resizes, for any session, SHALL exceed those limits.

#### Scenario: Endpoint lists a huge session
- **WHEN** a remote endpoint with `connect_at_launch` lists a detached session at 65535×65535 and Brindle launches
- **THEN** Brindle opens the session's tab at the default size and keeps running, with its local tabs

#### Scenario: Endpoint lists an ordinary size
- **WHEN** a remote endpoint lists a detached session at 120×40 and the user attaches it
- **THEN** the replay is fed at 120×40 before the tab takes its zone's size

### Requirement: An SSH endpoint's login environment is read once per connection
Each time Brindle connects to an SSH endpoint, the user's login shell SHALL be run once there, as an interactive login shell with no terminal, and its environment read, without anything its startup files print reaching the connection. Reading SHALL take at most 10 s, after which the shell is ended. When it can't be read, each program that would have used it SHALL get the SSH environment and SHALL say why, in its terminal or its agent zone.

#### Scenario: Startup files that print
- **WHEN** `~/.profile` and `~/.bashrc` on `A8` each print a line to standard output and to standard error, and the user opens an agent profile on `A8`
- **THEN** the connection works, the agent gets the login shell's environment, and none of those lines appear in any tab or zone

#### Scenario: A slow startup file
- **WHEN** `~/.profile` on `A8` waits 60 s before finishing, and the user opens a terminal profile on `A8` whose command is `htop`
- **THEN** within about 10 s `htop` runs with the SSH environment, and its terminal shows one dim line saying the login shell's environment on `A8` wasn't read because it took longer than 10 s

#### Scenario: A shell Brindle can't run this way
- **WHEN** the user's shell on `A8` is `/bin/tcsh`, and the user opens an agent profile on `A8`
- **THEN** the agent runs with the SSH environment, and the zone shows a note naming `tcsh` as the reason the login shell's environment wasn't read

#### Scenario: A startup file starts a background program
- **WHEN** `~/.profile` on `A8` starts `ssh-agent`, which keeps running
- **THEN** the login shell's environment is read without waiting for `ssh-agent` to exit, and programs on `A8` get it

#### Scenario: A reconnect reads it again
- **WHEN** the user adds `export FOO=2` to `~/.profile` on `A8` while connected, and the connection is lost and comes back
- **THEN** programs started on `A8` after the reconnect have `FOO=2`, and programs already running keep the environment they started with

#### Scenario: A shell session doesn't show the line
- **WHEN** the login shell's environment on `A8` couldn't be read, and the user opens a terminal profile on `A8` with no command
- **THEN** its login shell starts with the SSH environment, and its terminal shows no line about the login environment

### Requirement: A remote's keys
An SSH remote SHALL take `host` (a hostname or SSH config alias) and optional `user`, `port`, `identity_file` and `ssh_args`. A container remote SHALL take `container` (a name or ID), optional `user`, and `engine` (`docker` or `podman`, `docker` by default). Both kinds SHALL take an optional `connect_at_launch` (default `false`), defined by "Connecting at launch".

#### Scenario: Every SSH key
- **WHEN** `[remotes.A8]` sets `type = "ssh"`, `host = "A8"`, `user = "ubuntu"`, `port = 2222`, `identity_file = "~/.ssh/a8"` and `ssh_args = ["-o", "ServerAliveInterval=30"]`
- **THEN** the config loads, and a tab of a profile naming `A8` connects as `ubuntu` on port 2222 with that key and option

#### Scenario: An unknown key
- **WHEN** `[remotes.A8]` sets `hots = "A8"`
- **THEN** the config is reported invalid, naming the unknown key `hots`

### Requirement: An eager endpoint that can't be reached
An eager endpoint that can't be reached, or whose terminal server refuses this Brindle, SHALL count as offline and be retried with growing pauses, at most 60 s apart. Brindle SHALL NOT start or create a container to connect to it.

#### Scenario: Retried
- **WHEN** remote `A8` connects at launch, `A8` can't be reached for five minutes, and then can
- **THEN** "Attach Session…" shows `A8` as offline meanwhile, and within a minute of `A8` being reachable Brindle is connected to it

### Requirement: A remote's name is its endpoint
A remote's endpoint SHALL be its name: restored tabs and zones, recent directories, remembered agent options and connections SHALL be recorded and keyed by it. Changing a remote's keys under the same name SHALL keep its identity. Two names for one host SHALL be two endpoints. A renamed remote SHALL be a new endpoint, and nothing recorded under the old name SHALL carry over. A remote recorded by an earlier build as its target SHALL be read as unrecorded.

#### Scenario: Two names for one host
- **WHEN** `[remotes.A8]` and `[remotes.A8-work]` both name SSH host `A8` with user `ubuntu`, and the user opens a tab of a profile on each
- **THEN** Brindle has two connections to `A8`, one for each remote

#### Scenario: Keys changed under one name
- **WHEN** a tab of profile `A8 shell` on remote `A8` was open at quit in `/srv/app` with its session detached, and before the next launch the user changes `[remotes.A8]`'s `host` from `A8` to `a8.lan`, another name for the same machine
- **THEN** the next launch connects to `a8.lan` and attaches the tab's recorded session there

#### Scenario: Renamed remote
- **WHEN** a tab of profile `A8 shell` on remote `A8` was open at quit with a session, and the user renames remote `A8` to `lab` before the next launch
- **THEN** the next launch opens the tab saying remote `A8` isn't defined in the config, starts nothing, and the session stays detached on the host

#### Scenario: Recent directories stay with the old name
- **WHEN** `/srv/app` is a recent agent directory on remote `A8`, and the user renames `A8` to `lab`
- **THEN** the directory palette of `Claude on A8`, which now names `lab`, doesn't list `/srv/app`

#### Scenario: Recorded by an earlier build
- **WHEN** a build before this change recorded `/srv/app` as a recent agent directory under `Claude on A8`'s inline remote table, and the user replaces the table by hand with `[remotes.A8]` of the same keys and `remote = "A8"`
- **THEN** the directory palette for `Claude on A8` doesn't list `/srv/app`, and the recent directories file loads without an error

### Requirement: A closed terminal's connection
A terminal whose program is running, closed while its remote can't be reached, SHALL keep using the connection until its program has been told to end, for at most 5 minutes after the close. A terminal closed before its session started or was attached SHALL NOT keep using it. A launch waiting for an endpoint's first listing (see "Launch reattaches detached terminals" in `session-restore`) SHALL NOT keep a connection that no terminal uses.

#### Scenario: Closed before its session started
- **WHEN** the only tab on remote `A8` is closed while its new session is still starting, and `A8` doesn't connect at launch
- **THEN** Brindle's `ssh` process for `A8` exits within a few seconds, without waiting for the session

### Requirement: A profile whose remote can't be used
A profile whose `remote` names no `[remotes.<name>]` table, or is an inline `{ … }` table, SHALL load, and a launch of it SHALL open its tab showing why it can't run (the remote isn't defined, naming it; or the inline remote table is no longer read and belongs under `[remotes.<name>]`), with no program started, on this machine or anywhere else. Its zones restored with a session record SHALL attach it on their recorded remote while that remote is defined.

#### Scenario: Launch refused
- **WHEN** profile `Lab` sets `remote = "lab"`, the config has no `[remotes.lab]`, and the user opens `Lab`
- **THEN** a tab opens saying remote `lab` isn't defined in the config, and no shell runs on this machine

#### Scenario: Inline table refused
- **WHEN** profile `Work` sets `remote = { type = "ssh", host = "A8" }` and the user opens `Work`
- **THEN** a tab opens saying `Work`'s inline remote table is no longer read and to move it under `[remotes.<name>]`, no shell runs on this machine, and nothing connects to `A8`

#### Scenario: Restored session kept
- **WHEN** a zone of `Lab` recorded a session on remote `lab`, which is still detached there, and before the launch `Lab` was changed by hand to name the undefined `gone`
- **THEN** after the launch the zone shows that session from `lab`

#### Scenario: Recorded remote gone
- **WHEN** a zone of `Lab` recorded a session on remote `lab`, and `[remotes.lab]` was deleted by hand before the launch
- **THEN** after the launch the zone says remote `lab` isn't defined in the config, nothing is started or attached, and the session stays detached on its host

### Requirement: A remote's default directory
A remote under `[remotes.<name>]` SHALL take an optional `cwd`, the directory its zones start in when nothing else names one, read on the remote host and `~` when absent. A `cwd` that is neither absolute nor `~`-led SHALL be named on the config line and `~` used. It SHALL come after a requested directory, the active zone's directory and the profile's `cwd`, and SHALL NOT be part of the endpoint.

#### Scenario: The remote's directory
- **WHEN** `[remotes.A8]` sets `cwd = "/srv/app"`, the terminal profile `A8 shell` names `A8` and sets no `cwd`, and the user opens it from a tab whose zone is local
- **THEN** the new shell on `A8` starts in `/srv/app`

#### Scenario: The profile's directory wins
- **WHEN** `[remotes.A8]` sets `cwd = "/srv/app"` and the profile `A8 logs` naming it sets `cwd = "/var/log"`
- **THEN** a new tab of `A8 logs` starts in `/var/log`

#### Scenario: Following the active zone wins
- **WHEN** `[remotes.A8]` sets `cwd = "/srv/app"`, the active zone is a shell on `A8` in `/srv/web`, and the user opens `A8 shell`, which sets no `cwd`
- **THEN** the new shell starts in `/srv/web`

#### Scenario: A relative directory
- **WHEN** `[remotes.A8]` sets `cwd = "src"`
- **THEN** the config line says remote `A8`'s `cwd` must start with `/` or `~` and `~` is used, and its new zones start in the home directory

#### Scenario: Not part of the endpoint
- **WHEN** a tab of `A8 shell` on remote `A8` is open, and the user changes `[remotes.A8]`'s `cwd` and opens another tab of `A8 shell`
- **THEN** both tabs share one connection to `A8`, and the new one starts in the new `cwd`

### Requirement: A remote program with no directory starts in the home directory
A remote zone that no requested directory, active zone, profile `cwd` or remote `cwd` gives a directory SHALL start in the user's home directory on its host, whether it is a new tab, a split onto that host, or a restored zone with no recorded directory.

#### Scenario: No directory
- **WHEN** the terminal profile `A8 shell` and its remote set no `cwd`, the active zone is local, and the user opens `A8 shell` and runs `pwd`
- **THEN** it prints the user's home directory on `A8`, not `/`

#### Scenario: A split onto the host
- **WHEN** the user splits a local zone with the profile `A8 shell`, which sets no `cwd`
- **THEN** the new zone's shell on `A8` starts in the home directory

#### Scenario: Restored with no directory
- **WHEN** a zone of `A8 shell` was recorded with no directory and no session, and Brindle launches
- **THEN** its new shell on `A8` starts in the home directory

### Requirement: A remote's secret mappings
A `[remotes.<name>]` table SHALL accept `secrets`, a table mapping variables to secret names, with the rules of a profile's `secrets` table (see `profiles`). Its mappings SHALL apply to every program started on that remote, over the global scope and under the profile's. Secrets SHALL be looked up on the machine running Brindle and reach the remote only as the program's environment. The remote SHALL need no secret store.

#### Scenario: Remote secret
- **WHEN** `[remotes.a8]` sets `secrets = { OPENAI_API_KEY = "openai-work" }`, and the user opens a tab of any profile on `a8`
- **THEN** the program on `a8` has `OPENAI_API_KEY` set to `openai-work`'s value

#### Scenario: Profile over remote
- **WHEN** `[remotes.a8]` maps `OPENAI_API_KEY` to `openai-work`, and the profile `home` on `a8` maps it to `openai-personal`
- **THEN** a tab of `home` gets `openai-personal`'s value

#### Scenario: Remote without a store
- **WHEN** `a8` runs no Secret Service, and a profile on `a8` maps a secret the store on Brindle's machine holds
- **THEN** the program on `a8` gets the value

### Requirement: File transfers leave room for typing
On a remote's connection, Brindle SHALL limit how many bytes of files are on their way at once, in each direction, so that they wait in the connection for about a twentieth of a second, and a key press or its echo waits behind them for about a tenth of a second at most. Brindle SHALL find that limit from how long the transfer's own pieces take to arrive. However slow the connection is, one small piece SHALL be allowed on its way.

#### Scenario: Typing during an upload
- **WHEN** the user sends a prompt with a 5 MiB image over a 10 Mbit/s connection, and types in a terminal on the same remote while it is sent
- **THEN** a typed character shows about as fast as without the upload, at most about a tenth of a second later, during the whole upload

#### Scenario: Typing during a download
- **WHEN** the user shows a remote's 40 MiB sent file in its folder over a 10 Mbit/s connection, and types in a terminal on the same remote while it is downloaded
- **THEN** a typed character shows at most about a tenth of a second later than without the download

#### Scenario: A very slow connection
- **WHEN** a file is sent over a 250 kbit/s connection
- **THEN** it arrives whole, with one small piece at a time on its way

### Requirement: Paced transfers use a fast connection
The limit on the bytes on their way SHALL grow while they arrive without waiting, up to 2 MiB in each direction, and shrink when they wait. A paced transfer SHALL NOT need a setting, or a speed that the user enters.

#### Scenario: A fast connection
- **WHEN** a 40 MiB file is downloaded over a 100 Mbit/s connection with a 40 ms round trip
- **THEN** it takes no longer than it did when a single piece of 1 MiB was asked for at a time

#### Scenario: The connection slows down
- **WHEN** a connection goes from 50 Mbit/s to 5 Mbit/s during a download
- **THEN** within a few seconds a typed character again waits at most about a tenth of a second behind the download

### Requirement: Transfers of one connection share its limit
All of a connection's downloads together SHALL stay within one limit, whatever the number of zones that read, and all of its uploads within another. The image that is open SHALL be read first, then files downloaded to be shown in their folder, then thumbnails. Zones that read for the same purpose SHALL take turns, a piece each.

#### Scenario: Three zones
- **WHEN** three agent zones on `A8` each show new images, over a 10 Mbit/s connection, and the user types in a terminal on `A8`
- **THEN** a typed character waits no longer than while one zone reads

#### Scenario: Opened while thumbnails load
- **WHEN** one zone's thumbnails are being read, and the user opens an image in another zone on the same remote
- **THEN** the opened image is read before any more of the thumbnails

### Requirement: A stopped transfer leaves the connection at once
When a transfer is stopped, or what it reads isn't wanted any more, Brindle SHALL send or ask for nothing more of it. What was already on its way SHALL still count against the limit until it arrives.

#### Scenario: Stopped upload
- **WHEN** the user stops a prompt while its 5 MiB image is half sent over a 2 Mbit/s connection
- **THEN** the server has been told within about a tenth of a second beside the connection's own delay, and no more of the image follows

#### Scenario: Scrolled past
- **WHEN** a thumbnail is being read and the user scrolls far past it
- **THEN** no more of it is asked for

### Requirement: Transfers on a stalled connection
While nothing arrives, Brindle SHALL send and ask for no more than the limit, however long that lasts. A connection that comes back SHALL start again from a small limit, and what happens to a transfer whose connection was lost SHALL stay as it was: an upload and a download fail and can be tried again, and the prompt keeps its text and attachments.

#### Scenario: A network that stops for ten seconds
- **WHEN** the network to `A8` carries nothing for ten seconds during an upload, and then goes on
- **THEN** the upload goes on from where it was, and a key typed in between shows about as soon as the network is back

#### Scenario: Lost during an upload
- **WHEN** the connection to `A8` is lost during an upload and Brindle reconnects
- **THEN** the zone says the prompt wasn't sent, as before, its text and image are still in the prompt input, and sending it again works

#### Scenario: Lost while an attachment is opened
- **WHEN** the user opened their own 5 MiB image in the conversation, and the connection to `A8` is lost when half of it has arrived
- **THEN** the image loads on from there once Brindle has reconnected, and shows

### Requirement: A transfer waits for its zone
When a zone takes what it reads slower than it arrives, such as a download to a slow disk, Brindle SHALL ask for no more of that read while more than 4 MiB waits for the zone, until less than 1 MiB does. Other zones' transfers SHALL go on meanwhile. A session's transfers SHALL end with it, so that none keeps its connection open.

#### Scenario: A slow disk
- **WHEN** a 40 MiB file is downloaded over a fast connection to a disk that is much slower
- **THEN** no more than a few MiB of it wait in memory, and the download ends whole

#### Scenario: The session ends while its zone is behind
- **WHEN** an agent's session ends while a piece of its download is being written, and the user then closes its zone, the last on that remote
- **THEN** the zone was told that the download failed, and the connection to the remote ends as any unused one does

### Requirement: Transfers with the local terminal server aren't paced
Brindle SHALL NOT limit or measure transfers with the terminal server of the machine it runs on. A remote whose server doesn't take paced transfers SHALL be sent and asked for files as before.

#### Scenario: A local agent
- **WHEN** the user sends a prompt with a 5 MiB image to an agent on their own machine
- **THEN** its pieces go one after another as fast as they are written, and the server acknowledges none of them

#### Scenario: A server that doesn't
- **WHEN** Brindle connects to a remote whose server doesn't say that it takes paced transfers
- **THEN** uploads, downloads, and thumbnails work there as before
