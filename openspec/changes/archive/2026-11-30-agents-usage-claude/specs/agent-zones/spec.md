## ADDED Requirements

### Requirement: The account's limits under the prompt input
An agent zone whose conversation holds Claude's `_claude/rateLimit` with a window it can show SHALL show the window nearest its limit at the end of the row under the prompt input, after the usage and cost (` · ` between): `5h` for `five_hour`, `Week` for `seven_day`, else the name as sent, then the share used rounded down and `resets` with the time to its reset. It SHALL follow the conversation, stay while the agent is stopped, and take no press or focus.

#### Scenario: Shown
- **WHEN** the conversation's usage is 29754 tokens of 400000, its cost 0.20 USD, and `_claude/rateLimit` holds `five_hour` at 0.17 resetting in 3 hours 20 minutes and `seven_day` at 0.81 resetting in 2 days 5 hours
- **THEN** the zone shows `Context 7% · 29.8k/400k · $0.20 · Week 81% · resets 2d` under the prompt input

#### Scenario: The nearer window changes
- **WHEN** the agent then sends `_claude/rateLimit` with `five_hour` at 0.92 resetting in 40 minutes and `seven_day` at 0.85
- **THEN** the zone shows `5h 92% · resets 40m` after the usage and cost

#### Scenario: No usage or cost
- **WHEN** the conversation holds `_claude/rateLimit` with `seven_day` at 0.5 resetting in 3 days, and no usage or cost
- **THEN** the zone shows `Week 50% · resets 3d` alone at the row's end

#### Scenario: No limits
- **WHEN** the agent has sent no `_claude/rateLimit`
- **THEN** nothing about limits shows under the prompt input

### Requirement: Which window is nearest its limit
The window shown SHALL be the one with the largest share used. Between windows with the same share, it SHALL be the one `rateLimitType` names, else the one whose reset comes first. A window SHALL be shown only with a share used and a reset time it can read.

#### Scenario: A tie
- **WHEN** `_claude/rateLimit` holds `five_hour` and `seven_day` both at 0.5, with `rateLimitType` `seven_day`
- **THEN** the zone shows the `Week` window

#### Scenario: Only the top level
- **WHEN** `_claude/rateLimit` has no `unifiedWindows` but `rateLimitType` `five_hour`, `utilization` 0.3 and a `resetsAt` 2 hours away
- **THEN** the zone shows `5h 30% · resets 2h`

#### Scenario: A window without a share
- **WHEN** `_claude/rateLimit` has no `unifiedWindows`, `rateLimitType` `five_hour` and no `utilization`
- **THEN** nothing about limits shows

### Requirement: The time to a limit's reset
The time to a reset SHALL read in whole minutes under an hour (at least `1m`), in whole hours under a day, and in whole days from a day, each rounded down. The zone SHALL keep the text true as time passes, without a new update from the agent.

#### Scenario: Units
- **WHEN** the shown window resets in 59 minutes 30 seconds, then in 23 hours 59 minutes, then in 1 day 23 hours, then in 20 seconds
- **THEN** its reset reads `resets 59m`, `resets 23h`, `resets 1d` and `resets 1m`

#### Scenario: Time passes
- **WHEN** the zone shows `5h 40% · resets 2h` and two minutes later the window resets in 1 hour 59 minutes, the agent having sent nothing
- **THEN** the zone shows `5h 40% · resets 1h`

### Requirement: A window whose reset has passed is left out
A window whose reset time has passed SHALL NOT be shown, since its share is from before the reset. The nearest of the remaining windows SHALL show instead, and nothing about limits when none remains, until the agent sends limits again.

#### Scenario: The nearer window reset
- **WHEN** the zone shows `5h 92% · resets 1m` beside `seven_day` at 0.85, and the five-hour window's reset passes
- **THEN** the zone shows `Week 85% · resets` and the time to the weekly reset

### Requirement: A limit near its end is marked
The limit under the prompt input SHALL be drawn in the theme's warning colour when its window's status is other than `allowed` or 80% or more of it is used, and muted otherwise. Its colour and the usage's SHALL each follow their own rule.

#### Scenario: Claude warns
- **WHEN** the shown window is `seven_day` at 0.77 with status `allowed_warning`
- **THEN** `Week 77% · resets …` is in the warning colour

#### Scenario: Nearly used
- **WHEN** the shown window is `five_hour` at 0.8 with status `allowed`
- **THEN** `5h 80% · resets …` is in the warning colour

#### Scenario: Apart from the context
- **WHEN** the conversation's usage is 29754 tokens of 400000 and the shown window warns
- **THEN** `Context 7% · 29.8k/400k` stays muted and only the limit is in the warning colour

### Requirement: A reached limit says so
When the shown window's status is `rejected`, the zone SHALL show its name and `limit reached` in place of its share, with its reset, in the warning colour.

#### Scenario: Reached
- **WHEN** the shown window is `five_hour` at 1.0 with status `rejected`, resetting in 2 hours 10 minutes
- **THEN** the zone shows `5h limit reached · resets 2h` in the warning colour

### Requirement: Unreadable limits change nothing else
A `_claude/rateLimit` the zone can't read SHALL show nothing about limits, and a window in it the zone can't read SHALL be left out while the others show. The usage, cost and session SHALL go on unchanged.

#### Scenario: Not an object
- **WHEN** the conversation's `_claude/rateLimit` is `"busy"`
- **THEN** nothing about limits shows, and the usage under the prompt input shows as before

#### Scenario: One bad window
- **WHEN** `unifiedWindows` holds `five_hour` with `utilization` `"high"` and `seven_day` at 0.4 resetting in 3 days
- **THEN** the zone shows `Week 40% · resets 3d`
