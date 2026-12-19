# Design

## Context

See `proposal.md` for why. Facts this design rests on:

- **Antigravity over ACP** (agy 1.5.27, research-usage.md §A, captures at f0ec50ed): `usage_update {used, size}` (context only) and `session_info_update`; `session/new`'s `_meta.antigravity.tier {name: "Google AI Pro", id}`; no `quota` capability; `/usage` isn't a slash command (asked, the model ran `agy usage` itself, spending a turn). `~/.gemini/antigravity-cli` holds no quota (conversations are protobuf blobs in SQLite).
- **`agy usage`** (JOB C, 79e6c920, `quota/agy-*.stdout.txt`, `.stderr.txt`; cited, not copied):
  - text (the default, the same with `NO_COLOR=1`, no colour codes): four tab-separated rows `<group>\t<bucket name>\t<remaining %>\t<reset RFC 3339 or empty>`, `\n` endings, on stdout, exit 0; a 100% row has an empty last field;
  - `--json` (= `--output-format json`): one JSON object, `response` the same text, `command.data.groups[].buckets[]` = `{id (gemini-weekly, gemini-5h, 3p-weekly, 3p-5h), name, window (weekly | 5h), remaining_fraction (0–1), reset_time?, description}`;
  - `--help` prints to stderr, exit 0; an unknown flag prints usage and `Error: flags provided but not defined: -bogus`, exit 2; an unreachable network prints `Error: retrieving quota summary: failed to retrieve user quota summary: …` on stderr, exit 1, no stdout.
- **The quota model and `QUOTA_READ`** come from `agents-quota-status` (its design, decisions 3, 7 and 9).
- **A bounded child process from the core** is `agents-git-status`'s `run_bounded(program, args, dir, env, time, cap) -> RunOutcome::{Exited { code, stdout, stderr, truncated }, NotFound, TimedOut, Failed(String)}` seam item (its design, decision 1; tasks 1.2). Neither change is built; whichever lands first adds it.
- **Where profiles live.** The client owns profiles (`config.toml`); the core knows an agent's command and environment only from `SPAWN_AGENT` and `AGENT_RESTART`. So the client names what to read.

## Goals / Non-Goals

**Goals:**

- Antigravity's windows, as its own CLI reports them, on the host the agent runs on, with no tokens spent and no credentials touched by Brindle.
- Bounded in time, output and concurrency; every failure a value, shown on its profile.

**Non-Goals:**

- Reading Antigravity's SQLite state or its credentials (no quota there; rejected by the usage changes' record).
- A turn or slash command (D9.2).
- Profiles whose command wraps `agy` in another program (Open Questions).

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `QuotaSource::AgyCli` (declared by `agents-quota-status`, not added here) | shared type | `brindle-transcript`, `transcript/src/quota.rs` |
| `QUOTA_READ.session?`, `QUOTA_READ.readers?`, `UsageLimits.failed?` | codec (`process R6`) | `brindle-remote-protocol`, `remote-protocol/src/client.rs` |
| `names_agy(program)`, the test both the client and the core apply (decision 1) | pure, beside the `readers` it governs | `brindle-remote-protocol`, `remote-protocol/src/client.rs` |
| `reader_of(program)` (over `names_agy`), the commands, `parse_json`, `parse_text`, `AgyRead`, the fold of two runs into one outcome | pure (`fcis R1`; `railway R5`) | `brindle-remote-agent`, `remote-agent/src/usage/agy.rs` (new, `PURE_MODULES`) |
| `ReaderFloor`: when a profile may be read again, what a request joins | pure | `remote-agent/src/usage/readers.rs` (new) |
| The reader worker: runs the plan through `run_bounded` | server role worker (`process R8`) | `remote-agent/src/server/core/usage.rs`, on `agents-git-status`'s child-process places (`ChildPlaces`) |
| `run_bounded` | platform seam (`ports R4`, `R5`) | `remote-agent/src/server/platform/{unix,windows}/` (from `agents-git-status`) |
| The zone's ask (`QuotaAsk`), `PoolScope::Group`, group matching | GPUI-free model | `src/agent/model/quota.rs` |
| The Usage section's readers and failures | model and shell | `src/settings_dialog/usage_model.rs`, `usage.rs` |

## Decisions

### 1. Which profile, which program (`fcis R1`)

`usage::agy::reader_of(program: &str) -> Option<AgyReader>` is pure: a program whose file name, case aside and with `.exe` or `.cmd` dropped, is `agy`. The client applies it to each agent profile targeting a host, and the core applies it again to what it is given (a client never makes the core run another program in this path). For a session, the core takes the program and environment its agent process was started with (kept on the `AgentSession` since `SPAWN_AGENT`); for a profile with no running zone, the client sends them in `readers`. The command run is that program with `usage --json`, the profile's environment over the core's, in the user's home, stdin null, `NO_COLOR=1`. There is no configuration: no profile key names a program to read limits with (the user's decision of 2026-12-18), so a profile that starts Antigravity through a wrapper (a script, `npx`) shows no limits from this reader.

### 2. Running it (`process R8`; `ports R4`)

A read is a worker on the child-process places of `agents-git-status` decision 2 (`ChildPlaces`, `MAX_CHILD_READS` 2, a usage reader holding at most one, never the finder's `MAX_SEARCHES` places), under `catch_unwind`; whichever of the two changes lands first adds `ChildPlaces` and `run_bounded` as that decision says, including its combined worst case. `run_bounded` kills the program's whole tree at the deadline (a process group, or a job object on Windows), so an `agy` started through an npm `.cmd` shim leaves no child behind. It calls `run_bounded` with `AGY_TIME` (10 s), `MAX_AGY_OUTPUT` (256 KiB of stdout) and 16 KiB of stderr. On exit 2 it runs `agy usage` once more (an `agy` without `--json`), so at most 20 s. The worker sends one `AgyRead` back on its channel and wakes the loop. `process-architecture.md`'s R8 sentence on child-process workers (`agents-git-status`) gains this kind's time and work bounds, in the same change.

### 3. The parser and the outcome (`railway R1`, `R5`; `types R1`, `R5`)

```rust
pub enum AgyRead {
    Read(QuotaSnapshot),
    NotFound,                             // the program isn't on the host
    Failed { code: Option<i32>, message: String }, // agy's own `Error:` line, ≤ 256 bytes
    TimedOut,
    Unreadable(String),                   // the parser's reason
}
pub fn parse_json(stdout: &[u8]) -> Result<QuotaSnapshot, String>;
pub fn parse_text(stdout: &[u8]) -> Result<QuotaSnapshot, String>;
pub fn outcome(json: RunOutcome, text: Option<RunOutcome>) -> AgyRead;
```

- **Groups to pools:** a group's `id` if it has one, else its name, is the pool's id; its name the label; `QuotaSource::AgyCli`; state `Exhausted` when a bucket has nothing left, else `Available`.
- **Buckets to meters:** id and name as given; `window` `5h` → 300 minutes, `weekly` → 10080, anything else `WindowLength::Other(text)`; used = `1 − remaining_fraction` in tenths of a percent, rounded half up and clamped to 0–100% (one named conversion, `Share::of_remaining`); `reset_time` RFC 3339 to epoch seconds, absent or unreadable → none; `description` kept in `extra`; status `Unstated`.
- **Text rows:** the same mapping from `<group>\t<name>\t<N>%\t<reset>`, the window from the name (`Five Hour` → 5h, `Weekly` → week), ids made from the group and name. A row that doesn't split into four fields, or whose percent isn't one, is left out and counted (`omitted`).
- **Failures:** exit 1 (or any other non-zero) is `Failed` with the last stderr line that starts `Error: `, that prefix dropped, cut at a character to 256 bytes, control characters replaced; with no such line, the exit code alone. `NotFound`, `TimedOut` from the seam. An empty or non-JSON stdout with exit 0 is `Unreadable`.
- **Bounds:** the model's (16 pools, 16 meters, 256-byte texts).

Unit-tested on fixtures derived from the capture (the JSON and text stdouts, the help on stderr, exit 1's and exit 2's stderr), plus a truncated JSON, a remaining fraction of 1.2 and −0.1, a missing reset, a fifth unknown window, and a fuzz test of both parsers. No `panic` on any input.

### 4. When it reads (D9.3)

The client asks; the core keeps the floor:

- **Settings › Usage** (`agents-quota-status` decision 10): its `QUOTA_READ` gains `readers: [{profile, program, env}]` for each Antigravity profile targeting that host.
- **A zone:** `QuotaAsk` (pure, in `src/agent/model/quota.rs`) asks with `QUOTA_READ {session}` when the zone is shown (its tab selected, or its window focused while its tab is shown) and when a turn ends while shown, at most once per 60 s per zone. Visibility is the view's event; the model takes `now` (`fcis R2`). A hidden zone asks nothing (spec "Hidden").
- **The core's floor** (`ReaderFloor`, keyed by profile, and by the session's program and environment hash for a session): a read started or ended less than `READ_FLOOR` (60 s) ago isn't run again; the request is answered with the last outcome. A request while a read runs joins it. So a host runs at most one `agy usage` per profile per minute, whatever the clients do. The `QUOTA_READ` waits for the reads it started or joined as it waits for the agents it asked, at most `QUOTA_WAIT` (4 s, inside the client's 5 s `USAGE_WAIT`); a read still running then is answered later from the floor's last outcome, and a session's read reaches its zone anyway through the conversation's `details.quota`.

`QUOTA_READ {session}` for a session whose agent is an ACP quota agent steps `ClientAsked` as `agents-quota-status` does; for an Antigravity session, it runs this reader; for any other, it answers with what it has.

### 5. Where the read goes

A `Read` is kept per `(profile, agent)` as the ledger's `LimitSource::Quota` entry (its snapshot's `source` says `agy_cli`), and set as `details.quota` on every conversation of that profile on the host, so each Antigravity zone shows it (`agents-quota-status` decision 4's path, from the core rather than the connection). The ledger's `agent` is the session's `initialize` name for a session read, else the name the ledger last saw for that profile, else `agy`.

A failure keeps the last `Read` and is kept beside it in memory, `(profile, agent) → (at, reason)`; `QUOTA` carries it as `failed: {at, reason}` on the profile's `UsageLimits` entry (an entry with no `value` when no read ever succeeded). A core restart forgets failures (they are retried at the next ask) and keeps reads (in the ledger and the checkpoints, `process R2`).

### 6. The zone (spec "Antigravity's limits in the zone"; D9.5)

`PoolScope` gains `Group(String)`: every pool from `AgyCli`. A group's pools show while the conversation's current model option contains one of the group's words (its label's words, lower case, `models` and `and` dropped: `gemini`; `claude`, `gpt`), or while one of its windows is marked. Windows read `<group label> <window> N% · resets …`. A window with no reset isn't shown in the zone (the existing rule, "Which window is nearest its limit"); the section shows it. The zone shows nothing of a failure: it keeps the last read with its age (`agents-quota-status`, "A limit read long ago is marked"); the failure is shown on the profile in Settings › Usage and in the dump's limit line (`failed=`).

### 7. The wire (`process R4`–`R6`)

- `QUOTA_READ` gains `session?: SessionId` and `readers?: [{profile, program, env}]` (`env` a sorted map), each omitted when unset.
- `UsageLimits` gains `failed?: {at, reason}`; `value` becomes optional for an entry that has only a failure.

Both amend client protocol 4 in place, and protocol 4 has been released: no compatibility reader is added, the user's decision of 2026-12-16, reaffirmed on 2026-12-18, as its only consumer. They sit beside `agents-quota-status`'s messages, so no version meets another with half of them: a core with `WELCOME.quota` from a build without this change ignores `session` and `readers` (serde's default) and answers with what it has; the client then shows no Antigravity read and no failure. Transcripts: `client-quota-read-session`, `client-quota-read-readers`, `client-quota-failed`; the existing ones unchanged. Fuzzed.

### 8. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

A read in flight is dropped with the worker's deadline when the core restarts or steps down; the child is killed and reaped by the seam. Reads are kept in the ledger and the conversations' checkpoints; failures and floors are memory only. Brindle crashing changes nothing. The holder is untouched.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| A group's window in the Context card | AI Elements Context, https://ai-sdk.dev/elements/components/context, `ContextUsage`'s limit sections | approved gap G10, unchanged: new values |
| A profile's groups and windows in the Usage section | Item with Progress, as `agents-quota-status` | none |
| A profile whose read failed | Alert, https://ui.shadcn.com/docs/components/alert, inside the profile's ItemGroup (as a host's failures are inside its Card) | none |

No new gap.

## Risks / Trade-offs

- [`agy usage`'s format changes] → JSON first, text as the fallback, fixtures per version; an unknown field is ignored, an unknown window named as sent, a bad row counted and dropped.
- [A remote host's `agy` isn't on the core's `PATH`] → the profile's program as configured is run (an absolute path works); `NotFound` names it.
- [A read every minute while a zone is shown and busy] → once a minute per profile at most; a process that exits in about 2 s.
- [The error line names a proxy URL] → cut to 256 bytes, shown only on the user's own Usage section and dump.

## Migration Plan

Nothing migrates. Older cores answer without the reader; older clients never name readers.

## Open Questions

- Whether the session's tier (`_meta.antigravity.tier.name`, "Google AI Pro") should label the profile's limits: it belongs to `agents-billing-plan`'s plan label, which can read it later.
