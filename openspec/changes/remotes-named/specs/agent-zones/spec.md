# Spec Delta

## MODIFIED Requirements

### Requirement: Opening an agent zone
Opening an agent profile (from a shortcut, the picker, the profile menu, `brindle agent`, or as the default profile) SHALL open a tab whose zone starts an agent session of that profile in the terminal server of the profile's endpoint, running its command and arguments with its environment, in the profile's `cwd`, else a directory the window asks for (for `brindle agent`, see `command-line`). The zone SHALL show that the agent is starting until it is ready, and SHALL never wait on the window.

#### Scenario: Agent tab opens
- **WHEN** profile `Agent` sets `type = "agent"` and runs the fake ACP agent, and the user presses its ctrl-alt-N shortcut
- **THEN** the directory palette opens, and once the user presses enter on its first row a new active tab shows an agent zone that says the agent is starting, then shows an empty conversation and a prompt input with keyboard focus

#### Scenario: From the profile menu
- **WHEN** an agent profile sets `cwd = "~"` and the user opens it from the profile menu
- **THEN** its agent session starts in the home directory, and no directory palette opens

#### Scenario: Remote agent
- **WHEN** `[remotes.A8]` sets `type = "ssh"` and `host = "A8"`, an agent profile sets `remote = "A8"` and `cwd = "/srv/app"`, and the user opens it
- **THEN** the ACP agent runs on `A8` under its terminal server, in `/srv/app`, and the zone shows its conversation

#### Scenario: Agent environment
- **WHEN** an agent profile sets `env = { MODEL = "small" }`
- **THEN** the agent runs with `MODEL=small` and without the variables Brindle sets only for terminals, such as `TERM`
