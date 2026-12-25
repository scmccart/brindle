# Dynamic

Seven flows through the containers and components of the other pages, as sequences. [Index](README.md) · previous: [deployment](4-deployment.md)

Message names in capitals are the wire's: the client protocol's (`remote-protocol/src/client.rs`), H1's (`remote-protocol/src/holder.rs`) and the relay's (`remote-protocol/src/relay.rs`).

1. [A keystroke, and its echo painted](#1-a-keystroke-and-its-echo-painted)
2. [A launch: hand-off or restore](#2-a-launch-hand-off-or-restore)
3. [The first local tab, with no server running](#3-the-first-local-tab-with-no-server-running)
4. [A tab on a remote endpoint](#4-a-tab-on-a-remote-endpoint)
5. [An agent turn with a permission](#5-an-agent-turn-with-a-permission)
6. [An upgrade: the core hands its holders over](#6-an-upgrade-the-core-hands-its-holders-over)
7. [A core crash](#7-a-core-crash)

## 1. A keystroke, and its echo painted

```mermaid
sequenceDiagram
    actor User
    box Brindle
        participant View as TerminalView (UI thread)
        participant Writer as Connection writer thread
        participant Reader as Connection reader thread
        participant Task as Event task (UI thread)
    end
    participant Core as Server core
    participant Holder
    participant Program

    User->>View: Key down
    View->>View: keys.rs encodes it
    View->>Writer: Terminal::write, Session::input (under the input budget)
    Writer->>Core: DATA (session, bytes)
    Core->>Holder: INPUT
    Holder->>Program: Writes to the PTY
    Program-->>Holder: Echo and output
    Holder->>Core: OUTPUT
    Core->>Core: Feeds its emulator
    Core->>Reader: DATA (session, bytes)
    Reader->>Reader: The session's sink parses into the grid, under its lock
    Reader->>Task: Wakeup, through the EventGate
    Task->>View: Notifies, paced
    View->>View: TerminalElement reads the grid and paints
```

The reader thread does the parsing, so a flood of output never runs on the UI thread. The gate merges wakeups, so at most one waits. The task waits out 4 ms between updates once four came close together (`zone_feed/pace.rs`).

## 2. A launch: hand-off or restore

```mermaid
sequenceDiagram
    actor User
    participant Launch as brindle (this launch)
    participant Instance as brindle (the instance, if one runs)
    participant State as Session state
    participant Core as Server core

    User->>Launch: brindle [terminal PROFILE] [-d DIR] [-e CMD]
    Launch->>State: Takes session.lock

    alt The lock is held
        Launch->>Instance: One JSON line: kind, profile, directory, command (instance socket)
        Instance->>Instance: Opens the tab and raises the window
        Instance-->>Launch: ok, error: TEXT or usage: TEXT
        Launch-->>User: Exits
    else The lock is free: this launch is the instance
        Note over Launch: The next two run on the launch-list thread, while GPUI starts
        Launch->>Core: LIST, if a core runs (never starts one)
        Core-->>Launch: SESSIONS
        Launch->>State: Reads session.toml
        Launch->>Launch: startup_launch drops the recorded zones whose sessions aren't detached any more
        Launch->>Launch: Opens the window
        loop Each zone restored
            Launch->>Core: ATTACH, on its endpoint's connection, once that connection's own LIST shows the session
            Core-->>Launch: REPLAY_START, DATA…, REPLAY_END
        end
        Launch->>Launch: Attaches the detached sessions no zone recorded, as tabs at the end
        Launch->>Launch: Opens the asked tab, active
    end
```

A launch with a debug option (`--send`, `--dump-screen-after` and the like) never hands itself over. Beside a running Brindle it runs on its own, without the lock, and restores and records nothing; with no Brindle running it takes the lock as any launch does. `--no-restore` skips the restore for one launch. If the listing fails, every recorded zone is kept and nothing is dropped.

## 3. The first local tab, with no server running

```mermaid
sequenceDiagram
    participant UI as Terminal (UI thread)
    participant Spawn as server-spawn thread
    participant Systemd as systemd user manager
    participant Core as Server core
    participant Holder

    UI->>Spawn: Terminal::spawn returns at once
    Spawn->>Core: Connects to core.sock
    Core--xSpawn: Nothing listening
    Spawn->>Systemd: systemd-run --user --scope: brindle-remote serve --ready-fd 3
    Systemd->>Core: Starts
    Core->>Core: Takes core.lock, listens on core.sock
    Core-->>Spawn: One ready byte
    Spawn->>Core: HELLO (versions 1–4, client token)
    Core-->>Spawn: WELCOME (the version agreed, the core's build)
    Spawn->>Spawn: upgrade::offer: is the helper found newer than the core?
    Spawn->>Core: SPAWN (command, directory, environment, size, policy)
    Core->>Holder: Starts brindle-remote hold, in a scope of its own
    Core->>Holder: HELLO
    Holder-->>Core: WELCOME
    Core->>Holder: SPAWN
    Holder->>Holder: Opens a PTY and starts the program
    Holder-->>Core: SPAWNED (pid)
    Core-->>Spawn: SPAWNED (session, pid, key)
    Holder->>Core: OUTPUT…
    Core->>UI: DATA…, to the reader thread
```

A failure at any step (no helper, no connection, a refused spawn) becomes that tab's own message. Input typed meanwhile waits under the session's input budget. Before `systemd-run`, the spawn thread asks whether a scope takes `OOMPolicy=continue`; for a holder, `brindle-remote scoped` asks, so the core's loop doesn't wait. On Windows the starter runs `brindle-remote launch serve` from the per-build copy in place of `systemd-run`.

## 4. A tab on a remote endpoint

```mermaid
sequenceDiagram
    participant App as Brindle (the endpoint's connection)
    participant Ssh as ssh child process
    participant Relay as Relay (on the host)
    participant Core as Server core (on the host)

    App->>Ssh: ssh HOST sh -c SCRIPT
    Ssh->>Relay: The script execs the cached helper's relay
    alt The helper isn't cached, or isn't this version
        Ssh-->>App: Exit status 97
        Note over App,Ssh: Brindle uploads the static Linux helper with a separate ssh command
        App->>Ssh: Launches once more
        Ssh->>Relay: The script execs the relay
    end
    Relay-->>App: Frame marker (what the shell printed before it is dropped)
    par
        Relay->>Core: Connects, or starts serve and waits for its ready byte
        Relay->>Core: On a connection of its own: HELLO, and STEP_DOWN if the relay's build is newer and drives the running holders
        Note over Relay,Core: After a step-down the relay starts the new serve and connects again
    and
        Relay->>Relay: Reads the login shell's environment, 10 s at most
    end
    Relay-->>App: RELAY_HOST (version, build, environment, login environment)
    App->>Relay: HELLO (linger_secs 300, process_info)
    Relay->>Core: HELLO, the frame copied as it is
    Core-->>App: WELCOME, through the relay
    App->>Core: SPAWN, with the endpoint's environment merged in
    Core-->>App: SPAWNED, then DATA and PROCESS reports
    loop While the link is idle
        App->>Relay: RELAY_HEARTBEAT after 10 s without a write
        Relay->>App: RELAY_HEARTBEAT after 10 s without a write
    end
```

A container goes the same way through `docker exec` or `podman exec`, without the login environment; its helper is copied in with `exec` as root and `cp`. A link that read nothing for 30 s is ended and dialled again with backoff, a dim line in the endpoint's tabs saying so. Sessions that end with their client (`-e` tabs) are kept by the host's core for 300 s after a connection ends, so they survive a reconnect; the others stay detached as on this machine.

## 5. An agent turn with a permission

The core is the ACP client. The holder carries the agent's stdin and stdout as it carries a terminal's bytes, and Brindle sees only transcript events.

```mermaid
sequenceDiagram
    actor User
    participant Zone as Agent zone (Brindle)
    participant Core as Server core (ACP reducer)
    participant Holder
    participant Agent as ACP agent

    User->>Zone: Types a prompt, presses enter
    Zone->>Core: AGENT_PROMPT (text, attachments)
    Core->>Core: reduce::step: the user entry, a request id
    Core-->>Zone: TRANSCRIPT (the entry added, the turn working)
    Core->>Holder: A checkpoint, ahead of the request's bytes
    Core->>Holder: INPUT: session/prompt
    Holder->>Agent: A JSON line on stdin
    Core-->>Zone: OK

    loop As the agent works
        Agent-->>Holder: session/update on stdout
        Holder->>Core: OUTPUT
        Core->>Core: reduce::step: chunks, tool calls
        Core-->>Zone: TRANSCRIPT (events)
        Zone->>Zone: The reader folds, then the zone absorbs and draws
    end

    Agent-->>Holder: session/request_permission
    Holder->>Core: OUTPUT
    Core-->>Zone: TRANSCRIPT (a permission entry, the turn blocked)
    Core->>Holder: A checkpoint
    Zone-->>User: Shows the request's options
    User->>Zone: Chooses one
    Zone->>Core: AGENT_PERMISSION (entry, option)
    Core-->>Zone: TRANSCRIPT (the entry answered)
    Core->>Holder: A checkpoint
    Core->>Holder: INPUT: the request's answer
    Holder->>Agent: A JSON line on stdin

    Agent-->>Holder: The answer to session/prompt, with its stop reason
    Holder->>Core: OUTPUT
    Core-->>Zone: TRANSCRIPT (the turn ended)
    Core->>Holder: A checkpoint
```

The transcript lives in the core, so a zone that attaches later, or a Brindle that restarts mid-turn, gets the newest page of it replayed and the turn goes on without it. A prompt sent while a turn runs waits in the session's one queue slot.

## 6. An upgrade: the core hands its holders over

```mermaid
sequenceDiagram
    participant App as Brindle (the upgrading client)
    participant Old as Server core (old build)
    participant Holder as Holder (old build)
    participant New as Server core (new build)

    App->>Old: HELLO
    Old-->>App: WELCOME (core version, build, holder protocols)
    App->>App: upgrade::offer: the helper found is newer
    App->>App: Runs HELPER check --holder-protocols LIST
    App->>Old: STEP_DOWN
    Old->>Holder: A checkpoint of every session
    Old->>Holder: GOODBYE (handover)
    Old-->>App: OK, and exits
    App->>New: Starts serve from the new helper
    New->>Holder: HELLO
    Holder-->>New: WELCOME (its build, its sessions)
    New->>Holder: DRAIN, at once, since it is another build's
    Holder->>New: Each session's checkpoint, then its tail
    New->>New: Rebuilds each emulator: the checkpoint, then the tail
    App->>New: HELLO, with the same client token
    New-->>App: WELCOME, then a quiet replay of each session it holds for that token
    App->>New: LIST
    New-->>App: SESSIONS, which says which sessions the core no longer has
```

A holder is never replaced while it has sessions. A drained holder takes no new ones and exits when its last ends, so the programs keep their pids across the upgrade. New sessions go to a holder of the new build.

A relay upgrades its host's core the same way when its own build is newer, with the check made in-process (see flow 4). Brindle makes the offer only on a local endpoint's first connection, never on a reconnect.

## 7. A core crash

```mermaid
sequenceDiagram
    participant App as Brindle
    participant Core as Server core
    participant Holder
    participant New as Server core (restarted)

    Core--xHolder: Dies
    Core--xApp: The connection ends
    Holder->>Holder: Keeps its sessions running, the output since the last checkpoint in each tail
    Holder->>New: Starts serve, after 3 s with sessions and no core
    New->>Holder: HELLO
    Holder-->>New: WELCOME, checkpoints and tails
    New->>New: Rebuilds the emulators and the agent sessions
    App->>New: Reconnects: HELLO, with the same client token
    New-->>App: WELCOME, then a quiet replay of each session
    App->>New: LIST
    New-->>App: SESSIONS, which says which sessions the core no longer has
    Note over App,New: Had no core appeared within 5 s, Brindle would start one itself
```

The programs never notice: the holder is their parent, and it stayed. Tabs redraw from the replay without bells or notifications. Owners have 10 s after the new core starts to come back before a session they would have ended is hung up (`RECONNECT_GRACE`).

A tab says its session was lost when the new core's listing doesn't have it (its holder died too, or it was hung up meanwhile), and every local tab does when no core answers within 15 s (`RECONNECT_LIMIT`) or the core refuses the connection.
