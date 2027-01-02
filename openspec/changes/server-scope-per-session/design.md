# Design

## Is it worth it

**Not now.** What the evidence says, from this Linux machine (Ubuntu 26.04, systemd 259, 26 GiB of memory, 8 GiB of swap), read on 2027-01-02:

- **The hole is real.** `systemd-oomd` runs and watches `user@1000.service`, with a limit of 50% memory pressure for 20 s (`oomctl`). The holders' scopes are in there, with `ManagedOOMPreference=none`. By `systemd-oomd.service(8)` it sends `SIGKILL` to every process of the cgroup it picks.
- **It has never been used.** The journal goes back to 2026-10-02 and has no kill by `systemd-oomd`. That includes 2026-12-24, when the kernel ran out of memory and killed a program in a holder's scope. Most likely memory ran out before the pressure had lasted long enough; that part is inferred.
- **The kill that did happen is fixed.** The journal has one kernel kill in a holder's scope outside the scopes test, the one behind `server-survives-oom`. The holder in use now, started on 2026-12-31 with the new policy, reached 23 GB at its peak (`MemoryPeak`, page cache included) with no kill in it.
- **The change covers less than its name.** The likeliest runaway is a build that an agent starts by itself. It shares the agent's cgroup, so `systemd-oomd` would still end that agent and all its zones. The other sessions would live.

Against that, the change adds code to the holder, which can't be replaced while it has sessions (`process R1`). So the recommendation is to keep this defined and unbuilt until one of these is true:

- `journalctl -u systemd-oomd | grep Killed` names a `brindle-hold-` scope, on any machine the user has.
- The user wants a memory limit for a session, or to see what a session uses. Both need this change first.

## Context

- A role starts through `systemd-run --user --scope` (`remote-protocol/src/scope.rs:256`). The core and a holder start roles through the hidden `scoped` role, which first asks whether the scope takes `OOMPolicy=continue` (`scope.rs:150`, `scope.rs:191`).
- The holder starts a session's program itself, as its child: on a PTY (`remote-agent/src/pty/unix.rs:35`) or on pipes (`server/platform/unix/piped.rs:156`). It reports a program that can't be run as `SPAWN_FAILED` (`server/holder.rs:1302`, `holder.rs:1388`).
- An agent process is one pipe session, and the zones that share it are records with no program (`server/core/processes.rs:8`). A command that the server runs for an agent is a PTY session on the agent's holder (`server/core/commands.rs:6`).
- A core starts sessions only on a holder of its own build.
- A hang-up signals the program's process group, and kills what is left of the group after a grace (`server/platform/unix/pty.rs:131`, `holder.rs:1503`). A program in another group is left alone.

## Goals / Non-Goals

**Goals:** one `systemd-oomd` kill ends one session at most (or one agent process), the holder is never the one picked, and the person is told what happened.

**Non-Goals:** memory limits, showing memory use, ending all that a session started, telling an agent's own programs apart, and anything on Windows, where each session already has a job object.

## Decision 1: child cgroups in the holder's scope, not a scope for each program

Both ways were tried on this machine.

| | Through `systemd-run --scope` | A child cgroup made by the holder |
| --- | --- | --- |
| Added to a start | 4.5 ms (median of 40) | 0.1 ms to make it; fork to exit went from 1.24 to 1.28 ms (medians of 60), one of them 13 ms |
| The program's pid | the child's: `systemd-run` execs the program | unchanged |
| PTY, session leader, controlling terminal | kept | unchanged |
| A login shell's `-bash` | lost; needs a second helper after `systemd-run` to set it | unchanged |
| Arguments | **changed:** `$$` became `$`, and `${NAME}` is replaced (`--expand-environment`, on by default). The option to stop it came with 254 and an older one refuses it | unchanged |
| Environment | gains `INVOCATION_ID` | unchanged |
| A program that doesn't exist | `systemd-run` prints its own error on the terminal and exits with 1, so the tab closes | `SPAWN_FAILED`, and the tab says why, as today |
| The manager refuses | the program isn't run | not asked |
| The manager is silent | `systemd-run` gave up after 90 s, and the program wasn't run | not asked |
| Seen by `systemctl` | a unit for each session | one unit, and `systemd-cgls` shows the sessions in it |

The silent manager was a socket of the test's own that took connections and answered nothing.

`systemd-run` fails the one thing that question 5 of the proposal stage asked for: that the program starts all the same. Once the child has become `systemd-run`, nothing is left to start the program without it. The `$` change alone would break ordinary commands.

**Also rejected: moving the program after it has started.** The core could ask the user manager, through `busctl`, for a scope that takes the program's pid. That needs nothing of the holder, and took 3.5 ms. But only the pids named are moved: two children that the program had already started stayed behind, and the manager refuses to move more into a scope without `Delegate=`. `sh -c 'cargo build; …'` starts its child at once, and that child is the runaway.

**The cost of the way taken** is code in the holder (`process R1`). It is kept small:

- It runs once before there is a session, and then at each start and end of one.
- It decides nothing about sessions, and every step that fails leaves the session where it runs today.
- It asks no other process, and touches only the kernel's cgroup files. That is a few system calls beside a fork, so the loop doesn't wait on anyone (`process R8`).

`process R1` gets a sentence that names it, in the same commit.

## Decision 2: how the holder gets a scope it may divide

`Delegate=memory` lets the holder manage the tree below its scope. It is asked for together with `OOMPolicy=continue`, in the one question the `scoped` role already asks. So a start makes no more scopes than today. A systemd that refuses either gets neither, and the sessions share the scope as today. That covers every version before 253.

- **Only a holder's scope asks for it.** The core's has one process. `scoped` takes the role's needs as a word, from `enum Needs { OutliveOom, OutliveOomAndDivide }`. Both ends are one image, so no other build meets the new argument. Brindle's own question, for a core, is unchanged.
- **The holder must know that it was granted.** Nothing in the cgroup says so: a user's delegated scope had no extended attribute, and the user owns the files of a plain one too. So `scoped` sets `BRINDLE_HOLDER_UNIT=<unit>` for the holder when the answer was yes, and removes it otherwise. The holder divides only when its own cgroup's last part is `<unit>.scope`. A variable passed on by mistake (to a core that the holder starts, and so to that core's next holder) names another unit and does nothing. Session programs don't get it, since a session's environment is exactly the request's.
- **The dividing comes before the holder detaches.** A cgroup can't hand `memory` to its children while it has processes itself, and `daemonize` forks twice. So `hold` divides first, while it is the scope's only process, and the forks are born in the right place.

In order: make `holder`, move into it, turn on `memory` for the children, and set `user.oomd_omit` on `holder`. If any step but the last fails, the answer is "shared", with one line on standard error, and the holder runs on.

## Decision 3: a session's cgroup

- **Name:** `session-<id>-<n>`, where `n` counts the holder's starts. The id is for a person who reads `systemd-cgls`. It isn't enough alone: a new core can give out the id of a session that has ended (`core/sessions.rs:873`), while a program of that session still runs in the old cgroup.
- **Joining:** the holder makes the directory and opens its `cgroup.procs` before the fork. The child writes `0` to it, which is safe between fork and exec. So no program, however quick, starts outside.
- **A failure** to make, open, or join it leaves the program in the holder's cgroup, and it starts all the same. The log has one line. Such a program is then exempt from `systemd-oomd`, as the holder is. That is accepted: it takes a kernel that refuses a directory in a tree of the user's own.
- **Its end:** the holder removes the directory when it forgets the session. One that still has programs can't be removed (`EBUSY`, seen), so it goes on a list that is tried again at each later end and start. What is left when the holder exits goes with the scope, which stays until its last program ends, also seen.

## Decision 4: programs that outlive their session

They keep running, in their session's cgroup, as they keep running in the holder's scope today. Nothing new ends them. What ends them is what does today: their own exit, a kill, `systemctl --user stop` of the holder's scope, or a logout that ends the user manager. New is only that `systemd-oomd` counts their memory with the session that started them, and no longer with everyone's.

The cgroup would make the other answer easy, so it is listed below as a decision.

## Decision 5: agents

- **An agent process has one cgroup,** whatever number of zones share it. It is one process, and it can't be split by zone.
- **Each command the server runs for an agent** (`terminal/create`) has its own, since it is a holder session of its own. `systemd-oomd` can end the command and leave the agent, which gets the exit as it does for any signal.
- **A command that the agent runs by itself** is the agent's child and stays in its cgroup. Brindle isn't told of its start in a way that it could act on.

## Decision 6: what a person is told

When `systemd-oomd` ends a session's cgroup, the shell dies of `SIGKILL`. The holder is alive now, so it would report an exit by a signal, and an exit closes the tab (`src/workspace.rs:1939`). Today the holder dies too, and the tab stays with "Session lost". So the cause has to travel.

- **How it is known.** `systemd-oomd` counts its kills in the attribute `user.oomd_ooms` of the cgroup, which it sets before it kills (from the messages in the daemon's binary, version 259; no man page documents it). The holder reads it when a program was ended by `SIGKILL`, before it removes the cgroup. A pure function decides: a number above zero means `systemd-oomd`, and anything else means an ordinary end. If a later version renames it, a tab closes as for any kill. Nothing else breaks.
- **From the holder to the core:** `EXITED` and a held session's `exit` get `oomd: bool`, left out when false.
- **In the core:** `ProgramEnd` becomes `Exited { code }`, `EndedForMemory`, or `Lost`. The field becomes the variant where the message is read, so a code together with a memory kill can't be held (`types R1`, `R9`).
- **From the core to the client:** the existing `EXIT.lost`, with the text `systemd-oomd ended its programs to free memory`. A client of any build already keeps such a tab open and prints the text, a client that was away included.
- **An agent's log** gets the exit by a signal as today, and then a warning notice. It uses the notice that says how many other zones stopped with the process.

The kernel's kill of a tab's main program closes the tab, today and after this change. It is left alone here.

### Mockups

A tab, on its last screen:

```
   Compiling brindle v0.4.0 (/home/u/src/brindle)
    Building [=====================>     ] 412/503

Session lost: systemd-oomd ended its programs to free memory
```

An agent zone, with a second zone on the same process:

```
  ⚠ systemd-oomd ended the agent and what it ran, to free memory
  ⚠ one other zone used this agent process and stopped with it

 ┌──────────────────────────────────────────────────────────┐
 │ ⚠ Copilot was ended by a signal  [Continue conversation] │
 └──────────────────────────────────────────────────────────┘
```

The alert and how it offers to continue are today's, and only sketched here. The first notice line is the only new thing.

### Design system

Docs URLs are at the pinned reference (`ui/README.md`, "Reference").

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| The tab's line | none: text in the terminal's own screen, the existing "Session lost:" line with another reason (`src/terminal/server.rs:237`) | none | unchanged part |
| The agent log's notice | the transcript's existing warning notice, as the shared process's end uses it | none, another text | unchanged part |
| The agent's exit alert | Alert (https://ui.shadcn.com/docs/components/alert) | none | unchanged part |

No component, variant, or colour is added, so there is no gap to approve.

## Decision 7: hosts without a user manager

They keep what they have: no scope, and so no child cgroups. Nothing tells the user. The core's log already says once why a holder has no scope, and with no user manager there is no `systemd-oomd` watching one either. A scope that wasn't granted `Delegate` adds to the log line there is today.

## Decision 8: keeping `systemd-oomd` off the holder

Checked here: a user's own scope takes `ManagedOOMPreference=omit`, and systemd then sets `user.oomd_omit` to `1` on its cgroup. By `systemd.resource-control(5)` the daemon respects that under memory pressure when the cgroup and the watched one above it have the same owner. They do: `user@1000.service` belongs to the user. It doesn't respect it for swap, which systemd doesn't have it watch by default here (`ManagedOOMSwap=auto`).

The property isn't passed on to child cgroups, and only a cgroup without children can be picked. So the holder sets the same attribute on its own child, `holder`. **Not checked:** that the daemon spares it in a real kill, since that needs real memory pressure. Little hangs on it: the daemon picks by how hard a cgroup makes the kernel reclaim memory, and the holder is small.

The core keeps its plain scope. It can be restarted without losing a session.

## Layers

| Part | Kind | Place |
| --- | --- | --- |
| `Needs`, the scope's properties, the question | pure, with the role's shell | `remote-protocol/src/scope.rs` |
| Which cgroup to divide (`own_scope(cgroup, unit)`), a session's directory name, reading `user.oomd_ooms`' value | pure, tested on every platform (`fcis R7`) | new `remote-agent/src/server/platform/divide.rs`, beside `platform/piped.rs` |
| Making, joining, and removing cgroups, the attributes | platform seam, with the same items on Windows, which answer "shared" (`ports R4`, `R5`) | new `divide.rs` in `platform/unix/` and `platform/windows/` |
| `Place`, what a start joins | a type beside `PtyCommand`, since `pty` is the lowest band (`ports R15`) | `remote-agent/src/pty.rs` |
| Calling them | shell | `server/holder.rs` |
| What an end becomes, the notices' words | pure | `server/core/policy.rs`, `core/sessions.rs` |

States, as closed enums: `Divided::{Shared, Into(Tree)}` for the holder, and `Place::{Shared, Own(…)}` for a start. A session with its own cgroup under a holder that has none can't be written, since only a `Tree` makes `Place::Own`.

Expected failures: a scope that can't be divided, and a session's cgroup that can't be made, are log lines and not messages in a tab. Nothing that the person asked for failed.

## Versions, restarts, and upgrades

- **Wire:** the holder protocol's version 3 gets one optional field, left out when false, so every existing encoding stays byte for byte (`process R5`). A transcript pins it, and the fuzz test covers it (`process R6`).
  - A new core with an old holder reads no field, which is an ordinary exit.
  - An old core with a new holder ignores it, and the tab closes.
- **A core restart or crash** changes nothing: the cgroups are the holder's, and the core holds none of it. A program ended while no core runs is reported to the next one in `WELCOME`, with the field.
- **A Brindle crash** changes nothing.
- **An upgrade** leaves the old build's holders as they are. Their sessions share one cgroup until they end, and the holder drains. New sessions go to a holder of the new build, which divides its scope. Nothing moves a running session.
- **A holder crash** loses its sessions as today. Programs that ignore the hang-up stay in their cgroups, and the scope stays until they end.

## Rules relied on

`process R1` (amended by a sentence, not an exception), `R2`, `R4` to `R6`, `R8`, and `R12`; `ports R4`, `R5`, `R7`, and `R15`; `types R1` and `R9`; `railway R1` and `R6`; `fcis R1`, `R7`, and `R8`; `testing R1`, `R4`, and `R18`.

## Decisions

Taken as recommended, by the user's approval in advance (2027-01-02). The user hasn't seen them one by one.

1. **Build it now?** No. Keep it defined, and build it on one of the two signs in "Is it worth it". Otherwise: build it as written, or drop it.
2. **Should a program that outlives its shell on purpose keep running?** Yes, as today (decision 4). Otherwise everything that a session started ends with it, `nohup` and `tmux` included.
3. **Should a tab whose programs `systemd-oomd` ended stay open and say so?** Yes (decision 6). Otherwise it closes as after any exit, and the protocol field, the core's work, and the notice all go.

## Risks / Trade-offs

- [The holder gets code that can't be replaced while it has sessions] → it is small, every failure falls back to today's layout, and a session's start already runs under `catch_unwind` (`process R3`).
- [A cgroup join made one of 60 starts take 13 ms] → the holder's loop already waits for each fork and exec. Nobody sees 13 ms once.
- [`user.oomd_ooms` and `user.oomd_omit` aren't documented] → each costs only its own nicety when it is gone.
- [The real daemon is never run in a test] → the scopes test sets the attribute itself, and the journal tells of the first real one.
