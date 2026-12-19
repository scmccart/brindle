# Spec Delta

## MODIFIED Requirements

### Requirement: The account's limits under the prompt input
An agent zone whose conversation holds the agent's quota, else `_claude/rateLimit`, with a window it can show SHALL show each such window as a section of the context usage's card, after its counts and before the cost: `5h` for `five_hour`, `Week` for `seven_day`, else the name as sent, then the share used rounded down and `resets` with the time to its reset, over a bar of the share, the window nearest its limit first. It SHALL follow the conversation and stay while the agent is stopped.

#### Scenario: Shown
- **WHEN** the conversation's usage is 29754 tokens of 400000, its cost 0.20 USD, and `_claude/rateLimit` holds `five_hour` at 0.17 resetting in 3 hours 20 minutes and `seven_day` at 0.81 resetting in 2 days 5 hours
- **THEN** the zone shows `7% context`, and its card shows the context's counts, then `Week 81% · resets 2d` and `5h 17% · resets 3h`, each over a bar, then `Cost` and `$0.20`

#### Scenario: The nearer window changes
- **WHEN** the agent then sends `_claude/rateLimit` with `five_hour` at 0.92 resetting in 40 minutes and `seven_day` at 0.85
- **THEN** the card's first limit section reads `5h 92% · resets 40m`

#### Scenario: No usage or cost
- **WHEN** the conversation holds `_claude/rateLimit` with `seven_day` at 0.5 resetting in 3 days, and no usage or cost
- **THEN** the zone shows `Week 50%`, and its card `Week 50% · resets 3d`

#### Scenario: No limits
- **WHEN** the agent has sent no quota and no `_claude/rateLimit`
- **THEN** the card shows no limit section

#### Scenario: The agent's quota first
- **WHEN** the conversation holds the agent's quota with pool `plan`'s meter `five_hour` at `usedPercent` 10.6 over `PT5H` resetting in 2 hours, and `_claude/rateLimit` with `five_hour` at 0.3
- **THEN** the card shows `5h 10% · resets 2h` and no section from `_claude/rateLimit`

### Requirement: Codex's limits in the zone
An agent zone whose conversation holds Codex's `rate_limits` and not the agent's quota SHALL show its `primary` and `secondary` windows as the account's limits, under the same rules as Claude's: the share is `used_percent` rounded down, the reset is `resets_at`, the window nearest its limit the one shown on the trigger. A window SHALL read `limit reached` once its share is 100% or more. Credits and the plan SHALL NOT show in the zone.

#### Scenario: Shown
- **WHEN** the conversation holds Codex's `rate_limits` with `primary` at 42 over 300 minutes resetting in 3 hours 20 minutes, and `secondary` at 81 over 10080 minutes resetting in 2 days 5 hours
- **THEN** the Context card shows `5h 42% · resets 3h`, then `Week 81% · resets 2d` (the agent's order, as Claude's), the weekly section in the warning colour and named as the nearest limit

#### Scenario: Reached
- **WHEN** `primary` is at 100 over 300 minutes resetting in 50 minutes
- **THEN** the card shows `5h limit reached · resets 50m` in the warning colour

#### Scenario: Only one window
- **WHEN** `secondary` is `null` and `primary` is at 20 over 300 minutes resetting in 4 hours
- **THEN** the card shows only `5h 20% · resets 4h`

#### Scenario: Unreadable
- **WHEN** Codex's `rate_limits` is `"busy"`
- **THEN** nothing about limits shows, and the usage shows as before

#### Scenario: Codex's quota first
- **WHEN** the conversation holds Codex's `rate_limits` with `primary` at 16 over 43200 minutes, and the agent's quota with pool `codex`'s meter `primary` at `usedPercent` 17 over `P30D`
- **THEN** the card shows `30d 17% · resets …` once, from the quota

### Requirement: A limit near its end is marked
A limit section SHALL be drawn in the theme's warning colour when its window's status warns or is reached (Claude's other than `allowed`, the quota's `warning` or `exceeded`) or 80% or more of it is used, and muted otherwise; the context usage's button SHALL be in the warning colour while the window nearest its limit is. The context's counts and each window SHALL each follow their own rule.

#### Scenario: Claude warns
- **WHEN** the shown window is `seven_day` at 0.77 with status `allowed_warning`
- **THEN** its section `Week 77% · resets …` is in the warning colour, and so is the context usage's button

#### Scenario: Nearly used
- **WHEN** the shown window is `five_hour` at 0.8 with status `allowed`
- **THEN** `5h 80% · resets …` is in the warning colour

#### Scenario: Apart from the context
- **WHEN** the conversation's usage is 29754 tokens of 400000 and the shown window warns
- **THEN** the card's `29.8k / 400k` stays as it is, and only the limit's section is in the warning colour

#### Scenario: The quota warns
- **WHEN** the agent's quota holds a `P7D` meter at `usedPercent` 60 with status `warning`
- **THEN** its section `Week 60% · resets …` is in the warning colour

#### Scenario: The quota is ok
- **WHEN** the agent's quota holds a `PT5H` meter at `usedPercent` 30 with status `ok`
- **THEN** its section `5h 30% · resets …` is muted

### Requirement: A reached limit says so
When a window's status is Claude's `rejected` or the quota's `exceeded`, or a quota meter's share is 100% or more, its section SHALL show its name and `limit reached` in place of its share, with its reset, in the warning colour, and its bar full.

#### Scenario: Reached
- **WHEN** the shown window is `five_hour` at 1.0 with status `rejected`, resetting in 2 hours 10 minutes
- **THEN** the card shows `5h limit reached · resets 2h` in the warning colour

#### Scenario: The quota exceeded
- **WHEN** the agent's quota holds a `PT5H` meter at `usedPercent` 100 with status `exceeded`, resetting in 30 minutes
- **THEN** the card shows `5h limit reached · resets 30m` in the warning colour

### Requirement: A limit window is named by its length
A limit window that says its length, in minutes or as the quota's ISO 8601 duration, SHALL be named by it: `5h` for 300 minutes, `Week` for 10080, `Month` for one calendar month, whole hours under a day as `Nh`, whole days as `Nd`, and otherwise by the name as sent. A window without a length SHALL keep the names Claude's windows have.

#### Scenario: Other lengths
- **WHEN** Codex's `primary` is over 60 minutes and its `secondary` over 43200 minutes
- **THEN** their sections read `1h …` and `30d …`

#### Scenario: An odd length
- **WHEN** Codex's `primary` is over 90 minutes
- **THEN** its section reads `primary …`

#### Scenario: The quota's durations
- **WHEN** the agent's quota holds meters over `PT5H`, `P7D`, `P30D` and `P1M`
- **THEN** their sections read `5h …`, `Week …`, `30d …` and `Month …`

## ADDED Requirements

### Requirement: Which of the agent's quota windows show
From the agent's quota, the zone SHALL show the windows of every pool but those for one model, a pool for one model (as Claude's `seven_day_fable`) only while that model is the conversation's current model or one of its windows is marked, and nothing of a pool without windows. It SHALL NOT mix a quota's windows with Claude's or Codex's other reports.

#### Scenario: Another model's window
- **WHEN** the conversation's current model is `claude-sonnet-5-5`, and the quota holds pool `plan` with `PT5H` at 10 and pool `seven_day_fable` with `P7D` at 12
- **THEN** the card shows the `5h` section and not the Fable one

#### Scenario: The current model's window
- **WHEN** the conversation's current model is `claude-fable-5`
- **THEN** the card also shows `Fable weekly 12% · resets …`

#### Scenario: Another model's window warns
- **WHEN** the current model is `claude-sonnet-5-5` and pool `seven_day_fable`'s window is at 85
- **THEN** the card shows `Fable weekly 85% · resets …` in the warning colour

#### Scenario: A pool without windows
- **WHEN** the quota holds pool `credits` with state `exhausted` and no meters
- **THEN** the card shows nothing of it

#### Scenario: An exhausted pool is no limit reached
- **WHEN** a Codex conversation's quota holds pool `codex`'s meter `primary` at `usedPercent` 17 over `P30D` with no status, and pool `credits` with state `exhausted` and no meters
- **THEN** the card shows `30d 17% · resets …` muted, no section reads `limit reached`, and the context usage's button is not in the warning colour

### Requirement: A model's window and extra usage read by their pool
A window of a pool for one model SHALL read the pool's label before its share, as `Fable weekly 12% · resets 3d`. A meter of extra usage with an amount used and a limit SHALL read `Extra` and the amount of the limit in its currency, as `Extra $12.40 / $50.00`, over a bar of the share, shown only while its pool is available.

#### Scenario: Extra usage
- **WHEN** the quota holds pool `extra_usage`, available, with a meter of 12.4 used of a limit of 50 in `USD`
- **THEN** the card shows `Extra $12.40 / $50.00` over a bar a quarter full

#### Scenario: Extra usage turned off
- **WHEN** pool `extra_usage` has state `unavailable` and no meters
- **THEN** the card shows nothing of it

### Requirement: A limit read long ago is marked
A window from a quota read more than 6 hours before SHALL add how long ago it was read, as `· read 7h ago`, in whole hours under a day and whole days from a day. A window from a newer read SHALL NOT.

#### Scenario: An old read
- **WHEN** the conversation's quota was read 7 hours 10 minutes ago, with `P7D` at 40 resetting in 3 days
- **THEN** the card shows `Week 40% · resets 3d · read 7h ago`

#### Scenario: A fresh read
- **WHEN** the quota was read 5 minutes ago
- **THEN** its sections say nothing of when it was read

### Requirement: A turn refused at a limit says so
When the agent answers a prompt with ACP's quota-exceeded error, the turn SHALL end with a failure saying the usage limit was reached, naming the window and the time to its reset when the error gives them, as `Usage limit reached (5h) · resets 2h`, and the conversation SHALL take a later prompt. A prompt the failure holds SHALL say the same as why it wasn't sent.

#### Scenario: Refused
- **WHEN** the agent answers a prompt with error `-32003` naming meter `five_hour` of pool `plan`, resetting in 2 hours 10 minutes, and the quota names that meter `PT5H`
- **THEN** the turn ends with `Usage limit reached (5h) · resets 2h`

#### Scenario: A prompt waiting behind it
- **WHEN** a second prompt waits while that turn runs, and the agent refuses the turn so
- **THEN** the held prompt's row reads `not sent · Usage limit reached (5h) · resets 2h`

#### Scenario: Nothing named
- **WHEN** the error carries no data
- **THEN** the turn ends with `Usage limit reached`
