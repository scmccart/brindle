# Level 2: containers

The processes and files Brindle runs as. [Index](README.md) · previous: [system context](1-system-context.md) · next: [the app's components](3-components-app.md)

Brindle is two binaries. `brindle` is the window. `brindle-remote` is the helper, and each of its roles is a process of its own: `serve` (the core), `hold` (a holder), `relay`, `mcp` (the tool an agent starts), and the management commands. Brindle runs no PTY or pseudoconsole itself: every tab with a program is a session of a terminal server, this machine's or a remote endpoint's.

## On this machine

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 300}}}%%
flowchart TB
    user["`**User**
    *[Person]*`"]:::person

    subgraph system["Brindle, on the user's machine"]
        app["`**Brindle**
        *[Container: Rust, GPUI, alacritty_terminal]*
        The window: tabs, zones, palettes, settings. Keeps a terminal grid per attached session and draws it. Client of the core.`"]:::container
        cli["`**Management commands**
        *[Container: brindle-remote list, kill, status, stop]*
        One-shot clients of the core. They never start one.`"]:::container
        core["`**Server core**
        *[Container: brindle-remote serve, one per server directory]*
        Routes sessions between clients and holders. Runs an emulator per terminal session and the ACP client per agent session, attached or not. Writes checkpoints into holders.`"]:::container
        holder["`**Holder**
        *[Container: brindle-remote hold, one or more]*
        Parent of the programs. Owns their PTYs, pseudoconsoles and pipes, and parses nothing. Keeps each session's last checkpoint and the raw output since.`"]:::container
        mcp["`**Brindle's MCP server**
        *[Container: brindle-remote mcp, one per agent conversation that starts it]*
        The agent's child, which offers it one tool, send_files. Reads nothing of the files: it hands each call's paths to the core, and gives the agent the core's one-line answer.`"]:::container

        config[("`**Configuration**
        *[Container: config.toml]*
        Fonts, themes, profiles, keybindings`")]:::container
        state[("`**Session state**
        *[Container: session.toml, session.lock]*
        The window's tabs and zones, and which Brindle is the instance`")]:::container
        dir[("`**Server directory**
        *[Container: directory, user only]*
        core.lock, core.sock, core.log and each holder's lock, socket and log`")]:::container
        kept[("`**Kept attachments**
        *[Container: files, user only]*
        Texts and images attached to agent prompts, and copies of the files agents sent`")]:::container
    end

    programs["`**Shells and terminal programs**
    *[External software]*`"]:::external
    agents["`**ACP agents**
    *[External software]*`"]:::external
    desktop["`**Desktop environment**
    *[External system]*`"]:::external
    notifications["`**Notification service**
    *[External system]*`"]:::external
    endpoints["`**Remote endpoints**
    *[External system]*
    See the next diagram`"]:::external

    user -->|"Keys, pointer, IME"| app
    user -->|"Runs"| cli
    app -->|"Spawns, attaches and closes sessions; sends input; gets output and agent transcripts<br/>[client protocol 1–4, framed, over core.sock or a named pipe]"| core
    app -.->|"Starts when none answers"| core
    cli -->|"LIST, KILL, STATUS, STOP<br/>[client protocol]"| core
    core -->|"Spawn, input, resize, hang up, checkpoints; output and exits come back<br/>[H1 versions 1–3, framed, over the holder's socket or pipe]"| holder
    core -.->|"Starts when it needs one"| holder
    holder -.->|"Starts one when its core is gone 3 s"| core
    holder -->|"Runs each on a terminal<br/>[PTY, or ConPTY on Windows]"| programs
    holder -->|"Runs each on plain pipes<br/>[stdin, stdout, stderr]"| agents
    core -->|"Prompts, answers, reads updates, through the holder's INPUT and OUTPUT<br/>[ACP v1: JSON-RPC lines]"| agents
    core -.->|"Names it in session/new, load and resume, with a token for that start<br/>[ACP mcpServers: command, args, env]"| agents
    agents -->|"Starts it and calls send_files<br/>[MCP over stdio, JSON-RPC lines]"| mcp
    mcp -->|"Says it is there, then each call, on a connection of its own<br/>[tool protocol, framed, over core.sock or a named pipe]"| core
    app -->|"Reads at launch, polls its mtime, writes the settings dialog's edits<br/>[TOML]"| config
    app -->|"Locks, records, restores<br/>[TOML]"| state
    core -->|"Locks, listens, logs"| dir
    holder -->|"Locks, listens, logs"| dir
    core -->|"Stores uploads, reads them into prompts"| kept
    app -->|"Window, input, clipboard, links<br/>[GPUI]"| desktop
    app -->|"Notifications and their clicks<br/>[D-Bus or WinRT]"| notifications
    app -->|"One connection per endpoint<br/>[ssh, docker exec, podman exec]"| endpoints

    classDef person fill:#08427b,stroke:#052e56,color:#fff
    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    classDef external fill:#8a8a8a,stroke:#5f5f5f,color:#fff
    style system fill:none,stroke:#888,stroke-dasharray:5 5
```

| Container | Built from | Source |
| --- | --- | --- |
| Brindle | `brindle` | `src/` |
| Server core | `brindle-remote-agent`, binary `brindle-remote`, role `serve` | `remote-agent/src/server/core.rs`, `core/`, `remote-agent/src/acp/` |
| Holder | the same binary, role `hold` | `remote-agent/src/server/holder.rs`, `pty/`, `conpty/` |
| Brindle's MCP server | the same binary, role `mcp` | `remote-agent/src/server/mcp.rs`, `mcp/protocol.rs`; the core's side is `server/core/{tool_server,tool_conns,sent_files,looks,sent,tools}.rs` |
| Management commands | the same binary | `remote-agent/src/server/{cli,check}.rs` |
| Configuration | written by the user and by `src/config_edit.rs` | `src/config.rs` |
| Session state | written by Brindle | `src/session.rs`, `src/instance.rs` |
| Server directory | made by the core | `remote-protocol/src/{server_dir,endpoint}.rs` |
| Kept attachments | written by the core | `remote-agent/src/server/core/{kept,attachments}.rs` |

- **Brindle's MCP server** is started by the agent, not by Brindle, from what the conversation's `session/new`, `session/load` or `session/resume` gave it, and ends with the agent. It holds no files and never opens one; on a remote endpoint it runs there, and reaches that endpoint's core. A local profile whose command crosses into another system (`wsl.exe`, `docker exec`) runs the agent where this program isn't, and has no tool. The agent is told the server's name, which the core keeps in `mcp-server-name` beside the usage ledger, and a token that ends with the start.
- **The server directory on Windows** holds the locks and logs only. The core and the holders listen on named pipes, named from the directory's path and the user's SID.
- **Kept attachments** sit under the cache directory's `attachments` unless the profile's `attachments_dir` names another place. A remote agent's are kept on its endpoint, by that endpoint's core. The copies of the files an agent sent are in a store of their own there, which the agent isn't told of and which goes with its session.

Not drawn:

- **`brindle-remote check`** connects to no core. Brindle runs it on the helper it found, before it asks a running core to step down for an upgrade (see [dynamic](5-dynamic.md#6-an-upgrade-the-core-hands-its-holders-over)).
- **Shell integration scripts** (`shell-integration/brindle.{bash,zsh,fish,ps1}`) are embedded in `brindle`, which prints one with `--shell-integration SHELL`. The user's shell sources it and then emits the prompt marks Brindle reads.
- **The systemd user manager.** On Linux, Brindle, the core and a holder each start the role they need through `systemd-run --user --scope` where they can.
- **A later launch.** A second `brindle` finds `session.lock` held, sends its request to the instance as one JSON line over the instance socket (a Unix socket in the runtime directory, a named pipe on Windows), and exits (see [dynamic](5-dynamic.md#2-a-launch-hand-off-or-restore)).
- **`brindle-fake-acp-agent`**, a second binary of the helper crate. It is a scripted ACP agent for tests, and nothing packages it.

## On a remote endpoint

A profile can target an SSH host or a container. Its sessions then run in that endpoint's own terminal server, which is the same helper built for Linux. Brindle keeps one connection per endpoint and every tab on that endpoint shares it.

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 300}}}%%
flowchart TB
    subgraph local["The user's machine"]
        app["`**Brindle**
        *[Container: Rust, GPUI]*
        Runs remote sessions exactly as local ones, through one connection per endpoint`"]:::container
        transport["`**ssh, docker or podman**
        *[External software: child process]*
        One per endpoint. Its stdin and stdout are the link.`"]:::external
    end

    subgraph endpoint["Remote endpoint: a Linux host or a container"]
        relay["`**Relay**
        *[Container: brindle-remote relay, Linux only]*
        A client of its host's core that copies whole frames between the core and its own stdio. Upgrades that core when its own build is newer. On SSH it also reads the login shell's environment.`"]:::container
        rcore["`**Server core**
        *[Container: brindle-remote serve]*
        As on the user's machine`"]:::container
        rholder["`**Holder**
        *[Container: brindle-remote hold]*
        As on the user's machine`"]:::container
        rmcp["`**Brindle's MCP server**
        *[Container: brindle-remote mcp]*
        Started by the agent there, as on the user's machine`"]:::container
        cache[("`**Helper cache**
        *[Container: directory named by version and digest]*
        The static Linux helper Brindle copied here`")]:::container
        rdir[("`**Server directory**
        *[Container: directory, user only]*`")]:::container
        rprograms["`**Programs and ACP agents**
        *[External software]*
        Whatever the profile runs, on the endpoint`"]:::external
    end

    app -->|"Starts, and reads and writes its stdio"| transport
    transport -->|"Runs the cached helper's relay; exit status 97 says it is missing<br/>[sh -c]"| relay
    app -->|"Copies the helper on status 97, then launches once more<br/>[a separate ssh command, or exec as root and cp]"| cache
    app <-->|"The relay's frame marker and RELAY_HOST or RELAY_ERROR, then client protocol frames both ways; RELAY_HEARTBEAT after 10 s idle, each way<br/>[over the child's stdio]"| relay
    relay -->|"The client's frames, unread past their headers<br/>[client protocol over core.sock]"| rcore
    relay -.->|"Starts when none answers"| rcore
    rcore -->|"H1"| rholder
    rcore --> rdir
    rholder --> rdir
    rholder -->|"PTYs and pipes"| rprograms
    rprograms -->|"Starts it, for an agent<br/>[MCP over stdio]"| rmcp
    rmcp -->|"Says it is there, then each call<br/>[tool protocol over core.sock]"| rcore

    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    classDef external fill:#8a8a8a,stroke:#5f5f5f,color:#fff
    style local fill:none,stroke:#888,stroke-dasharray:5 5
    style endpoint fill:none,stroke:#888,stroke-dasharray:5 5
```

- **The link is a relay process's stdio from its frame marker on.** What a login shell printed before the marker is dropped. `RELAY_HOST` comes first, then the client protocol (`src/server/client/{link,relay}.rs`, `remote-agent/src/server/relay.rs`).
- **Sessions outlive a dropped link.** Brindle's `HELLO` asks the remote core to keep, for 300 s after the connection ends, the sessions that would otherwise end with their client (`RELAY_LINGER_SECS`); the others stay detached as local ones do. Brindle ends a link that read nothing for 30 s and the relay one that read nothing for 60 s; a dropped link reconnects with backoff.
- **The cache** is `~/.cache/brindle/<version>-<digest>/` on an SSH host and `/tmp/brindle-helper-<version>-<digest>/`, owned by root, in a container (`src/server/transport.rs`).

## Build view: which crate builds which container

Eight workspace crates. The two binaries never reference each other, and the six shared crates never reference each other (`docs/architecture/README.md`, checked by `tests/architecture.rs`). Neither binary uses `brindle-rules` yet (OpenSpec change `agents-permission-rules`).

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 280}}}%%
flowchart LR
    subgraph bins["Binaries"]
        brindle["`**brindle**
        *[Crate: src/]*
        The app and its composition root`"]:::container
        helper["`**brindle-remote-agent**
        *[Crate: remote-agent/]*
        Binaries brindle-remote and the test-only brindle-fake-acp-agent`"]:::container
    end

    subgraph shared["Shared crates"]
        ui["`**brindle-ui**
        *[Crate: ui/]*
        Components and tokens on GPUI`"]:::lib
        termcore["`**brindle-term-core**
        *[Crate: term-core/]*
        Pure terminal state: parser, marks, status, replay, emulator`"]:::lib
        protocol["`**brindle-remote-protocol**
        *[Crate: remote-protocol/]*
        Frames, messages, versions, server directory and access rules`"]:::lib
        transcript["`**brindle-transcript**
        *[Crate: transcript/]*
        Agent transcript events and their fold`"]:::lib
        pictures["`**brindle-pictures**
        *[Crate: pictures/]*
        Images decoded within limits, scaled and turned`"]:::lib
        rules["`**brindle-rules**
        *[Crate: rules/]*
        Permission rules' filters, read and run in counted steps`"]:::lib
    end

    gpui["`**gpui 0.3.0**`"]:::external
    alacritty["`**alacritty_terminal 0.26**`"]:::external
    serde["`**serde, serde_json**`"]:::external
    image["`**image**`"]:::external
    jaq["`**jaq-core**
    Its lexer and parser only`"]:::external
    acp["`**agent-client-protocol-schema**
    Named in remote-agent/src/acp/ only`"]:::external

    brindle --> ui
    brindle --> termcore
    brindle --> protocol
    brindle --> transcript
    brindle --> pictures
    brindle --> gpui
    helper --> termcore
    helper --> protocol
    helper --> transcript
    helper -->|"Linux only"| pictures
    helper --> acp
    ui --> gpui
    termcore --> alacritty
    protocol --> serde
    transcript --> serde
    pictures --> image
    rules --> jaq
    rules --> serde

    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    classDef lib fill:#d9d9d9,stroke:#8a8a8a,color:#000
    classDef external fill:#8a8a8a,stroke:#5f5f5f,color:#fff
    style bins fill:none,stroke:#888,stroke-dasharray:5 5
    style shared fill:none,stroke:#888,stroke-dasharray:5 5
```
