# Spec Delta

## ADDED Requirements

### Requirement: A double click answers a confirmation once
A double click on a requested confirmation's button SHALL ask the owner for that action once, and its second click SHALL ask for nothing, whatever confirmation's button it then lands on. Enter, space, and a press by assistive technology SHALL each ask.

#### Scenario: Another one under the pointer
- **WHEN** the first click of a double click on `Allow once` takes its confirmation out of the list, and another's `Allow once` comes under the pointer
- **THEN** the owner is asked for the first one's `Allow once` alone

#### Scenario: From the keyboard
- **WHEN** a confirmation's button has focus and the person presses enter, then enter again
- **THEN** the owner is asked twice
