# Spec Delta

## MODIFIED Requirements

### Requirement: Each limit in the dump
After the `--- limits` line, the dump SHALL print one `--- limit window=NAME[ minutes=M] percent=P|none resets=EPOCH|none status=allowed|warning|rejected|other:NAME[ shown][ expired]` per window it read, in the order the agent sent them: the window's name as sent, its length in minutes when the agent said it, its share rounded down, its reset in epoch seconds, its status (`allowed_warning` as `warning`), `shown` on the window under the prompt input, and `expired` once its reset has passed.

#### Scenario: Two windows
- **WHEN** the agent sends the limits of "Limits and overage", and the dump is taken
- **THEN** the dump has a `--- limit window=five_hour percent=17 …` line with `status=allowed`, then a `--- limit window=seven_day percent=81 …` line ending `status=warning shown`

#### Scenario: Expired
- **WHEN** every window the agent sent has a reset time in the past, and the dump is taken
- **THEN** each `--- limit` line ends with `expired`

#### Scenario: Codex's windows
- **WHEN** the conversation holds Codex's `rate_limits` with `primary` at 42 over 300 minutes and `secondary` at 81 over 10080 minutes, both resetting later, and the dump is taken
- **THEN** the dump has `--- limits level=high label="Week 81% · resets 2d"`, then a `--- limit window=primary minutes=300 percent=42 …` line with `status=allowed`, then a `--- limit window=secondary minutes=10080 percent=81 …` line ending `status=allowed shown`

## ADDED Requirements

### Requirement: What the server read in the dump
While an agent zone's conversation holds anything the server read of it from the agent's own files, the `--- session-info` line SHALL print it as ` files=JSON` after its `usage=` field's place and before `omitted=`: by source, as compact JSON with each object's keys in order. The line SHALL be printed for it even when the agent said nothing else of the session.

#### Scenario: What the server read
- **WHEN** the conversation holds Codex's `rate_limits` with `plan_type` `plus` and `credits` `{"has_credits": false, "unlimited": false, "balance": null}`, and the dump is taken
- **THEN** the `--- session-info` line has `files={"codex":{"rate_limits":{…,"plan_type":"plus",…},"timestamp":"…"}}`, holding the credits as read

#### Scenario: Nothing read
- **WHEN** the agent isn't Codex, and the dump is taken
- **THEN** the `--- session-info` line, when there is one, has no `files=`
