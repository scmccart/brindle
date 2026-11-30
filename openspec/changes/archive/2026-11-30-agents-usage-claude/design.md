# Design

## Context

See proposal.md for why. What exists today:
- The server keeps every `usage_update` key with the conversation, `_meta` merged per namespace, and sends it to clients (`agents-session-info` decision 14). Claude's `_claude/rateLimit` therefore already reaches the client, in `Conversation::details.usage["_meta"]["_claude/rateLimit"]` (`transcript/src/event.rs`, `SessionDetails`). It survives core restarts, upgrades and agent restarts as the usage does.
- The footer note is built by pure code: `src/agent/model/usage.rs` (`session_note` → `UsageNote { label, level, percent }`). The view maps it to `brindle-ui`'s `FooterNote { label, tone }` (`src/agent/view.rs`, `footer_note_of`) and hands it to `PromptInput::set_footer_note`.
- The dump's `--- usage` and `--- session-info` lines are in `src/agent/model/dump.rs`.
- The shapes seen in the fixtures (`remote-agent/tests/fixtures/acp/claude-*`, claude-agent-acp 0.112–0.113):
  - The top level has `status` (`allowed`, `allowed_warning`), `resetsAt` (epoch seconds), `rateLimitType` (`five_hour`, `seven_day`), and `utilization` (0–1), which is absent in some records.
  - `overageStatus`, `overageDisabledReason`, `isUsingOverage` and, near a limit, `surpassedThreshold`.
  - `unifiedWindows`: an object of windows by name, each with `utilization`, `resetsAt` and `status`, and on a warning window `surpassedThreshold`.
  - The top-level status can read `allowed_warning` while every window reads `allowed`.

So this change is client-only: a parser and a note in pure code, a second footer part, a redraw timer and two dump lines. No wire, checkpoint or config change, so `process R4`–`R6` and `R15` don't apply, and a core restart, a crash or an upgrade can't change this state: it is derived from what the server already keeps.

## Goals / Non-Goals

**Goals:**
- A limits model that doesn't name Claude, so `agents-usage-codex` fills it from Codex's `rate_limits`.
- The footer note's two parts each in their own tone.
- A relative reset text that stays true while the zone sits idle.

**Non-Goals:**
- Showing the overage state in the zone. It goes only in the dump, until a capture shows a real overage in use.
- Notifications when a limit nears or is reached.
- Polling a provider's endpoint, or reading Claude's files.

## Decisions

### 1. A pure limits model in `src/agent/model/limits.rs`

`Limits { windows: Vec<LimitWindow>, nearest_kind: Option<WindowName>, overage: Option<Overage> }`, where:
- `LimitWindow { name: WindowName, used: Option<Share>, resets_at: Option<EpochSeconds>, status: WindowStatus }`
- `WindowName` is the name as sent (`five_hour`, `seven_day`, any other), a newtype over `String`. Its short label (`5h`, `Week`, else the name) is a method on it.
- `WindowStatus` is `Allowed | Warning | Rejected | Other(String)`, a closed enum. `allowed_warning` maps to `Warning`. An unknown status is kept by name, never dropped (`types R1`, `R7`).
- `Share` holds the fraction used as integer parts per million, so ordering and rounding down are exact and the type is `Eq`. It is parsed from a JSON number at the boundary and clamped to at least 0. More than 1 is kept: a window past its limit reads over 100%.
- `EpochSeconds(u64)` is a newtype, so a reset time doesn't meet the token counts or a `Duration` without a named conversion (`types R5`).
- `Overage { status: Option<String>, using: Option<bool>, reason: Option<String> }`. These values are shown only in the dump, as the agent sent them.

It joins `PURE_MODULES` in `tests/architecture.rs` and `fcis`'s first table, as the other `src/agent/model/` files do.

Alternative considered: parsing in the server and sending typed limits. It was rejected because the server already sends the raw value, and a wire change would cost a protocol version for something only the client reads.

### 2. Parsing is tolerant, per window (`railway R5`, `types R6`)

`claude_limits(&serde_json::Map) -> Option<Limits>` reads `_meta["_claude/rateLimit"]` from the conversation's kept usage keys.
- Not an object: `None`.
- Each `unifiedWindows` entry is read on its own. A value of the wrong type leaves that field `None`, and a window without a share or a reset is kept for the dump but never shown.
- With no `unifiedWindows`, the top level makes one window named by `rateLimitType`, when there is one.

It never panics, and it allocates only the window names. It runs at render, on a map bounded at 16 KiB by the server (`agents-session-info`).

### 3. The note is a pure function of the limits and `now` (`fcis R1`, `R2`)

`limits_note(&Limits, now: EpochSeconds) -> LimitsView { shown: Option<ShownLimit>, expired: Vec<bool>, next_change: Option<EpochSeconds> }`, where `ShownLimit { index, label, level: UsageLevel }`.
- **Candidates:** windows with a share and a reset after `now`.
- **Nearest:** the largest share, then the window `rateLimitType` names, then the earliest reset, then the order sent, so the choice is total and stable.
- **Label:** `{short} {percent}% · resets {left}`, or `{short} limit reached · resets {left}` for `Rejected`.
- **`left`:** under 3,600 s in whole minutes (at least `1m`); under 86,400 s in whole hours; else whole days. All are rounded down, as the context percentage is.
- **Level:** `High` when the status isn't `Allowed` (`Warning`, `Rejected`, `Other`), or the share is 80% or more (`HIGH_USAGE_PERCENT`, shared with the context note). An unknown status warns, because it more likely means trouble than not.
- **`next_change`:** the earliest moment the label could change: the next unit boundary of the shown reset, or the reset itself (which drops the window), or the earliest reset among the other candidates. The view's timer waits for it (decision 5).

`ChatModel::limits_note(now)` calls it with the conversation's details, as `usage_note` does.

### 4. The footer note becomes parts (`ui-components`)

`FooterNote` changes from `{ label, tone }` to `{ parts: Vec<FooterPart { label, tone }> }`. `PromptInput` draws each part in its tone, with a muted ` · ` between parts.

The zone gives up to two parts: the usage and cost note, as today, then the limit. Keeping one tone for the whole note was rejected because a warning limit would colour a context note that isn't nearly full, and the specs say each follows its own rule.

`brindle-ui`'s own story or test for the footer gains the two-part case.

### 5. A redraw timer in the view, at the note's next change (`process R13`)

The view (the shell) reads the wall clock (`SystemTime::now()` → `EpochSeconds`) once per render where it builds the footer, and passes it in. It keeps one `Task` timer, replaced on each render, that fires at `next_change` (at most one per zone) and only notifies.
- There is no timer when no limit shows.
- A minute-resolution label fires at most once a minute. An hour or day label fires at its boundary, hours away.
- This is not the motion clock, which steps at 10 Hz while something animates. A 10 Hz clock for a label that changes once a minute at most would keep the window busy.

The wall clock, not the executor's `Instant`, is required, because `resetsAt` is wall time. The timer's wait is computed from the same `now`.

### 6. The dump prints the model, not the footer (`command-line`)

`--- limits level=… [label=…] [overage=… using-overage=… overage-reason=…]`, then one `--- limit window=NAME percent=P|none resets=EPOCH|none status=WORD[ shown][ expired]` per window, in the order sent. They go after `--- usage` and before `--- session-info`, which keeps printing the raw `_meta` as before.

The dump takes `now` from its caller (the debug hook reads the wall clock), so the dump stays pure.

### 7. Tests in the layers `testing` names

- **Unit tests in `limits.rs`:** parsing every fixture shape, a non-object, a bad window, the top-level fallback; the nearest choice and its tie-breaks; the four reset units and their boundaries; expiry; levels; `next_change`. All use fixed `now` values (`testing R1`, `R8`).
- **Unit tests in `prompt_input.rs`:** the two-part note.
- **Unit tests in `dump.rs`:** both lines.
- **An e2e case, `agent-limits`:** the fake ACP agent sends `usage_update`s with `_claude/rateLimit`. The case writes the script with `resetsAt` values computed from its own clock when it writes it (now + 2 days 5 hours, so `resets 2d` holds for the case's whole run), and checks the dump's `--- limits` and `--- limit` lines, then a second update moving the nearest window. Colours are checked through the dump's `level`, not pixels: the tone mapping is unit-tested.
- **Manual check:** the two parts' colours in brindle-light, brindle-dark and solarized-dark, and a real Claude zone's limit.

## Risks / Trade-offs

- **[Claude changes `_claude/rateLimit`'s shape]** → It is tolerant per field. An unknown status is kept and warns. A missing share shows nothing rather than a wrong number. The fixtures pin the shapes seen.
- **[The share is only as fresh as the last `usage_update`]** → Claude sends one per turn, so an idle zone shows the share from the last turn. The reset still counts down, and the window drops out at its reset rather than showing a stale share for a new window.
- **[The machine's clock is wrong]** → The reset text is off by the same amount. It is a relative hint, and the dump keeps the epoch values.
- **[A long footer on a narrow zone]** → The parts are short (`Week 81% · resets 2d`). The footer row's existing truncation applies. The note at a large font size goes on the manual list.

## Open Questions

- Whether the HTTP capture or Claude's status line shows windows that `_claude/rateLimit` lacks (such as a model-scoped weekly limit). The model takes windows by name, so a new one needs only its short label.
