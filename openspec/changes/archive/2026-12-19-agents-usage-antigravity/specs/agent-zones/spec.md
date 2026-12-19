# Spec Delta

## ADDED Requirements

### Requirement: Antigravity's limits in the zone
An Antigravity zone SHALL show the windows read by its CLI of the group of models its current model belongs to, and of any group whose window is marked, each read by the group's name and the window, as `Gemini Models 5h 30% · resets 2h`, under the rules of the account's limits. A model belongs to a group whose name, `models` and `and` aside, has a word its name contains.

#### Scenario: The current model's group
- **WHEN** the conversation's current model is `gemini-3-pro`, and the read holds `Gemini Models` at 30% over 5h and `Claude and GPT models` at 10% over 5h
- **THEN** the card shows `Gemini Models 5h 30% · resets …` and nothing of the other group

#### Scenario: Another group warns
- **WHEN** the other group's week window is at 90%
- **THEN** the card also shows `Claude and GPT models Week 90% · resets …` in the warning colour

### Requirement: An Antigravity zone asks for its limits when shown
An Antigravity zone SHALL ask its host for fresh limits when it is shown and when a turn ends while it is shown, and SHALL NOT ask while hidden. A zone is shown while its tab is the selected tab of an active window, whether or not it holds the focus; it is hidden while another tab is selected or its window isn't active.

#### Scenario: Shown
- **WHEN** the user selects the tab holding an Antigravity zone
- **THEN** the zone asks its host for fresh limits for its agent session

#### Scenario: A split's other zone
- **WHEN** the user selects a tab split between an Antigravity zone and the zone holding the focus
- **THEN** the Antigravity zone asks its host for fresh limits too

#### Scenario: Hidden
- **WHEN** an Antigravity zone's tab isn't shown and its turn ends
- **THEN** the zone asks nothing
