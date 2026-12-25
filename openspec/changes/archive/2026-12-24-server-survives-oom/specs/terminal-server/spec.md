## ADDED Requirements

### Requirement: An out-of-memory kill ends one program
On Linux, when the kernel kills a program in a holder's or the core's systemd scope for want of memory, the other processes in that scope SHALL keep running, and so SHALL every other session. This SHALL hold where systemd lets a scope say so (version 253 and later). On an older systemd, or one that doesn't answer in time, a role SHALL still start in a scope of its own.

#### Scenario: A program killed for want of memory
- **WHEN** the kernel kills a program that a session's shell started, because the holder's scope is out of memory
- **THEN** the shell reports the kill and takes input, and the holder and its other sessions run on

#### Scenario: An older systemd
- **WHEN** `systemd-run` or the user manager refuses `OOMPolicy` for a scope
- **THEN** the core and the holders start in scopes of their own without it

#### Scenario: A slow user manager
- **WHEN** the user manager doesn't answer for 2 seconds whether it takes `OOMPolicy` for a scope
- **THEN** Brindle's first local tab starts the core in a scope without it, with its whole start limit still to run

#### Scenario: An older helper
- **WHEN** Brindle starts a core from a `brindle-remote` of an earlier build
- **THEN** the core starts in a scope with `OOMPolicy=continue`, as one of its own build does

### Requirement: A loss is told to a client that was away
When a session's holder ends while the session's client is away and may still return, the server SHALL tell the client on its return that the session was lost with its holder, and SHALL NOT report an exit.

#### Scenario: Holder lost while the link is down
- **WHEN** a remote tab's link is down, the holder of its session is killed, and the link comes back within the reconnect grace
- **THEN** the tab stays open on its last screen, with a line saying that its session was lost because its holder ended
