# Design

## Context

See proposal.md, "Why", for the problem. This section records what the code on `main` (`ca2bc59a`, after PR #280) does, because it differs from how the problem was first described.

### What the code does today

- **When.** `policy::agent_checkpoint_due(at, since)` checkpoints an agent session at every reducer `Moment`, at a step-down, at a detach, and otherwise once `since`, the stdout fed since the last checkpoint, passes `CHECKPOINT_AFTER` (512 KiB, `core/sessions.rs`). A long line in 64 KiB reads is checkpointed about every 576 KiB: 14 times for 8 MiB.
- **What a record holds.** Checkpoint format 2 (`acp/checkpoint/mod.rs`) is a header (`BACP`, format 2), a base record `B`, and segment records `S`. Each record is its kind, its sequence number, its JSON state, and then the partial line's length and bytes. The state's `lines` object holds the partial's kind and `covers`. Since PR #280 it also holds an over-long line's length and `scan` (the bounded state that finds its top-level `id` and `method`, at most `MAX_ID_LEN` + `MAX_METHOD` + 64 escaped), with no bytes.
- **The partial line is already a delta.** Since `agents-checkpoint-deltas` (decision 3), `encode_segment` writes `lines.from` and only the bytes past those already stored. It does this when the partial is the line the last record collected, in the same agent process (`tool_epoch`), starting at the same offset, and grown. `Written.line` (`LineMark { epoch, start, len }`) is what the core keeps to tell. `decode` joins the deltas and refuses a gap (`Unreadable::PartialGap`). A base always writes the partial whole. The real-role test `a_core_killed_while_a_long_line_arrives_applies_the_line_once` (`tests/agents/checkpoint_deltas.rs`) pins this, and the existing spec scenario "A long line arriving in pieces" states it.
- **How a due checkpoint is written.** In `agent_checkpoint_form(stored, at, segment_len, trimmed, holder)` (`core/policy.rs`), the checkpoint is written whole (`CHECKPOINT_BEGIN`) when any of these hold, and appended (`CHECKPOINT_APPEND`) otherwise:
  - `Stored` is `Unknown`. That is the case after an adoption, a core restart, `Agent::restarted`, a fault (`agent_faulted`), or a holder `ERROR` naming the session (`Agent::forget_stored`).
  - It is a step-down.
  - A `Trimmed` event is unsaved.
  - The holder is `Adoption::Drain`, of another build.
  - `appended + segment_len > base`: the segments would outgrow the base.
  - `base + appended + segment_len > MAX_CHECKPOINT_LEN` (96 MiB).
  - No segment was encoded.
- **The holder** (`server/holder.rs`, `holder/policy.rs`) refuses an append below H1 3 (`append_open_refusal`) and an append onto an empty checkpoint or past 96 MiB (`append_refusal`). Otherwise, on `CHECKPOINT_END`, it extends the stored bytes and covers its tail. It keeps `TAIL_LIMIT` (1 MiB) of tail past the stored checkpoint. Past that, the oldest bytes go and the session is marked `truncated`.

### Where a long line still costs more than its length

1. **The size rule.** The line's bytes in the segments count as growth over the base. With a small base, the line forces whole checkpoints, and each one rewrites the line so far: at 0.6, 1.7, and 3.9 MiB. With a 20 KiB base and 64 KiB reads, an 8 MiB line costs about 12.4 MiB, about 1.5 times its length. The cost is bounded, but each whole checkpoint is a multi-MiB blob queued on the holder connection behind the others. That is the lag seen in #280's CI. The existing kill test avoids the rule on purpose: it builds a 5 MiB log first, "so the line's checkpoints are appended to it".
2. **The build rule.** Every checkpoint sent to a holder of another build is whole. `Adoption::Drain` holders keep their sessions until those sessions end (`process R12`). So after every upgrade, each running agent session is checkpointed whole, the log included, for the rest of its life. For an 8 MiB line, the 14 checkpoints carry about 60 MiB of line bytes plus 14 copies of the log. This cost grows with the square of the line's length. It is the case the problem statement's "about 16 checkpoints and 68 MB" describes. The rule exists only because a pre-release H1 3 holder might lack `CHECKPOINT_APPEND` (`agents-log-paging` design, decision 10 and "Decisions made in the design", 2).
3. **One whole checkpoint per adoption, restart, step-down, fault, holder error, or trim.** Each one rewrites the line so far once. This cost is bounded: one copy of at most 8 MiB each time.

The user's decision (option 1: append the line's new bytes with `CHECKPOINT_APPEND`, and keep the 1 MiB tail) is already how a segment is written. This change makes it hold in cases 1 and 2. It leaves case 3 as it is, since each of those is a single bounded copy.

## Goals / Non-Goals

**Goals:**
- While a line arrives, the bytes sent to the holder are linear in the line's length: each byte once, plus at most one copy of the bytes so far for each event in case 3.
- The holder's memory bound (96 MiB stored, 1 MiB tail), the core's memory (no copy of the line beyond the `Lines` partial), crash recovery, and adoption all stay as they are.
- No change to H1, the checkpoint format, the client protocol, the holder, or Brindle.

**Non-Goals:**
- Fewer checkpoints during a line, or a larger tail (rejected by the user).
- Avoiding the one whole checkpoint after an adoption or restart (decision 7).
- Per-record savings on the small fields written whole in every segment (decision 6).
- The shared-process connection checkpoint (`BACN`), which belongs to `agents-shared-process` (see "How this meets agents-shared-process").

## Layer map

| Part | Layer | Crate and file |
| --- | --- | --- |
| What a segment wrote of the partial line (`LineWritten`) | pure | `brindle-remote-agent`, `acp/checkpoint/mod.rs` (in `PURE_MODULES`) |
| The size rule with the live line, `Stored::Known.live`, `HolderAppends`, `holder_appends` | pure | `brindle-remote-agent`, `server/core/policy.rs` (in `PURE_MODULES`) |
| Passing the segment's line and the holder's H1 version in; the log line | shell (the core's loop handler) | `brindle-remote-agent`, `server/core/agents.rs` |
| The holder | unchanged | `server/holder.rs`, `holder/policy.rs` |

Every decision is a pure function of values the shell already has (`fcis R1`, `R9`). The shell reads the holder's negotiated version (`Holder::protocol()`) and the encoded segment, calls the policy, and applies the result. No new `cfg` is added (`ports R4`), and no crate reference changes (`ports R1`–`R3`). `brindle-remote-protocol`, `brindle-transcript`, `brindle-ui`, and the app are untouched.

## Decisions

### 1. A segment says what it wrote of the partial line (`types R1`, `R10`)

```rust
// acp/checkpoint/mod.rs
/// What one segment wrote of the partial line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineWritten {
    /// No collected partial: none, an over-long line's scan, or resyncing.
    None,
    /// The partial from its first byte (`from` left out): a new line, a new
    /// process, or a line that didn't continue the last record's.
    Whole { len: u64 },
    /// Only the bytes past those already stored (`lines.from` > 0).
    Continued { added: u64 },
}

pub struct Segment { pub bytes: Vec<u8>, pub changes: WrittenChanges, pub line: LineWritten }
```

`encode_segment` sets `line` from what it already computes: `line_mark(session)`, `line_from(line, last.line)`, and the partial's length. `Some(mark)` with `from > 0` gives `Continued { added: len - from }`. `Some(mark)` with `from == 0` gives `Whole { len }`. `None` gives `None`. The record's bytes are unchanged.

`LineWritten` rules out a segment that claims bytes of a continued line without a stored line under it. Only `encode_segment` builds one, from the `Written` it was given.

### 2. The size rule counts the live line beside the base (`fcis R1`, `types R10`, `R11`)

`Stored::Known` gains `live: u64`: the bytes of the line still collecting that the segments hold. It is not counted in the base. Only `Stored::whole` and `Stored::appended` build `Known`, and they keep `live <= appended`:

```rust
pub(super) enum Stored {
    Unknown,
    Known { base: u64, appended: u64, live: u64, seq: u32, written: Written },
}
/// What `agent_checkpoint_form` reads of an encoded segment.
pub(super) struct SegmentSize { pub(super) len: u64, pub(super) line: LineWritten }

impl Stored {
    pub(super) fn whole(len: u64, written: Written) -> Self;          // live: 0 (the base holds the partial)
    pub(super) fn appended(self, segment: SegmentSize, changes: WrittenChanges) -> Self;
}

/// The live line's bytes after appending a segment that wrote `line`.
pub(super) fn live_after(live: u64, line: LineWritten) -> u64 {
    match line {
        LineWritten::None => 0,
        LineWritten::Whole { len } => len,
        LineWritten::Continued { added } => live.saturating_add(added),
    }
}
```

`agent_checkpoint_form(stored, at, segment: Option<SegmentSize>, trimmed, holder)` appends when `agent_appendable` holds and both of these hold, and writes whole otherwise:

- `overhead' <= base + live'`, where `live' = live_after(live, segment.line)`, `appended' = appended + segment.len`, and `overhead' = appended' - live'`;
- `base + appended' <= MAX_CHECKPOINT_LEN` (as today).

What this keeps true:
- **The stored chain stays at most about twice a whole checkpoint.** `base + live` is about what a whole checkpoint written now would hold: the base's state, plus the line's bytes that the segments hold. The rule keeps `base + appended' <= 2 × (base + live')`. That is the old "segments no larger than the base" with the live line moved to the base's side. The 96 MiB check still bounds the chain absolutely.
- **A line never makes a checkpoint whole by its own length.** Each 512 KiB step adds about 512 KiB to `live` and about 1 KiB of other fields to the overhead, so the budget grows faster than the overhead.
- **Dead line bytes are compacted.** When the line ends, passes `MAX_LINE`, or its process is replaced, the next segment writes `None` or a new `Whole`, `live'` drops, and the old line's stored bytes become overhead. The next checkpoint after that is whole once the overhead passes `base + live`. A base holding a partial that later ends keeps those bytes until the next whole checkpoint. That is at most `MAX_LINE` + 1, inside the same 2× bound.

**The cost, stated as the test pins it.** Suppose a line of length L arrives under a stored base, and none of decision 7's events happens. Then the bytes sent while it arrives are at most L, plus the merged events of those steps, plus `RECORD_ALLOWANCE` for each record. If such an event happens, it adds one whole checkpoint of at most the base's state plus the line so far.

### 3. Holders of another build are appended to (`process R1`, `R12`)

`agent_appendable(stored, at, trimmed, holder: HolderAppends)` replaces its `Adoption` parameter:

```rust
pub(super) enum HolderAppends {
    /// It negotiated H1 3 (`APPEND_PROTOCOL`), which has `CHECKPOINT_APPEND`.
    Takes,
    /// It hasn't welcomed the core, or negotiated below H1 3.
    WholeOnly,
}
pub(super) const APPEND_PROTOCOL: u32 = 3; // the holder's `holder::policy::APPEND_PROTOCOL`, the same number
pub(super) fn holder_appends(protocol: Option<u32>) -> HolderAppends;
```

The shell passes `Holder::protocol()`. A holder that hasn't welcomed the core is still `WholeOnly`, keeping `agents-log-paging` decision 26. An agent session lives only on a holder that negotiated H1 3 (`placement`, `PIPES_PROTOCOL`, and `holder::policy::shown`), so `WholeOnly` for a welcomed holder is a guard, not a path. `Adoption` keeps its other uses: draining, placement, and `SERVER_STATUS`.

Every build that can speak H1 3 to a core has `CHECKPOINT_APPEND`, because H1 3 is unreleased and was amended in place to carry it (`agents-log-paging`). The only exception is a development holder built before that change (before 2026-11-26) and still running. See Risks.

A draining holder still takes no new sessions and still exits after its last one (`process R12`). Appends change only the bytes it stores. It parses none of them (`process R1`).

### 4. No wire or format change (`process R4`–`R6`, `R15`)

- **H1 3:** unchanged. `CHECKPOINT_APPEND`, its refusals, and adoption's single blob are as `agents-log-paging` defined them. The fixtures `holder-checkpoint-append` and `holder-checkpoint-append-refused` and the sliced-frame equality test pin them, and no fixture changes. A `WELCOME` field was considered and rejected (overnight decision 5). (Amended after review: `CHECKPOINT_END`'s `covers` became an offset, and a failed checkpoint refuses the session's appends until a whole one, decision 26.)
- **Checkpoint format 2:** unchanged. `lines.from`, the deltas, and `PartialGap` are `agents-checkpoint-deltas`' decision 3. The pinned base and the pinned delta chain (`PINNED` and the chain test in `checkpoint/mod.rs`) don't change. This change only decides when a record is a segment, not what a segment is.
- **`LARGEST_CHECKPOINT` and `STATE_PARTS`:** unchanged. A whole checkpoint holds what it held: the partial whole, at most `MAX_LINE` + 1, or the scan, counted in `STATE_PARTS`. The `const` assertions (`LARGEST_CHECKPOINT <= MAX_CHECKPOINT_LEN`, `STATE_PARTS == 3_227_226`) and `the_children_fit_the_checkpoint_headroom_the_design_states` hold as they are. A chain can be longer than a whole checkpoint, as it can today. `agent_checkpoint_form`'s 96 MiB check bounds it, and the holder's `append_refusal` enforces the same limit.
- **The scan's field:** written whole in every record, as now. It is under 64 KiB, so `agents-checkpoint-deltas` decision 4's rule writes it whole. A segment with `"partial": "too_long"` reports `LineWritten::None`.
- **Client protocol 4 and Brindle:** untouched.

### 5. What survives what (`process R1`–`R3`, `R12`)

| Event | What happens |
| --- | --- |
| core crash or SIGKILL mid-line | The holder stores the base and the segments it accepted, the line's bytes once across them. The next core decodes the chain and joins the partial (`decode`, unchanged), then feeds the tail. The tail is under 1 MiB, since a checkpoint covered it every 512 KiB. `Stored`, with `live` in it, was in the dead core's memory, so the new core starts at `Unknown` and its first checkpoint is whole: one copy of the line so far. Then it appends again. |
| upgrade (`STEP_DOWN`) mid-line | The old core writes every agent checkpoint whole, the line so far included. The new core adopts the old-build holder (`Drain`) and writes its first checkpoint whole (`Unknown`). From then on it appends to that holder. That is new: before this change, every later checkpoint on it was whole. |
| a holder `ERROR` naming the session, or a fault | `Agent::forget_stored`: `Unknown`, so the next checkpoint is whole. Unchanged. |
| the agent restarted (`Agent::restarted`) | `Unknown`. Its first checkpoint is whole, with the new `tool_epoch` and no `LineMark`. Unchanged. |
| the line passes `MAX_LINE` | The next segment writes the scan, with no bytes, and `LineWritten::None`. `live` becomes 0, and the 8 MiB already stored becomes overhead. With a small base, the next checkpoint is whole and small, since a whole checkpoint holds only the scan. |
| Brindle crash or quit | Nothing on the server changes. |
| holder crash | Unchanged (`agents-session-recovery`): an agent that can continue is kept as lost with its holder, its log in the core. |
| an older core adopting a holder this core appended to | It reads format 2 chains (every core since `agents-checkpoint-deltas` does). An older core with the build rule writes whole checkpoints to it, which is safe. |

`process R2`: `live` is kept in the core's memory only. A core restart loses it and loses nothing, since the next checkpoint is whole and resets it.

### 6. Failures and where they show (`railway R1`, `R5`, `R6`)

Nothing new can fail. A refused append is today's: an `ERROR` naming the session, `forget_stored`, and the next checkpoint whole. A chain the next core can't read is adopted as "the conversation could not be restored: …" on that session's zone, as today. The new types add no failure path. `live_after` saturates, and `Stored::appended` on `Unknown` stays `Unknown`. A `match` on `LineWritten`, `HolderAppends`, or `Partial` names every variant (`railway R3`, `types R2`).

### 7. Tests, by layer (`testing R1`, `R7`, `R8`, `R13`, `R17`)

- **Pure, `checkpoint/mod.rs`:** `encode_segment` reports `None`, `Whole { len }`, and `Continued { added }` for each case of `line_from`. In a random-steps run driven by the size rule, the sum of `added` and `len` matches the bytes the records carry.
- **Pure, `core/policy.rs`:** a table test of `agent_checkpoint_form` with `live` (a continued line under a tiny base appends; the same bytes as events write whole; `None` after a long line makes its bytes count; the 96 MiB check still binds), and `holder_appends`. These go through the existing `Checkpointing` harness:
  - an 8 MiB line in 64 KiB reads under a base of a few KiB: no whole checkpoint, and bytes written ≤ `MAX_LINE` + `RECORD_ALLOWANCE` × records + merged events;
  - the line then ending, small events following, and a whole checkpoint coming once the overhead passes the base;
  - a line past `MAX_LINE`;
  - a trim mid-line: one whole checkpoint, then appends;
  - a seeded property run (`XorShift`) of random line lengths, reads, moments, events, line ends, and adoptions (`Stored::Unknown`). After every checkpoint it checks: the blob decodes to the live session; `base + appended <= 2 × (base + live) + one segment` or the checkpoint was whole; `live <= appended`; and, with no case-3 event since the base, the line's bytes in the records equal the line's bytes so far.
- **Real role, `tests/agents/checkpoint_deltas.rs`, with the fake ACP agent (`send-part`):**
  - an 8 MiB line in a new session: the logged checkpoints while it arrives are all appended, and their summed lengths are under the line's length plus 1 MiB;
  - a SIGKILL after at least four parts in a new session (no 5 MiB log first): the stored blob is one `B` and `S` records whose partials join to the line's first bytes; the next core's checkpoints after its first are appended; the line is applied once.
- **Real role, `tests/upgrade.rs`:**
  - a step-down part-way through an 8 MiB line on an other-build holder (`other_build_copy`, both platforms): the new core's first checkpoint is whole and the rest are appended; its summed lengths are under its first plus the rest of the line plus 1 MiB; the line is applied once;
  - `a_draining_holder_of_another_build_is_sent_only_whole_agent_checkpoints` becomes `…_is_sent_appended_agent_checkpoints_after_the_first`, its stored records a `B` and `S`s.
- **Observation:** the core's checkpoint log line, which the tests already parse (`session {id}: checkpointed with {held} bytes of a line still arriving`), gains `: {whole|appended} of {len} bytes`. The over-long variant gets the same. The prefix is unchanged, so `held_line_checkpoints` and the #280 test read as before.
- **Perf (`testing R14`):** `agent-tool-heavy` already sends an 8 MiB line in 64 KiB pieces. Its numbers, before and after, go into "As built". It reports and never passes or fails.
- **Fixtures:** none change (decision 4). The H1 transcripts and the pinned checkpoints are re-run to show it.

### How this meets agents-shared-process

`agents-shared-process` (designed, being built on another branch) adds a per-process connection checkpoint, `BACN` format 1, always whole and small, and member records. This change doesn't depend on it. The two meet in three places:

- **Member records.** A member's lines are whole (its decision: the shell feeds each routed line as `Input::Stdout(line + b"\n")`), so a member's `Lines` never collects, every segment reports `LineWritten::None`, and its `live` stays 0. This change's size rule then reduces to today's for members, with nothing to merge.
- **The process's partial line.** In that design as written, the process's `covers` drops only up to the lowest member `stream`, which is always a line's end. So while a long line arrives on a shared process, nothing checkpoints its bytes, and the holder's 1 MiB tail is the only place they live. A line over about 1 MiB truncates the tail, and a core restart then steps the members `OutputLost`. This is the problem this change solves for a solo session, in the place where the user rejected growing the tail. The fix there follows this design: the connection checkpoint carries the collecting line as a delta, in a record appended with `CHECKPOINT_APPEND` and accounted with this change's `live`, instead of staying always whole. Whichever of the two lands second should reconcile them. If `agents-shared-process` lands first without it, its follow-up gets a proposal-only change.
- **As built.** `agents-shared-process` landed first, and this change carries the connection checkpoint's line as appended segments (decisions 18–21), so no follow-up is needed.
- **Merge points.** Both changes edit `agent_checkpoint_form`'s call site in `core/agents.rs` and the `Checkpointing` harness. The signatures here (`SegmentSize`, `HolderAppends`) take values the member path also has.

## Risks / Trade-offs

- **A development holder from before `agents-log-paging` (before 2026-11-26), still running with an agent session, gets an append it can't decode.** It answers an `ERROR` with no session, then `ERROR`s naming the session for the chunks and the end. The core forgets what is stored and writes whole next. But the failed append's `covers` never reached the holder, so the next whole checkpoint covers less tail than it should. A later adoption could then feed some bytes twice. → Development builds only. Released H1 3 holders all have `CHECKPOINT_APPEND`, and per the project's rule, unreleased protocols aren't binding. Such a holder is three weeks old and still holding an agent. Ending those agent sessions before installing this build avoids it. Rejected alternative: overnight decision 5.
- **Dead line bytes in a base.** A whole checkpoint written mid-line holds the partial. If the line then ends, those bytes stay in the base until the next whole checkpoint, and they also raise the budget for segments. → At most `MAX_LINE` + 1, within the same 2× bound and the 96 MiB check.
- **Appending to old-build holders widens appends beyond long lines.** Every checkpoint of a session on a draining holder now appends, not just a long line's. → This is `agents-log-paging`'s intended behaviour, held back only by the pre-release concern above. The real-role draining test and the upgrade-mid-line test cover it on both platforms.
- **The terminal-server scenario keeps its old name until archive.** A modified block can't drop a scenario. → The archive step renames it (tasks.md, "Workflow follow-up").

## Migration Plan

Nothing to migrate: no stored format, wire message, or config changes. A core with this change appends to holders of any build that negotiated H1 3. Rollback to a build before it restores the build rule (whole checkpoints to other builds), and reads every chain this core wrote.

## Decisions made overnight (2026-12-15)

The user chose option 1 (append the partial line's new bytes with `CHECKPOINT_APPEND`; don't grow the tail to about 9 MiB) and asked for every other decision to be made and logged for review. Each entry gives the choice, the alternatives, and the reason.

1. **What option 1 means here, given segments already carry only the line's new bytes.**
   - *Chosen:* make the existing delta hold in the two cases where whole checkpoints still rewrite the line: the size rule (decision 2) and the build rule (decision 3).
   - *Alternatives:* (a) do nothing, since the delta exists; (b) a new record kind carrying only line bytes.
   - *Why:* (a) leaves the 1.5× rewrites behind the CI lag, and the quadratic cost on every session after an upgrade. (b) adds a decoder path and fixtures for no gain over the existing `lines.from` delta.
2. **The size rule's formula: `appended' − live' <= base + live'`.**
   - *Chosen:* the live line counts on the base's side.
   - *Alternatives:* (a) take the line out of the segments only, `appended' − live' <= base`; (b) a floor such as `max(base, 1 MiB)`; (c) leave the size rule alone and skip it while a line collects.
   - *Why:* (a) still forces a whole checkpoint mid-line under a tiny base, once a dozen records of always-whole fields pass it. (b) is an arbitrary constant that changes small sessions' compaction too. (c) never compacts dead bytes left by lines that ended. The chosen form keeps the existing "at most twice a whole checkpoint" bound, with the live line inside the whole checkpoint.
3. **When the stored line bytes stop being live.**
   - *Chosen:* at the first segment that doesn't continue the line (it ended, it passed `MAX_LINE`, a new process, a new line). From then they count as overhead.
   - *Alternatives:* (a) keep them live until the next whole checkpoint; (b) compact at once when the line ends.
   - *Why:* (a) lets dead bytes ride without bound across later lines. (b) forces a whole checkpoint after every long line even under a large base. The size rule already decides when that is worth it.
4. **Where `live` is kept.**
   - *Chosen:* on `Stored::Known`, fed by `LineWritten` from the segment.
   - *Alternatives:* (a) derive it from `Written.line` (`LineMark.len`); (b) keep it in `Written`.
   - *Why:* (a) counts the base's part of the line as well, so it would need a second number anyway. (b) puts a holder-accounting fact in the encoder's record-content type. `Stored` already owns `base` and `appended`.
5. **Appends to a holder of another build: allowed when it negotiated H1 3.**
   - *Chosen:* negotiated H1 3 is enough.
   - *Alternatives:* (a) keep the build rule; (b) a `WELCOME` field `appends: true`, sent by holders from this build on; (c) send appends and fall back on an `ERROR`.
   - *Why:* (a) leaves every session after an upgrade with whole checkpoints for life, about 60 MiB per 8 MiB line plus a log copy per checkpoint. That case is the problem statement's "68 MB", and the user asked for an upgrade-mid-line test. (b) is exact for pre-log-paging development holders, but it adds a permanent field that no release can send as `false` (`types R12`) and duplicates what the negotiated version says. The project's rule is that unreleased protocols aren't binding, and nothing reads development-build state. (c) loses a checkpoint's `covers` on every refusal (Risks).
6. **The small fields stay whole in every segment.**
   - *Chosen:* no change. The notes' phrase "the rest of the state written only when it changes" already holds for every large field (`methods`, `outputs`, `dismissed`, the anchors). The rest are under 64 KiB by `agents-checkpoint-deltas` decision 4's rule, about 1 KiB a record in practice.
   - *Alternatives:* patch every field.
   - *Why:* it saves about 1 KiB per 512 KiB of line (0.2%), at the cost of a decode path per field.
7. **The first checkpoint after an adoption, restart, fault, or holder error stays whole.**
   - *Chosen:* `Stored::Unknown`, as today.
   - *Alternatives:* rebuild `Stored::Known` and `Written` from the adopted chain, so the next core appends at once.
   - *Why:* it is one bounded copy, at most the state plus 8 MiB. Rebuilding `Written` from a decode adds a second source of truth, which must match the stored records exactly, or the next delta is a `PartialGap` and the session is not restored.
8. **The step-down stays whole.**
   - *Chosen:* as today.
   - *Alternatives:* append at the step-down.
   - *Why:* the next core starts at `Unknown` whatever the old one wrote, and a compact base makes its adoption cheaper. It is one copy per upgrade.
9. **`CHECKPOINT_AFTER` (512 KiB) and `TAIL_LIMIT` (1 MiB) are unchanged.**
   - *Chosen:* as today.
   - *Alternatives:* none beyond the user's rejected option.
   - *Why:* the user's decision. The tail must cover the bytes between two checkpoints.
10. **No change to H1, checkpoint format 2, `LARGEST_CHECKPOINT`, or `STATE_PARTS`.**
    - *Chosen:* this change only decides a record's form.
    - *Alternatives:* (a) a named bound for a chain's length beside `LARGEST_CHECKPOINT`; (b) amend H1 3 or format 2 in place for a line record.
    - *Why:* (a) is already bounded by the 96 MiB check that the policy and the holder share, and naming it adds a constant nothing reads. (b) isn't needed (decision 1).
11. **The scan is written whole in every record.**
    - *Chosen:* as #280 left it, with `LineWritten::None` for it.
    - *Alternatives:* a delta for the scan.
    - *Why:* it is under `MAX_ID_LEN` + `MAX_METHOD` + 64 escaped, far under the 64 KiB "write it whole" rule.
12. **How the real-role tests see the traffic.**
    - *Chosen:* add the record's form and length to the existing checkpoint log line, which the tests already parse, and sum it.
    - *Alternatives:* (a) a `BRINDLE_TEST_…` counter; (b) infer the traffic from the stored blob only.
    - *Why:* (a) adds a switch and a seam for one number. (b) can't see rewrites that a later whole checkpoint replaced, though the kill test also uses the blob to show the line is stored once.
13. **The traffic bounds' numbers.**
    - *Chosen:* real role, under L + 1 MiB in a new session, and under the first whole + the rest + 1 MiB after an upgrade. Pure, ≤ L + `RECORD_ALLOWANCE` × records + events, with no whole checkpoint.
    - *Alternatives:* 2 × L.
    - *Why:* today's code sends about 1.5 × L in a new session, so a 2 × bound wouldn't catch the regression this change fixes. 1 MiB covers 14 records' fields and the fake agent's events many times over (`testing R8`: the rule, not a timing).
14. **How it meets `agents-shared-process`.**
    - *Chosen:* no dependency. A note on the connection checkpoint's partial line, and a proposal-only follow-up if that change lands without it ("How this meets agents-shared-process").
    - *Alternatives:* wait for it, or design `BACN` appends here.
    - *Why:* it is being built in parallel, and its `BACN` is its own format.
15. **Spec shape.**
    - *Chosen:* two added `agent-sessions` requirements ("A line still arriving is checkpointed once", "Holders of another build are appended to"), leaving "Checkpoints append what changed" as it is, and modifying `terminal-server`'s "Protocol versions" scenario. That scenario keeps its old name, to be renamed at archive.
    - *Alternatives:* (a) modify "Checkpoints append what changed"; (b) add a scenario under a new name and drop the old one.
    - *Why:* (a) would change a description already over 500 characters, which `openspec validate --strict` rejects. Its text stays true. (b) is refused, because a modified block must keep every scenario.
16. **Order against `agents-shared-process`.**
    - *Chosen:* implementable on its own. Whichever lands second merges `main` and adapts the call site.
    - *Alternatives:* implement only after it (the earlier note).
    - *Why:* the code it touches is small and pure, and its tests stand alone. Serial landing still applies: one code PR in CI at a time.
17. **The `Adoption` type stays.**
    - *Chosen:* a new `HolderAppends` for checkpoints only.
    - *Alternatives:* reuse `Adoption` with a changed meaning.
    - *Why:* `Adoption` still decides draining, placement, and `SERVER_STATUS`, which are unchanged. Two meanings in one type is what `types R1` and `R12` warn against.

## As built

Measured on Linux (x86_64), 2026-12-16. "Before" is `58860cc4` (`main` with `agents-shared-process` archived); "after" is this branch.

- **2.3, the pure long-line test** (`checkpoints_of_a_long_line_in_a_new_session_carry_it_once`, an 8 MiB line in 64 KiB reads under a base of a few KiB): 8,261,649 bytes written in 14 records, no whole checkpoint, within the bound of 8,402,944. Run once with `live` forced to 0 (the old rule), it wrote 18,879,404 bytes, with 4 whole checkpoints while the line arrived, and failed.
- **The connection checkpoint** (decision 18; `a_connection_checkpoints_a_long_line_by_appending_its_bytes_once`, the same line on a shared process): 8,260,556 bytes in 14 records, none whole; written whole every time, as before, 61,934,430.
- **2.6:** the tool-heavy conversation and long line wrote 29,220,305 bytes for 13,072,007 added (41,430,334 before); the 64 MiB conversation wrote 191,580,972 for 67,108,864 added, with 10 whole checkpoints after trims, the same as before (it has no partial lines).
- **4.1, real role:** an 8,323,299-byte line, 14 appended checkpoints of the process's connection totalling 7,802,877 bytes while it arrived (the last one before the line ends).
- **5.3, perf `agent-tool-heavy`** (release builds, `scripts/with-xvfb`, in a `systemd-run --user` scope; reported, not passed or failed, `testing R14`): gate to shown 2,266.04 ms before, 2,272.32 ms after, 3,000 calls and an 8 MiB line each. The case times what Brindle shows, which the holder's traffic doesn't gate on this machine, so the two are the same within noise.

## Decisions made while building (2026-12-16)

The user was away; each entry gives the choice, the alternatives, and the reason, for review.

18. **`BACN`'s partial line is appended in this change.**
    - *Chosen:* carry the connection checkpoint's line in progress as a delta now, with this change's accounting, rather than as a follow-up.
    - *Alternatives:* a proposal-only follow-up change (the brief's fallback).
    - *Why:* `agents-shared-process` landed first, and every agent session is now a member of a process. A member's lines are whole (its `LineWritten` is `Whole { len: 0 }` or `None`, never `Continued`), so a long line's bytes live only in the process's `BACN`, which was written whole at every checkpoint: about 62 MB for an 8 MiB line in the pure test. Without this, the requirement "A line still arriving is checkpointed once" doesn't hold for any session. It fit cleanly: the same size rule (`chain_form`, shared with `agent_checkpoint_form`) and the same `HolderAppends`.
19. **`BACN` format 1 is amended in place, as length-framed records.**
    - *Chosen:* a header, then records of `u32` state length, state, `u32` line length, and line bytes; the first is the base, the rest segments. Each segment carries the full state (it is small) and only the line's bytes past those stored, with `lines.from` in its state; `decode` joins them, the last state winning, and a `from` that doesn't continue the line is `Unreadable::PartialGap`.
    - *Alternatives:* (a) a format 2 beside format 1; (b) a state patch per segment, as agent records have.
    - *Why:* (a) format 1 is unreleased, so the project's rule is to amend it. (b) the state is a few KiB at most, and a patch would add a decode path per field for nothing (overnight decision 6's reasoning).
20. **When the connection checkpoint is written whole.**
    - *Chosen:* when nothing stored is known (a new process, after an adoption, after a holder `ERROR` naming the process), at a step-down, when a segment is too large, when the holder's H1 version is below 3, and when the chain would outgrow the base and the line still arriving or pass 96 MiB (`policy::processes::connection_checkpoint_form`, `ConnectionStored`).
    - *Alternatives:* append at the step-down too.
    - *Why:* the same as overnight decisions 7 and 8 for agent records.
21. **A holder `ERROR` naming a process forgets its stored state** (`Core::forget_process_stored`), as one naming an agent session does, so the next connection checkpoint is whole.
22. **The real-role tests read the process's log lines and blob.** The checkpoint log lines for a held line are the process's (`agent process N: checkpointed with H bytes of a line still arriving: appended of L bytes`), so 4.1–4.3 sum those, and 4.2 reads the stored `BACN` records (the base holding no line bytes, the segments joining to the line's first bytes once) and checks that the member's records hold none. `held_line_checkpoints`, which reads the session's lines, is unchanged (3.2) and still matches the over-long and log-heavy tests.
23. **Pure-test shapes.**
    - The trim test (2.4 c) injects an `Event::Trimmed` into `unsaved`, since the harness can't reach the log's trim through a reducer step without a 16 MiB log.
    - The line-ended test (2.4 a) uses a 6 MiB base and a 1.5 MiB line. The applied line's event (its content) also counts as segment overhead, so a smaller base compacts at once and the test couldn't see the line's bytes counting as overhead.
    - The holder test (2.4 d) expects two whole checkpoints for both builds, because the line's end compacts under the test's tiny base.
24. **The draining-holder test (4.4) has a 16 KiB first reply.** With `two_turns`' tiny base, each turn's segment outgrows the base and every checkpoint is rightly whole, so the inverted test needed a base larger than a turn's segments to show appends.

## Decisions after the architecture review (2026-12-16)

25. **`BACN`'s bytes are pinned** (`process R6`): a whole checkpoint of a greeted connection with a line in progress (`PINNED`), and a base with two segments, one continuing the line and one holding a new line whole (`PINNED_CHAIN`). Each test asserts the exact encoding and that the pinned bytes decode back to the connection.
26. **`CHECKPOINT_END`'s `covers` is an offset, and a failed checkpoint blocks appends until a whole one** (`process R2`, `railway R1`; H1 3 is unreleased, so amended in place).
    - *The window:* `covers` counted the bytes since the previous checkpoint. When the holder refused a process's checkpoint (`NothingToAppendTo`, `PastLimit`, or a blob that didn't hold together), it covered nothing, but the core had moved `entry.base` on. From then on the holder's tail held bytes from before the core's base, and an adoption would feed them twice. Appends already in flight when the `ERROR` arrived were stored after the gap.
    - *Chosen:* (a) `covers` is the offset in the output the checkpoint covers, counted from the session's start, or from the start of the tail a core adopted. The holder keeps `read` and `covered` (the highest offset stored, at most `read`) and drops the tail up to `covered`. The next checkpoint it stores repairs whatever a refused one left, and an offset behind `covered` drops nothing. The core sends a terminal's `Screen::fed` and a process's connection offset less its `origin` (0 for a process it started, the adopted checkpoint's base for one it adopted). (b) After any checkpoint blob for a session fails, the holder refuses that session's appends (`AppendRefusal::AfterAFailure`) until a whole checkpoint is stored, so no segment is appended after a gap. The core already forgets what is stored on that `ERROR` and writes whole next.
    - *Alternatives:* (a) a proposal-only follow-up with the window written down here; (b) an acknowledgement per checkpoint from the holder, so the core moves `entry.base` only on success; (c) roll `entry.base` back on an `ERROR`.
    - *Why:* (a) the fix was small: the `CHECKPOINT_END` frame keeps its bytes, and only its meaning and the holder's two counters change. (b) adds a message and a new negotiated version for what an offset already gives. (c) can't tell which of several checkpoints in flight an `ERROR` belongs to.
    - *Agent records:* a member's record has no tail (its `covers` is 0), so the offset doesn't change it. A refused append to a record, followed by appends in flight, had the same gap, and (b) closes it for records as well. The repair is shown by `tests/holder.rs`' `a_failed_append_is_repaired_by_the_next_whole_checkpoint` and `a_whole_checkpoint_after_a_failed_append_covers_its_tail_and_appends_resume`, and by the holder's `Tail` unit test `the_next_checkpoint_covers_what_a_refused_one_left`. The fixture `holder-checkpoint-append` was regenerated with offsets 120, 184, and 214. It is unshipped, so its file was deleted and written again.
27. **Review smells.** `APPEND_PROTOCOL` is one constant in `brindle_remote_protocol::holder`, beside `MAX_CHECKPOINT_LEN`, which both the holder's and the core's policies read. `ConnectionStored::Known` holds a `StoredChain` whose fields are private to `policy::processes`, so `live <= appended` can only come from `whole` and `appended`. The shell reads the held line through `ConnectionStored::held`. An enum variant's fields can't be private in Rust, so the struct was the cheap way to get there.
