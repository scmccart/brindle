# Level 3: components of the app

Inside the `brindle` process (`src/`). [Index](README.md) · previous: [containers](2-containers.md) · next: [the terminal server's components](3-components-server.md)

The first diagram is the whole app, in the order its modules reference each other. The three after it zoom into the parts with threads of their own: the terminal pipeline, the agent zone and the server client.

## Overview

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 280}}}%%
flowchart TB
    subgraph app["brindle"]
        subgraph b1["Composition"]
            main["`**Composition root**
            *[Component: main.rs]*
            Parses the command line, takes the session lock and reads the config and the launch's state before GPUI starts, opens the window, watches the config file`"]:::component
            instance["`**Instance**
            *[Component: instance.rs]*
            One Brindle per state directory: hears a later launch's request, which main.rs opens as a tab`"]:::component
        end
        subgraph b2["Window"]
            workspace["`**Workspace**
            *[Component: workspace.rs, workspace/]*
            The one window: tab strip, notices, overlay slot. Owns the tabs.`"]:::component
        end
        subgraph b3["Window contents"]
            zoneview["`**Zone view**
            *[Component: zone_view.rs, zone_view/]*
            A tab's zones on screen: headers, dividers, focus. Each zone keeps its profile, host and theme and holds one view.`"]:::component
            overlays["`**Overlays**
            *[Component: picker.rs, picker/, settings_dialog.rs, settings_dialog/, close_confirm.rs, link_confirm.rs]*
            Palettes, the settings dialog, confirmations`"]:::component
        end
        subgraph b4["Zone content"]
            agent["`**Agent zone**
            *[Component: agent/]*
            An agent session's conversation: the fold, the chat model, the view, Markdown`"]:::component
            termview["`**Terminal view**
            *[Component: terminal_view.rs, terminal_element.rs, find_bar.rs]*
            Keys, mouse, IME, cursor; paints the grid; scrollback find`"]:::component
        end
        subgraph b5["Sessions and state"]
            terminal["`**Terminal model**
            *[Component: terminal/]*
            An alacritty grid and the session feeding it; key and mouse encoders, program status`"]:::component
            restore["`**Session restore**
            *[Component: session.rs, reattach.rs, layout.rs]*
            Records tabs and zones, and decides which detached sessions a launch attaches`"]:::component
            zonetree["`**Zone tree**
            *[Component: zone_tree.rs]*
            Pure: a tab's binary split tree, its ids, rectangles and split targets`"]:::component
            actions["`**Actions**
            *[Component: actions.rs]*
            One table behind config names, default keys and the command palette`"]:::component
        end
        subgraph b6["Server access and services"]
            client["`**Server client**
            *[Component: server/client.rs, server/client/]*
            One connection per endpoint, a session per zone, input bounds, upgrades`"]:::component
            endpoints["`**Remote endpoints**
            *[Component: server/mod.rs, transport.rs, host.rs, hosts.rs, identity.rs, budget.rs]*
            Which server a session runs in; finds and deploys the helper; launches an endpoint's relay`"]:::component
            notify["`**Notifications**
            *[Component: notify/]*
            Policy and rate limit, then D-Bus, a toast or the test log; emits click and close outcomes; raises the window`"]:::component
        end
        subgraph b7["Configuration"]
            config["`**Configuration and settings**
            *[Component: config.rs, config_edit.rs, permission_rules.rs, settings.rs, theme.rs]*
            The parsed config, edits to its file, the GPUI global every view reads, colour themes`"]:::component
        end
    end

    core["`**Server core**
    *[Container]*`"]:::container
    transport["`**ssh, docker, podman**
    *[External software]*`"]:::external
    service["`**Notification service**
    *[External system]*`"]:::external

    main -->|"Opens the window, applies each reloaded config, opens a later launch's tab"| workspace
    main -->|"Hands the launch over when the lock is held, else listens for later launches"| instance
    main -->|"First read, then reloads"| config
    main -->|"Takes session.lock, reads the saved window, lists sessions"| restore
    workspace -->|"Shows one at a time"| overlays
    workspace -->|"Owns one tree view per tab"| zoneview
    workspace -->|"Records what is open"| restore
    workspace -->|"Bells, notifications, agent notices"| notify
    overlays -->|"Lists and runs"| actions
    overlays -->|"Conversations, the close question's text"| agent
    zoneview -->|"A terminal zone's view"| termview
    zoneview -->|"An agent zone's view"| agent
    zoneview -->|"Splits, focus order, rectangles"| zonetree
    termview -->|"Writes input, reads the grid"| terminal
    termview -->|"Binds its keys"| actions
    agent -->|"Binds its keys"| actions
    agent -->|"AgentLink: prompts, permissions, uploads"| client
    terminal -->|"Session: spawn, attach, input, resize"| client
    terminal -->|"Notifier, OSC 99 assembly"| notify
    restore -->|"Hosts, session keys, listings"| endpoints
    zonetree -->|"A zone's Host"| endpoints
    client -->|"Dials an endpoint's relay"| endpoints
    client -->|"Client protocol 1–4<br/>[Unix socket or named pipe]"| core
    endpoints -->|"Runs as a child"| transport
    endpoints -->|"Profiles, remote targets"| config
    notify -->|"The notification policy"| config
    notify -->|"D-Bus or WinRT"| service

    classDef component fill:#85bbf0,stroke:#5d82a8,color:#000
    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    classDef external fill:#8a8a8a,stroke:#5f5f5f,color:#fff
    style app fill:none,stroke:#888,stroke-dasharray:5 5
    style b1 fill:none,stroke:#bbb,stroke-dasharray:2 4
    style b2 fill:none,stroke:#bbb,stroke-dasharray:2 4
    style b3 fill:none,stroke:#bbb,stroke-dasharray:2 4
    style b4 fill:none,stroke:#bbb,stroke-dasharray:2 4
    style b5 fill:none,stroke:#bbb,stroke-dasharray:2 4
    style b6 fill:none,stroke:#bbb,stroke-dasharray:2 4
    style b7 fill:none,stroke:#bbb,stroke-dasharray:2 4
```

- **An arrow here is a reference in the code:** the component at its tail names an item of the one at its head, in production code (a file's `#[cfg(test)]` module doesn't count). The thin arrows are a selection of the references that point down the bands: every component also names Configuration, and `main.rs` names nearly all of them. [Layering](#layering) describes the enforced rules.
- **Ownership runs one way:** `Workspace` → `Tab` → `ZoneTreeView` → `Zone` → `ZoneContent::{Terminal(TerminalView), Agent(AgentView)}` → `Terminal` or `Agent` → a `Session` of the server client.
- **Platform seams** aren't drawn: `desktop.rs` (launcher registration), `links.rs` (opening URLs and Explorer reveal), `primary.rs` (the primary selection), `session_env/platform.rs` (env case sensitivity), `cursor.rs`, `win.rs`, and the per-platform modules inside `notify/`, `terminal/` and `server/client/`.
- **Debug hooks** (`--send`, `--dump-screen-after`, `latency.rs`) live in `main.rs` and `workspace.rs` and drive the same components.

## Layering

The bands are an order enforced by `tests/architecture.rs` (`ports R15`, `app_modules_stay_in_their_bands`) with zero exceptions. With `arch-palette-rows`, `arch-workspace-shared-items`, `arch-notify-handles`, `arch-client-port-types`, `arch-session-plumbing`, `arch-remote-module-names`, `arch-wire-types-boundary` and `arch-module-order` retired, the top-level modules sort cleanly into the seven bands with no reference pointing up and no cycle between components.

- **Inside a band:** `agent/view.rs` names `terminal_view::LinkFailed`; `terminal_view.rs`, `terminal_element.rs` and `find_bar.rs` name each other, as one component.
- **Direct crate imports:** cross-band code imports `brindle_term_core`, `brindle_remote_protocol`, and `crate::zone_tree` directly rather than through higher-band re-exports. (`terminal::{context, progress, shell_integration, status}`, `terminal::pointer`'s types, `notify::osc`, and `zone_view`'s `zone_tree` re-exports remain available to callers in their own or higher bands.)

The shared crates, by who names them:

| Crate | Named by |
| --- | --- |
| `brindle-ui` | every module that draws: `workspace.rs`, `zone_view.rs`, the overlays, `terminal_view.rs`, `find_bar.rs`, `agent/` (8 files), and `actions.rs`, `settings.rs`, `theme.rs`, `motion.rs`, `main.rs` |
| `brindle-term-core` | `terminal/` (`mod.rs`, `pointer.rs`, `cmdline.rs`), `links.rs`, `grid_size.rs`, `mark.rs`, `session.rs`, `theme.rs`, `agent/` (`status::State`), `server/{host,identity}.rs`, `terminal_element.rs`, `notify/{osc,kitty}.rs`; the rest reach its types through the re-exports above |
| `brindle-remote-protocol` | wire message envelopes stop in `server/client.rs` and `server/client/`, checked by `only_the_server_client_names_wire_envelopes`; current-version plain value types and shared bounds reach `server/{mod,agent,sink,identity}.rs`, `config.rs`, `terminal/mod.rs`, `agent/` (the chat model's `OptionValue`, `PromptAttachment` and `UploadKind` among them), `instance.rs`, `layout.rs`, `reattach.rs`, `picker/`, `win.rs`, `workspace.rs`, `zone_view.rs` and `main.rs` |
| `brindle-transcript` | `agent/transcript.rs` alone, which re-exports what the zone uses |
| `brindle-pictures` | `agent/pictures.rs`, which draws with it, and `agent/model/pictures.rs`, for the size a thumbnail has |
| `brindle-rules` | `permission_rules.rs` alone, which reads the config's rules with it |

## The terminal pipeline

Data flows **session → `Terminal` → `TerminalView` → `TerminalElement`**. Output is parsed on the connection's reader thread, never on the UI thread.

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 280}}}%%
flowchart TB
    subgraph uithread["UI thread (GPUI)"]
        view["`**TerminalView**
        *[Component: terminal_view.rs]*
        Key, mouse and IME handlers; focus; cursor blink`"]:::component
        encoders["`**Encoders**
        *[Component: terminal/keys.rs, mouse.rs]*
        Pure: a keystroke or a mouse event as the bytes a program expects`"]:::component
        model["`**Terminal**
        *[Component: terminal/mod.rs, a GPUI entity]*
        Owns the grid's lock and its backend; emits title, bell and exit events`"]:::component
        element["`**TerminalElement**
        *[Component: terminal_element.rs]*
        Batches each row into same-style runs and paints them`"]:::component
        task["`**Event task**
        *[Component: zone_feed/pace.rs]*
        Drains the channel in paced chunks and applies them in order`"]:::component
    end

    subgraph shared["Shared between threads"]
        term[("`**Term**
        *[Arc of FairMutex of alacritty Term]*
        The grid, scrollback and modes`")]:::component
        gate["`**EventGate**
        *[Component: zone_feed/events.rs]*
        Bounds the channel: merges wakeups, drops side events past its marks`"]:::component
        budget["`**InputBudget**
        *[Component: server/budget.rs]*
        Bounds input waiting for a session at 4 MiB`"]:::component
    end

    subgraph reader["server-reader thread, one per connection"]
        demux["`**Connection reader**
        *[Component: server/client/connection.rs]*
        Reads frames and hands each to its session's sink, under catch_unwind`"]:::component
        sink["`**Session sink**
        *[Component: terminal/server.rs]*
        Feeds output through the parser into the grid and reports what it finds`"]:::component
        parser["`**Parser and OSC scanner**
        *[Component: brindle-term-core]*
        Prompt marks, program status, progress, contexts, notifications`"]:::lib
    end

    subgraph writer["server-writer thread"]
        out["`**Connection writer**
        *[Component: server/client/connection.rs]*
        Queues messages and holds them while the link is down`"]:::component
    end

    core["`**Server core**
    *[Container]*`"]:::container

    view --> encoders
    view -->|"write(bytes), resize"| model
    model -->|"Session::input"| budget
    budget --> out
    out -->|"DATA, RESIZE"| core
    core -->|"DATA, EXIT, and PROCESS from a remote endpoint's core"| demux
    demux --> sink
    sink --> parser
    sink -->|"Feeds under the lock"| term
    sink -->|"Wakeup, title, findings"| gate
    gate -->|"Unbounded channel, bounded by the gate"| task
    task -->|"Applies and notifies"| model
    model -->|"Observed"| view
    view --> element
    element -->|"Reads under the lock"| term

    classDef component fill:#85bbf0,stroke:#5d82a8,color:#000
    classDef lib fill:#d9d9d9,stroke:#8a8a8a,color:#000
    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    style uithread fill:none,stroke:#888,stroke-dasharray:5 5
    style shared fill:none,stroke:#888,stroke-dasharray:5 5
    style reader fill:none,stroke:#888,stroke-dasharray:5 5
    style writer fill:none,stroke:#888,stroke-dasharray:5 5
```

- **Brindle and the core both emulate.** The core keeps an emulator per session so it can replay a screen to a client that attaches. Brindle keeps its own grid for what it draws, and answers the program's queries.
- **A failure is a tab's own.** A sink that panics on a session's output stops that session being shown and leaves the reader running for the endpoint's other sessions.

## The agent zone

Data flows **the connection's reader → `AgentShared` → `ChatModel` → `AgentView`**. The core is the ACP client; Brindle only folds the transcript events the core sends.

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 280}}}%%
flowchart TB
    subgraph reader["server-reader thread"]
        sink["`**Agent sink**
        *[Component: agent/sink.rs]*
        Decodes each TRANSCRIPT event and folds it`"]:::component
    end

    subgraph shared["Shared between threads"]
        agentshared[("`**AgentShared**
        *[Arc of Mutex, agent/shared.rs]*
        The transcript and what changed since the zone last looked`")]:::component
        gate["`**EventGate**
        *[Component: zone_feed/events.rs]*
        One merged Changed, plus life events`"]:::component
    end

    subgraph uithread["UI thread (GPUI)"]
        entity["`**Agent**
        *[Component: agent/mod.rs, a GPUI entity]*
        Copies what changed under the lock, then absorbs and draws with it released`"]:::component
        chat["`**ChatModel**
        *[Component: agent/model/]*
        No entity, window or context (of GPUI it names SharedString alone): phase, blocks, queue, permissions, login, options, usage, plans, attachments`"]:::component
        markdown["`**Markdown**
        *[Component: agent/markdown.rs]*
        Pure: message text into blocks and links`"]:::component
        view["`**AgentView**
        *[Component: agent/view.rs]*
        Draws the model only: conversation, alerts, prompt input, footer`"]:::component
        requests["`**Requests**
        *[Component: a trait in agent/mod.rs]*
        What the zone asks of its session; a test's fake implements it too`"]:::component
    end

    link["`**AgentLink**
    *[Component: server/mod.rs]*
    An agent session of the server client`"]:::component
    transcript["`**brindle-transcript**
    *[Component: crate]*
    Events and their fold`"]:::lib
    ui["`**brindle-ui**
    *[Component: crate]*
    MessageScroller, Message, Tool, Confirmation, PromptInput`"]:::lib
    core["`**Server core**
    *[Container]*`"]:::container

    core -->|"TRANSCRIPT, AGENT_PAGE, ATTACHMENT"| sink
    sink -->|"Folds"| agentshared
    sink -->|"Through agent/transcript.rs"| transcript
    sink -->|"Changed"| gate
    gate --> entity
    entity -->|"Takes the changes"| agentshared
    entity --> chat
    chat --> markdown
    view -->|"Observes"| entity
    view --> ui
    view -->|"Prompt, answer, cancel"| entity
    entity --> requests
    requests --> link
    link -->|"AGENT_PROMPT, AGENT_PERMISSION, AGENT_CANCEL, uploads"| core

    classDef component fill:#85bbf0,stroke:#5d82a8,color:#000
    classDef lib fill:#d9d9d9,stroke:#8a8a8a,color:#000
    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    style uithread fill:none,stroke:#888,stroke-dasharray:5 5
    style shared fill:none,stroke:#888,stroke-dasharray:5 5
    style reader fill:none,stroke:#888,stroke-dasharray:5 5
```

`agent/transcript.rs` is the one module that names `brindle_transcript`, and `agent/markdown.rs` the one that names `pulldown-cmark`.

## The server client

One `Connection` per endpoint, shared by every session on it. Nothing here runs on the UI thread: a session's start, a reconnect and an upgrade each finish on a thread of their own.

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 280}}}%%
flowchart TB
    callers["`**Terminal model, Agent zone**
    *[Components]*`"]:::component

    subgraph client["Server client and remote endpoints"]
        registry["`**shared(host)**
        *[Component: server/client.rs]*
        Keeps one connection per endpoint`"]:::component
        session["`**Session**
        *[Component: server/client/session.rs]*
        One program in a server. Starts or attaches on its own thread, then sends input, resize, close, detach.`"]:::component
        sinktrait["`**SessionSink**
        *[Component: a trait in server/sink.rs]*
        What the reader calls. The terminal's sink implements it in terminal/server.rs; the agent's is implemented in agent/sink.rs`"]:::component
        connection["`**Connection**
        *[Component: server/client/connection.rs]*
        A reader and a writer thread, pending requests, reconnects`"]:::component
        upgrade["`**Upgrade offer**
        *[Component: server/client/upgrade.rs]*
        Decides whether the helper Brindle found should replace the running core`"]:::component
        uploads["`**Uploads**
        *[Component: server/client/upload.rs]*
        Pure: one attachment at a time, piece by piece`"]:::component
        locallink["`**Local link**
        *[Component: server/client/unix.rs, windows.rs, pipe.rs]*
        The core's Unix socket or named pipe, and starting a core`"]:::component
        relaylink["`**Relay link**
        *[Component: server/client/relay.rs, link.rs, endpoint_env.rs]*
        A relay's stdio as the link; heartbeats; the endpoint's environment`"]:::component
        deploy["`**Helper deployment**
        *[Component: server/transport.rs, server/mod.rs]*
        Finds the helper, builds the ssh or exec command, copies the helper when the endpoint lacks it`"]:::component
        hosts["`**Endpoint states**
        *[Component: server/host.rs, hosts.rs]*
        Host, local or a remote target, and how each endpoint stands`"]:::component
    end

    protocol["`**brindle-remote-protocol**
    *[Component: crate]*
    Frames, messages, version negotiation, server directory`"]:::lib
    core["`**Server core**
    *[Container: this machine]*`"]:::container
    transport["`**ssh, docker, podman**
    *[External software]*`"]:::external
    relay["`**Relay**
    *[Container: remote endpoint]*`"]:::container

    callers -->|"Start or attach, with a sink"| session
    session --> registry
    registry --> connection
    registry -->|"On a local endpoint's first connection"| upgrade
    connection -->|"Calls on the reader thread"| sinktrait
    connection --> uploads
    connection -->|"Host::Local"| locallink
    connection -->|"Host::Remote"| relaylink
    relaylink --> deploy
    connection --> hosts
    connection --> protocol
    locallink -->|"Client protocol"| core
    locallink -.->|"Starts serve"| core
    deploy -->|"Child process"| transport
    transport --> relay
    relaylink -->|"RELAY_HOST, then client protocol"| relay

    classDef component fill:#85bbf0,stroke:#5d82a8,color:#000
    classDef lib fill:#d9d9d9,stroke:#8a8a8a,color:#000
    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    classDef external fill:#8a8a8a,stroke:#5f5f5f,color:#fff
    style client fill:none,stroke:#888,stroke-dasharray:5 5
```

The threads, by the names they are started with: `server-reader` and `server-writer` for a local connection; `relay-reader`, `relay-writer`, `relay-watch` and `relay-idle` for a remote one, with `relay-marker`, `relay-wait`, `relay-stderr` and `remote-stderr` around its child process; `server-spawn` per starting session; `eager-connect` for an endpoint connected at launch; `launch-list` and `launch-connect` at launch; `instance`, `link-opener`, `notify-log` and, on Windows, `toasts`.
