## ADDED Requirements

### Requirement: An agent process and its commands have cgroups
On Linux, when a holder's scope may be divided, an agent process SHALL have one cgroup, whatever number of sessions share it. Each command that the server runs for an agent SHALL have a cgroup apart from the agent's. What the agent starts by itself SHALL be in the agent's cgroup.

#### Scenario: Two sessions on one process
- **WHEN** two sessions share one agent process
- **THEN** that process is in one cgroup, which neither the holder nor another session is in

#### Scenario: A command the server runs is killed for memory
- **WHEN** an agent runs a command through `terminal/create`, and every process in that command's cgroup is killed
- **THEN** the agent runs on, and its `terminal/wait_for_exit` is answered with an exit by a signal

### Requirement: An agent ended by systemd-oomd says so
When `systemd-oomd` kills an agent process, each session on it SHALL get the agent's exit as for any signal, and then a warning notice saying that `systemd-oomd` ended the agent and what it ran, to free memory. A session whose conversation can be continued SHALL stay.

#### Scenario: Two sessions on a killed process
- **WHEN** `systemd-oomd` kills the cgroup of an agent process that two sessions share and that offered `session/resume`
- **THEN** each session's log holds the agent's exit by a signal, the notice naming `systemd-oomd`, and the notice that one other zone stopped with it, and both sessions are still listed

#### Scenario: An agent killed by hand
- **WHEN** the user kills an agent process with SIGKILL
- **THEN** the log holds its exit by a signal and no notice naming `systemd-oomd`
