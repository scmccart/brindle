# Spec Delta

## ADDED Requirements

### Requirement: A menu item that keeps the menu open
A menu item SHALL be able to keep its menu open when chosen: the owner SHALL be told of the choice as of any item, the menu SHALL stay open with focus where it was, and the owner SHALL be able to replace the open menu's entries, naming the item to highlight by its key.

#### Scenario: Chosen from the keyboard
- **WHEN** a keep-open item is highlighted and the user presses enter
- **THEN** the owner is told, the menu is still open, and the item stays highlighted after the owner replaces the entries

#### Scenario: Chosen by the pointer
- **WHEN** the user clicks a keep-open item
- **THEN** the owner is told and the menu is still open

#### Scenario: Another item
- **WHEN** the user chooses an item that doesn't keep the menu open
- **THEN** the menu closes as before
