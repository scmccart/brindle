## ADDED Requirements

### Requirement: A session's programs have a cgroup of their own
On Linux, when a holder's systemd scope may be divided, the holder SHALL run in a cgroup of its own inside that scope, and each session's program SHALL start in another, before it runs any of its own code. What a program starts SHALL be in its session's cgroup. A session's program, arguments, environment, process id, and terminal SHALL be the same as without it.

#### Scenario: Two sessions of one holder
- **WHEN** two terminal sessions run on one holder whose scope may be divided
- **THEN** the holder and the two shells are in three cgroups inside the holder's scope

#### Scenario: A kill of one session's cgroup
- **WHEN** every process in one session's cgroup is killed at once, as `systemd-oomd` does
- **THEN** the holder and its other sessions run on

#### Scenario: A program that starts another at once
- **WHEN** a session's command is `sh -c 'sleep 600 & wait'`
- **THEN** the shell and the `sleep` are both in that session's cgroup

#### Scenario: A program that doesn't exist
- **WHEN** a session asks for a program that isn't there
- **THEN** the start fails with a message naming the program, as it does without a cgroup of its own

### Requirement: A session starts where no cgroup can be made
When a holder has no scope, when systemd refuses to let its scope be divided or doesn't answer in time, or when a session's cgroup can't be made or joined, the session's program SHALL start all the same, beside the holder. The log SHALL say why in one line, and no client SHALL be told.

#### Scenario: No user manager
- **WHEN** a holder starts on a host with no systemd user manager
- **THEN** its sessions start and run, in the cgroup the holder is in

#### Scenario: An older systemd
- **WHEN** `systemd-run` or the user manager refuses the properties for a holder's scope
- **THEN** the holder starts in a scope of its own, and its sessions share that scope

#### Scenario: A holder of an older build
- **WHEN** a core of this build adopts a holder of an earlier one
- **THEN** that holder's sessions run on, in the scope they share

### Requirement: The holder is left out of systemd-oomd's choice
A holder that runs in a cgroup of its own SHALL ask `systemd-oomd` to leave that cgroup out. It SHALL NOT ask that for a session's cgroup.

#### Scenario: What the cgroups ask
- **WHEN** a holder whose scope may be divided runs a session
- **THEN** the holder's cgroup has `user.oomd_omit` set to `1`, and the session's has no such attribute

### Requirement: Programs that outlive their session keep running
A program that isn't in the process group of its session's program, such as a daemon or one started with `setsid`, SHALL keep running when the session ends, in the cgroup of that session. An empty cgroup of an ended session SHALL be removed.

#### Scenario: A program left behind
- **WHEN** a shell starts `setsid sleep 600` and exits
- **THEN** the session ends, and the `sleep` keeps running

#### Scenario: Nothing left behind
- **WHEN** a session ends with none of its programs left, while another session keeps the holder running
- **THEN** the ended session's cgroup is gone

### Requirement: A session ended by systemd-oomd says so
When `systemd-oomd` kills a terminal session's program, the server SHALL tell the session's client that the session was lost and that `systemd-oomd` ended its programs to free memory, and SHALL NOT report an exit. A client that was away and may still return SHALL be told on its return.

#### Scenario: An open tab
- **WHEN** `systemd-oomd` kills the cgroup of a tab's session
- **THEN** the tab stays open on its last screen, with the line `Session lost: systemd-oomd ended its programs to free memory`

#### Scenario: A program killed by hand
- **WHEN** the user sends SIGKILL to a tab's shell
- **THEN** the client is told of an exit, and the tab closes

#### Scenario: No core at the time
- **WHEN** `systemd-oomd` kills a detached session's cgroup while no core runs, and its client returns in time to a new core
- **THEN** the client is told that the session was lost, and why
