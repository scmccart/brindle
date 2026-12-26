## ADDED Requirements

### Requirement: The core says whether it takes permission rules
When a client connects with client protocol 4, the core SHALL say in its answer whether it takes permission rules. A client SHALL send rules, and a pause of them, only to a core that said so. A core speaking an older protocol SHALL say nothing of them.

#### Scenario: A core that takes them
- **WHEN** a client that speaks protocols 1 to 4 connects to a core of this release
- **THEN** the core's answer says it takes permission rules

#### Scenario: A core that doesn't
- **WHEN** a client whose config has rules starts an agent on a core whose answer doesn't say it takes them
- **THEN** the start carries no rules, the agent runs, and each permission request waits for the user

#### Scenario: Another client's session
- **WHEN** a client sends rules for an agent session that another client has attached
- **THEN** it gets an error, and the session's rules don't change

### Requirement: The core suggests rules and tries a filter
The client that has an agent session attached SHALL be able to ask what rules the core suggests for a permission request that waits, and whether a filter would allow that request by itself. The core SHALL answer from the whole request, not from what its log keeps. It SHALL say so when the request no longer waits, when it no longer has the whole of it, and when it can't read the filter, with why. Asking SHALL NOT decide the request.

#### Scenario: A long command
- **WHEN** a request to run a command of 20 KiB waits, whose text the log cut, and the client asks about the filter `mentions("rm")` with `rm` in the part that was cut
- **THEN** the core's answer is by the whole command, and the request still waits

#### Scenario: After a restart
- **WHEN** the core restarted while the request waited, and the client asks for suggestions
- **THEN** the core says that it no longer has the whole request

#### Scenario: A filter from a newer Brindle
- **WHEN** a client asks about a filter with a function that this core doesn't have
- **THEN** the core answers that it refuses the filter and why, and the request still waits

### Requirement: Trying a filter is bounded
The core SHALL keep the whole of the 8 newest waiting requests of a session and no more. It SHALL hold one ask for each client, a newer one in place of one it hasn't begun, and begin at most 10 a second for each.

#### Scenario: Many requests wait
- **WHEN** nine requests of a session wait, and the client asks for suggestions for the first
- **THEN** the core says that it no longer has the whole request, and the user can still answer it

#### Scenario: A client that asks without a pause
- **WHEN** a client sends 1,000 asks at once, each with another filter
- **THEN** the core answers the last one, begins no more than 10 in a second, and other sessions' output goes on
