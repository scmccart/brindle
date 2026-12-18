# Design

## Context

See `proposal.md` for why. Facts this design rests on:

- **Copilot over ACP** (copilot 1.0.127, research-usage.md §A, captures at f0ec50ed): `usage_update {used, size}` and `session_info_update` only; no `quota` capability; `/usage` prints only the session's AI credits. On disk, `~/.copilot/session-state/<id>/events.jsonl` holds spend (`session.usage_checkpoint`, `accountingSnapshot`), not entitlement.
- **Copilot's server mode** (JOB C, copilot 1.0.128, 79e6c920, `quota/copilot-headless-getquota.json`, `scripts/capture-copilot-headless-quota.py`; cited, not copied):
  - `copilot --headless --port N` (`--server` also works); port 0 picks one and prints `CLI server listening on port P`. With `COPILOT_CONNECTION_TOKEN` set, only a client that sends it is accepted; without it, any local client is (the CLI warns).
  - Framing: LSP style, `Content-Length: N\r\n\r\n` then N bytes of JSON-RPC 2.0, over TCP on localhost (vscode-jsonrpc).
  - The first call must be `connect {token}` → `{ok, protocolVersion: 4, version, taskKinds, …}`; anything before it, `ping` included, is error `-32001` (AUTHENTICATION_REQUIRED).
  - `account.getQuota {}` needs no session and works right after `connect`: `{quotaSnapshots: {chat, completions, premium_interactions: {isUnlimitedEntitlement, entitlementRequests, usedRequests, remainingPercentage, resetDate?, hasQuota, overage, usageAllowedWithExhaustedQuota, overageAllowedWithExhaustedQuota, tokenBasedBilling}}}`. The captured account: chat 200 entitled, 7 used, 96.5% remaining, reset 2027-01-01; completions 2000, 0 used; premium interactions entitlement 0, `hasQuota` false (token-based billing). `resetDate` is absent on some snapshots.
  - Also there: `status.get`, `auth.getStatus {isAuthenticated, authType, host, login}` (not used: the login is personal data Brindle doesn't need).
- **Records on file:** `agents-usage-copilot` decision 9 rejected GitHub's undocumented `copilot_internal/user` with a stored token, and calling any endpoint with another app's credential; D9.4 keeps that. Copilot premium requests reset monthly, on the 1st at 00:00 UTC (GitHub's billing docs).
- **From the other changes:** the quota model and `QUOTA_READ` (`agents-quota-status`), the reader floor, `QUOTA_READ.session`/`readers`, `UsageLimits.failed`, the zone's ask when shown and the Usage section's readers (`agents-usage-antigravity`). The platform has `sys::random_u64()` on both platforms (used for the core's ids).

## Goals / Non-Goals

**Goals:**

- Copilot's monthly entitlements, as its own CLI reports them, on the agent's host, with Copilot's own login and no request billed.
- The short-lived server reachable only by this read: a random token, the loopback address, a few seconds, stopped whole.
- Every failure a value, shown on its profile.

**Non-Goals:**

- `copilot_internal/user` or any GitHub endpoint with a stored token (D9.4).
- GitHub's billing REST API with a personal access token (D9.4: only if the user asks later).
- Keeping one Copilot server running per host (D9.6's alternative): a long-lived listener for a once-a-minute read isn't worth its exposure.
- AI credits: unchanged (`agents-usage-copilot`'s sums of the event log).

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `QuotaSource::CopilotCli` (declared by `agents-quota-status`, not added here) | shared type | `brindle-transcript`, `transcript/src/quota.rs` |
| `reader_of(program)`, the token's text, the port line, the framing codec (`encode`, `Frames`), the two requests, the answers' decoders, `CopilotRead`, the snapshot | pure (`fcis R1`; `railway R5`) | `brindle-remote-agent`, `remote-agent/src/usage/copilot_quota.rs` (new, `PURE_MODULES`) |
| `start_reader(program, args, env) -> ReaderChild` (no window, stdin null, own process group or job), `ReaderChild::kill_tree` | platform seam (`ports R4`, `R5`) | `remote-agent/src/server/platform/{unix,windows}/` |
| The reader worker: start, read the port, connect, ask, stop | server role worker (`process R8`) | `remote-agent/src/server/core/usage.rs`, on `agents-git-status`'s child-process places (`ChildPlaces`) |
| The floor, joining, keeping reads and failures | as `agents-usage-antigravity` | `usage/readers.rs`, `server/core/usage.rs` |
| Copilot pools' scope and names; the section's request counts | GPUI-free model | `src/agent/model/quota.rs`, `src/settings_dialog/usage_model.rs` |

## Decisions

### 1. Which profile, which program

`reader_of(program)` is pure: a program whose file name, case aside and with `.exe` or `.cmd` dropped, is `copilot`. As for Antigravity, the client names Copilot profiles in the Usage section's `readers`, a zone names its session, and the core applies `reader_of` again to what it runs. The command is that program with `--headless --port 0`, the profile's environment over the core's with `COPILOT_CONNECTION_TOKEN` set last (a profile's own value of it is replaced), in the user's home.

### 2. The read, step by step (D9.6; `process R8`)

On a worker on `agents-git-status`'s child-process places as a usage reader (`ChildPlaces`, its decision 2: never the finder's places, at most one usage reader at once, the combined worst case stated there), under `catch_unwind`, with one deadline `COPILOT_TIME` (15 s) from the start:

1. **Token:** 32 hex digits from two `random_u64()` calls; no random source is `Failed("no random source on this host")`, and nothing is started.
2. **Start:** `start_reader` (decision 4). `NotFound` if the program can't be started.
3. **Port:** read stdout and stderr line by line, at most `MAX_ANNOUNCE` (64 KiB) together, until a line matches `CLI server listening on port <P>` with P in 1–65535 (`parse_port`, pure). The CLI exiting first is `NoServer { reason }`, the reason its last `Error:` line or its exit code.
4. **Connect:** TCP to `127.0.0.1:P`, else `[::1]:P`; never any other address, whatever the line says. Refused or unreachable is `NoServer`.
5. **`connect`:** `{"jsonrpc":"2.0","id":1,"method":"connect","params":{"token":T}}`, framed; the answer `ok: true` goes on; an error `-32001` or `ok` not true is `Refused`.
6. **`account.getQuota`:** id 2, params `{}`; the result decoded (decision 3); an error answer is `Failed { code, message }`.
7. **Stop:** always, on every path including a panic caught by the worker: close the socket, `kill_tree`, reap. The deadline passing at any step is `TimedOut(stage)`.

Messages from the server that answer neither id (notifications, its own requests) are read and skipped, within the frame bounds; Brindle answers none of them, since the read ends within seconds. `process-architecture.md`'s R8 gains this kind: its deadline, its read bounds, the child it starts and stops, and the loopback socket it opens.

### 3. The codec and decoder (`railway R1`, `R5`; `types R1`, `R5`)

```rust
pub fn encode(id: u64, method: &str, params: Value) -> Vec<u8>;   // "Content-Length: N\r\n\r\n" + JSON
pub struct Frames { buf: Vec<u8> }                                // incremental
impl Frames { pub fn push(&mut self, bytes: &[u8]) -> Vec<Result<Value, FrameError>>; }
pub enum FrameError { HeaderTooLong, NoLength, BadLength, TooLarge(usize), NotJson }
pub enum Stage { Starting, Connecting, Asking }
pub enum CopilotRead {
    Read(QuotaSnapshot),
    NotFound,
    NoServer { reason: String },
    Refused,
    Failed { code: Option<i64>, message: String },
    TimedOut(Stage),
    Unreadable(String),
}
pub fn quota_snapshot(result: &Value) -> Result<QuotaSnapshot, String>;
```

- **Framing:** headers end at `\r\n\r\n` within `MAX_HEADER` (8 KiB); `Content-Length` is required (case-insensitive), other headers ignored; a body past `MAX_FRAME` (1 MiB) is `TooLarge` and ends the read as `Unreadable`. Split and joined frames across any byte boundary decode the same.
- **Snapshots to pools:** one pool per key of `quotaSnapshots`, id the key, label `Premium requests` for `premium_interactions`, `Chat`, `Completions`, else the key; `QuotaSource::CopilotCli`.
  - `hasQuota` false: state `Unavailable`, no meters, `description` "billed by tokens" when `tokenBasedBilling` is true.
  - `isUnlimitedEntitlement` true: state `Available`, one meter with no share, `amounts { used: usedRequests, limit: None, unit: Requests }`, `extra.unlimited = true`.
  - Otherwise one meter `monthly`: `WindowLength::Months(1)`; used = `100 − remainingPercentage`, in tenths, clamped (`Share::of_remaining`, as Antigravity's); `amounts { used: usedRequests, limit: entitlementRequests, unit: Requests }`; `resetDate` as a date (midnight UTC) or an RFC 3339 time, absent → none; status `Exceeded` when `remainingPercentage` ≤ 0, else `Unstated`; state `Exhausted` when exceeded and `usageAllowedWithExhaustedQuota` is false, else `Available`.
  - `overage`, `overageAllowedWithExhaustedQuota`, `usageAllowedWithExhaustedQuota` and unknown keys go to the meter's `extra`, as sent.
- A snapshot that isn't an object is left out and counted; no input panics.

Unit-tested on fixtures derived from the capture (the `connect` answer, the `getQuota` answer with its three snapshots, the `-32001` error, the port line) plus frames split at every byte, a missing length, a 2 MiB body, a `resetDate` absent and as a time, `remainingPercentage` 120 and −5, an unknown snapshot key; and a fuzz test of `Frames` and the decoder.

### 4. The child's seam (`ports R4`, `R5`, `R9`)

`start_reader(program, args, env) -> io::Result<ReaderChild>` starts the program with stdin null and stdout and stderr piped, with no console window on Windows. On Unix it is put in its own process group (`setpgid`), and `kill_tree` signals the group (`SIGKILL`) and reaps. On Windows it is put in a job object with kill-on-close, and `kill_tree` terminates the job, so a `copilot.cmd` shim's Node child goes too. `ReaderChild::lines(deadline, cap)` yields lines from both pipes. `agents-git-status`'s `run_bounded` doesn't fit: it waits for the exit, and this child must be talked to while it runs; the two items share the platform's spawn helper and its `kill_tree` (`agents-git-status` decision 2 puts `run_bounded`'s child in a process group or job too). Tested on both platforms (CI's Linux and Windows jobs): a child that starts a grandchild is stopped with it; a line past the cap; a deadline.

### 5. The token stays private (spec "The Copilot reader's token stays private")

The token lives in the worker's stack and the child's environment only. It is never in a log line, an error, the dump, the ledger, a checkpoint or a message: every text leaving the worker (a stderr line, a failure's reason) passes `scrub(text, token)`, which replaces each occurrence with `…`. On Unix the child's environment is readable only by the same user (`/proc/<pid>/environ` is the owner's); the server listens only while the read runs, a few seconds. The port line is the only stdout kept.

### 6. Where the read goes, and when

As `agents-usage-antigravity` decisions 4 and 5: the floor (one read per profile per minute), the zone's ask when shown and at a shown turn's end, the Usage section's `readers`, a `Read` kept per `(profile, agent)` in the ledger and on the profile's conversations, a failure kept in memory and answered as `failed`.

### 7. The zone and the section (D9.5)

`scope_of` gives every `CopilotCli` pool `PoolScope::Plan`: Copilot's entitlements are account-wide, not per model. In the zone a Copilot pool's window reads the pool's label in place of `Month` (`Chat 3% · resets 14d`), since every Copilot window is monthly; a pool without a share (unlimited) or without meters (unavailable) shows nothing there. The existing `Cost` row (AI credits) is unchanged. The section shows every pool with its amounts: `7 / 200 requests`, `0 requests · unlimited`, `unavailable · billed by tokens`.

### 8. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

A read in flight when the core restarts or steps down is dropped; its child is killed with the worker's deadline, and on a core crash by the process group or job (the job's last handle closing on Windows; on Unix the group is signalled by the next core only if it was recorded, so a crash mid-read can leave a Copilot server running until its own idle exit: Risks). Reads persist in the ledger and the conversations' checkpoints; failures and floors don't.

### 9. The wire

Nothing beyond `agents-usage-antigravity`'s amendments: a Copilot reader is named the same way, and its outcome travels as a snapshot or a `failed` entry. `QuotaSource::CopilotCli` is not a new value: `agents-quota-status` declares it with `AgyCli` and an `Other(String)`, so every client that reads `details.quota` decodes it (spec `agent-sessions` "Transcript event forms are fixed for each protocol version").

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| A Copilot pool's window in the Context card | AI Elements Context, https://ai-sdk.dev/elements/components/context, `ContextUsage`'s limit sections | approved gap G10, unchanged: new values |
| A Copilot pool in the Usage section (share, requests, reset, unlimited, unavailable) | Item with Progress, as `agents-quota-status`; Item description for the requests and states | none |
| A failed read | Alert inside the profile's ItemGroup, as `agents-usage-antigravity` | none |

No new gap.

## Risks / Trade-offs

- [The SDK's server protocol is in public preview and may change] → fixtures per version; `protocolVersion` from `connect` kept in the snapshot's `extra`; a change shows as `Unreadable` with the reason, never a panic.
- [A Node start per read, a few seconds] → once a minute per profile at most, only on asks.
- [A core crash mid-read leaves a Copilot server listening] → it is token-guarded and on loopback; Windows' job closes with the core; on Unix the next read's group kill can't reach it. Recorded rather than solved; the alternative (a pid file) adds state for a rare case.
- [Port announced on a non-loopback interface] → Brindle connects only to `127.0.0.1` or `::1`, whatever the line says.
- [`copilot` on `PATH` is a different program] → the profile's own program is run, as the profile itself runs it.

## Migration Plan

Nothing migrates. Older cores ignore Copilot readers; older clients never name them.

## Open Questions

- Whether to read `auth.getStatus`'s `authType` for `agents-billing-plan`'s plan label (without `login`): deferred to that change.
- A personal-token route through GitHub's billing API for accounts where the CLI isn't installed on the agent's host (D9.4): only on the user's request.
