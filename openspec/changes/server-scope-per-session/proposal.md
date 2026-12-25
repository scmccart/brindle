# Proposal

**Depends on:** `server-survives-oom` (the holder's scope outlives an out-of-memory kill in it).
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-24).** A follow-up from the review of `server-survives-oom`. This change has no design, specs, or tasks yet. (`.openspec.yaml` sets `skip_specs` only so that the proposal validates on its own. The design stage removes it and writes the specs.)

## Why

On Linux, every program of every session of a holder runs in the holder's systemd scope, so whatever acts on that scope acts on all of them. `server-survives-oom` keeps the kernel's out-of-memory kill to one program, but not `systemd-oomd`. That daemon watches for memory pressure, is on by default on some distributions, and kills a whole cgroup whatever its `OOMPolicy`. One runaway build can still end every session on the machine.

Asking `systemd-oomd` to spare the holder's scope (`ManagedOOMPreference`) isn't the answer while the programs are in it. `avoid` would have other applications killed first, although the runaway program is in the scope. `omit` would exempt everything the user starts in Brindle.

## What Changes

- **Each session's programs run in a scope of their own,** beside the holder's. A memory kill, `systemd-oomd`, and a limit then act on one session.
- **The holder's scope holds the holder alone,** and asks `systemd-oomd` to leave it out.
- **It becomes possible,** each its own change: a memory limit for a session, showing the memory that a session uses, and ending everything a session started at once.

## Two ways

1. **Start each program through `systemd-run --scope`,** much as the `scoped` role starts a server role. The holder changes little, and `systemctl` sees each session. Each start costs a round trip or two to the user manager, and waits when it is slow. A login shell's name (`-bash`) needs care, since `systemd-run` sets the program's name itself.
2. **Give the holder's scope `Delegate=yes`,** and let the holder make a child cgroup for itself and one for each session, which a program joins before its exec. A start then asks nothing of the user manager. But it puts cgroup code into the holder, which must stay small and can't be replaced while it has sessions (`process R1`).

**Recommended: the first.** It keeps the holder as it is, and a fault in it costs one start rather than every session.

## To settle first

1. **Programs that outlive their shell on purpose** (`nohup`, a daemon, `tmux`). Today they stay in the holder's scope when their session ends. Whether they stay in the session's scope, and what then ends it.
2. **Agent processes that several sessions share.** Whether the process has a scope of its own, and which scope the commands it runs for each session are in.
3. **Hosts without a user manager,** or where the user doesn't linger, and containers. They have no scopes today and would keep that. Whether anything should tell the user.
4. **Opting the holder out of `systemd-oomd`.** By the review's reading of systemd's sources, a user's own cgroup can ask that only from systemd 252, and only for memory pressure. It is to be tried on a real one.
5. **What a start costs,** measured, and what happens when the user manager is slow or refuses: the program must start all the same.
6. **What a tab or an agent zone says** when its own scope is killed: its program ended, but by whom.

## Capabilities

### Modified Capabilities

- `terminal-server`: where a session's programs run, and what ends with them.
- `agent-sessions`: the same for agent processes and their commands, once the second question is settled.

## Impact

- `remote-protocol/src/scope.rs`, the holder's starts (`remote-agent/src/pty/`, `server/platform/unix/`), the opt-in scopes test, `docs/code-map.md`, and `docs/c4/4-deployment.md`. Windows isn't affected.
