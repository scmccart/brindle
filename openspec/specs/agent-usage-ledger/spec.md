# agent-usage-ledger Specification

## Purpose

Each host's terminal server keeps a usage ledger of the agent conversations Brindle started there: figures the agents themselves reported, totalled by UTC day, agent profile, agent and model, read by Brindle for its settings dialog.

## Requirements

### Requirement: Each host's server keeps a usage ledger
Each terminal server SHALL keep one usage ledger for its host, counting only the agent conversations started through it. A conversation SHALL be counted once, by its agent and ACP session id, whichever session, agent process or client ran it. The ledger SHALL count tokens (input, output, cache read, cache write, thinking), requests, turns, and the cost, AI credits and premium requests the agent reported.

#### Scenario: A turn is counted
- **WHEN** an agent session of profile `Claude` answers a prompt with usage of 1200 input and 80 output tokens for model `claude-sonnet-5-5`
- **THEN** the host's ledger holds, for today's UTC day, profile `Claude`, that agent and that model, 1200 input tokens, 80 output tokens and 1 turn

#### Scenario: A continued conversation
- **WHEN** a conversation counted with 1 turn is continued in a new agent session and answers one more prompt
- **THEN** the ledger holds 2 turns for it, and the first turn's figures once

#### Scenario: A conversation Brindle didn't start
- **WHEN** an agent's own history holds a conversation no session of this server started
- **THEN** the ledger holds nothing of it

### Requirement: The ledger holds only reported figures
The ledger SHALL hold only figures an agent reported, over ACP or in its own files beside the session, and counts of what Brindle saw (turns, conversations). It SHALL NOT estimate a cost from tokens or price tables. A figure the agent didn't report SHALL be absent, not zero.

#### Scenario: No cost reported
- **WHEN** an agent reports tokens for its turns and never a cost
- **THEN** the ledger holds its tokens and no cost for it

#### Scenario: Each currency apart
- **WHEN** one conversation reports a cost in `USD` and another in `EUR`
- **THEN** the ledger holds two amounts, one per currency

### Requirement: A reported running total is the conversation's value
When an agent reports a running total, such as ACP's cumulative cost, it SHALL be taken as that figure's value for its conversation, replacing the one kept rather than adding to it. A total that starts again in a new agent process SHALL count as that process's own, beside the earlier ones. A total that falls SHALL lower the count by the same amount.

#### Scenario: A cost grows
- **WHEN** a conversation's agent reports a cost of 0.10 USD, then 0.25 USD
- **THEN** the ledger holds 0.25 USD for it

#### Scenario: A new agent process
- **WHEN** an agent reported a cost of 0.009 USD, the conversation is continued in a new agent process, and that process reports 0.005 USD
- **THEN** the ledger holds 0.014 USD for the conversation

#### Scenario: A total falls
- **WHEN** an agent process reported a cost of 0.25 USD and then reports 0.20 USD
- **THEN** the ledger holds 0.20 USD for it

### Requirement: Per-response figures fill only what no total covers
Figures from the agent's own records of each response SHALL count only for a figure the agent reports no running total or turn figure for in that conversation. Once an agent reports a total for a figure, that total SHALL replace what records or turns had counted for it.

#### Scenario: Copilot's credits
- **WHEN** a Copilot conversation's records sum to 1250000000 nano AI credits, and its prompt answers report tokens
- **THEN** the ledger holds 1.25 AI credits from the records and the tokens from the answers, not the records' tokens

#### Scenario: Codex's rollout total
- **WHEN** a Codex turn's answer reports 3411 input tokens, and the rollout's running total for the conversation then reads 14269 input tokens of which 11008 were cached
- **THEN** the ledger holds 3261 input and 11008 cache read tokens for the conversation

### Requirement: An agent's limits are kept as it reported them
The ledger SHALL keep, per agent profile and agent, the last limit figures the agent reported (its quota's pools and windows, else each window's share, reset time and status, and any credit balance), with the time they were reported. An agent process that offers quota SHALL have its other limit reports kept with its conversation only, not in the ledger. The ledger SHALL NOT compute, estimate or correct them from its own counts.

#### Scenario: Claude's windows
- **WHEN** a Claude agent reports its five-hour window at 42% resetting at 15:00 UTC
- **THEN** the ledger keeps that window at 42% resetting at 15:00 UTC with the report's time, whatever its token counts

#### Scenario: The agent's quota
- **WHEN** a Codex agent of profile `Codex` offering quota answers `quota/status` with pool `codex`'s meter `primary` at 17 over `P30D` and pool `credits` exhausted
- **THEN** the ledger keeps, for profile `Codex` and that agent, both pools as sent, with the time of the answer

#### Scenario: Another report doesn't replace the quota
- **WHEN** a Claude agent offering quota has a snapshot in the ledger, then sends `_claude/rateLimit` in a `usage_update`
- **THEN** the ledger keeps the snapshot

### Requirement: The ledger survives the server's restarts
The ledger SHALL survive client exits, Brindle crashes, core restarts, upgrades and the machine's reboots. A core restart, an upgrade or a read of the agent's files again SHALL NOT count a figure twice. A core killed without warning MAY lose the last second of figures.

#### Scenario: Core killed and adopted
- **WHEN** a conversation's ledger holds 2 turns, the core is killed with SIGKILL after its next save, and a new core adopts the session
- **THEN** the ledger holds 2 turns, and a third turn makes it 3

### Requirement: A continue the ledger doesn't know counts only what is new
When an agent session continues a conversation the ledger holds nothing of, the first running total the agent reports for the whole conversation SHALL be taken as already spent, and only what it gains later SHALL count.

#### Scenario: A conversation from before the ledger
- **WHEN** a Codex conversation started before the ledger existed is continued, and its rollout's total reads 40000 tokens, then 52000 after a turn
- **THEN** the ledger holds 12000 tokens for it

### Requirement: The ledger stays bounded without losing totals
The ledger SHALL stay within fixed bounds. Past them it SHALL merge its oldest detail into coarser rows, one per UTC calendar month, never dropping a figure from the all-time totals, and SHALL never merge a day of the last 90. A ledger file it can't read SHALL be kept aside, not overwritten, and its replies SHALL say so.

#### Scenario: Old days merged
- **WHEN** the ledger passes its row bound and holds rows older than 90 days
- **THEN** those rows merge into one row per UTC month, profile, agent and model, and the all-time totals are unchanged

#### Scenario: An unreadable ledger
- **WHEN** the core starts and its ledger file isn't one it can read
- **THEN** the file is kept under another name, a new ledger starts, and each reply says an unreadable ledger was kept

#### Scenario: Rows merged before months
- **WHEN** a ledger written by an older build holds rows merged into one row dated before its 90 days
- **THEN** those rows are kept as they are and still count in the all-time totals

### Requirement: A client reads a host's ledger
A client SHALL be able to ask a host's server for its ledger's totals since a UTC day, or for all time, by profile, agent and model, with the agents' last reported limits. Any client of the server MAY ask; the answer SHALL NOT need an agent session.

#### Scenario: Seven days
- **WHEN** a client asks for the totals since six UTC days before today
- **THEN** the server answers with the rows of those seven days and the reported limits

#### Scenario: An older server
- **WHEN** a client asks a server that doesn't keep a ledger
- **THEN** the client is told the host keeps no ledger, and nothing is sent

### Requirement: The ledger keeps the agent's quota as it comes
The ledger SHALL keep an agent's quota snapshot whether or not its conversation had opened when it came, and the same snapshot read again with its new time once the kept one is 30 minutes old. The latest limit report of a profile's agent SHALL stand, whatever its source.

#### Scenario: The quota before the conversation
- **WHEN** a Codex agent offering quota answers the greeting's `quota/status` before it answers `session/new`
- **THEN** the ledger keeps the snapshot, with the time of the answer

#### Scenario: The same quota later
- **WHEN** the ledger holds a Codex agent's snapshot reported 30 minutes ago, and the agent answers `quota/status` with the same pools and meters
- **THEN** the ledger keeps the snapshot with the time of the new answer

#### Scenario: A later process without quota
- **WHEN** a profile's agent has a snapshot in the ledger, and a later agent process of that profile that doesn't offer quota sends `_claude/rateLimit`
- **THEN** the ledger keeps that report in place of the snapshot

### Requirement: A client asks a host for fresh limits
A client on protocol 4 SHALL be able to ask a host's server for fresh limits. The server SHALL ask each of its running agent processes that offers quota and wasn't asked in the last minute, and answer once each has answered, or after 4 seconds, with the limits the ledger then keeps. The server SHALL say in its welcome that it takes the request, and a client SHALL send it only to a server that said so.

#### Scenario: Fresh limits
- **WHEN** a host runs a Codex agent process offering quota, last asked 5 minutes ago, and a client asks for fresh limits
- **THEN** the server asks the agent, and its answer holds the agent's new snapshot

#### Scenario: Asked a moment ago
- **WHEN** the agent process was asked 20 seconds ago and a client asks for fresh limits
- **THEN** the server answers at once with the limits it keeps, without asking the agent

#### Scenario: An agent that doesn't answer
- **WHEN** an agent process doesn't answer `quota/status` within 4 seconds
- **THEN** the server answers with the limits it keeps, and keeps the agent's later answer when it comes

#### Scenario: An older server
- **WHEN** a client connects to a server whose welcome doesn't say it takes the request
- **THEN** the client asks it for no fresh limits, and reads the limits in its ledger's answer as before

### Requirement: A fresh limits read reaches Antigravity profiles
A client's ask for fresh limits SHALL be able to name a session, or agent profiles with their program and environment, and the server SHALL read Antigravity's limits for each named Antigravity profile, running or not, keeping the read in the ledger as that profile's limits. A read that failed SHALL be answered with its reason and time beside the profile's last kept limits.

#### Scenario: A profile with no zone
- **WHEN** no Antigravity agent runs on the host and the client asks for fresh limits naming profile `Antigravity` with program `agy`
- **THEN** the answer holds that profile's limits as `agy usage` read them

#### Scenario: A failed read
- **WHEN** the profile's read exits with 1
- **THEN** the answer holds the profile's last kept limits and says the read failed, why, and when

### Requirement: A long conversation's figures stay in their month
However long a conversation runs, the ledger SHALL count each of its figures on the UTC day it was reported while that day is in the last 90, and in that day's month after. A figure of one conversation counted under more than 512 combinations of day, model and way of paying MAY have a day's amount counted on an earlier day of the same month, or under another model of it.

#### Scenario: Past the bound
- **WHEN** a figure's contributions pass 512 and two of one month are merged
- **THEN** each month and the all-time totals stay exact, a total of the last 7 or 30 days may be off, and no row of the last 90 days is merged

#### Scenario: Two models a day
- **WHEN** a conversation reports 1 USD billed on each of two models every day from 2026-10-15 to 2026-12-22
- **THEN** the ledger holds 34 USD billed for October, 60 USD for November and 44 USD for December

### Requirement: A running conversation is followed however long it is idle
The ledger SHALL keep the totals last reported for a conversation while a session of the server runs it, however long it reports nothing, so that its agent process going on counts only what is new.

#### Scenario: Idle for months
- **WHEN** an agent process reported a cost of 3.00 USD, its session stays open and reports nothing for 100 days, and the same process then reports 3.10 USD
- **THEN** the ledger holds 3.10 USD for the conversation, 0.10 USD of it on that day

### Requirement: Each cost is kept with how it was paid for
The ledger SHALL keep each cost under how the agent process that reported it was paid for when it reported it: billed per use (an API key, an external cloud or a gateway), a subscription, or unknown, the profile's `billing` deciding when it sets one. Amounts paid for in different ways SHALL never be added together.

#### Scenario: An API key
- **WHEN** a Claude agent reports its login as an Anthropic API key, and then a cost of 0.25 USD
- **THEN** the ledger holds 0.25 USD billed for that conversation

#### Scenario: A subscription
- **WHEN** a Claude agent reports its login as account plan `max`, and then a cost of 0.25 USD
- **THEN** the ledger holds 0.25 USD of subscription cost for that conversation, and no billed cost

#### Scenario: A login changed mid-conversation
- **WHEN** an agent process under a subscription reported 0.10 USD, then reports an API key login, then a cost of 0.25 USD
- **THEN** the ledger holds 0.10 USD of subscription cost and 0.15 USD billed for the conversation

#### Scenario: An older process's total falls
- **WHEN** a conversation's first agent process reported 0.30 USD under a subscription, a second one 0.12 USD billed, and the first then reports 0.25 USD
- **THEN** the ledger holds 0.25 USD of subscription cost and 0.12 USD billed for the conversation

#### Scenario: Nothing reported
- **WHEN** an agent that reports no login reports a cost of 0.05 USD, and its profile sets no `billing`
- **THEN** the ledger holds 0.05 USD of unknown payment

#### Scenario: The profile decides
- **WHEN** a profile sets `billing = "api"` and its agent reports a subscription login and a cost of 0.05 USD
- **THEN** the ledger holds 0.05 USD billed

### Requirement: A cost is counted on the model that came with it
The ledger SHALL count a reported cost on the row of the model the agent names in the same message, by its full id. A cost that names none, or names one that is blank, too long or not text, SHALL be counted on the model chosen in the session, and the message SHALL still be read. When a running total names another model than before, each model SHALL have what was added while it was named, and the conversation's own total SHALL stay the agent's. A cost already counted SHALL keep its row.

#### Scenario: One model
- **WHEN** a Claude session set to `opus` reports costs of 0.10 USD and then 0.22 USD in one turn, both naming `claude-opus-5-5`, and the answer lists that model's tokens
- **THEN** one row, `claude-opus-5-5`, holds the turn, its tokens and 0.22 USD, and there is no `opus` row

#### Scenario: A helper model
- **WHEN** a turn's cost of 0.23 USD names `claude-opus-5-5` and its answer lists tokens for that model and for `claude-haiku-5-5`
- **THEN** the `claude-opus-5-5` row holds the 0.23 USD, and the `claude-haiku-5-5` row its tokens and no cost

#### Scenario: A model changed
- **WHEN** an agent process reports a cost of 0.20 USD naming `claude-opus-5-5`, then 0.25 USD naming `claude-sonnet-5-5`
- **THEN** the ledger holds 0.20 USD for `claude-opus-5-5` and 0.05 USD for `claude-sonnet-5-5`, 0.25 USD for the conversation

#### Scenario: A total that falls after a change
- **WHEN** that process then reports 0.22 USD, naming either model
- **THEN** the ledger holds 0.20 USD for `claude-opus-5-5` and 0.02 USD for `claude-sonnet-5-5`

#### Scenario: No model named
- **WHEN** a session set to `opus` reports a cost of 0.05 USD that names no model
- **THEN** the ledger holds 0.05 USD on the `opus` row

### Requirement: A client reads a host's ledger for a span of days
A client SHALL be able to ask for the ledger's totals from one UTC day to another, both included. A row merged for a month SHALL count only when the span holds its whole month.

#### Scenario: Last month
- **WHEN** today is 2026-12-18 and a client asks from 2026-11-01 to 2026-11-30
- **THEN** the answer holds the rows of November's days and none of December's

#### Scenario: A merged month
- **WHEN** the ledger holds a row merged for July 2026, and a client asks from 2026-07-15 to 2026-08-15
- **THEN** the July row isn't counted

### Requirement: A client reads the conversations of a span
A client SHALL be able to ask a host for the conversations active in a span of days, or all time, that the ledger still follows: newest first, at most 50, each with its title, profile, agent, main model, first and last day and its whole totals, cost per currency and by how it was paid for, and how many more there were.

#### Scenario: Two conversations
- **WHEN** the ledger follows a conversation with 0.42 USD billed last active today and one with 0.10 USD of subscription cost last active yesterday, and a client asks for this month's conversations
- **THEN** the answer lists today's conversation first with 0.42 USD billed, then yesterday's with 0.10 USD of subscription cost

#### Scenario: Many conversations
- **WHEN** 60 conversations were active in the span
- **THEN** the answer lists the 50 newest and says 10 more were left out
