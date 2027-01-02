# Proposal

**Depends on:** `server-survives-oom`, landed 2026-12-24 (the holder's scope outlives an out-of-memory kill in it).
**Next:** nothing depends on it.

**Status: defined (2027-01-02), and not to be built for now.** design.md, "Is it worth it", has the evidence and the signs that would change it. The three decisions (design.md, "Decisions") are taken as recommended: the user approved that in advance on 2027-01-02, before the recommendations were written.

## Why

On Linux, every program of every session of a holder runs in the holder's systemd scope, so whatever acts on that scope acts on all of them. `server-survives-oom` keeps the kernel's out-of-memory kill to one program, but not `systemd-oomd`. That daemon watches for memory pressure, is on by default on some distributions (on Ubuntu 26.04, where this was measured), and kills a whole cgroup whatever its `OOMPolicy`. One runaway build can still end every session of a holder.

It hasn't happened yet, as far as the user's machine shows. Its journal holds no kill by `systemd-oomd` since 2026-10-02, although the daemon ran and watched the user's programs all that time, the day of the kernel's kill included.

Asking `systemd-oomd` to spare the holder's scope (`ManagedOOMPreference`) isn't the answer while the programs are in it. `avoid` would have other applications killed first, although the runaway program is in the scope. `omit` would exempt everything the user starts in Brindle.

## What Changes

- **Each session's programs run in a cgroup of their own,** inside the holder's scope. `systemd-oomd` then ends one session, not all of them. An agent process has one too, shared by its zones, and so has each command that the server runs for an agent.
- **The holder runs in a cgroup of its own** beside them, and asks `systemd-oomd` to leave it out.
- **A tab whose programs `systemd-oomd` ended stays open and says so,** and so does an agent zone. Without this, such a tab would close without a word, which is worse than today's "Session lost" line.
- **It becomes possible,** each its own change: a memory limit for a session, showing the memory that a session uses, and ending everything a session started at once.

What stays as it is:

- A program that outlives its shell on purpose (`nohup`, a daemon, `tmux`) still does.
- Hosts with no user manager, containers, and a systemd before 253 run sessions as today.
- The programs that an agent starts by itself stay in the agent's cgroup. If one of them runs away, `systemd-oomd` ends that agent, for every zone on it. Brindle can't tell those programs apart.

## The way, settled

The proposal stage recommended starting each program through `systemd-run --scope`. Measured, that way is wrong: it changes `$` in the program's arguments, it runs nothing at all when the user manager refuses, and it waits 90 seconds when the manager is silent. The other way is taken: the holder's scope gets `Delegate=memory`, and the holder makes a child cgroup for each session. That costs about 0.1 ms for each start and asks nothing of the user manager. design.md, decision 1, has the numbers.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `terminal-server`: where a session's programs run, and what a client is told when `systemd-oomd` ends them.
- `agent-sessions`: the same for agent processes and the commands that the server runs for them.

## Impact

- **`brindle-remote-protocol`:** `src/scope.rs`, and one optional field on the holder's exit report.
- **`brindle-remote-agent`:** the `scoped` role's arguments, a new seam for a session's cgroup (`server/platform/`), `pty.rs` and `pty/unix.rs`, `server/holder.rs`, and the core's `sessions.rs`, `processes.rs`, and `policy.rs`.
- **Brindle:** no code. Its tests' `scoped_unit` learns the new paths.
- No change to the client protocol's form, a checkpoint, the config, or Windows.
- **Tests:** `remote-agent/tests/core.rs`, among them the opt-in scopes test, and a window test.
- **Docs:** `README.md`, `docs/code-map.md`, `docs/c4/4-deployment.md`, and `process R1`'s text.
