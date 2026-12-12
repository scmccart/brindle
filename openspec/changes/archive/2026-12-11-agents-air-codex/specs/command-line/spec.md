# Spec Delta

## ADDED Requirements

### Requirement: Message phases in the dump
In an agent zone's dump, an agent message's `--- entry` line SHALL name its phase when it has one, as `phase=commentary` or `phase=final_answer` after the word `agent`, and, for a commentary message the zone draws as a step, `step=yes` and whether the sheet shows it (`open=yes` or `open=no`). A message with no phase SHALL be dumped as before. `--wait-for` SHALL match these lines.

#### Scenario: Commentary in the dump
- **WHEN** the fake ACP agent streams `Checking.` as commentary during a working turn, and the dump is taken
- **THEN** the dump has `--- entry 2 agent phase=commentary step=yes open=no "Checking."`

#### Scenario: No phase in the dump
- **WHEN** the fake ACP agent answers `Hello!` with no phase, and the dump is taken
- **THEN** the dump has `--- entry 2 agent "Hello!"`

### Requirement: Commands that set an option in the dump
In an agent zone's dump, the `--- commands` line SHALL end with `sets=N` when N of the session's commands set an option that the session has, and the `--- completion` block's row of such a command SHALL end with `(On)` while the option holds the command's value, as a row of Brindle's own command ends with `(Brindle)`.

#### Scenario: Codex's plan command
- **WHEN** the fake ACP agent offers `plan`, which sets its option `collaboration_mode` to `plan`, and `compact`, and the dump is taken
- **THEN** the dump's commands line reads `--- commands count=2 sets=1`

#### Scenario: On in the list
- **WHEN** the collaboration mode is `plan`, and Brindle runs `--send '/pl' --dump-screen-after 2`
- **THEN** the `--- completion` block's row for `/plan` ends with `(On)`
