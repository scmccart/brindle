# Proposal

**Depends on:** `remotes-named` (proposal, for the user's review), for one requirement only: this change restates `settings-dialog` "Agent profile fields" as `remotes-named` leaves it (no attachments field in the profile editor: a remote's attachments directory is edited in the Remotes section, since `remotes-named` drops inline remote tables), so `remotes-named` is archived first. Otherwise it builds on `agents-usage-ledger` (archived): the ledger, `USAGE`, the Usage section. It is independent of `agents-quota-status`, but both read connection-wide notifications from a shared agent process and both change Settings › Usage; whichever lands first adds the connection-wide route, and the section's parts compose as the design's "How the Usage section composes" says.
**Next:** budgets and alerts (D10.5) are not proposed.

**Status: proposal, design, specs and tasks written; decided overnight 2026-12-17, for the user's review.** Decisions D10.1 to D10.5 of the feedback batch are the design: the plan is read from the agent's own `auth/status_update` and `_auth/status_update` (kind and plan, never the email or organization), with a profile key `billing = "auto" | "subscription" | "api"` to override; every ledger cost carries how it was paid for; Settings › Usage shows billed spend apart from a subscription's list-price equivalent, never summed; "This month" and "Last month" periods, old rows merged per month; a per-conversation cost list; the conversation's total in the zone; no price-table estimates; no budgets of Brindle's own.

## Why

Most work setups pay for agents per use, through an API key, a cloud provider or a gateway, and need to see and total what their conversations cost. Brindle already keeps every cost an agent reports, but it can't tell billed spend from a subscription's notional cost: Claude reports a `cost` under a Max plan too (its list-price figure for the use), and the ledger adds both into one `USD` column. It also offers no calendar month, which is how invoices and budgets work, no list of what each conversation cost, and the zone shows only the current agent process's cost, so a continued conversation's spend reads low.

## What Changes

- The terminal server reads `auth/status_update` (ACP's stable form) and `_auth/status_update` (claude-agent-acp's older one) from each agent process: the active login's kind (a subscription account, an API key, an external cloud such as Bedrock or Vertex, a gateway, or none), its plan and its label. It drops the email and the organization as it reads them, and never logs, keeps or sends them.
- An agent profile gains `billing` (`auto` by default, `subscription`, `api`) and a "Billing" choice in its editor. With `auto`, the agent's report decides; Brindle never reads environment variables or credential files to guess.
- Every cost the ledger counts is kept under how it was paid for when it was reported: billed, subscription, or unknown. A login changed mid-conversation splits the conversation's cost at the change. Amounts of different kinds are never added together.
- Settings › Usage shows cost in three columns (billed; subscription, list price; unknown), says what each means, gains "This month" and "Last month", lists the period's conversations with their totals (newest first, 50 per host), and shows each profile's plan as last reported.
- The ledger merges rows older than 90 days per UTC month instead of into one row, so every month stays exact.
- The zone's `Cost` row shows the conversation's total as the ledger counts it, every agent process included, a subscription's amount followed by `list price`.
- `USAGE` gains an end day and a sessions request, `USAGE_LEDGER` gains the cost kinds, sessions and plans, `SPAWN_AGENT` and `AGENT_RESTART` gain `billing`, and a conversation gains its login and its total, all amending client protocol 4, the agent checkpoint and the ledger's format 1 in place.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: the server keeps how the agent's login is paid for, never its email or organization, and sends each conversation's total cost.
- `agent-usage-ledger`: each cost kept by how it was paid for; months kept when old rows merge; totals for a span of days; the conversations of a span.
- `agent-zones`: the zone's cost is the conversation's total; a subscription's cost reads as list price; several currencies joined.
- `settings-dialog`: month periods; billed and subscription cost apart; the period's conversations; each profile's plan; the "Billing" choice.
- `profiles`: an agent profile's `billing` key.

## Impact

- `brindle-transcript`: `LoginKind`, `Login`, `Billing`, `SessionDetails.login` and `.spent`.
- `brindle-remote-protocol`: `USAGE.until?`, `USAGE.conversations?`, `USAGE_LEDGER`'s `billed`/`subscription` cost maps, `conversations`, `more_conversations` and `plans`, `SPAWN_AGENT.billing?`, `AGENT_RESTART.billing?`, transcripts.
- `brindle-remote-agent`: the v1 decoders of both auth status messages (`acp/v1/`), the forms and dialect items, the connection's login (`acp/share.rs`), `usage::billing_of`, the fold's cost buckets, month rows, the span and session queries, the ledger file's additions, the conversation's total.
- `brindle`: the `billing` config key and its finding (`src/config.rs`), the profile editor's choice, the Usage section's periods, columns, conversations list and plans, the zone's cost row and the dump.
- Docs: `docs/code-map.md`, `docs/reference/debug-hooks.md`, `docs/manual-checks/README.md`, README's profile keys.
