# Proposal

**Depends on:** nothing.
**Next:** nothing depends on it.

**Status: designed (2026-12-15).** This change came out of a review of the agent session's bounds (`remote-agent/src/acp/limits.rs`, from `agents-event-bounds`) on 2026-12-07; the proposal was written on 2026-12-08. The design re-checked every case on `main` at `388d51b6`, after background work, subagents, session management, option defaults and restore, form elicitation, and clear and rename landed: design.md, "What moved since the proposal", records what held, what was added, and what was dropped. Most bounds limit only what Brindle keeps and shows, never what the agent does, and say so with a mark or a notice. The ones below can lose something without the person being told, or stall a turn. The user ranked it a tier-1 bug on 2026-12-15.

## Why

1. **A line past 8 MiB can stall a turn.** `Lines` drops a line longer than `MAX_LINE` (8 MiB) and the reducer posts a warning notice. If that line was a request (a `session/request_permission` whose raw input holds a large file being written, a form, a terminal request, a subagent's permission), nothing answers it and the agent waits forever; if it was the answer to one of Brindle's own requests, that request never settles. The turn shows working until the person stops it. One real agent (Antigravity) writes a request's `id` after its `params`, so the id can sit past the 8 MiB.
2. **An answer whose id is readable but whose body isn't stalls the same way** (added 2026-12-15): it is counted as a bad line, and its request never settles.
3. **A request lost with a truncated holder tail stalls the agent** (added 2026-12-15): a core restart settles Brindle's own requests, but a permission or form the agent asked in the lost output is never answered, while the turn shows failed and a Stop does nothing.
4. **Slash commands and session options can go missing where the person won't see it.** `bounded_commands` and `bounded_options` keep each list within one 64 KiB event and leave out whole commands, or whole options (a long model list), that don't fit, rather than shortening descriptions; choices past 256 are dropped uncounted. The one notice is a `detail` one, hidden at the default transcript verbosity, and it mixes untypeable commands with usable ones left out for room. (The proposal said "with no notice"; there is one, but it is hidden.)

## What Changes

- An over-long line keeps a bounded scan of its top level, which finds its `id` and `method` wherever they sit. A request is answered as an unreadable one of its kind is (a permission `cancelled`, a form declined, a terminal request refused), with a warning naming the size; an answer to Brindle's own request settles that request as one whose answer couldn't be read, its turn or client request failing with the cause shown. Other over-long lines keep today's notice.
- An answer with a readable id and an unreadable body settles its request the same way.
- A truncated tail that fails a turn also sends `session/cancel` and answers the waiting requests cancelled.
- A command or option list over its event's budget shortens descriptions first, longest first; only then are commands, options or choices left out, and those that could be used are said in a `normal` warning. A select's current choice is always kept.

Dropped from the proposal: the prompt bound (its refusal is clear, and a long paste becoming an attachment is a feature of its own). Found and left to a follow-up by recommendation: a listed page past 256 conversations skips the rest. design.md's Open Questions hold the decisions that are the user's.

## Capabilities

### Modified Capabilities
- `agent-sessions`: the commands and options bounds and their notices, a notice's weight, an over-long request answered, an answer Brindle can't take settling its request, and a truncated tail cancelling the turn it failed.

`agent-zones` needs no change: the zone draws the new warnings as notices under its verbosity rules, and a failed turn as it does today.

## Impact

- `remote-agent/src/acp/`: a new pure `scan.rs`; `lines.rs` (`Partial::TooLong`, `Piece::TooLong`); `envelope.rs` (`Malformed::BadAnswer`); `forms.rs` (`Refusal::TooLarge`); `reduce/mod.rs` and every purpose's handler (`Answer`, `Unread`), `reduce/options.rs` (the shortening pass and warnings), `reduce/rewind.rs`, `reduce/turn.rs`; `checkpoint/state.rs` (the scan, checkpoint format 2 amended in place, unreleased); `limits.rs`'s derivation text.
- No wire change: no client or holder message or transcript event changes shape.
- Tests: reducer and module unit tests, a fuzz test for the scan, the limits property test, and real-role tests with the fake ACP agent. No e2e case.
