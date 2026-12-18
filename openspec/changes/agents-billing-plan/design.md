# Design

## Context

See `proposal.md` for why. Facts this design rests on (research-usage.md §C, captures at f0ec50ed and 79e6c920 on `capture/feedback-batch-20261217`, cited and not copied):

- **What the agents say of their login.** claude-agent-acp (0.112–0.118, `src/auth-status.ts`) sends `_auth/status_update {authStatus: {kind, label, detail?, account?: {plan, email, organization}}}` and ACP's stabilised `auth/status_update {state, accounts: [{label, description?, active, email?, organization?, _meta: {claudeCode: {kind, plan?, detail?}}}]}` (https://agentclientprotocol.com/announcements/auth-status-stabilized), at `initialize`, at each `session/new` and at the start of each prompt; JOB C saw both on Claude and Codex. `kind` is `account` (a subscription; `plan` raw, such as `max`, label "Claude Max"), `api_key` (label "Anthropic API key", detail `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `env` or `API key helper`), `external` ("AWS Bedrock", "Google Vertex AI", "Azure AI Foundry", …), `gateway`, `none`. An API key outranks a stored subscription login, as Claude Code's own precedence, so the reported kind is what pays for the turn. Codex sends the same shape ("ChatGPT Free", "ChatGPT Plan"). Antigravity names its tier in `session/new`'s `_meta`; Copilot says nothing in-band.
- **Today** these are `NotificationKind::Other`, routed to nobody and never logged "since some carry the account's email" (`acp/forms.rs`). The schema crate (`=1.22.0`) has `unstable_auth_status`, off.
- **Cost.** Every Claude capture under Max carries `usage_update.cost {amount, currency: "USD"}`: cost alone can't tell the plan. The ledger keeps cost as `Figures.cost: BTreeMap<Currency, Nano>` per row `(day, profile, agent, model)`, a `RunTotal` per agent process, never summed across currencies; `USAGE {req, since?}` answers per profile, agent and model; rows older than 90 days merge, past `MAX_ROWS`, into one `Before` row per profile, agent and model (`agents-usage-ledger` decisions 3–11). The zone shows `SessionDetails.cost`, the current agent process's figure.
- **Decisions on file.** Reported figures only, no price tables (`agents-usage-ledger` decision 2; D10.4). The ledger's format 1 and client protocol 4 are amended in place (the user's rule while they are its only consumer).

## Goals / Non-Goals

**Goals:**

- Know, per agent process and without guessing, whether its cost is billed or a subscription's list-price figure, and keep every cost under that answer.
- Totals that match how money is counted: calendar months, per session, billed apart from notional.
- Never hold an account's email or organization.

**Non-Goals:**

- Estimating a cost the agent doesn't report (D10.4), or converting Copilot's AI credits to money.
- Budgets, alerts or Brindle's own caps (D10.5); the agents' own caps show through `agents-quota-status` (Claude's extra usage).
- Reading environment variables, `apiKeyHelper` or credential files to guess the plan (D10.1).
- Antigravity's tier and Copilot's `auth.getStatus` as plan labels (Open Questions).

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `LoginKind`, `Login`, `Billing`, `SpentCost`; `SessionDetails.login`, `.spent` | shared types (`types R1`) | `brindle-transcript`, `transcript/src/event.rs` |
| `USAGE.until?`, `USAGE.sessions?`, `UsageFigures.billed`/`.subscription`, `USAGE_LEDGER.sessions`/`.more_sessions`/`.plans`, `SPAWN_AGENT.billing?`, `AGENT_RESTART.billing?` | codec (`process R6`) | `brindle-remote-protocol`, `remote-protocol/src/client.rs` |
| Reading both auth status messages, dropping email and organization | pure, ACP v1 only (`ports R14`) | `remote-agent/src/acp/v1/decode.rs` |
| `NotificationKind::AuthStatus`, the dialect item | forms and seam | `acp/forms.rs`, `acp/dialect.rs` |
| The process's login, handed to members | pure | `acp/share.rs` (`RouteKey::Connection`, shared with `agents-quota-status`) |
| `billing_of(setting, login) -> Billing` | pure (`fcis R1`) | `remote-agent/src/usage/mod.rs` |
| Cost buckets in the fold, month rows, the span and session queries, plans, the conversation's total | pure | `usage/fold.rs`, `usage/query.rs`, `usage/file.rs` |
| Stamping the session's total and login on its conversation; `billing` on the session | server role (loop) | `remote-agent/src/server/core/agents.rs`, `core/usage.rs` |
| The `billing` key, its finding, the editor's choice | config and dialog | `src/config.rs`, `src/settings_dialog/` |
| Periods, columns, sessions, plans | GPUI-free model | `src/settings_dialog/usage_model.rs` |
| The zone's cost text | GPUI-free model | `src/agent/model/usage.rs` |
| The views | shell, composes only (`design R5`) | `src/settings_dialog/usage.rs`, `src/agent/view.rs` |

## Decisions

### 1. Reading the login (D10.1; `ports R14`; `railway R5`)

Both messages are hand-decoded in `acp/v1/`, as `agents-quota-status` decides for quota (its decision 2: tolerant per field, the pin unmoved). The form:

```rust
pub enum LoginKind { Subscription, ApiKey, External, Gateway, None, Other(String) }
pub struct Login { pub kind: LoginKind, pub plan: Option<String>, pub label: Option<String>,
                   pub detail: Option<String>, pub extra: Map<String, Value> }
```

- `_auth/status_update`: `authStatus.kind` (`account` → `Subscription`, `api_key` → `ApiKey`, `external`, `gateway`, `none`, else `Other`), `label`, `detail`, `account.plan`.
- `auth/status_update`: the account whose `active` is true (else the first), its `label`; `_meta.claudeCode.{kind, plan, detail}` when present; with no kind, `state` signed out is `None`, anything else `Other(label)`.
- **Privacy at the decoder:** `email` and `organization` are never read into the form; every key so named, at any depth of what goes to `extra`, is dropped before the form exists, so no later code can keep, log or send them. A unit test feeds both shapes with an email and asserts its bytes appear nowhere in the form's encoding. `forms.rs`'s comment changes from "ignored" to "read without the email".
- Texts are cut to 256 bytes; anything unreadable leaves the kept login (spec "Unreadable").

These notifications name no session, so they take `RouteKey::Connection` (added by whichever of this change and `agents-quota-status` lands first) and the connection keeps the process's last `Login`, handed to every member and every joiner as `Input::Login`, which sets the conversation's `details.login`. A message that does carry a `sessionId` goes to that session alone.

### 2. How a cost was paid for (D10.1, D10.2; `types R1`)

```rust
pub enum Billing { Billed, Subscription, Unknown }
pub enum BillingSetting { Auto, Subscription, Api }    // the profile's `billing`
pub fn billing_of(setting: BillingSetting, login: Option<&Login>) -> Billing;
```

`Api` → `Billed`; `Subscription` → `Subscription`; `Auto` → the login: `Subscription` kind → `Subscription`; `ApiKey`, `External`, `Gateway` → `Billed` (each is charged per use; the cost the agent reports is its list-price estimate of that charge); `None`, `Other` or no login → `Unknown`. Pure and table-tested.

The profile's setting reaches the core on `SPAWN_AGENT.billing?` and `AGENT_RESTART.billing?` (`"subscription"` or `"api"`, omitted for `auto`), kept on the `AgentSession` and in its checkpoint's `usage` object beside the run, so a core restart keeps it. A shared process's members may differ: each member's reports use its own setting with the process's login. A move (`agents-move-directory`, independent of this change; whichever lands second adds the test) starts its new agent process through the restart's lifecycle on the same `AgentSession`, so it keeps the stored setting without `AGENT_MOVE` carrying one; the moved session's total (`spent`) is the ledger's count for its conversation id, so a fork move starts a new total under the fork's id while the source's stays with the source in the sessions list, and a reopen or handoff keeps counting under the id the session then has.

### 3. The ledger's cost buckets (`agents-usage-ledger` decisions 3–5)

`Figures.cost` becomes three maps, one per `Billing`: `billed`, `subscription`, `unknown` (`cost` in the file and on the wire keeps meaning `unknown`, so an older ledger's costs load as unknown). Ownership and last values stay per `Figure::Cost(Currency)`, so a `RunTotal` keeps its continuity across a login change; what changes is where a delta lands: each `FiguresReport` carries the `Billing` at report time (the shell computes it with `billing_of` as it sets the profile and time), and the fold adds the delta to that bucket of today's row and records the bucket in the contribution, so a takeback or a fall comes out of the bucket it went into (spec "A login changed mid-session": 0.10 subscription, then 0.25 total billed adds 0.15 billed). Tokens, requests and turns are not split. Ruled out by the types: a cost without its currency or its bucket; a sum across buckets.

### 4. Months (D10.3)

`DayKey` gains `Month(YearMonth)` (UTC). Pruning merges rows of days before the last 90 into their month's row per profile, agent and model, oldest first, until under `MAX_ROWS`; existing `Before` rows are kept as they are (no split is possible) and still count in all-time totals (spec "Rows merged before months"). "This month" is from the 1st of the client's UTC month to today; "Last month" its previous month, wholly within the last 90 days, so always day-exact. `USAGE` gains `until?: u32`; a `Month` row counts in a span only when the span holds its whole month, a `Before` row only for all time.

### 5. Sessions (D10.3)

`USAGE.sessions?: true` asks for the sessions the ledger follows (its conversation entries, `agents-usage-ledger` decision 9) whose last report falls in the span: newest first, at most `MAX_USAGE_SESSIONS` (50), each `{agent, title?, session, profile?, model?, first_day, last_day, figures}` where `figures` is the session's whole total (the sum of its contributions, buckets kept apart), and `more_sessions` the count left out. Whole totals rather than the span's share: a session's contributions are merged past 64 per figure, so a span's share of a long session would be approximate; the section says "with their totals" (spec "Usage section lists the period's sessions"). Retired sessions (idle 90 days) aren't listed, which only matters for "All time". The list fits the reply's 640 KiB budget (50 entries of 256-byte texts).

### 6. The session's total in the zone (D10.3)

After each fold that changes a conversation's cost, the core stamps the conversation's total, `Ledger::conversation_cost(key) -> Vec<SpentCost { billing, currency, nano }>`, onto that session's conversation as `details.spent` and sends it. The zone's `Cost` row reads `details.spent` when present, else `details.cost` (an older core, or no ledger): each billed amount, then each subscription amount followed by `list price`, then each unknown one, joined by commas, formatted as today (`cost_label`). The agent process's own figure stays in `details.cost` and in the dump (`cost=` and the new `spent=`), so nothing is reconciled silently. The ledger's save cadence is unchanged; stamping is a pure read of the ledger after `apply`.

### 7. Plans in the section

The ledger keeps per `(profile, agent)` the last `{billing, label?, plan?, at}` (at most 256 entries, as limits), from each login change; `USAGE_LEDGER.plans` carries them. The section shows the label (`Claude Max`, `Anthropic API key`) beside the profile's limits, or `Subscription (set in the profile)`/`API, billed per use (set in the profile)` when the client's profile sets `billing`.

### 8. The wire and the files (`process R4`–`R6`, `R15`)

All fields are optional and omitted when unset, so every existing encoding stays byte for byte (`process R5`); they amend client protocol 4 in place by the user's rule. Versions meeting: an older core ignores `billing`, `until` and `sessions` (it answers a 7-day-style span from `since` and no sessions; the section shows "this host can't list sessions" and labels its cost unknown); an older client ignores `billed`, `subscription`, `sessions`, `plans`, `login` and `spent`, reading `cost` as before (then only unknown cost: acceptable while the user is the only consumer). The ledger file format 1 gains `billed`/`subscription` maps, month day keys (`"m:2026-07"`), `plans`, and the bucket in each contribution; an older build ignores the unknown fields, but a month day key is a row it can't read, so it keeps the whole file aside (renamed, never overwritten, `agents-usage-ledger` decision 9) and starts a new ledger: a downgrade past this change loses the ledger's view, never its file. The agent checkpoint gains `billing` and the conversation's `login` and `spent`.

Transcripts: `client-usage-until`, `client-usage-sessions`, `client-usage-ledger-billing` (rows with all three buckets, sessions, `more_sessions`, plans), `client-spawn-agent-billing`, `client-agent-restart-billing`; a conversation with `login` and `spent` in `brindle-transcript`; existing ones unchanged. Decoders fuzzed. ACP fixtures for both auth status shapes derived from the JOB C logs with the email and organization replaced by placeholders, then asserted absent from the decoded form.

### 9. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

The login and total ride in each conversation's checkpoint and survive a core restart and an upgrade; the connection's login is memory only and refilled by the agent's next auth status (it sends one at each prompt). Billing settings ride in the session's checkpoint. The ledger's buckets, months and plans are in its file, saved as today. A Brindle crash changes nothing. The holder is untouched.

### 10. How the Usage section composes with `agents-quota-status`

Top to bottom, per the section's layout today: the period Select (this change adds two options); each host's Card holding, first, the limits per profile (`agents-quota-status` adds every pool, the old mark and the fresh read; this change adds the plan label to each profile's group header), then the totals Table (this change splits cost into three columns), then the sessions Table (this change). Each change owns its rows and requirements: `agents-quota-status` only adds requirements to `settings-dialog`, and this change alone modifies "Usage section keeps Brindle's count apart from the agents' figures", so the two deltas never touch one requirement. Whichever lands second places its part in the order above; no shared code but `UsageModel`, whose fields each adds.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The two new periods | Select, https://ui.shadcn.com/docs/components/select (the section's existing period choice) | none |
| Billed, list-price and unknown cost columns, with a caption saying what each means | Table, https://ui.shadcn.com/docs/components/table (TableHead per column, TableCaption) | approved gap G30, unchanged: new columns |
| The sessions list per host | Table (G30) under its own CardDescription-headed block in the host's Card, https://ui.shadcn.com/docs/components/card | approved gap G30 |
| "N more sessions" | a last TableRow, as the totals' "N more rows" | none |
| A profile's plan label | Badge (`outline`), https://ui.shadcn.com/docs/components/badge, in the profile's ItemGroup header | none |
| The "Billing" choice in the profile editor | Select, as the editor's other choices, with a FieldDescription note (https://ui.shadcn.com/docs/components/field) | none |
| The zone's `Cost` row with `list price` | AI Elements Context's cost row (`ContextValues::cost`, approved gap G10) | none: the owner's text |

No new gap.

## Risks / Trade-offs

- [An agent that reports no login (Copilot, Gemini, Antigravity)] → its costs are `Unknown` unless the profile sets `billing`; Copilot reports credits, not currency, so nothing changes for it today.
- [Claude's figure under an API key is a list-price estimate; Bedrock and gateways may bill differently] → the section says the invoice is the record; no correction is attempted (D10.4).
- [A login switch between a cost report and the next auth status] → Claude sends its auth status at each prompt's start, before the turn's costs; a switch mid-turn lands at the next report.
- [Sessions listed with whole totals, not the period's share] → labelled; exact per-period shares would need per-day contributions without the 64 cap.
- [An older client against a newer core shows only unknown cost] → in-place amendment by the user's rule; Brindle upgrades remote cores from the newer client.

## Migration Plan

Old ledgers load with every cost unknown and their `Before` rows kept; new costs carry their bucket from the first report after the upgrade. Rollback: before any month row exists, an older build reads the file, ignoring the buckets (its next save drops the billed and subscription amounts, keeping the unknown ones and every other figure); once a month row exists, it keeps the file aside and starts anew (decision 8).

## Open Questions

- Antigravity's `_meta.antigravity.tier.name` ("Google AI Pro") and Copilot's `auth.getStatus` `authType` as plan labels for agents that send no auth status: small additions to decision 7 once the user wants them.
- Whether the zone should also show the current agent process's cost beside the session's total; recommended no (the dump has it).
