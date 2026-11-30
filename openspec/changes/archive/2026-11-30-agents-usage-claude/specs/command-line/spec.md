## ADDED Requirements

### Requirement: Limits in the dump
While an agent zone's conversation holds limits it can read, the dump SHALL print `--- limits level=normal|high[ label="TEXT"][ overage=STATUS][ using-overage=yes|no][ overage-reason="…"]` after the `--- usage` line's place and before `--- session-info`: whether the limit is marked, the text shown under the prompt input (none when no window shows), and the overage state as the agent sent it. `--wait-for` SHALL match it.

#### Scenario: Limits and overage
- **WHEN** the fake ACP agent sends `_claude/rateLimit` with `overageStatus` `rejected`, `overageDisabledReason` `org_level_disabled`, `isUsingOverage` false, and `unifiedWindows` holding `five_hour` at 0.17 and `seven_day` at 0.81 with status `allowed_warning`, resetting in 2 days 5 hours, and the dump is taken
- **THEN** the dump has `--- limits level=high label="Week 81% · resets 2d" overage=rejected using-overage=no overage-reason="org_level_disabled"`

#### Scenario: Every window has reset
- **WHEN** every window the agent sent has a reset time in the past, and the dump is taken
- **THEN** the `--- limits` line has no `label`

#### Scenario: No limits
- **WHEN** the agent has sent no `_claude/rateLimit`, and the dump is taken
- **THEN** the dump has no `--- limits` line

### Requirement: Each limit in the dump
After the `--- limits` line, the dump SHALL print one `--- limit window=NAME percent=P|none resets=EPOCH|none status=allowed|warning|rejected|other:NAME[ shown][ expired]` per window it read, in the order the agent sent them: the window's name as sent, its share rounded down, its reset in epoch seconds, its status (`allowed_warning` as `warning`), `shown` on the window under the prompt input, and `expired` once its reset has passed.

#### Scenario: Two windows
- **WHEN** the agent sends the limits of "Limits and overage", and the dump is taken
- **THEN** the dump has a `--- limit window=five_hour percent=17 …` line with `status=allowed`, then a `--- limit window=seven_day percent=81 …` line ending `status=warning shown`

#### Scenario: Expired
- **WHEN** every window the agent sent has a reset time in the past, and the dump is taken
- **THEN** each `--- limit` line ends with `expired`
