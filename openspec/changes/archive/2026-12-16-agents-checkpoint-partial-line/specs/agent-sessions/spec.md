## ADDED Requirements

### Requirement: A line still arriving is checkpointed once
While one line from an agent arrives, the checkpoints the server writes to its holder SHALL carry each byte of that line once, plus at most one more copy of the bytes so far for each adoption, agent restart, step-down, trim, or holder error during the line. The line's stored bytes SHALL NOT make a checkpoint whole while the line arrives, and SHALL count as growth once the line ends, passes its bound, or its agent process is replaced.

#### Scenario: A long line in a new session
- **WHEN** an agent session whose stored checkpoint is a base of a few KiB, written before the agent's first answer, receives one 8 MiB line in 64 KiB pieces
- **THEN** no checkpoint written while the line arrives is whole
- **AND** the bytes the core writes to the holder while the line arrives are under the line's length plus 1 MiB

#### Scenario: The line ends
- **WHEN** a long line that the segments hold as it arrived ends, and later checkpoints are appended
- **THEN** the line's stored bytes count toward the segments outgrowing the base, so a later checkpoint is written whole once they and the rest outgrow it, and that whole checkpoint no longer holds the line's raw bytes

#### Scenario: The line passes its bound
- **WHEN** a line that the segments hold as it arrived passes 8 MiB
- **THEN** the next checkpoints hold only what the server keeps of an over-long line, and the line's stored bytes count toward the segments outgrowing the base

#### Scenario: Core killed while a long line arrives in a new session
- **WHEN** an agent session with a base of a few KiB has checkpointed at least four 512 KiB parts of an 8 MiB line, the core is killed with SIGKILL, and the agent finishes the line before a new core adopts the holder
- **THEN** the holder stores the one base written before the line and segments that together hold the line's first bytes once, in order
- **AND** the new core applies the whole line once, and its first checkpoint after the adoption is the only whole one written while the rest of the line arrives

#### Scenario: A whole checkpoint for another reason
- **WHEN** an entry is trimmed from the log while a long line arrives
- **THEN** that checkpoint is whole and holds the line's bytes so far once, and the checkpoints after it while the line arrives are appended

### Requirement: Holders of another build are appended to
The server SHALL append an agent session's checkpoints to its holder whatever the holder's build, as it does to a holder of its own build. The first checkpoint after the core adopts the holder SHALL still be whole.

#### Scenario: A holder of another build
- **WHEN** an agent session runs on a holder of another build after an upgrade, and its turns are checkpointed
- **THEN** after the new core's first whole checkpoint, its checkpoints are appended as segments, and a core killed afterwards rebuilds the session from them

#### Scenario: Upgrade while a long line arrives
- **WHEN** the core is upgraded part-way through an agent's 8 MiB line, the agent's holder is of the old build and drains, and the agent finishes the line under the new core
- **THEN** the old core's step-down checkpoint and the new core's first checkpoint are whole, and every later one while the line arrives is appended to that holder
- **AND** the bytes the new core writes to the holder while the rest of the line arrives are under that first checkpoint's length plus the rest of the line plus 1 MiB
- **AND** the line is applied once
