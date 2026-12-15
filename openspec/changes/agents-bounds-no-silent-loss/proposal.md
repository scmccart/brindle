# Proposal

**Depends on:** nothing.
**Next:** nothing depends on it. `agents-prompt-paste-attachment` (proposal stage) was split out of it.

**Status: designed (2026-12-15); answers folded in (2026-12-15), no open question.** This change came out of a review of the agent session's bounds (`remote-agent/src/acp/limits.rs`, from `agents-event-bounds`) on 2026-12-07; the proposal was written on 2026-12-08. The design re-checked every case on `main` at `388d51b6`, after background work, subagents, session management, option defaults and restore, form elicitation, and clear and rename landed: design.md, "What moved since the proposal", records what held, what was added, and what was dropped. Most bounds limit only what Brindle keeps and shows, never what the agent does, and say so with a mark or a notice. The ones below can lose something without the person being told, or stall a turn. The user ranked it a tier-1 bug on 2026-12-15, and answered the design's six open questions the same day: the lists are paged rather than kept in one event, and the listed-page skip is fixed here (design.md, "Answered"). The user answered the two questions those answers raised on 2026-12-15 too: a 512 KiB budget a list, and at most 16 efforts a choice, each kept whole. Counting the checkpoint's slack for the budget showed it can't come out of `STATE_SLACK` alone; the user answered on 2026-12-15 that the holder's checkpoint maximum grows to hold it, with the log's limit kept, and that it becomes 96 MiB (design.md, "Answered").

## Why

1. **A line past 8 MiB can stall a turn.** `Lines` drops a line longer than `MAX_LINE` (8 MiB) and the reducer posts a warning notice. If that line was a request (a `session/request_permission` whose raw input holds a large file being written, a form, a terminal request, a subagent's permission), nothing answers it and the agent waits forever; if it was the answer to one of Brindle's own requests, that request never settles. The turn shows working until the person stops it. One real agent (Antigravity) writes a request's `id` after its `params`, so the id can sit past the 8 MiB.
2. **An answer whose id is readable but whose body isn't stalls the same way** (added 2026-12-15): it is counted as a bad line, and its request never settles.
3. **A request lost with a truncated holder tail stalls the agent** (added 2026-12-15): a core restart settles Brindle's own requests, but a permission or form the agent asked in the lost output is never answered, while the turn shows failed and a Stop does nothing.
4. **Slash commands and session options can go missing where the person won't see it.** `bounded_commands` and `bounded_options` keep each list within one 64 KiB event and leave out whole commands, or whole options (a long model list), that don't fit, rather than shortening descriptions; choices past 256 are dropped uncounted. The one notice is a `detail` one, hidden at the default transcript verbosity, and it mixes untypeable commands with usable ones left out for room. (The proposal said "with no notice"; there is one, but it is hidden.) A real agent meets it today: Claude with its skills and MCP prompts offers 145 commands, about 77,000 bytes as Brindle keeps them, and about 20 are left out.
5. **Asking for more conversations skips some** (added 2026-12-15): Agent Conversations… keeps the first 256 of the agent's page and passes the agent's cursor on, so the next page starts after the agent's last row and the ones between are never listed.

## What Changes

- An over-long line keeps a bounded scan of its top level, which finds its `id` and `method` wherever they sit. A request is answered as an unreadable one of its kind is (a permission `cancelled`, a form declined, a terminal request refused), with a warning naming the size; an answer to Brindle's own request settles that request as one whose answer couldn't be read, its turn or client request failing with the cause shown. Other over-long lines keep today's notice.
- An answer with a readable id and an unreadable body settles its request the same way.
- A truncated tail that fails a turn also sends `session/cancel` and answers the waiting requests cancelled.
- A command or option list goes out in as many page events as it needs, each within 64 KiB, so the size of one event never leaves out an entry; a model option's choices continue across pages. A client takes a paged list once its last page arrives and shows the list it held until then. Each list is kept within a budget of 512 KiB that the checkpoint pays for: descriptions are shortened first, longest first; only then are entries left out. A select's current choice is always kept, and a choice's efforts are bounded so a choice fits one page.
- Whatever the count caps or the budget still leave out (commands past 256, options past 32, choices past 256, efforts past 16) is said in a `normal` warning naming the counts; untypeable and unreadable entries stay a `detail` count.
- Asking for more conversations after a page of 256 gives the rest of the agent's page before its next one: Brindle's reply carries a cursor of its own that wraps the agent's and says how many rows were served. The server still keeps no list, and the conversations palette shows its `More…` row as it does.

Dropped from the proposal: the prompt bound (its refusal is clear); a long paste becoming an attachment is the follow-up `agents-prompt-paste-attachment`. Every question design.md raised is answered.

## Capabilities

### Modified Capabilities
- `agent-sessions`: the commands and options bounds and their notices, long lists sent in pages, the list budget and the shortening, a notice's weight, a listed page's rest and a cursor the server didn't give, an over-long request answered, an answer Brindle can't take settling its request, and a truncated tail cancelling the turn it failed.

`agent-zones` needs no change: the zone draws the new warnings as notices under its verbosity rules, a failed turn as it does today, a list as it does once it is whole, and the conversations palette's `More…` row as it does.

## Impact

- `remote-agent/src/acp/`: a new pure `scan.rs`; `lines.rs` (`Partial::TooLong`, `Piece::TooLong`); `envelope.rs` (`Malformed::BadAnswer`); `forms.rs` (`Refusal::TooLarge`); `reduce/mod.rs` and every purpose's handler (`Answer`, `Unread`), `reduce/options.rs` (the budget, the shortening pass, the efforts bound, the warnings, emitting pages), `reduce/list.rs` (`ListCursor`, `Refused::BadCursor`), `reduce/rewind.rs`, `reduce/turn.rs`; `checkpoint/state.rs` (the scan, checkpoint format 2 amended in place, unreleased); `limits.rs` (`LISTS_STATE` for two 512 KiB lists, `STATE_SLACK` replaced by `STATE_PARTS`, the counted sum of its parts, `LARGEST_CHECKPOINT` 67,008,641 → 68,138,747 with `LOG_LIMIT` unchanged, and the derivation text); `reduce/options.rs` also bounds the kept `modes`, which grow without end today.
- `brindle-transcript`: `ListPage` and `MoreChoices` on `Event::Commands` and `Event::Options`, a new pure `list_pages.rs`, the fold's pending lists, the replay's pages, and `LIST_LIMIT` and `MAX_LIST_PAGES`.
- H1, amended in place (unreleased): `holder::MAX_CHECKPOINT_LEN` 64 MiB → 96 MiB (answered 2026-12-15; 32,524,549 bytes of headroom over the new `LARGEST_CHECKPOINT`, up to 32 MiB more a session in the worst case), which the holder and the core both enforce; the `holder-checkpoint-append-refused` fixture, which names the limit, is rewritten. No new version.
- Protocol 4, amended in place (unreleased; the 0.4.0 release PR #25 isn't merged): the `page` and `more` fields, left out for a one-page list so existing encodings stay byte for byte, and `AGENT_CONVERSATIONS`' `next` as Brindle's cursor. No new version.
- Brindle's client: `src/agent/shared.rs` (a list changes once it is whole) and `src/agent/conversations.rs` (a row already held is skipped).
- Tests: reducer, transcript, and module unit tests, a fuzz test for the scan and for paged lists, the limits property and derivation tests, transcript tests for the paged lists and the listed cursor, a view test of the command palette, and real-role tests with the fake ACP agent. No e2e case.
