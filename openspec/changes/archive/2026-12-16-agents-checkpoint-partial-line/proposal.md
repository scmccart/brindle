# Proposal

**Depends on:** nothing (`agents-bounds-no-silent-loss`, PR #280, is on `main`).
**Next:** nothing depends on it. `agents-shared-process`, designed and being built on another branch, meets it at the connection checkpoint (design.md, "How this meets agents-shared-process").

**Status: designed (2026-12-15), no open question.** The problem was found while fixing #280's CI. The user chose the approach on 2026-12-15: append the partial line's new bytes to the stored checkpoint with `CHECKPOINT_APPEND`, and don't grow the holder's tail. The user was away overnight and asked for every other decision to be made and logged. design.md, "Decisions made overnight (2026-12-15)", lists each one with its alternatives and the reason.

## Why

While an agent's long stdout line arrives (under the 8 MiB `MAX_LINE`), its bytes so far are part of the session's state. The core checkpoints the session every 512 KiB of stdout (`CHECKPOINT_AFTER`), and it can't checkpoint less often, because the holder keeps only 1 MiB of tail past its stored checkpoint for crash replay.

Reading the code on `main` (design.md, "What the code does today") shows that a segment already carries only the line's new bytes (`agents-checkpoint-deltas`, decision 3). The line still costs more than its length, because two rules write the checkpoint whole, and each whole checkpoint rewrites the line's bytes so far:

1. **The size rule.** A checkpoint is written whole when its segments would outgrow the base. A line's own bytes count as segment growth, so in a session whose base is small, the line forces whole rewrites at about 0.6, 1.7, and 3.9 MiB. With a 20 KiB base and 64 KiB reads, that is about 12.4 MiB written for an 8 MiB line. It is also why, in #280's CI, the stored checkpoint ran tens of MB behind the core: the whole checkpoints queued up behind one another.
2. **The build rule.** Every checkpoint sent to a holder of another build is whole. After any upgrade, every running agent session stays on such a holder for the rest of its life. Each of an 8 MiB line's 14 checkpoints then resends the line so far, plus the whole log: about 60 MiB for the line alone, which grows with the square of the line's length. The rule only exists to keep appends away from pre-release holders that lacked `CHECKPOINT_APPEND`.

## What Changes

- A line still arriving no longer makes a checkpoint whole. Its bytes held in segments count beside the base, not as growth over it. Once the line ends, goes over the bound, or its process is replaced, those stored bytes count as growth, so the next compaction drops them.
- Agent checkpoints are appended to any holder that negotiated H1 3, its build aside. Every H1 3 build that can hold a pipe session has `CHECKPOINT_APPEND`, since H1 3 is unreleased and was amended in place to carry it. A whole checkpoint stays the rule at step-down, after an adoption or a restart, after a holder `ERROR`, after a trim, and near the 96 MiB maximum.
- The result: while one line arrives, each of its bytes is sent to the holder once. Each adoption, restart, step-down, trim, or holder error adds at most one more copy of the bytes so far. No checkpoint is skipped, the holder's tail stays 1 MiB, and crash recovery is unchanged.
- No wire change and no checkpoint format change: H1 3, checkpoint format 2, `LARGEST_CHECKPOINT`, and `STATE_PARTS` stay as they are. The core's checkpoint log line gains the record's form and length, so the real-role tests can sum what was sent.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: two added requirements beside "Checkpoints append what changed", whose text stays true and is left as it is. "A line still arriving is checkpointed once": the line's bytes don't make a checkpoint whole, and its cost is its length plus one copy for each adoption, restart, step-down, trim, or holder error. "Holders of another build are appended to". Their scenarios cover a long line in a new session, the line ending or passing its bound, a core kill part-way through one, and an upgrade part-way through one.
- `terminal-server`: "Protocol versions". Its scenario about appended checkpoints changes from "a draining holder of another build gets only whole checkpoints" to "it gets segments after the core's first whole checkpoint". The scenario keeps its old name, because a modified block can't drop a scenario; the name is corrected at archive (tasks.md, "Workflow follow-up").

## Impact

- `remote-agent/src/acp/checkpoint/mod.rs`: `Segment` reports what it wrote of the partial line (`LineWritten`). The format is unchanged.
- `remote-agent/src/server/core/policy.rs`: `Stored::Known` gains `live`, the bytes of the line still arriving that its segments hold. `agent_checkpoint_form` uses it in the size rule. `agent_appendable` takes `HolderAppends` from the holder's negotiated H1 version in place of `Adoption`.
- `remote-agent/src/server/core/agents.rs`: passes the segment's line and the holder's version, and adds the form and length to the checkpoint log line.
- Tests: pure policy and encoder tests in `policy.rs` and `checkpoint/mod.rs`. Real-role tests with the fake ACP agent in `remote-agent/tests/agents/checkpoint_deltas.rs` and `remote-agent/tests/upgrade.rs`: a long line in a new session, a core kill part-way through one, and an upgrade part-way through one, each with a bound on the bytes sent. The draining-holder test is inverted.
- Docs: `docs/code-map.md`'s core and checkpoint entries.
- Not touched: the holder (`process R1`), H1 and its fixtures, the client protocol, Brindle, and the UI.
