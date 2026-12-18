# Tasks

Before starting:
- The wire change amends client protocol 4, the agent checkpoint and the ledger's format 1 in place (design decisions 6–8). Re-check with the user that this still holds before 1.1, and that client number 81 and core number 51 are still free in `remote-protocol/src/client.rs` and in the open changes (`agents-git-status` claims 79 and 50, `agents-move-directory` 80).
- The schema crate stays at `=1.22.0` (design decision 2): no `cargo update`, no `Cargo.lock` change.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted. Never run a real agent CLI or call a provider API: fixtures and the fake ACP agent only.

## 1. Shared contracts

- [ ] 1.1 Add `transcript/src/quota.rs` (`QuotaSnapshot`, `QuotaPool`, `QuotaMeter`, `WindowLength`, `Share`, `Amounts`, `Unit`, `PoolState`, `MeterStatus`, `QuotaSource` with `Acp`, `AgyCli`, `CopilotCli` and `Other(String)`) with the ISO 8601 duration and RFC 3339 parsers and `Share::of_amounts` (design decision 3), and `SessionDetails.quota`. Verify with unit tests: `PT5H`, `P7D`, `P30D`, `P1M`, `PT90M`, `P1W` and an odd duration; a `resetsAt` with an offset and one unreadable; `usedPercent` 10.6 kept as 106 tenths and 120 kept past 100; shares from amounts; a conversation with `details.quota` round-tripping, an old one decoding to `None`, unknown keys kept in `extra`; a snapshot whose `source` is `agy_cli`, `copilot_cli` or an unknown `gemini_cli` decoding (the last as `Other`), so no later reader breaks a client of this change.
- [ ] 1.1a Add `TurnState::Failed.limit: Option<LimitHit>` (`pool`, `meter`, `resets_at`, each optional) to `transcript/src/event.rs`, omitted when `None` (design decision 5). Verify with unit tests: a failed turn without `limit` encoding byte for byte as before (the `tests/fixtures/v4/` fixture unchanged), one with every field round-tripping, a protocol 4 decoder ignoring `limit`, and the field in `fuzz.rs`.
- [ ] 1.2 Add `QuotaRead` (`QUOTA_READ`, 81), `Quota` (`QUOTA`, 51) and `Welcome.quota` to `remote-protocol/src/client.rs` with the protocol notes under protocol 4's amendments (decision 7). Verify with the transcripts `client-quota-read`, `client-quota` and `client-welcome-quota`, the existing `WELCOME` and `USAGE_LEDGER` transcripts unchanged byte for byte, both decoders in `fuzz.rs`, and the largest `QUOTA` fitting one frame.
- [ ] 1.3 Derive minimal ACP fixtures from the JOB C logs (79e6c920, `quota/`): Claude's `quota/status_update` and `quota/status` answer (pools `plan`, `seven_day_fable`, `extra_usage`), Codex's answer (pools `codex`, `credits`), an `initialize` answer with `quota: {}`, and a `-32003` prompt answer, keeping only the messages and fields these tests read, into `remote-agent/tests/fixtures/acp/`. Verify by reading each against the capture and checking no prompt text, path, login or skill list is in them.

## 2. Pure code (`brindle-remote-agent`)

- [ ] 2.1 In `acp/v1/decode.rs` and `encode.rs`, read `initialize`'s `quota` capability, `quota/status_update`'s params and `quota/status`'s result into `QuotaSnapshot` by hand, per field, keeping unknown keys and bounding pools, meters, texts and size (16, 16, 256 B, 16 KiB); write `quota/status`; map `-32003` to `Failure::QuotaExceeded`. Add `NotificationKind::Quota`, `Initialized.quota` and the failure to `acp/forms.rs`, and `Dialect::quota_status_request`/`quota_snapshot` to `acp/dialect.rs` (decision 2). Verify with unit tests over the fixtures of 1.3; a meter with `usedPercent` `"high"` left out and counted; params `"busy"` unreadable; 20 pools cut to 16; `quota` as `true` read as not offered; `acp_versions_stay_in_their_modules` and `acp_error_codes_stay_in_their_version` passing.
- [ ] 2.2 Add `acp/quota.rs` with `QuotaWatch` (decision 4) to `PURE_MODULES` and fcis's table. Verify with unit tests: an ask when greeted with quota offered and none without; a turn end with no push since the turn began asks, one with a push doesn't; a second turn end inside 60 s sets `due` to the floor's end and `tick` asks then; a client ask inside 60 s of a receipt doesn't ask; one request in flight, a trigger folded into it; a timeout after 10 s clears it.
- [ ] 2.3 Route `NotificationKind::Quota` and slot-0 answers to `RouteKey::Connection` in `acp/share.rs`, keep `Connection.quota`, hand `Input::Quota` to every member and to a joining one, and set the conversation's `details.quota` in the reducer. Verify with unit tests of `share.rs` (a push routed to the connection, two members both given the snapshot, a joiner given it with `Joined`) and of the reducer (the conversation sent with the snapshot, an unchanged snapshot sending nothing).
- [ ] 2.4 Add `LimitSource::Quota` to `usage/mod.rs` with `MAX_QUOTA` (16 KiB), report it once per profile on a snapshot change, and stop reporting `_claude/rateLimit` and Codex's `rate_limits` to the ledger for a process that offered quota (decision 6). Verify with unit tests of the reducer's reports and of `Ledger::apply` (the snapshot kept per `(profile, agent)`, a fallback after it ignored, a snapshot past the bound keeping the previous); the ledger file round trip with `source: "quota"`, and an older file reading unchanged.
- [ ] 2.5 Grow `acp/limits.rs`'s bounds table and `CONVERSATION_EVENT`'s budget for `details.quota`. Verify the compile-time budget asserts pass and a conversation with the largest snapshot fits.

## 3. The core (shell)

- [ ] 3.1 In `server/core/agents.rs`, step the watch at greeting, at each member's turn end (with the turn's start time from the shell's clock) and at `tick`; write the request on slot 0; wake the loop at `QuotaWatch::due`. Verify with real-process tests in `remote-agent/tests/agents.rs` with the fake ACP agent scripted to offer `quota`: a scripted push reaches the client's conversation; a turn without a push makes the core send `quota/status` and its answer reaches the conversation; an agent without `quota` is never asked; two sessions of one shared process both get the snapshot.
- [ ] 3.2 Handle `QUOTA_READ` in `server/core/usage.rs` (step `ClientAsked` on every live connection that offers quota, answer within `QUOTA_WAIT` 4 s with the ledger's limits, one in flight per client), and set `WELCOME.quota`. Verify with real-process tests: an answer holding the fake agent's new snapshot; a second read inside 60 s answered at once without asking the agent; a fake agent that never answers gives an answer after 4 s and its later answer still lands in the ledger; no agent process is started by a read.
- [ ] 3.3 Pin restarts: the core killed with SIGKILL after a snapshot and adopted keeps the conversation's snapshot; the next turn end asks again. Verify with a real-process test in `remote-agent/tests/agents.rs`.

## 4. Brindle's client and model

- [ ] 4.1 Send `QUOTA_READ` and route `QUOTA` in `src/server/client` only to a core whose `WELCOME` has `quota` (`types R9`). Verify with unit tests of the request gating and a fake-core test of the answer reaching its caller.
- [ ] 4.2 Add `src/agent/model/quota.rs` (`PoolScope`, `scope_of`, `limits_of`, `zone_windows`, `section_windows`, `STALE_AFTER`) and build `src/agent/model/limits.rs`'s `Limits` from it, `conversation_limits` replaced by `limits_of` (decisions 1 and 9). Verify with unit tests: the quota chosen over `_claude/rateLimit` and Codex's rollout, never merged; Claude's and Codex's pools scoped; Fable's window hidden under Sonnet, shown under Fable and when at 85; `Extra $12.40 / $50.00`; a pool without meters left out; `· read 7h ago` past 6 h and nothing at 5 min; `ok`, `warning` and `exceeded` marking; `Month` for `P1M`; the quota-exceeded words with and without data.
- [ ] 4.3 Extend the dump's limit line in `src/agent/model/dump.rs` with `source`, `observed` and `pools`. Verify with unit tests of the line for each source; update `docs/reference/debug-hooks.md` in the same commit.

## 5. The views

- [ ] 5.1 Feed the Context card's limit sections (`ContextUsage`, AI Elements Context, approved gap G10) from `zone_windows`, and the failed turn's text from the quota-exceeded words. Verify with view tests in `src/agent/view/tests/` (a GPUI test window, the fake ACP agent scripted to push quota): the card's sections for Claude's three pools under Sonnet, the extra-usage row, the warning colour on a `warning` meter, and a refused turn's text; `agent_views_compose_only` passes.
- [ ] 5.2 Show every pool per `(host, profile, agent)` in the Usage section with Item, ItemGroup and Progress (https://ui.shadcn.com/docs/components/item, https://ui.shadcn.com/docs/components/progress), the old mark as an outline Badge, and send `QUOTA_READ` on show, replacing a host's limits on its answer (decision 10). Verify with unit tests of `UsageModel::quota_answer` (a late answer ignored) and a view test on a real core (`src/server/client/real_core.rs`): opening "Usage" shows the fake agent's pools, then its fresh snapshot.

## 6. End to end, manual checks and docs

- [ ] 6.1 Add the e2e case `agent_quota_status` (`tests/e2e/cases/agent.rs`, the fake ACP agent scripted to offer quota and answer `quota/status` after a turn): the dump's `--- limits … source=quota` line shows the scripted window after the turn. Verify with `BRINDLE_E2E=1 scripts/with-xvfb cargo test --test e2e agent_quota` run from a `systemd-run --user --scope`.
- [ ] 6.2 Add manual checks to `docs/manual-checks/README.md`: a real Claude and a real Codex zone each showing their windows (Claude's Fable weekly only under Fable), matching the agent's own `/usage` and `/status`, locally and over SSH; Settings › Usage after a turn; hovering the card with a real pointer. Verify by reading the steps against the built views.
- [ ] 6.3 Update `docs/code-map.md` (the quota channel in `acp/`, the connection's snapshot and watch, the ledger's `quota` source, the client's `limits_of`). Verify by reading it against the code.

## 7. Integration

- [ ] 7.1 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify both pass.

## Workflow follow-up

- Archive the change in the implementation PR once the review is done, syncing the agent-sessions, agent-zones, agent-usage-ledger and settings-dialog deltas.
- Tell `agents-acp-v2`'s owner that the v2 dialect needs `quota_status_request` and `quota_snapshot` (design, Open Questions).
