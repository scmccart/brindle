# Spec Delta

## ADDED Requirements

### Requirement: Copilot's AI credits under the prompt input
An agent zone whose conversation holds Copilot's summed AI credits, and no cost from the agent, SHALL show them where a cost shows: the last row of the context usage's card, `Cost` and the credits; with no usage, the button reads the credits alone. The credits SHALL read as the nano-units summed divided by 10^9, to two decimals, then `AI credits`; a positive amount under 0.005 as `<0.01 AI credits`. They SHALL NOT change whether the usage is marked nearly full.

#### Scenario: With the usage
- **WHEN** the conversation's usage is 29754 tokens of 400000 and Copilot's credits are 1250000000
- **THEN** the zone shows `7% context`, and resting the pointer on it shows a card ending in `Cost` and `1.25 AI credits`

#### Scenario: Without a usage
- **WHEN** the conversation has Copilot's credits of 3000000000 and no usage
- **THEN** the zone's button reads `3.00 AI credits`

#### Scenario: A sliver
- **WHEN** the conversation has Copilot's credits of 1000000 and no usage
- **THEN** the zone's button reads `<0.01 AI credits`

#### Scenario: The agent's own cost first
- **WHEN** the conversation has a cost of 0.25 USD from the agent and Copilot's credits of 1250000000
- **THEN** the card's `Cost` row reads `$0.25`

#### Scenario: Not shown
- **WHEN** the conversation holds Copilot's sums with 0 records
- **THEN** the card has no `Cost` row, and Copilot's `cost` and `aiCreditsStatus` show nowhere in the zone
