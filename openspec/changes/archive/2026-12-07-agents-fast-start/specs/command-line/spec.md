## ADDED Requirements

### Requirement: An agent zone's start in the dump
While an agent zone shows its start's steps, `--dump-screen-after` SHALL print after its `--- agent` line one `--- startup step=connecting|launching|opening|continuing|applying state=done|running "LABEL"` line per step shown, in order, and one `--- pending-option key="KEY" value="VALUE"` line per pending starting option, in the profile's order. The `--- prompt` line's status SHALL be `starting` while the input takes typing before the agent is ready. `--wait-for` SHALL match those lines.

#### Scenario: Steps in the dump
- **WHEN** Brindle runs `brindle agent Fake --dump-screen-after 2` against a fake ACP agent that waits before answering `session/new`
- **THEN** the dump has `--- startup step=connecting state=done`, `--- startup step=launching state=done` and `--- startup step=opening state=running "Opening a new conversation"`, in that order, and `--- prompt status=starting`

#### Scenario: Pending options in the dump
- **WHEN** profile `Fake` sets `options = { mode = "plan" }` and the dump is taken before the agent answers `session/new`
- **THEN** the dump has `--- pending-option key="mode" value="plan"`, and no `--- option` line

#### Scenario: Ready
- **WHEN** the agent is ready and the dump is taken
- **THEN** the dump has no `--- startup` or `--- pending-option` line, and its `--- prompt` line has `status=ready`

#### Scenario: Typed while starting, in the dump
- **WHEN** Brindle runs `brindle agent Fake --send early --key enter --dump-screen-after 2` against a fake ACP agent that waits before answering `initialize`
- **THEN** the dump has `--- queued waiting "early"`, a `--- startup` line with `step=launching state=running`, and `--- prompt status=starting`
