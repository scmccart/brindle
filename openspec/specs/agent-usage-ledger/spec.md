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
The ledger SHALL keep, per agent profile and agent, the last limit figures the agent reported (each window's share, reset time and status, and any credit balance), with the time they were reported. It SHALL NOT compute, estimate or correct them from its own counts.

#### Scenario: Claude's windows
- **WHEN** a Claude agent reports its five-hour window at 42% resetting at 15:00 UTC
- **THEN** the ledger keeps that window at 42% resetting at 15:00 UTC with the report's time, whatever its token counts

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
The ledger SHALL stay within fixed bounds. Past them it SHALL merge its oldest detail into coarser rows, never dropping a figure from the all-time totals, and SHALL never merge a day of the last 90. A ledger file it can't read SHALL be kept aside, not overwritten, and its replies SHALL say so.

#### Scenario: Old days merged
- **WHEN** the ledger passes its row bound and holds rows older than 90 days
- **THEN** those rows merge into one row per profile, agent and model dated before the 90 days, and the all-time totals are unchanged

#### Scenario: An unreadable ledger
- **WHEN** the core starts and its ledger file isn't one it can read
- **THEN** the file is kept under another name, a new ledger starts, and each reply says an unreadable ledger was kept

### Requirement: A client reads a host's ledger
A client SHALL be able to ask a host's server for its ledger's totals since a UTC day, or for all time, by profile, agent and model, with the agents' last reported limits. Any client of the server MAY ask; the answer SHALL NOT need an agent session.

#### Scenario: Seven days
- **WHEN** a client asks for the totals since six UTC days before today
- **THEN** the server answers with the rows of those seven days and the reported limits

#### Scenario: An older server
- **WHEN** a client asks a server that doesn't keep a ledger
- **THEN** the client is told the host keeps no ledger, and nothing is sent
