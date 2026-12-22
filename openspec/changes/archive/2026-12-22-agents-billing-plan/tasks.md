# Tasks

Before starting:
- The wire change amends client protocol 4, the agent checkpoint and the ledger's format 1 in place (design decision 8), by the user's standing rule of 2026-12-16 and 2026-12-18 while they are its only consumer.
- `agents-quota-status` has landed: `RouteKey::Connection` and `Connection::read_connection_line` are there, and the login takes them as the quota does.
- The schema crate stays at `=1.22.0`: both auth status messages are hand-decoded.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted. Never run a real agent CLI: fixtures and the fake ACP agent only.

## 1. Shared contracts

- [x] 1.1 Add `AccountKind`, `Login`, `Billing` and `SpentCost` (`transcript/src/billing.rs`), `SessionDetails.login` and `SessionDetails.spent` to `brindle-transcript` (decisions 1–3, 6). Verify with unit tests: a conversation with both round-tripping, an old one decoding with neither, `Login` having no field but `kind`, `plan` and `label`, and a login said again without its kind keeping it.
- [x] 1.2 Add `USAGE.until?`, `USAGE.conversations?`, the `billed` and `subscription` cost maps on `UsageFigures`, `USAGE_LEDGER.listed`, `more_conversations` and `plans`, `BillingSetting`, `SPAWN_AGENT.billing?` and `AGENT_RESTART.billing?` to `remote-protocol/src/client.rs` with the protocol notes (decision 8). Verify with the transcripts `client-usage-until`, `client-usage-conversations`, `client-usage-ledger-billing`, `client-spawn-agent-billing` and `client-agent-restart-billing`, every existing transcript unchanged byte for byte, and the decoders in `fuzz.rs` (the largest `USAGE_LEDGER` within its budget is 2.4's, where the budget is).
- [x] 1.3 Derive fixtures of `_auth/status_update` and `auth/status_update` for Claude's and Codex's subscriptions from the JOB C logs (79e6c920) into `remote-agent/tests/fixtures/acp/`, with each email, organization and login replaced by a placeholder, and write the API key, external and signed-out ones by hand as `-reconstructed` (no capture has them). Verify by comparing their keys with the capture's, and by a test that every email, organization and name in them is one of the placeholders.

## 2. Pure code (`brindle-remote-agent`)

- [x] 2.1 Hand-decode both auth status messages in `acp/v1/decode.rs` into `Login`, keeping its kind, plan and label alone and dropping one that holds the email, organization or user's name; add `NotificationKind::AuthStatus` and its dialect item (decision 1). Verify with unit tests over the fixtures: each kind and plan; the active account chosen; params `"busy"` unreadable; a session-scoped one routed to its session; the placeholders' bytes absent from the form's encoding and its `Debug` output; a fuzz test of the decoder; `acp_versions_stay_in_their_modules` passing.
- [x] 2.2 Keep the process's `Login` on the connection in `acp/share.rs`, hand it to members and joiners (`Input::Login`), and set the conversation's `details.login` in the reducer. Verify with unit tests: two members both given it, a joiner given it, an unchanged login sending nothing, Codex's pair of messages keeping the kind, and a new process's conversation without the ended one's login.
- [x] 2.3 Add `billing_of` to `usage/mod.rs`, have the reducer put each report's `Billing` in its `FiguresReport`, and keep cost in three buckets in `usage/fold.rs` with each contribution's bucket (decisions 2 and 3). Verify with unit tests: `billing_of`'s full table; an API key's cost billed; a subscription's cost apart; a login change mid-run splitting 0.10 and 0.15; a fall taken back from its own bucket; a takeover by a higher kind removing from the right buckets; contributions of two buckets never merged; an old ledger's cost read as unknown.
- [x] 2.4 Add `DayKey::Month` and merge old rows per month in pruning; add `until` to the query, and `conversations` and `plans` (decisions 4, 5 and 7). Verify with unit tests: pruning makes one row per month and never touches the last 90 days; `Before` rows kept; a span counting a month row only when whole; last month's rows; conversations newest first, 50 and `more_conversations`, the largest reply within its budget; plans kept per `(profile, agent)` and bounded; the file round trip with buckets, month keys and plans; a fuzz test of the file decoder.
- [x] 2.5 Add `Ledger::conversation_cost` (decision 6). Verify with unit tests of a conversation continued across two runs (0.30 + 0.12 = 0.42) and of mixed buckets.

## 3. The core (shell)

- [x] 3.1 Keep `billing` from `SPAWN_AGENT` and `AGENT_RESTART` on the session and in its checkpoint, hand the process's login to its members and joiners, stamp `details.spent` after a fold that changes a conversation's cost and when a conversation opens, keep a short line in progress out of the connection's checkpoint (decision 1), and answer `USAGE` with `until`, `conversations` and `plans` (decisions 2, 5–7). Verify with real-process tests in `remote-agent/tests/agents/billing_plan.rs` (fake ACP agent scripted to send `_auth/status_update` and costs): an API key's cost in the billed column of `USAGE_LEDGER`; a subscription's apart; `billing = "api"` overriding; a continued conversation's `spent` at 0.42 USD on its conversation; the core killed and adopted keeping `billing`, `login` and `spent`; a `USAGE` with `conversations` listing the conversation; no email, organization or name from the fixture anywhere in the client's frames, the core's log or the ledger file.

## 4. Brindle's config, client and models

- [x] 4.1 Add `billing` to agent profiles in `src/config.rs` (`auto` default, `subscription`, `api`; a finding naming the profile for another value or on a terminal profile), sent on `SPAWN_AGENT` and `AGENT_RESTART`; document it in README's profile keys. Verify with unit tests of the config parsing and findings and of the spawn request's field.
- [x] 4.2 Extend `src/settings_dialog/usage_model.rs`: `Period::{ThisMonth, LastMonth}` with their spans, the three cost columns in rows and sum, conversations per host, plans with the profile's own setting (decisions 4, 5, 7 and 10). Verify with unit tests: last month's span on 2026-12-18; the sum never adding billed and list price; the conversations' rows; `Subscription (set in the profile)`; late answers dropped as today.
- [x] 4.3 Make the zone's cost text read `details.spent` (billed, then `list price`, then unknown, joined by commas), else `details.cost`, in `src/agent/model/usage.rs`, and add `spent=` to the dump (decision 6). Verify with unit tests of each scenario of the agent-zones delta and of the dump line; update `docs/reference/debug-hooks.md` in the same commit.

## 5. The views

- [x] 5.1 Add the "Billing" Select with its FieldDescription note to the agent profile editor (`src/settings_dialog/profiles.rs`, after "Share agent process"; https://ui.shadcn.com/docs/components/select, https://ui.shadcn.com/docs/components/field), writing and removing the key. Verify with a view test of the editor (a GPUI test window): the choice shown for agent profiles only, `billing = "api"` written, "Automatic" removing it, and the `Agent` table otherwise unchanged byte for byte.
- [x] 5.2 Add the two periods, the three cost columns with their TableCaption, the conversations Table (approved gap G30) with "N more conversations", and the plan Badge in the "Reported by the agents" Card to the Usage section (decision 10's order). Verify with a view test on a real core (the `usage` module of `src/workspace/window_tests/settings.rs`): a billed and a subscription profile's costs in their columns and the sum; "Last month"; the conversations list; `agent_views_compose_only` (or the section's compose-only check) passing.
- [x] 5.3 Show the zone's `Cost` row from the new text through `ContextUsage` (approved gap G10). Verify with a view test in `src/agent/view/tests/`: a continued conversation's card reading `$0.42`, a subscription's `$0.42 list price`.

## 6. Manual checks and docs

- [x] 6.1 Add manual checks to `docs/manual-checks/README.md`: a real Claude profile on an API key and one on a subscription, their costs in the right columns and in the zone, matching the Anthropic Console's usage page for the API key; "This month" and "Last month"; the conversations list over SSH. Verify by reading the steps against the built views.
- [x] 6.2 Update `docs/code-map.md` (the login on the connection, `billing_of`, the cost buckets, month rows, conversations, the zone's total). Verify by reading it against the code.
- [x] 6.3 Count a cost on the model named beside it (decision 11): `model_ran` in `acp/v1/decode.rs`, the reducer's cost report, and the caption under a host's table. Verify with unit tests of the id read from captured costs and of odd ones, of the ledger's rows after one model, a helper, a changed model, a fall after a change and no id, and with a real core's rows.

## 7. Integration

- [x] 7.1 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify both pass.

## Workflow follow-up

- Archive the change in the implementation PR once the review is done, syncing its five deltas.
