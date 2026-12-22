# Spec Delta

## MODIFIED Requirements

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

## ADDED Requirements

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
