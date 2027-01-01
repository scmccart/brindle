## ADDED Requirements

### Requirement: The rule editor's suggestions for a joined command
For a joined command the editor SHALL offer a rule for its whole text first. It SHALL then offer one rule for all the parts that need one, only when each of them is a command that Brindle suggests with its arguments open, and with the same limits on the arguments. Its label SHALL name each of these commands. Each suggestion SHALL allow the request by itself.

#### Scenario: Two commands that are suggested
- **WHEN** the editor opens on a request to run `cargo build && cargo test 2>&1 | tail -20`
- **THEN** it offers the exact command, and then a rule with `runs("cargo build")` or `runs("cargo test")` that takes no long options and no paths, and its label names both

#### Scenario: One that isn't
- **WHEN** the editor opens on a request to run `cargo test && git push`
- **THEN** it offers the exact command alone

#### Scenario: A change to another directory
- **WHEN** the editor opens on a request to run `cd /etc && ls`
- **THEN** it offers the exact command alone

### Requirement: A rule's words stand below the call's title
The words that say which rules decided a call SHALL always stand on a line of their own below its title, from the title's left edge, whatever the zone's width and however many the rules. They SHALL wrap over as many lines as they need, and SHALL never be cut. The title SHALL still be cut with an ellipsis, and the icon, the chevron, and a summary such as `exit 0` SHALL stay on its line.

#### Scenario: A wide zone
- **WHEN** one rule named `tests` allowed a call that ended with `exit 0`, in a zone 1,200 pixels wide
- **THEN** `exit 0` stands beside the title, and `Allowed by rule "tests"` on the line below, from the title's left edge

#### Scenario: A narrow zone
- **WHEN** five rules with names of 80 characters allowed the parts of a call, in a zone 300 pixels wide
- **THEN** all five names can be read whole, over several lines, within the zone

### Requirement: A rule's words on a request without its call
A request that rules decided and whose call isn't in the conversation SHALL show the rules' words as a call's line does: on a line of their own below its title, wrapped and never cut.

#### Scenario: A request without its call
- **WHEN** the rule named `tests` allowed a request whose call isn't in the conversation
- **THEN** the request's line shows its title, and `Allowed by rule "tests"` on the line below, from the title's left edge

## MODIFIED Requirements

### Requirement: A permission a rule decided
A tool call whose permission rules decided SHALL show no permission row and SHALL NOT mark the zone or its tab as needing attention. The call's line SHALL say, in place of an option's name, that it was allowed or denied, with the name of every rule that took part, or its number and list when it has none, in words that nothing the agent sends can change. A name that several of these rules share SHALL be said once. A denied call SHALL look as one the user rejected.

#### Scenario: Allowed by a named rule
- **WHEN** the rule named `cargo test` allowed the call `cargo test -p app`
- **THEN** the call's line reads `cargo test -p app`, and below it `Allowed by rule "cargo test"`

#### Scenario: Denied by a rule with no name
- **WHEN** the third rule of the profile `Claude`, which has no name, denied a call
- **THEN** the call's line says `Denied by rule 3 (Claude)`, with the look of a rejected call

#### Scenario: Asked again
- **WHEN** the rule named `tests` allowed a call, and a second request for the call is cancelled
- **THEN** the call's line says `Allowed by rule "tests"` and `Cancelled`

#### Scenario: Several rules
- **WHEN** the rules `tests` and `git reads` allowed the parts of a call
- **THEN** the call's line says `Allowed by rules "tests" and "git reads"`

### Requirement: The rule's name starts as what the request is about
The editor SHALL open with the name filled in as the request's command as rules see it, else the path of the file it names, written as the request's row writes it, on one line, and cut to 80 characters. It SHALL NOT take the request's title. With neither, the name SHALL be empty. The filled-in name SHALL be there only while the filter is empty or a chosen suggestion, and a name that the user typed or emptied SHALL stay.

#### Scenario: A command
- **WHEN** the editor opens on a request to run `cargo test`
- **THEN** its name is `cargo test`, which the user can change or empty

#### Scenario: Codex on Windows
- **WHEN** the editor opens on Codex's request to run `Get-Content notes.txt` in its PowerShell wrapper
- **THEN** its name is `Get-Content notes.txt`, and the request's row shows the text that Codex sent

#### Scenario: Neither a command nor a file
- **WHEN** the editor opens on a request that names no command and no file
- **THEN** its name is empty

#### Scenario: A suggestion chosen
- **WHEN** the editor opens on a request to run `cargo test`, and the user chooses a suggestion
- **THEN** its name is still `cargo test`

#### Scenario: A filter written by hand
- **WHEN** the editor opens on a request to run `cargo test`, and the user types `.kind == "execute"` as the filter and saves it
- **THEN** the name is empty, and a call that the rule allows later is said to be allowed by the rule's number

#### Scenario: A typed name
- **WHEN** the user types the name `mine` and then changes the filter by hand
- **THEN** the name is still `mine`
