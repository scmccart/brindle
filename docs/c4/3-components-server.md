# Level 3: components of the terminal server

Inside `brindle-remote` (`remote-agent/src/`): how its modules layer, then one diagram per role. [Index](README.md) · previous: [the app's components](3-components-app.md) · next: [deployment](4-deployment.md)

`remote-agent/src/main.rs` dispatches on the first argument: `serve`, `hold`, `relay`, the management commands (`list`, `kill`, `status`, `stop`, `check`), the Windows-only `launch`, and the Linux-only hidden `scoped` and `login-env`.

## Layering

The crate's modules reference each other one way, read from the `use` items and `crate::` paths of its production code (2026-11-30):

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 260}}}%%
flowchart TB
    subgraph roles["Roles"]
        role["`**core, holder, relay, cli, check**
        *[Component: server/core.rs, core/, holder.rs, holder/, relay.rs, cli.rs, check.rs]*
        No role names another, except the relay and cli calling check`"]:::component
    end
    subgraph pure["Pure code"]
        acp["`**ACP client**
        *[Component: acp/]*
        Names no sibling module`"]:::component
        policy["`**Policies and decisions**
        *[Component: server/core/policy.rs, attachments.rs, files.rs, holder/policy.rs, login_env.rs]*
        No IO. Each takes the ids, limits and plain types it decides over from its role's files`"]:::component
    end
    subgraph pieces["Shared pieces"]
        shared["`**conn, event_loop, daemon, dir, build_id, fault**
        *[Component: server/]*
        Framed connections, the loop's types, the detached start, the server directory`"]:::component
    end
    subgraph seam["Platform seam"]
        platform["`**platform/unix, platform/windows**
        *[Component: server/platform/]*`"]:::component
        pty["`**pty, conpty**
        *[Component: pty.rs, pty/, conpty/]*
        The PTY command and timings, the Linux PTY, the Windows pseudoconsole`"]:::component
    end

    role --> acp
    role --> policy
    role --> shared
    role --> platform
    role --> pty
    policy -->|"Checkpoint and store types"| acp
    policy -->|"Timings, Foreground"| pty
    policy -->|"Listing types"| platform
    shared --> platform
    platform --> pty

    classDef component fill:#85bbf0,stroke:#5d82a8,color:#000
    style roles fill:none,stroke:#bbb,stroke-dasharray:2 4
    style pure fill:none,stroke:#bbb,stroke-dasharray:2 4
    style pieces fill:none,stroke:#bbb,stroke-dasharray:2 4
    style seam fill:none,stroke:#bbb,stroke-dasharray:2 4
```

- **Between the crate's modules nothing points up.** `server/` names `acp/`, `pty`, `conpty/` and `liveness.rs`; `conpty/` names `pty`; none of them names `server/`. The core and the holder name the same shared pieces and never each other.
- **Inside a role, files name each other both ways.** A policy file is pure, and takes what it decides over from its role: `core/policy.rs` names `clients::ClientToken`, `sessions::{Life, Ownership, CHECKPOINT_AFTER}` and the core's limits, and `attachments.rs` and `files.rs` re-export the seam's plain listing types (`Listed`, `DirEntry`).
- **One two-way pair, by design.** `event_loop.rs` and `daemon.rs` re-export their platform's items, and the platform modules name the types those two files define for both platforms (`Interest`, `timestamp`).
- **`tests/architecture.rs` holds part of this:** the schema crate stays in `acp/`, a platform `cfg` stays in its seam, and `helper_modules_stay_in_their_bands` enforces module band order and keeps `server/core` and `server/holder` separated (`ports R15`).

## The core (`serve`)

One thread on the platform's event loop, with each file search on a thread of its own. It takes `core.lock` for its life, so there is one core per server directory.

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 280}}}%%
flowchart TB
    clientsext["`**Brindle, management commands, a relay**
    *[Containers]*`"]:::container

    subgraph core["brindle-remote serve"]
        clients["`**Clients**
        *[Component: server/core/clients.rs]*
        Accepts with the peer check, negotiates the version, queues each client's answers`"]:::component
        manage["`**Management**
        *[Component: server/core/manage.rs]*
        LIST, KILL, STATUS, STOP, and STEP_DOWN for an upgrade`"]:::component
        sessions["`**Sessions**
        *[Component: server/core/sessions.rs]*
        Spawns through a holder, moves bytes between client and holder, applies close policies`"]:::component
        screen["`**Screens**
        *[Component: server/core/screen.rs]*
        An emulator per terminal session, behind catch_unwind; renders replays and checkpoints`"]:::component
        agents["`**Agent sessions**
        *[Component: server/core/agents.rs]*
        The shell around the ACP reducer: gathers each input, steps, applies the output in order`"]:::component
        acp["`**ACP client**
        *[Component: acp/]*
        Pure. See the next diagram.`"]:::component
        tools["`**Tool server and sent files**
        *[Component: server/core/tool_server.rs, tool_conns.rs, sent_files.rs, sent_copies.rs, copies.rs, looks.rs, sent.rs, tools.rs]*
        Names Brindle's MCP server and gives each start its token; takes the tool process's connections, which can hand over one call; looks at a call's files on bounded threads, keeps a copy of each for the session's life, and answers`"]:::component
        commands["`**Agent commands**
        *[Component: server/core/commands.rs]*
        The terminals an agent asks for, run as PTYs on the agent's own holder`"]:::component
        kept["`**Attachment store**
        *[Component: server/core/kept.rs, attachments.rs, small_reads.rs, small.rs]*
        Takes uploads, reads kept texts and images into prompts, drops what nothing references; has small pictures of sent images made by a program that is shut in`"]:::component
        finder["`**File search**
        *[Component: server/core/finder.rs, files.rs]*
        An agent zone's file mentions, searched on a file-search thread`"]:::component
        process["`**Process info**
        *[Component: server/core/process.rs]*
        A session's foreground program and directory, for clients that ask`"]:::component
        holders["`**Holders**
        *[Component: server/core/holders.rs]*
        Finds holders in the server directory, starts and adopts them, speaks H1`"]:::component
        policy["`**Policies**
        *[Component: server/core/policy.rs]*
        Pure: the lifecycle, placement, refusals, when a checkpoint is due`"]:::component
        platform["`**Event loop and platform seam**
        *[Component: server/event_loop.rs, conn.rs, platform/unix, platform/windows]*
        Loop, framed connections, listeners with the peer check, locks, role start`"]:::component
    end

    termcore["`**brindle-term-core**
    *[Component: crate]*
    Emulator, replay`"]:::lib
    protocol["`**brindle-remote-protocol**
    *[Component: crate]*
    Client protocol and H1 codecs`"]:::lib
    transcript["`**brindle-transcript**
    *[Component: crate]*
    Events, attachment ids`"]:::lib
    holder["`**Holder**
    *[Container]*`"]:::container
    files[("`**Kept attachments**
    *[Container: files]*`")]:::container

    toolproc["`**Brindle's MCP server**
    *[Container: brindle-remote mcp]*`"]:::container

    clientsext -->|"Client protocol 1–4"| clients
    toolproc -->|"Hello, then each send_files call<br/>[tool protocol]"| tools
    tools -->|"The call's files, looked at; the answer"| agents
    agents -->|"The server's name and a token, for a session/new, load or resume"| tools
    clients --> manage
    clients -->|"SPAWN, ATTACH, DATA, RESIZE, CLOSE, DETACH"| sessions
    clients -->|"SPAWN_AGENT and the AGENT_ messages"| agents
    clients -->|"AGENT_FIND_FILES"| finder
    clients -->|"Uploads, attachment reads, a prompt's attachments"| kept
    sessions --> screen
    sessions --> process
    sessions --> holders
    agents -->|"reduce::step, checkpoint::encode and adopt"| acp
    agents --> commands
    agents --> kept
    agents --> holders
    commands --> holders
    tools --> platform
    clients --> policy
    sessions --> policy
    agents --> policy
    holders --> policy
    screen --> termcore
    agents --> transcript
    kept --> transcript
    clients --> protocol
    holders --> protocol
    clients --> platform
    holders --> platform
    holders -->|"H1 versions 1–3"| holder
    kept --> files

    classDef component fill:#85bbf0,stroke:#5d82a8,color:#000
    classDef lib fill:#d9d9d9,stroke:#8a8a8a,color:#000
    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    style core fill:none,stroke:#888,stroke-dasharray:5 5
```

- **The core is one struct.** `clients.rs`, `manage.rs`, `sessions.rs`, `agents.rs`, `commands.rs`, `kept.rs`, `finder.rs`, `process.rs`, `holders.rs` and the tool server's `tool_conns.rs` and `sent_files.rs` are each an `impl Core` block over the same state, split by concern. The arrows between them are calls among parts of one loop, not layers: they name each other's types freely. `policy.rs`, `attachments.rs` and `files.rs` are the pure code those blocks call, and `screen.rs` is a type of its own.
- **The crates.** Every file of the core names `brindle-remote-protocol`; the diagram draws the two parts that speak it on a connection. `brindle-transcript` is named by `agents.rs`, `kept.rs`, `attachments.rs` and `policy.rs`, and `brindle-term-core` by `screen.rs` and `sessions.rs`.
- **A session's content is a screen or an agent.** A terminal session has an emulator the core feeds whether or not a client is attached. An agent session has an `AgentSession` from the ACP reducer instead.
- **The core and the holder name no platform type.** What they need from the system is in `server/platform/{unix,windows}`, two module sets with the same items (`event_loop`, `conn`, `listen`, `lock`, `daemon`, `pty`, `piped`, `dir`, `files`, `store`, `sys`), and in the crate's `pty` module (the PTY command, the shutdown timings, a session's `Foreground`, with the Linux PTY in `pty/unix.rs`) and `conpty/`.
- **Checkpoints go to the holder.** After 512 KiB of a session's output (`CHECKPOINT_AFTER`), before a step-down and on a detach, the core renders the session and sends it to the holder, which then drops the output the checkpoint covers.

## The core's ACP client

`remote-agent/src/acp/` is pure code: no IO, no clock, no threads. It is the only code that names the ACP schema crate. The core's agent sessions call it with one input at a time and apply what it returns.

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 280}}}%%
flowchart LR
    shell["`**Agent sessions**
    *[Component: server/core/agents.rs]*
    Gathers inputs: the agent's stdout, the client's commands, a holder's reports, a due wake`"]:::component

    subgraph acp["acp/ (pure)"]
        lines["`**Lines**
        *[Component: lines.rs]*
        The agent's stdout split into lines`"]:::component
        envelope["`**Envelope**
        *[Component: envelope.rs]*
        The JSON-RPC envelope of each line: request, notification, response, error`"]:::component
        dialect["`**Dialect**
        *[Component: dialect.rs]*
        The ACP version a session speaks: the one seam between versions`"]:::component
        v1["`**ACP v1**
        *[Component: v1/decode.rs, v1/encode.rs]*
        Reads what a v1 agent writes; writes what Brindle asks of one`"]:::component
        forms["`**Forms**
        *[Component: forms.rs]*
        What every version decodes into: updates, tool fields, outputs, permission requests`"]:::component
        reduce["`**Reducer**
        *[Component: reduce/]*
        step(session, input) to output: transcript events, bytes for the agent's stdin, terminal operations, a checkpoint moment`"]:::component
        rpc["`**RPC state**
        *[Component: rpc.rs]*
        Request ids and what each pending request is for`"]:::component
        checkpoint["`**Checkpoint**
        *[Component: checkpoint/]*
        Encodes a session whole or as an appended segment; adopts one after a core restart`"]:::component
        helpers["`**Helpers**
        *[Component: diff.rs, plain.rs, uri.rs, base64.rs, limits.rs]*
        Diff hunks, an output as plain text, file URIs, image encoding, bounds`"]:::component
    end

    schema["`**agent-client-protocol-schema**
    *[External crate]*`"]:::external
    transcript["`**brindle-transcript**
    *[Component: crate]*
    Events and their fold`"]:::lib

    shell -->|"step"| reduce
    shell -->|"encode, encode_segment, adopt"| checkpoint
    reduce --> lines
    reduce --> envelope
    reduce --> dialect
    dialect --> v1
    v1 --> forms
    v1 --> schema
    reduce --> forms
    reduce --> rpc
    reduce --> helpers
    reduce -->|"Emits events, keeps the log"| transcript
    checkpoint --> transcript

    classDef component fill:#85bbf0,stroke:#5d82a8,color:#000
    classDef lib fill:#d9d9d9,stroke:#8a8a8a,color:#000
    classDef external fill:#8a8a8a,stroke:#5f5f5f,color:#fff
    style acp fill:none,stroke:#888,stroke-dasharray:5 5
```

The reducer's modules follow the conversation: `starting`, `login`, `turn`, `tools`, `permission`, `terminals`, `options`, `plans`, `info`, `rename`, `list`, `attach`, `restore`, `lifecycle`, `text`.

## The holder (`hold`)

One thread on the same loop. It is the programs' parent and parses nothing, so it rarely needs to change, and a core can restart or upgrade around it.

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 280}}}%%
flowchart TB
    core["`**Server core**
    *[Container]*`"]:::container

    subgraph holder["brindle-remote hold"]
        loop["`**Holder loop**
        *[Component: server/holder.rs]*
        Serves its core over H1, reads and writes each session, reaps exits, starts a core when it has sessions and none for 3 s`"]:::component
        hpolicy["`**Policies**
        *[Component: server/holder/policy.rs]*
        Pure: which index a holder claims, what a checkpoint append refuses, which logs go`"]:::component
        store["`**Checkpoint and tail**
        *[Component: in memory, per session]*
        The core's last checkpoint, uninterpreted, and up to 1 MiB of raw output since`"]:::component
        pty["`**PTY sessions**
        *[Component: pty.rs, pty/unix.rs]*
        Linux: opens the terminal, starts the program in its own group, hangs it up`"]:::component
        conpty["`**ConPTY sessions**
        *[Component: conpty/, platform/windows/pty.rs]*
        Windows: the packaged pseudoconsole, or the one built into Windows when a session asks for it`"]:::component
        piped["`**Pipe sessions**
        *[Component: platform piped]*
        A program on plain stdin, stdout and stderr, with no terminal: an ACP agent`"]:::component
        platform["`**Event loop and platform seam**
        *[Component: server/event_loop.rs, platform/]*
        poll(2) and a SIGCHLD pipe on Linux, one IOCP on Windows`"]:::component
    end

    programs["`**Shells and terminal programs**
    *[External software]*`"]:::external
    agents["`**ACP agents**
    *[External software]*`"]:::external

    core -->|"HELLO, SPAWN, SPAWN_PIPES, INPUT, RESIZE, HANGUP, PAUSE, RESUME, CHECKPOINT_, DRAIN, GOODBYE"| loop
    loop -->|"WELCOME, SPAWNED, SPAWN_FAILED, OUTPUT, EXITED, STDERR_TAIL, and to a core adopting it CHECKPOINT_ and TAIL_"| core
    loop -.->|"Starts serve"| core
    loop --> hpolicy
    loop --> store
    loop --> pty
    loop --> conpty
    loop --> piped
    loop --> platform
    pty -->|"PTY"| programs
    conpty -->|"Pseudoconsole"| programs
    piped -->|"Pipes"| agents

    classDef component fill:#85bbf0,stroke:#5d82a8,color:#000
    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    classDef external fill:#8a8a8a,stroke:#5f5f5f,color:#fff
    style holder fill:none,stroke:#888,stroke-dasharray:5 5
```

## The relay, the management commands and role start

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 280}}}%%
flowchart TB
    brindle["`**Brindle**
    *[Container: another machine]*`"]:::container
    localbrindle["`**Brindle**
    *[Container: this machine]*`"]:::container
    user["`**User**
    *[Person]*`"]:::person

    subgraph relayproc["brindle-remote relay (Linux only)"]
        relay["`**Relay**
        *[Component: server/relay.rs]*
        Writes the frame marker, reaches or starts its host's core, upgrades it when its own build is newer, sends RELAY_HOST, then copies whole frames both ways by their headers`"]:::component
        liveness["`**Liveness**
        *[Component: liveness.rs]*
        When the client last sent a frame; ends a link silent for 60 s`"]:::component
        loginenv["`**Login environment**
        *[Component: server/login_env.rs, the login-env role]*
        Runs the user's login shell once and reads the environment it ends up with`"]:::component
    end

    subgraph cliproc["brindle-remote list, kill, status, stop, check"]
        cli["`**Management commands**
        *[Component: server/cli.rs]*
        list, kill, status and stop: clients of the core that never start one`"]:::component
        check["`**Upgrade check**
        *[Component: server/check.rs]*
        Whether this build's core speaks every H1 version the running holders do`"]:::component
    end

    subgraph start["Role start, inside the helper"]
        daemon["`**Detached start**
        *[Component: server/daemon.rs, platform daemon]*
        Linux: double fork, setsid, a ready pipe. Windows: the launch trampoline, so no role has a live parent.`"]:::component
        scope["`**Scopes**
        *[Component: brindle-remote-protocol scope.rs]*
        Runs a role under systemd-run --user --scope when a user manager is there`"]:::lib
    end

    core["`**Server core**
    *[Container]*`"]:::container

    brindle -->|"The relay's stdio<br/>[through ssh or an exec]"| relay
    relay --> liveness
    relay --> loginenv
    relay -->|"Client protocol over core.sock"| core
    relay -.-> daemon
    user --> cli
    cli -->|"LIST, KILL, STATUS, STOP"| core
    localbrindle -->|"Runs check as a child process before it asks its own core to step down"| check
    relay -->|"The same check, in process, before it upgrades its host's core"| check
    daemon --> scope
    daemon -.->|"serve"| core

    classDef person fill:#08427b,stroke:#052e56,color:#fff
    classDef component fill:#85bbf0,stroke:#5d82a8,color:#000
    classDef lib fill:#d9d9d9,stroke:#8a8a8a,color:#000
    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    style relayproc fill:none,stroke:#888,stroke-dasharray:5 5
    style cliproc fill:none,stroke:#888,stroke-dasharray:5 5
    style start fill:none,stroke:#888,stroke-dasharray:5 5
```

Four processes start server roles: Brindle's client and a relay start a core, the core starts holders, and a holder starts a core when its own is gone. The relay, the core and a holder use the detached start drawn here. Brindle can't, since the app never depends on the helper crate: its starter is its own (`src/server/client/unix.rs`, `windows.rs`). Both sides share the scope rules and the ready pipe, which live in `brindle-remote-protocol`.

`check` connects to no core. It answers from its arguments whether this build's core speaks the H1 versions named.
