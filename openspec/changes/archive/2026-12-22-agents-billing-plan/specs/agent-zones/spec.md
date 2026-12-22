# Spec Delta

## MODIFIED Requirements

### Requirement: The session's cost under the prompt input
An agent zone whose conversation has a cost SHALL show it as the last row of the context usage's card, `Cost` and the amount: the conversation's total as its host's ledger counts it, every agent process of it included, else the agent's own figure. With no usage, the context usage's button SHALL read the amount alone and its card hold only what else it has. The cost SHALL NOT change whether the usage is marked nearly full.

#### Scenario: Beside the usage
- **WHEN** the conversation's usage is 43983 tokens of 1000000 and its cost 0.2040919 USD
- **THEN** the zone shows `4% context`, and resting the pointer on it shows a card ending in `Cost` and `$0.20`

#### Scenario: Alone
- **WHEN** the conversation has a cost of 0.25 USD and no usage
- **THEN** the zone shows `$0.25`

#### Scenario: Another currency
- **WHEN** the conversation's cost is 0.2 EUR and it has no usage
- **THEN** the zone shows `0.20 EUR`

#### Scenario: A continued conversation
- **WHEN** the conversation's first agent process reported 0.30 USD billed, its current one reports 0.12 USD, and the host's ledger counts 0.42 USD billed for the conversation
- **THEN** the card's `Cost` row reads `$0.42`

#### Scenario: No ledger
- **WHEN** the conversation's host keeps no ledger and the agent reports a cost of 0.12 USD
- **THEN** the card's `Cost` row reads `$0.12`

## ADDED Requirements

### Requirement: A cost reads in its currency
A cost SHALL read US dollars as `$` and the amount rounded to the cent, a positive amount under half a cent as `<$0.01`, and any other currency as the amount to two decimals and the currency's code. Amounts in several currencies SHALL be joined by commas.

#### Scenario: A sliver
- **WHEN** the conversation's cost is 0.004 USD and it has no usage
- **THEN** the zone shows `<$0.01`

#### Scenario: Two currencies
- **WHEN** the conversation's total is 0.42 USD and 0.20 EUR
- **THEN** the card's `Cost` row reads `$0.42, 0.20 EUR`

### Requirement: A subscription's cost reads as list price
A cost the host's ledger counts as paid by a subscription SHALL be followed by `list price`, since it is what the use would cost at the provider's list prices, not what was billed. A conversation with both SHALL show the billed amount first, then the subscription's, and one of unknown payment SHALL read as the amount alone.

#### Scenario: Under a subscription
- **WHEN** the conversation's total is 0.42 USD of subscription cost
- **THEN** the card's `Cost` row reads `$0.42 list price`

#### Scenario: Both
- **WHEN** the conversation's total is 0.15 USD billed and 0.10 USD of subscription cost
- **THEN** the card's `Cost` row reads `$0.15, $0.10 list price`
