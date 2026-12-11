# Level 1: system context

Brindle as one box: who uses it and what it meets. [Index](README.md) · next: [containers](2-containers.md)

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 300}}}%%
flowchart TB
    user["`**User**
    *[Person]*
    Works in shells, editors and coding agents`"]:::person

    brindle["`**Brindle**
    *[Software system]*
    A GPU-accelerated terminal emulator with tabs, zones and profiles. Its sessions run in a persistent terminal server, so they outlive the window. A zone shows a terminal or an ACP agent's conversation.`"]:::system

    programs["`**Shells and terminal programs**
    *[External software]*
    bash, PowerShell, vim, tmux and whatever else the user runs`"]:::external
    agents["`**ACP agents**
    *[External software]*
    Coding agents that speak the Agent Client Protocol, such as Claude and Codex through their ACP adapters`"]:::external
    endpoints["`**Remote endpoints**
    *[External system]*
    Linux hosts reached with OpenSSH, and Docker or Podman containers`"]:::external
    desktop["`**Desktop environment**
    *[External system]*
    A Wayland or X11 session on Linux, the Windows 11 shell: windows, input, IME, clipboard, launchers, the URL opener`"]:::external
    notifications["`**Notification service**
    *[External system]*
    org.freedesktop.Notifications on Linux, toasts on Windows`"]:::external
    systemd["`**systemd user manager**
    *[External system: Linux]*
    Runs transient scopes`"]:::external

    user -->|"Types, points, reads"| brindle
    brindle -->|"Runs them on a terminal, reads their output<br/>[PTY or ConPTY, escape sequences]"| programs
    brindle -->|"Starts them, prompts them, answers their requests<br/>[ACP v1: JSON-RPC lines over stdio]"| agents
    brindle -->|"Copies its helper there and runs sessions in it<br/>[ssh, docker exec, podman exec]"| endpoints
    brindle -->|"Draws its window, takes input, copies and pastes, opens links<br/>[GPUI: Vulkan or OpenGL ES, or Direct3D 11]"| desktop
    brindle -->|"Shows notifications, hears their clicks<br/>[D-Bus or WinRT]"| notifications
    brindle -->|"Starts its server's processes in scopes of their own<br/>[systemd-run --user --scope]"| systemd

    classDef person fill:#08427b,stroke:#052e56,color:#fff
    classDef system fill:#1168bd,stroke:#0b4884,color:#fff
    classDef external fill:#8a8a8a,stroke:#5f5f5f,color:#fff
```

## Notes

- **Programs and agents run on either side.** A profile's program or agent runs on this machine or on a remote endpoint. On an endpoint it runs in that endpoint's own terminal server, which the copied helper provides (see [containers](2-containers.md#on-a-remote-endpoint)).
- **tmux is an ordinary program.** Brindle has no tmux integration; it draws what tmux prints.
- **The scope is why a session outlives the desktop's app scope.** Stopping the scope Brindle was launched in doesn't reach the server. Without a user manager, or with `BRINDLE_NO_SCOPE=1`, the server's processes start directly (`remote-protocol/src/scope.rs`).
- **Supported platforms:** Linux and Windows 11. The relay, and so the server side of a remote endpoint, is Linux only.
