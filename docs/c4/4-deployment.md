# Deployment

Where each container from [level 2](2-containers.md) sits. [Index](README.md) · previous: [the terminal server's components](3-components-server.md) · next: [dynamic](5-dynamic.md)

Each environment variable that moves a directory is named in the notes, since the tests and `scripts/run-throwaway.sh` use them to run a Brindle beside the user's own.

## Linux

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 300}}}%%
flowchart TB
    subgraph machine["The user's Linux machine: a Wayland or X11 session"]
        subgraph appscope["The launcher's app scope"]
            app["`**brindle**
            *[Container instance]*
            With brindle-remote beside it`"]:::container
        end
        subgraph servescope["brindle-serve-HEX.scope, in the user's systemd manager"]
            core["`**brindle-remote serve**
            *[Container instance]*`"]:::container
        end
        subgraph holdscope["brindle-hold-HEX.scope"]
            holder["`**brindle-remote hold**
            *[Container instance]*`"]:::container
            children["`**Programs and agents**
            *[The holder's children]*`"]:::external
            mcp["`**brindle-remote mcp**
            *[The agent's child, one per agent session]*`"]:::container
        end
        config[("`**~/.config/brindle/config.toml**`")]:::container
        state[("`**~/.local/state/brindle/**
        session.toml, session.lock`")]:::container
        run[("`**$XDG_RUNTIME_DIR/brindle/**
        core.lock, core.sock, core.log, holder-BUILD-N.sock, .lock, .log`")]:::container
        inst[("`**$XDG_RUNTIME_DIR/brindle-instance-HASH.sock**`")]:::container
        cache[("`**$XDG_CACHE_HOME/brindle/**
        Kept attachments`")]:::container
    end

    app --> config
    app --> state
    app --> inst
    app -->|"core.sock"| core
    core -->|"holder socket"| holder
    holder --> children
    children -->|"stdio"| mcp
    mcp -->|"core.sock"| core
    core --> run
    holder --> run
    core --> cache

    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    classDef external fill:#8a8a8a,stroke:#5f5f5f,color:#fff
    style machine fill:none,stroke:#888,stroke-dasharray:5 5
    style appscope fill:none,stroke:#888,stroke-dasharray:5 5
    style servescope fill:none,stroke:#888,stroke-dasharray:5 5
    style holdscope fill:none,stroke:#888,stroke-dasharray:5 5
```

- **Scopes:** each role runs in a scope named `brindle-<role>-<hex>`. The core's and the holders' have `OOMPolicy=continue` where systemd takes it (253 and later), so a program that the kernel kills for want of memory ends alone. With no user manager, no `systemd-run`, or `BRINDLE_NO_SCOPE=1`, a role starts directly instead: a double fork and `setsid`.
- **Server directory:** `$BRINDLE_SERVER_DIR`, else `$XDG_RUNTIME_DIR/brindle`, else `~/.cache/brindle/run`, mode 0700. Peers are checked with `SO_PEERCRED`.
- **Other directories:** `BRINDLE_CONFIG` names the config file, `BRINDLE_STATE_DIR` the state directory and `BRINDLE_CACHE_DIR` the cache.
- **Helper:** `BRINDLE_SERVER_HELPER`, else `BRINDLE_REMOTE_AGENT`, else `brindle-remote-linux-x86_64` or `brindle-remote` beside the executable, in that order.

## Windows 11

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 300}}}%%
flowchart TB
    subgraph machine["The user's Windows 11 machine"]
        subgraph install["Install directory"]
            app["`**brindle.exe**
            *[Container instance]*`"]:::container
            helper["`**brindle-remote.exe**
            *[File]*
            No server role runs from here: Brindle copies it by build id first`"]:::container
            linuxhelper["`**brindle-remote-linux-x86_64**
            *[File]*
            The static Linux helper, for remote endpoints`"]:::container
        end
        subgraph copies["%LOCALAPPDATA%\brindle\server\BUILD"]
            core["`**brindle-remote.exe serve**
            *[Container instance]*
            Detached: no live parent`"]:::container
            holder["`**brindle-remote.exe hold**
            *[Container instance]*`"]:::container
        end
        conpty["`**ConPTY**
        *[conpty.dll and OpenConsole.exe, packaged in the helper]*`"]:::external
        children["`**Programs and agents**
        *[The holder's children]*`"]:::external
        mcp["`**brindle-remote.exe mcp**
        *[The agent's child, one per agent session, run from the core's own copy]*`"]:::container
        config[("`**%APPDATA%\brindle\config.toml**`")]:::container
        state[("`**%LOCALAPPDATA%\brindle**
        session.toml, session.lock`")]:::container
        run[("`**%LOCALAPPDATA%\brindle\run**
        core.lock, core.log, holder locks and logs`")]:::container
        cache[("`**%LOCALAPPDATA%\brindle\cache**
        Kept attachments`")]:::container
    end

    app --> config
    app --> state
    app -->|"Reads, and copies by build id into the directory below"| helper
    app -->|"Named pipe brindle-server-HASH-core"| core
    core -->|"Named pipe ...-holder-BUILD-N"| holder
    holder --> conpty
    conpty --> children
    holder -->|"Plain pipes, in a job"| children
    children -->|"stdio"| mcp
    mcp -->|"Named pipe ...-core"| core
    core --> run
    holder --> run
    core --> cache

    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    classDef external fill:#8a8a8a,stroke:#5f5f5f,color:#fff
    style machine fill:none,stroke:#888,stroke-dasharray:5 5
    style install fill:none,stroke:#888,stroke-dasharray:5 5
    style copies fill:none,stroke:#888,stroke-dasharray:5 5
```

- **Per-build copies:** Windows locks a running image and a holder runs for days, so roles run from a copy named by build id, and the installed helper stays replaceable.
- **Detached start:** `brindle-remote launch <role>` creates the role from its own image and exits at once, so ending Brindle's process tree doesn't reach the server.
- **Pipes, not sockets:** the pipes are named from a hash of the server directory's path and the user's SID. Each end checks the other's user and integrity level before it reads or writes.
- **Elevation:** an elevated Brindle uses `run-elevated`, `server-elevated` and `state-elevated`, so it is a separate instance with a separate server.
- **The instance pipe** is `\\.\pipe\brindle-instance-<hash>-<user>`.

## A remote endpoint

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 300}}}%%
flowchart TB
    subgraph local["The user's machine, Linux or Windows"]
        app["`**brindle**
        *[Container instance]*`"]:::container
        ssh["`**ssh**
        *[Child process, one per SSH endpoint]*`"]:::external
        exec["`**docker exec or podman exec**
        *[Child process, one per container endpoint]*`"]:::external
        linuxhelper["`**The static Linux helper**
        *[File: x86_64 musl]*
        BRINDLE_REMOTE_AGENT, else beside the executable`"]:::container
    end

    subgraph host["A Linux host, as the SSH user"]
        hcache[("`**~/.cache/brindle/VERSION-DIGEST/**
        brindle-remote, user only`")]:::container
        hrelay["`**brindle-remote relay --login-environment**
        *[Container instance, one per connection]*`"]:::container
        hcore["`**brindle-remote serve**
        *[Container instance]*`"]:::container
        hholder["`**brindle-remote hold**
        *[Container instance]*
        And the programs it runs`"]:::container
    end

    subgraph container["A container, as the profile's user"]
        ccache[("`**/tmp/brindle-helper-VERSION-DIGEST/**
        brindle-remote, owned by root, for all its users`")]:::container
        crelay["`**brindle-remote relay**
        *[Container instance, one per connection]*`"]:::container
        ccore["`**brindle-remote serve**
        *[Container instance]*`"]:::container
        cholder["`**brindle-remote hold**
        *[Container instance]*
        And the programs it runs`"]:::container
    end

    app --> ssh
    app --> exec
    app -->|"Copies when the endpoint lacks it"| linuxhelper
    ssh -->|"stdio"| hrelay
    exec -->|"stdio"| crelay
    linuxhelper -->|"Copied to"| hcache
    linuxhelper -->|"Copied to"| ccache
    hrelay -->|"core.sock"| hcore
    hcore --> hholder
    crelay -->|"core.sock"| ccore
    ccore --> cholder

    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    classDef external fill:#8a8a8a,stroke:#5f5f5f,color:#fff
    style local fill:none,stroke:#888,stroke-dasharray:5 5
    style host fill:none,stroke:#888,stroke-dasharray:5 5
    style container fill:none,stroke:#888,stroke-dasharray:5 5
```

- **An agent there** starts `brindle-remote mcp` from the same helper, as in the Linux diagram above. It speaks to the core beside it and needs nothing from the user's machine.
- **One relay per connection, one server per user.** The relay ends with its link. The core and holders stay, with the sessions, which is how a remote tab survives a dropped link or a quit.
- **Scopes on a host:** the relay starts the core in a scope only when the user has lingering enabled (`/var/lib/systemd/linger/<name>`) and a user manager answers. Otherwise it starts it directly.
- **The endpoint's server directory** resolves as on Linux above, in the endpoint user's own environment.
- **Releases** ship the static helper as `brindle-remote-linux-x86_64` beside the Windows executable and in the Linux archive.
