# Design

## Context

See `proposal.md` for why. Facts this design rests on (research-usage.md §C, captures at f0ec50ed and 79e6c920 on `capture/feedback-batch-20261217`, cited and not copied):

- **What the agents say of their login.** claude-agent-acp (0.112–0.118, `src/auth-status.ts`) sends `_auth/status_update {authStatus: {kind, label, detail?, account?: {plan, email, organization}}}` and ACP's stabilised `auth/status_update {state, accounts: [{label, description?, active, email?, organization?, _meta: {claudeCode: {kind, plan?, detail?}}}]}` (https://agentclientprotocol.com/announcements/auth-status-stabilized), at `initialize`, at each `session/new` and at the start of each prompt; JOB C saw both on Claude and Codex. `kind` is `account` (a subscription; `plan` raw, such as `max`, label "Claude Max"), `api_key` (label "Anthropic API key", detail `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `env` or `API key helper`), `external` ("AWS Bedrock", "Google Vertex AI", "Azure AI Foundry", …), `gateway`, `none`. An API key outranks a stored subscription login, as Claude Code's own precedence, so the reported kind is what pays for the turn. Codex sends the same shape ("ChatGPT Free", "ChatGPT Plan"). Antigravity names its tier in `session/new`'s `_meta`; Copilot says nothing in-band.
- **What the captures add** (their structure read with every value masked): Codex's `auth/status_update`, sent right after its `_auth/status_update`, names no kind and no plan, only the label. ACP's own account (`AuthAccount` in the schema crate) also has `name`, the user's display name, beside `email` and `organization`; its states are `authenticated`, `unauthenticated`, `not_required` and `unknown`. Every captured login is a subscription.
- **Today** these are `NotificationKind::Other`, routed to nobody and never logged "since some carry the account's email" (`acp/forms.rs`). The schema crate (`=1.22.0`) has `unstable_auth_status`, off.
- **Cost.** Every Claude capture under Max carries `usage_update.cost {amount, currency: "USD"}`: cost alone can't tell the plan. The ledger keeps cost as `Figures.cost: BTreeMap<Currency, Nano>` per row `(day, profile, agent, model)`, a `RunTotal` per agent process, never summed across currencies; `USAGE {req, since?}` answers per profile, agent and model; rows older than 90 days merge, past `MAX_ROWS`, into one `Before` row per profile, agent and model (`agents-usage-ledger` decisions 3–11). The zone shows `SessionDetails.cost`, the current agent process's figure.
- **Decisions on file.** Reported figures only, no price tables (`agents-usage-ledger` decision 2; D10.4). The ledger's format 1 and client protocol 4 are amended in place (the user's rule while they are its only consumer).

### What changed since the proposal

Main moved between 2026-12-18 and 2026-12-22. None of it changes what the user sees of this change:

- `agents-quota-status` landed first, with `RouteKey::Connection`, `Connection::read_connection_line` and the pattern of handing a process's state to its members and joiners (`Input::Quota`). The login takes the same way (decision 1).
- The reported limits are in one card, "Reported by the agents", after each host's card and the "All hosts" sum, not inside each host's card. Decision 10 places the plans there.
- `agents-usage-antigravity` reads a profile's limits with no session, so a profile may have limits and no login; it then shows no plan.
- Settings is a tab with a sidebar; the profile editor also has "Ask for directory" and the secrets' rows. "Billing" goes after "Share agent process". A key handed to an agent from the secrets store is one more source Brindle doesn't look at to guess the plan (decision 2).
- Names taken: `brindle-transcript` has a `LoginKind` (how a login method runs), so the login's kind is `AccountKind`; `USAGE_LEDGER.conversations` is already the count of conversations, so the list is `listed`.

## Goals / Non-Goals

**Goals:**

- Know, per agent process and without guessing, whether its cost is billed or a subscription's list-price figure, and keep every cost under that answer.
- Totals that match how money is counted: calendar months, per conversation, billed apart from notional.
- Never hold an account's email, organization or user name.

**Non-Goals:**

- Estimating a cost the agent doesn't report (D10.4), or converting Copilot's AI credits to money.
- Budgets, alerts or Brindle's own caps (D10.5); the agents' own caps show through `agents-quota-status` (Claude's extra usage).
- Reading environment variables, `apiKeyHelper`, the secrets store or credential files to guess the plan (D10.1).
- Antigravity's tier and Copilot's `auth.getStatus` as plan labels (Open Questions).

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `AccountKind`, `Login`, `Billing`, `SpentCost`; `SessionDetails.login`, `.spent` | shared types (`types R1`) | `brindle-transcript`, `transcript/src/billing.rs`, `transcript/src/event.rs` |
| `USAGE.until?`, `USAGE.conversations?`, `UsageFigures.billed`/`.subscription`, `USAGE_LEDGER.listed`/`.more_conversations`/`.plans`, `BillingSetting` on `SPAWN_AGENT.billing?` and `AGENT_RESTART.billing?` | codec (`process R6`) | `brindle-remote-protocol`, `remote-protocol/src/client.rs` |
| Reading both auth status messages, keeping the kind, plan and label alone | pure, ACP v1 only (`ports R14`) | `remote-agent/src/acp/v1/decode.rs` |
| `NotificationKind::AuthStatus`, the dialect item | forms and seam | `acp/forms.rs`, `acp/dialect.rs` |
| The process's login, handed to members | pure | `acp/share.rs` (`RouteKey::Connection`, as the quota's) |
| The conversation's `details.login` and `.spent`, each report's `Billing` | pure (the reducer) | `acp/reduce/billing.rs`, `acp/reduce/usage.rs` |
| `billing_of(setting, login) -> Billing` | pure (`fcis R1`) | `remote-agent/src/usage/mod.rs` |
| Cost buckets in the fold, month rows, the span and conversation queries, plans, the conversation's total | pure | `usage/fold.rs`, `usage/query.rs`, `usage/file.rs` |
| Handing a login to the members, a total to its session; `billing` on the session | server role (loop) | `remote-agent/src/server/core/processes.rs`, `core/agents.rs`, `core/usage.rs` |
| The `billing` key, its finding, the editor's choice | config and dialog | `src/config.rs`, `src/settings_dialog/` |
| Periods, columns, sessions, plans | GPUI-free model | `src/settings_dialog/usage_model.rs` |
| The zone's cost text | GPUI-free model | `src/agent/model/usage.rs` |
| The views | shell, composes only (`design R5`) | `src/settings_dialog/usage.rs`, `src/agent/view.rs` |

## Decisions

### 1. Reading the login (D10.1; `ports R14`; `railway R5`)

Both messages are hand-decoded in `acp/v1/`, as `agents-quota-status` decides for quota (its decision 2: tolerant per field, the pin unmoved). The form:

```rust
pub enum AccountKind { Subscription, ApiKey, External, Gateway, None, Unstated, Other(String) }
pub struct Login { pub kind: AccountKind, pub plan: Option<String>, pub label: Option<String> }
```

- `_auth/status_update`: `authStatus.kind` (`account` → `Subscription`, `api_key` → `ApiKey`, `external`, `gateway`, `none`, else `Other`; absent is `Unstated`), `label`, `account.plan`.
- `auth/status_update`: the account whose `active` is true (else the first), its `label`; `_meta.claudeCode.{kind, plan}` when present; with no kind, `state` `unauthenticated` is `None`, anything else `Unstated`.
- **Privacy at the decoder:** the form holds what the spec names and nothing else, so no later code can keep, log or send the rest. There is no `extra` and no `detail`: a list of keys to drop would have let ACP's `name` through, and would let through the next such field. The values under any key that contains `email`, `org`, `name` or `user`, whatever its case (`emailAddress`, `orgName`, `displayName`), at any depth of the message, are read only to compare; a value under a key that contains `plan`, `type` or `kind` (`plan`, `planName`, `organizationType`, `user.type`), inside one too, stays the login's own. Texts are compared by their letters and digits alone, so spacing, punctuation and control characters hide nothing. A kind, plan or label is dropped when its words spell one of those values, when it holds one of 6 characters or more anywhere, when a word of it is the email's login name (with or without its `+` tag), a word of that login (`jane` and `doe` of `jane.doe`), or a word of the user's name, each of 3 letters or more, or when it holds an email address (specs "A label that names the user" and "A label that names the user in part"); a kind so dropped reads as `Unstated`. An organization's words are not looked for one by one, since they are often ordinary (`Example Team`). A user whose name or login is a label's own word, such as `Max`, loses that label and plan, and never the kind. A unit test feeds both shapes with each of them and asserts its bytes appear nowhere in the form's encoding or its `Debug` output. `forms.rs`'s comment changes from "ignored" to say so.
- Texts are cut to 256 bytes; anything unreadable leaves the kept login (spec "Unreadable").
- **A login said again** (`Login::after(kept)`): Codex follows its `_auth/status_update` with a stable message that names the same label and no kind, which would turn a subscription into an unknown one. A login with no kind, and no label or the kept one's, keeps the kept one (spec "A login said again without its kind").

These notifications name no session, so they take `RouteKey::Connection`, and the connection keeps the process's last `Login`, handed to every member when it changed and to every joiner, as `Input::Login`, which sets the conversation's `details.login`. A message that does carry a `sessionId` goes to that session alone. The session forgets the login when it joins a process, so one from a process that ended never says how the next is paid for; a conversation that opens takes what its process said, or none.

**The line in progress.** The raw line is only ever in the core's memory and the holder's tail, but for one path: a connection checkpoint taken while a line arrives stores its bytes, and Claude sends its auth status right behind the greeting's answer, which checkpoints. A short line in progress therefore stays in the tail, and the checkpoint's base at its start; only one past `CHECKPOINT_AFTER`, which is why the line is stored at all (`agents-shared-process` decision 14), is held.

### 2. How a cost was paid for (D10.1, D10.2; `types R1`)

```rust
pub enum Billing { Billed, Subscription, Unknown }
pub enum BillingSetting { Auto, Subscription, Api }    // the profile's `billing`
pub fn billing_of(setting: BillingSetting, login: Option<&Login>) -> Billing;
```

`Api` → `Billed`; `Subscription` → `Subscription`; `Auto` → the login: `Subscription` kind → `Subscription`; `ApiKey`, `External`, `Gateway` → `Billed` (each is charged per use; the cost the agent reports is its list-price estimate of that charge); `None`, `Unstated`, `Other` or no login → `Unknown`. Pure and table-tested. `BillingSetting` is the wire's (`brindle-remote-protocol`), as `Suggestions` is.

The profile's setting reaches the core on `SPAWN_AGENT.billing?` and `AGENT_RESTART.billing?` (`"subscription"` or `"api"`, omitted for `auto`), kept on the `AgentSession` and in its checkpoint's `usage` object beside the run, so a core restart keeps it. A shared process's members may differ: each member's reports use its own setting with the process's login.

### 3. The ledger's cost buckets (`agents-usage-ledger` decisions 3–5)

`Figures.cost` becomes three maps, one per `Billing`: `billed`, `subscription`, `unknown` (`cost` in the file and on the wire keeps meaning `unknown`, so an older ledger's costs load as unknown). Ownership and last values stay per `Figure::Cost(Currency)`, so a `RunTotal` keeps its continuity across a login change; what changes is where a delta lands: each `FiguresReport` carries the `Billing` at report time (the reducer, which holds both the session's setting and its login, computes it with `billing_of`), and the fold adds the delta to that bucket of today's row and records the bucket in the contribution, so a takeback or a fall comes out of the bucket it went into (spec "A login changed mid-conversation": 0.10 subscription, then 0.25 total billed adds 0.15 billed). A `RunTotal`'s contribution also names its run (`run`, optional in the file), so when one agent process's total falls while the conversation has a newer one, it takes back its own amounts first, then those that name no run (an older file's, or several runs' merged), and another run's only so that the conversation's sum stays right. Tokens, requests and turns are not split. Two contributions of different buckets are never merged (decision 4 says which are). Ruled out by the types: a cost without its currency or its bucket; a sum across buckets.

### 4. Months (D10.3)

`DayKey` gains `Month(YearMonth)` (UTC). Pruning merges rows of days before the last 90 into their month's row per profile, agent and model, oldest first, until under `MAX_ROWS`; existing `Before` rows are kept as they are (no split is possible) and still count in all-time totals (spec "Rows merged before months"). "This month" is from the 1st of the client's UTC month to today; "Last month" its previous month, wholly within the last 90 days, so always day-exact. `USAGE` gains `until?: u32`; a `Month` row counts in a span only when the span holds its whole month, a `Before` row only for all time.

**A conversation's contributions.** Pruning is not the only thing that merges days. Each figure of a conversation remembers which rows it added to, so a fall or a takeover can take it back, and merging two of those contributions moves the newer's amount to the older's row. `agents-usage-ledger` merged the two oldest past 64, whatever their days, which moved a long conversation's cost into an earlier month. `to_merge` (`usage/fold.rs`) decides it now, never across buckets and never changing an all-time total:

| Contributions of the figure | What merges | What stays exact |
| --- | --- | --- |
| up to 64 (`MERGE_PAST`) | nothing | everything |
| 65 to 512 | two of the same row and run, else two of the same model and month, both before the last 90 days | each day of the last 90, each month, each model |
| past 512 (`MAX_CONTRIBUTIONS`) | also, in this order: two of the same row; two old ones of a month; two of a month and model; two of a month | each month |
| past 512, all of different months | two of the same bucket | the all-time totals |

So a figure may remember more than 64: up to one contribution for each day, model, bucket and run of the last 90 days, and one for each month before. Getting past 512 takes one conversation with more than five of those on every one of the 90 days, and one month alone outgrows it only with hundreds of models. A day's amount may then be counted on an earlier day of the same month, or on another model, so "7 days" can be off while "This month" and "Last month" are not. The last line needs contributions in over 170 different months, and is there so the bound always holds.

### 5. Conversations (D10.3)

`USAGE.conversations?: true` asks for the conversations the ledger follows (its conversation entries, `agents-usage-ledger` decision 9) active in the span, that is, which last reported in it or have a contribution to one of its days, so one worked on in November and again in December is in both months' lists: the last active first, at most `MAX_USAGE_CONVERSATIONS` (50), each `{agent, title?, session, profile?, model?, first_day, last_day, figures}` where `figures` is the conversation's whole total (the sum of its contributions, buckets kept apart), and `more_conversations` the count left out. The reply's list is `listed` (`conversations` is the count it always had), present and maybe empty when asked for, absent otherwise, so a core that ignored the request is told apart from one with nothing to list. `title` is the conversation's, which the ledger didn't keep: it now keeps each conversation's title and first day, both optional in the file (a conversation from before has no title until it next changes, and its first day is its earliest contribution's). `model` is the one with the most tokens. Whole totals rather than the span's share: the row then reads as the conversation's own `Cost` does in its zone, and a share of days already merged by month couldn't be given; the section says "with their totals" (spec "Usage section lists the period's conversations"). Retired conversations (idle 90 days) aren't listed, which only matters for "All time". A conversation that a session runs never retires: its process goes on from the totals it last reported, and forgetting them counted the whole total again at its next report. The core's shell names the sessions' conversations before each fold (`Ledger::hold`), and none retires for being idle while a session is still being adopted, since its conversation isn't known yet. The list and the plans share the rows' 640 KiB budget, each with a bound of its own (128 KiB and 64 KiB), and the rows get what is left.

### 6. The conversation's total in the zone (D10.3)

After each fold that changes a conversation's cost, and when a conversation opens (a continued one has a total before its new process reports), the core steps the session with the conversation's total, `Ledger::conversation_cost(key) -> Vec<SpentCost { billing, currency, nano }>`, as `Input::Spent`; the reducer sets `details.spent` and sends the conversation when it changed. Every other session running the same conversation is stepped with the new total too. At most 32 costs are sent (`MAX_SPENT`); past that, which only made-up currency codes reach, the log says once that some were left out. A host with no ledger never does. The zone's `Cost` row reads `details.spent` when present, else `details.cost` (an older core, or no ledger): each billed amount, then each subscription amount followed by `list price`, then each unknown one, joined by commas, formatted as today (`cost_label`). The agent process's own figure stays in `details.cost` and in the dump (`cost=` and the new `spent=`), so nothing is reconciled silently. The ledger's save cadence is unchanged; stamping is a pure read of the ledger after `apply`.

### 7. Plans in the section

The ledger keeps per `(profile, agent)` the last `{billing, label?, plan?, at}` (at most 256 entries, as limits), from each login change, reported by the reducer as `UsageReport::Plan`; `USAGE_LEDGER.plans` carries them (`UsagePlan`). The section shows the label (`Claude Max`, `Anthropic API key`) beside the profile's limits, or `Subscription (set in the profile)`/`API, billed per use (set in the profile)` when the client's profile sets `billing`.

### 8. The wire and the files (`process R4`–`R6`, `R15`)

All fields are optional and omitted when unset, so every existing encoding stays byte for byte (`process R5`); they amend client protocol 4 in place by the user's rule. Versions meeting: an older core ignores `billing`, `until` and `conversations` (it answers a 7-day-style span from `since` and no `listed`; the section shows "this host can't list conversations" and labels its cost unknown); an older client ignores `billed`, `subscription`, `listed`, `plans`, `login` and `spent`, reading `cost` as before (then only unknown cost: acceptable while the user is the only consumer). The ledger file format 1 gains `billed`/`subscription` maps, month day keys (`"m:2026-07"`), `plans`, each conversation's `title` and `first_day`, and the bucket and the run in each contribution; an older build ignores the unknown fields, but a month day key is a row it can't read, so it keeps the whole file aside (renamed, never overwritten, `agents-usage-ledger` decision 9) and starts a new ledger: a downgrade past this change loses the ledger's view, never its file. The agent checkpoint gains `billing` and the conversation's `login` and `spent`.

Transcripts: `client-usage-until`, `client-usage-conversations`, `client-usage-ledger-billing` (rows with all three buckets, conversations, `more_conversations`, plans), `client-spawn-agent-billing`, `client-agent-restart-billing`; a conversation with `login` and `spent` in `brindle-transcript`; existing ones unchanged. Decoders fuzzed. ACP fixtures for both auth status shapes derived from the JOB C logs with the email and organization replaced by placeholders, then asserted absent from the decoded form. JOB C ran on subscriptions alone, so the API key, external and signed-out fixtures are written by hand from the shapes the Context describes, and named `-reconstructed`.

### 9. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

The login and total ride in each conversation's checkpoint and survive a core restart and an upgrade; the connection's login is memory only and refilled by the agent's next auth status (it sends one at each prompt), while a session adopted with its process takes its own back from its conversation. A core killed after a new process greets and before its conversation opens again takes back the ended process's login instead, until the next auth status, which comes at the next prompt's start. Billing settings ride in the session's checkpoint. The ledger's buckets, months and plans are in its file, saved as today. A Brindle crash changes nothing. The holder is untouched.

### 10. How the Usage section composes with `agents-quota-status`

Both `agents-quota-status` and `agents-usage-antigravity` have landed. Top to bottom, as `render_usage` lays the section out: the period Select (this change adds two options); each host's Card with the totals Table (this change splits cost into three columns; `figure_columns` shows a column in every host's table and in the sum's when any host's row or the sum has that figure, so every table has the same ones) and, new, a Card after it titled `<host> · conversations` with the conversations Table, whose figures are `Tokens`, the costs and Copilot's credits, a column there when any listed conversation has it; the "All hosts" Card with the sum (the same three columns), which says how many of the hosts listed it is the sum of, leaving out one that answered but can't total a calendar month; and the "Reported by the agents" Card with each profile's limits, where this change adds the plan label, on the first item drawn for the profile, or on one of its own for a profile whose limits draw none. The hosts' cards say that days and months are in UTC.

**Token counts (the user's decision of 2026-12-22).** Both tables draw them short with the zone's own formatter (`tokens` in `src/agent/model/usage.rs`, `12.3M`, `123k`, extended to billions), and each cell's name for assistive technology and the dump keep the whole count. Costs, turns and requests are never shortened. The totals keep Input, Output, Cache read, Cache write and Thinking apart; a conversation has one `Tokens`, its input, output, cache reads and cache writes. The ledger keeps those four from overlapping (`token_figures`), and thinking is left out because it is part of the output: in every captured prompt answer that gives both a total and thinking (110 of them, across the agents), the total is the sum without it. The caption under the list says so. Turns and requests are in the totals only.

**Column widths.** `table::Table`'s columns were equal-width, a constraint `ui/README.md` listed, and at the default 1000 px window the totals table's ten columns broke a cost of $100. They are now sized to their content, as a browser sizes shadcn's Table, so this is the reference and not a new gap; the constraint that remains is that a cell wraps where the reference's scrolls sideways. A column has two widths, its widest cell on one line and its longest word, number or date. When all fit, each has the first and the spare is shared in proportion; when they don't, each gives way in proportion to the difference, so none breaks a word before all are at their longest. Below that, words break before numbers do. A longest word counts only to 12 ems of the text size (168 px at the table's 14): a title that is one long word (a path, a URL, an identifier, kana) would otherwise be a column that can't wrap, and the dates and numbers beside it would shrink to give it room. Past the cap it breaks inside its own cell, and numbers, dates and ordinary words still don't.

gpui 0.3.0 has no table layout, a row must stay a box of its own (its line, its fill, its accessibility node), and an element learns its width only after its height is settled. So `column_tracks` (`ui/src/primitives/columns.rs`, pure) gives the decision as flex terms, a basis, a grow and a shrink factor and a floor, which every row shares, and a test holds the drawn columns to a browser's widths. Texts are measured when one of them, the font or the size changes, and a frame with the same ones only compares them (`process R14`). The sum's table has its own widths, so its columns no longer stand under a host's. This change touches none of the requirements those two added.

### 11. Which model a cost is on (the user's idea, 2026-12-22)

`agents-usage-ledger` decision 4 put a cost on the row of the session's `model` option, whose value for Claude is an alias (`opus`, `default`), while its answers list tokens by full id (`claude-opus-5-5`). So one model had two rows, one with the cost and one with the tokens. The start-up list doesn't tie the two: it gives `opus` the name "Opus 5.5" and no id.

The cost message does. claude-agent-acp sends each cost as a `usage_update` of the session with `_meta["_claude/model"]`, the full id: on all 131 captured costs (0.112.0 to 0.117.1), always the selected model's, and in the 123 turns that had one, always the listed model with the most tokens. So nothing is mapped or guessed:

- `model_ran` (`acp/v1/decode.rs`) reads the id into `UsageUpdate.model` (`ports R14`). It is the agent's text: taken when it is text, not blank, with no control character and within the ledger's 256 bytes, else none, and the update is read all the same (`railway R5`). It stays in the conversation's `details.usage` as sent.
- The reducer reports the cost with that model, else the option's value as before. Only the message's own id counts, not an earlier one's, so a message without one is not given a model it didn't name.
- The fold needs no change. A `RunTotal`'s last value is the process's whatever the model, so what a report adds goes to the model it names, and a fall takes back the newest amounts from the rows they are on.

**A helper's cost** can't be told apart: Claude lists a second model in about half its turns (a small Haiku, a median 1.3% of the tokens), and the message has one amount. It is all on the main model's row, and the caption under a host's table says so, or the helper's dash would read as free.

**Costs already counted** keep their rows, `opus` among them. Which model an alias meant when they were counted isn't in the file, and an alias moves when a new model comes out. A period that spans the update shows both rows, and "All time" keeps them.

**Not seen in a capture:** a model changed between two turns of one agent process, and a subagent on another model than its session's. Either way each amount goes to the model its message names. Whether a subagent's cost names the subagent's model is asked for as a capture; the caption's "main model" would be wrong for it.

Copilot has the same split for another reason: its answers name no model. That is `agents-usage-copilot-model`.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The two new periods | Select, https://ui.shadcn.com/docs/components/select (the section's existing period choice) | none |
| Billed, list-price and unknown cost columns, with a caption saying what each means | Table, https://ui.shadcn.com/docs/components/table (TableHead per column, TableCaption) | approved gap G30, unchanged: new columns |
| The conversations list per host | Table (G30) in a Card of its own after the host's, https://ui.shadcn.com/docs/components/card, as the section's other cards; never a Card in a Card | approved gap G30 |
| "N more conversations" | a last TableRow, as the totals' "N more rows" | none |
| A profile's plan label | Badge (`outline`), https://ui.shadcn.com/docs/components/badge, in the first Item of the profile's ItemGroup in the "Reported by the agents" Card | none |
| The "Billing" choice in the profile editor | Select, as the editor's other choices, with a FieldDescription note (https://ui.shadcn.com/docs/components/field) | none |
| The zone's `Cost` row with `list price` | AI Elements Context's cost row (`ContextValues::cost`, approved gap G10) | none: the owner's text |

No new gap. G30's Table is closer to its reference: its columns are sized to their content (above).

## Risks / Trade-offs

- [An agent that reports no login (Copilot, Antigravity)] → its costs are `Unknown` unless the profile sets `billing`; Copilot reports credits, not currency, so nothing changes for it today.
- [Claude's figure under an API key is a list-price estimate; Bedrock and gateways may bill differently] → the section says the invoice is the record; no correction is attempted (D10.4).
- [A login switch between a cost report and the next auth status] → Claude sends its auth status at each prompt's start, before the turn's costs; a switch mid-turn lands at the next report.
- [Conversations listed with whole totals, not the period's share] → labelled (decision 5).
- [One conversation past 512 contributions of a figure counts a day's amount on an earlier day of its month] → it takes more than five models and ways of paying on each of 90 days; the months stay exact (decision 4).
- [The file's 16 MiB is the only bound on the whole ledger, and a ledger past it isn't saved] → known limit. Real use is far from it (two models a day for 179 conversations each active for 90 days came to 6.9 MB; three new conversations a day, each active for 60 days in two processes a day, to 15.9 MB), but 30 new ones a day, each active for 10 days, came to 20.8 MB. The figure bound of 512 brings it nearer than 64 did. The core keeps counting in memory, says in its log and in each reply (`unsaved`) that it can't save, and a restart then loses what the file lacks; a bound on the ledger as a whole is a change of its own.
- [An older client against a newer core shows only unknown cost] → in-place amendment by the user's rule; Brindle upgrades remote cores from the newer client.

## Migration Plan

Old ledgers load with every cost unknown and their `Before` rows kept; new costs carry their bucket from the first report after the upgrade. Rollback: before any month row exists, an older build reads the file, ignoring the buckets (its next save drops the billed and subscription amounts, keeping the unknown ones and every other figure); once a month row exists, it keeps the file aside and starts anew (decision 8). What an older build already moved into an earlier month, merging a long conversation's contributions, stays there: nothing in the file says where it came from. An older build keeps the newest 64 contributions of a figure, so after going back and forward again a long conversation's total reads low, while its rows are untouched. Its contributions also lose their buckets then: a conversation keeps its former billed and subscription amounts as unknown, while its rows have lost them.

## Open Questions

- Antigravity's `_meta.antigravity.tier.name` ("Google AI Pro") and Copilot's `auth.getStatus` `authType` as plan labels for agents that send no auth status: small additions to decision 7 once the user wants them.
- Whether the zone should also show the current agent process's cost beside the conversation's total; recommended no (the dump has it).
