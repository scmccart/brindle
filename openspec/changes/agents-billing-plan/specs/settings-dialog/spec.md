# Spec Delta

## MODIFIED Requirements

### Requirement: Usage section totals
The Usage section SHALL show, for a period chosen from "This month", "Last month", "7 days", "30 days", "90 days" and "All time" (7 days when first shown), each reachable host's usage ledger totals by agent profile, agent and model, and a sum of the hosts that gave them. A period of N days SHALL be the N UTC days ending today, and a month its UTC calendar month. The section SHALL ask again when shown and when the period changes, never blocking the dialog.

#### Scenario: Two hosts
- **WHEN** this machine's ledger holds 1000 output tokens for profile `Claude` and a connected SSH host's holds 500 for profile `Codex`, both today, and the user opens "Usage"
- **THEN** the section shows each host's row and a sum of 1500 output tokens

#### Scenario: A shorter period
- **WHEN** a host's ledger holds a turn from 20 days ago, and the user picks "7 days"
- **THEN** that turn is not in the totals, and picking "30 days" shows it

#### Scenario: Waiting for a host
- **WHEN** a host has not answered yet
- **THEN** the section shows it as loading and the other hosts' totals, and the user can still change section

#### Scenario: Last month
- **WHEN** today is 2026-12-18, a host's ledger holds a turn on 2026-11-30 and one on 2026-12-01, and the user picks "Last month"
- **THEN** the totals hold the turn of 2026-11-30 and not the other

#### Scenario: Last month on an older host
- **WHEN** the one host listed runs a terminal server that can't end a period on a given day, and the user picks "Last month"
- **THEN** the section says that host can't total a calendar month, shows none of its totals, and says the sum is of 0 of the 1 host listed

### Requirement: Usage section keeps Brindle's count apart from the agents' figures
The section SHALL label its totals as Brindle's count of the conversations it started. It SHALL show each profile's last reported limits apart from them, as the agent reported them and with the time of the report in UTC (with its date when it isn't today's), and SHALL NOT reconcile the two: where an agent's own figure and Brindle's count differ, each is shown as it is.

#### Scenario: Limits as reported
- **WHEN** a Claude profile's last report put its five-hour window at 42%, reported today at 13:02 UTC
- **THEN** the section shows that window at 42% as reported at "13:02 UTC", apart from the totals

#### Scenario: A conversation's cost in its zone
- **WHEN** a Claude conversation was continued once, its current agent process reports 0.12 USD, and the ledger holds 0.42 USD for both processes
- **THEN** the zone and the section both show the ledger's 0.42 USD, and the dump keeps the agent process's own 0.12 USD

### Requirement: Agent profile fields
For an agent profile the editor SHALL also edit its starting options, whether its agent may run commands, whether its zones share an agent process, and how its agent is paid for. Its remote's attachments directory SHALL be edited in the Remotes section, not here. Its command field SHALL say that an agent profile needs a command, where a terminal profile's says that blank means the user's shell. A terminal profile's editor SHALL show none of the agent's fields.

#### Scenario: Agent profile fields
- **WHEN** the user edits a local agent profile
- **THEN** the editor shows its name, remote, command, arguments, directory, environment, starting options, "Run commands", "Share agent process", "Billing", theme, font size and default, and no Type field

#### Scenario: Terminal profile fields
- **WHEN** the user edits a terminal profile
- **THEN** the editor shows no starting options, no "Run commands" switch, no "Share agent process" switch, no "Billing" choice and no Attachments field

#### Scenario: Sharing turned off
- **WHEN** the user turns "Share agent process" off for agent profile `Codex` and saves
- **THEN** the config file's `Codex` profile holds `share_process = false`, and turning it back on and saving removes the key

## ADDED Requirements

### Requirement: Billing choice of an agent profile
An agent profile's editor SHALL show a "Billing" choice of "Automatic", "Subscription" and "API, billed per use", "Automatic" when `billing` is absent or `auto`, with a note that Automatic follows what the agent reports of its login. Choosing "Subscription" or "API, billed per use" and saving SHALL write `billing`; choosing "Automatic" and saving SHALL remove the key.

#### Scenario: Set to API
- **WHEN** the user chooses "API, billed per use" on the agent profile `Claude` and saves
- **THEN** the `Claude` table has `billing = "api"`

#### Scenario: Back to automatic
- **WHEN** an agent profile has `billing = "subscription"`, and the user chooses "Automatic" and saves
- **THEN** the profile's table has no `billing` key

### Requirement: Usage section keeps billed cost apart from subscription cost
The section SHALL show cost in separate columns, billed, a subscription's list price, and of unknown payment, never added together, in the rows and in the sum. It SHALL say that a subscription's cost is what the use would cost at list prices, and that billed cost is the agent's own estimate, the provider's invoice being the record. Under a host's rows it SHALL also say that a cost covers the whole turn, helper models included, on its main model's row.

#### Scenario: Both kinds
- **WHEN** a host's ledger holds 0.42 USD billed for profile `Claude API` and 1.10 USD of subscription cost for profile `Claude`
- **THEN** the section shows 0.42 USD in the billed column of `Claude API`'s row, 1.10 USD in the list price column of `Claude`'s row, and a sum of 0.42 USD billed and 1.10 USD list price, never 1.52 USD

### Requirement: Usage section lists the period's conversations
Below each host's totals the section SHALL list the host's conversations active in the period, newest first: title, profile, main model, last day, its tokens as one figure, and what it cost, each kind of cost apart as in the totals, at most 50 per host, then how many more there were. A conversation's figures SHALL be its whole totals, said as such. Its tokens SHALL be its input, output, cache reads and cache writes together, said as such, with thinking not added, since it is part of the output.

#### Scenario: A conversation's row
- **WHEN** this machine's ledger follows a conversation titled `Fix the parser` of profile `Claude`, last active today, with 0.42 USD billed, and the user opens "Usage" on "This month"
- **THEN** the conversations list shows `Fix the parser`, `Claude`, today's date and 0.42 USD in the billed column

#### Scenario: A conversation's tokens
- **WHEN** a conversation used 123456 input, 23456 output, 12345678 cache read, 2345678 cache write and 3456 thinking tokens
- **THEN** its row shows `14.8M` tokens

### Requirement: Usage section shows token counts short
The section SHALL show token counts short, as an agent zone's context usage does (`950`, `23.5k`, `123k`, `12.3M`, `1.3B`), and give assistive technology the whole count. It SHALL show costs, turns and requests in full.

#### Scenario: A large count
- **WHEN** a host's ledger holds 12345678 cache read tokens and 101.10 USD billed for profile `Claude`
- **THEN** the row shows `12.3M` and `$101.10`, and assistive technology reads the count as `12,345,678`

#### Scenario: Just under a million
- **WHEN** a row's input is 999950 tokens
- **THEN** it shows `1M`, never `1000k`

### Requirement: Usage section shows how each profile is paid for
Beside a profile's limits, or alone when it has none, the section SHALL show how its agent was last paid for: the plan's label as the agent last reported it (as `Claude Max` or `Anthropic API key`), or the profile's own `billing` when it sets one, and nothing when neither is known.

#### Scenario: Reported
- **WHEN** profile `Claude`'s agent last reported a subscription login labelled `Claude Max`
- **THEN** the section shows `Claude Max` beside that profile's limits

#### Scenario: Set by the profile
- **WHEN** profile `Copilot` sets `billing = "subscription"` and its agent reports no login
- **THEN** the section shows `Subscription (set in the profile)` for it
