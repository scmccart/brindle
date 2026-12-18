# Tasks

Before starting:
- The wire change amends client protocol 4, the agent checkpoint and the ledger's format 1 in place (design decision 8). Re-check with the user that this still holds before 1.1.
- If `agents-quota-status` hasn't landed, add `RouteKey::Connection` here (its decision 4's routing, without quota) and tell that change it exists.
- The schema crate stays at `=1.22.0`: both auth status messages are hand-decoded.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted. Never run a real agent CLI: fixtures and the fake ACP agent only.

## 1. Shared contracts

- [ ] 1.1 Add `LoginKind`, `Login`, `Billing`, `SpentCost`, `SessionDetails.login` and `SessionDetails.spent` to `brindle-transcript` (decisions 1–3, 6). Verify with unit tests: a conversation with both round-tripping, an old one decoding with neither, and no field named `email` or `organization` on `Login`.
- [ ] 1.2 Add `USAGE.until?`, `USAGE.conversations?`, the `billed` and `subscription` cost maps on `UsageFigures`, `USAGE_LEDGER.conversations`, `more_conversations` and `plans`, `SPAWN_AGENT.billing?` and `AGENT_RESTART.billing?` to `remote-protocol/src/client.rs` with the protocol notes (decision 8). Verify with the transcripts `client-usage-until`, `client-usage-conversations`, `client-usage-ledger-billing`, `client-spawn-agent-billing` and `client-agent-restart-billing`, every existing transcript unchanged byte for byte, the decoders in `fuzz.rs`, and the largest `USAGE_LEDGER` with 50 sessions within its budget.
- [ ] 1.3 Derive fixtures of `_auth/status_update` and `auth/status_update` (subscription, API key, external, signed out) from the JOB C logs (79e6c920) into `remote-agent/tests/fixtures/acp/`, with each email, organization and login replaced by a placeholder. Verify by reading them against the capture and searching them for `@`.

## 2. Pure code (`brindle-remote-agent`)

- [ ] 2.1 Hand-decode both auth status messages in `acp/v1/decode.rs` into `Login`, dropping `email` and `organization` at any depth; add `NotificationKind::AuthStatus` and its dialect item (decision 1). Verify with unit tests over the fixtures: each kind and plan; the active account chosen; params `"busy"` unreadable; a session-scoped one routed to its session; the placeholder email's bytes absent from the form's encoding; `acp_versions_stay_in_their_modules` passing.
- [ ] 2.2 Keep the process's `Login` on the connection in `acp/share.rs`, hand it to members and joiners (`Input::Login`), and set the conversation's `details.login` in the reducer. Verify with unit tests: two members both given it, a joiner given it, an unchanged login sending nothing.
- [ ] 2.3 Add `BillingSetting` and `billing_of` to `usage/mod.rs`, carry the report's `Billing` in `FiguresReport`, and keep cost in three buckets in `usage/fold.rs` with each contribution's bucket (decisions 2 and 3). Verify with unit tests: `billing_of`'s full table; an API key's cost billed; a subscription's cost apart; a login change mid-run splitting 0.10 and 0.15; a fall taken back from its own bucket; a takeover by a higher kind removing from the right buckets; an old ledger's cost read as unknown.
- [ ] 2.4 Add `DayKey::Month` and merge old rows per month in pruning; add `until` to the query, and `conversations` and `plans` (decisions 4, 5 and 7). Verify with unit tests: pruning makes one row per month and never touches the last 90 days; `Before` rows kept; a span counting a month row only when whole; last month's rows; sessions newest first, 50 and `more_conversations`; plans kept per `(profile, agent)` and bounded; the file round trip with buckets, month keys and plans; a fuzz test of the file decoder.
- [ ] 2.5 Add `Ledger::conversation_cost` (decision 6). Verify with unit tests of a conversation continued across two runs (0.30 + 0.12 = 0.42) and of mixed buckets.

## 3. The core (shell)

- [ ] 3.1 Keep `billing` from `SPAWN_AGENT` and `AGENT_RESTART` on the session and in its checkpoint, compute each report's `Billing` with the process's login, stamp `details.spent` after a fold that changes a conversation's cost, and answer `USAGE` with `until`, `conversations` and `plans` (decisions 2, 5–7). Verify with real-process tests in `remote-agent/tests/agents.rs` (fake ACP agent scripted to send `_auth/status_update` and costs): an API key's cost in the billed column of `USAGE_LEDGER`; a subscription's apart; `billing = "api"` overriding; a continued conversation's `spent` at 0.42 USD on its conversation; the core killed and adopted keeping `billing`, `login` and `spent`; a `USAGE` with `conversations` listing the conversation; no email from the fixture anywhere in the client's frames or the ledger file.

## 4. Brindle's config, client and models

- [ ] 4.1 Add `billing` to agent profiles in `src/config.rs` (`auto` default, `subscription`, `api`; a finding naming the profile for another value or on a terminal profile), sent on `SPAWN_AGENT` and `AGENT_RESTART`; document it in README's profile keys. Verify with unit tests of the config parsing and findings and of the spawn request's field.
- [ ] 4.2 Extend `src/settings_dialog/usage_model.rs`: `Period::{ThisMonth, LastMonth}` with their spans, the three cost columns in rows and sum, conversations per host, plans with the profile's own setting (decisions 4, 5, 7 and 10). Verify with unit tests: last month's span on 2026-12-18; the sum never adding billed and list price; the conversations' rows; `Subscription (set in the profile)`; late answers dropped as today.
- [ ] 4.3 Make the zone's cost text read `details.spent` (billed, then `list price`, then unknown, joined by commas), else `details.cost`, in `src/agent/model/usage.rs`, and add `spent=` to the dump (decision 6). Verify with unit tests of each scenario of the agent-zones delta and of the dump line; update `docs/reference/debug-hooks.md` in the same commit.

## 5. The views

- [ ] 5.1 Add the "Billing" Select with its FieldDescription note to the agent profile editor (https://ui.shadcn.com/docs/components/select, https://ui.shadcn.com/docs/components/field), writing and removing the key. Verify with a view test of the editor (a GPUI test window): the choice shown for agent profiles only, `billing = "api"` written, "Automatic" removing it, and the `Agent` table otherwise unchanged byte for byte.
- [ ] 5.2 Add the two periods, the three cost columns with their TableCaption, the conversations Table (approved gap G30) with "N more conversations", and the plan Badge to the Usage section (decision 10's order). Verify with a view test on a real core (`src/server/client/real_core.rs`): a billed and a subscription profile's costs in their columns and the sum; "Last month"; the conversations list; `agent_views_compose_only` (or the section's compose-only check) passing.
- [ ] 5.3 Show the zone's `Cost` row from the new text through `ContextUsage` (approved gap G10). Verify with a view test in `src/agent/view/tests/`: a continued conversation's card reading `$0.42`, a subscription's `$0.42 list price`.

## 6. Manual checks and docs

- [ ] 6.1 Add manual checks to `docs/manual-checks/README.md`: a real Claude profile on an API key and one on a subscription, their costs in the right columns and in the zone, matching the Anthropic Console's usage page for the API key; "This month" and "Last month"; the conversations list over SSH. Verify by reading the steps against the built views.
- [ ] 6.2 Update `docs/code-map.md` (the login on the connection, `billing_of`, the cost buckets, month rows, sessions, the zone's total). Verify by reading it against the code.

## 7. Integration

- [ ] 7.1 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify both pass.

## Workflow follow-up

- Archive the change in the implementation PR once the review is done, syncing its five deltas.
