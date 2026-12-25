# Design

## Decision 1: ask with a scope that runs `true`

A scope takes `OOMPolicy` from systemd 253. What the versions do, from their sources:

| systemd | A kill for want of memory in a scope | `systemd-run --scope -p OOMPolicy=continue` |
| --- | --- | --- |
| up to 251 | the scope goes on | refused, the program isn't run |
| 252 | the whole scope is killed, with no setting for it | refused, the program isn't run |
| 253 and later | as `OOMPolicy` says, by default `stop` | taken |

A start must not fail for the property, so it is asked for only once it is known to be taken. The question goes to both `systemd-run` and the user manager, which can be of two versions between an upgrade and the next login. So before a role starts, `systemd-run` runs `true` with the property, in a scope of its own (`<unit>-ask`). If that succeeds within 2 s, the role starts with the property. Any other answer, or none in time, costs only the property, never the scope, and is one log line. The bound matters because the user manager is slow just when memory is short.

Rejected:

- **The version alone** (`systemd-run --version`): it doesn't speak for the manager, and a wrong yes fails the start.
- **A second try without the property:** a failed start doesn't tell whether `systemd-run` or the role failed, so each place that starts a role would need to remember what it tried.
- **`Delegate=yes`,** which makes `continue` the default: it also comes with 253, and it hands the cgroup over, which nothing here wants.

The cost is one short scope for each start of a role: once for a core, and once for each holder.

## Decision 2: who asks

**Brindle asks for itself.** It starts a core on a thread that waits for the core anyway. It asks before its 2 s start limit begins, then runs `systemd-run … <helper> serve`. The helper needs nothing new, so one of an older build, which `BRINDLE_SERVER_HELPER` may name, starts as before (`process R12`).

**The core, a holder, and the relay let the role's starter ask.** The core and a holder start roles from their one loop, which must not wait for another process (`process R8`). So their starter becomes `brindle-remote scoped SYSTEMD_RUN UNIT PROGRAM ARGS…`, a hidden role that asks and then execs `systemd-run`, which execs the program. All three start their own image, so the role is always there. The pid, the ready pipe, standard error, and the environment are the starter's throughout. It is the Linux counterpart of Windows' `launch` role. `sh -c` would do the same without a role, but some shells drop variables whose names they can't spell, and a remote's sessions get the core's environment.

The background indicator and the Brindle that it starts keep the plain scope: they hold no sessions.

## Decision 3: the programs' `oom_score_adj` stays

Raising it for a session's programs would make them likelier victims than the holder and the core. It is left out:

- The kernel picks mostly by memory in use. A holder uses a few MiB and a runaway program many GiB, so the score rarely decides.
- Every program the user runs would inherit it, and could not lower it again. A build or a database started in Brindle would be killed before the same one started in another terminal, which the user didn't ask for.

## Decision 4: a loss is kept as a loss

`Life::ExitedAwaitingOwner` keeps how the program ended, `ProgramEnd::{Exited { code }, Lost}`, in place of a code that was `None` for both a signal and a lost holder. The `EXIT` sent to the returning owner is made from it. A core restart loses such a session as before, since its holder is gone, and the client then finds it missing from the listing and says it was lost.

## Not done

- **A log line with the cause.** The scope's `memory.events` counts kills, but the cgroup goes with the scope, so the core would have to look before it knows that the holder is gone. The journal has the cause.
- **`systemd-oomd`,** which kills a whole cgroup under memory pressure, whatever the policy. A holder can't opt out while the programs share its scope: `server-scope-per-session` proposes a scope for each session.
- **A holder that the kernel kills itself.** Its programs get a hang-up as their terminals close, as in any holder's crash. One that ignores it stays in the scope, which `stop` would have cleared.
