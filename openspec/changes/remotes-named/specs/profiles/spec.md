# Spec Delta

## MODIFIED Requirements

### Requirement: Remote target
A profile MAY name one remote Linux endpoint with `remote = "<name>"`, a remote defined under `[remotes.<name>]` with the keys `remote-connections` defines ("A remote's keys"). A profile's `remote` SHALL only be a name; an inline `remote = { … }` table SHALL NOT be read, and the profile SHALL NOT run locally in its place ("A profile whose remote can't be used"). The profile's command, arguments, working directory, environment, theme, and font size SHALL otherwise retain their local meanings on that endpoint.

#### Scenario: SSH config alias
- **WHEN** `[remotes.A8]` sets `type = "ssh"` and `host = "A8"`, and a profile sets `remote = "A8"`
- **THEN** Brindle invokes OpenSSH using `A8`, so the user's SSH configuration, agent, proxy, and host-key policy apply

#### Scenario: Existing container
- **WHEN** `[remotes.devbox]` sets `type = "container"` and `container = "devbox"`, and a profile sets `remote = "devbox"`
- **THEN** Brindle opens the profile in the already-running `devbox` through `docker exec` and does not create or start a container

#### Scenario: Connect at launch
- **WHEN** `[remotes.devbox]` sets `type = "container"`, `container = "devbox"` and `connect_at_launch = true`
- **THEN** Brindle connects to `devbox` at launch, and still does not start it when it is stopped

#### Scenario: An inline table
- **WHEN** a profile sets `remote = { type = "ssh", host = "A8" }`
- **THEN** its launches are refused with the reason in the tab, and nothing runs on this machine or on `A8`

### Requirement: A remote's attachments directory
A remote under `[remotes.<name>]`, of either kind, SHALL accept an optional `attachments_dir`: the directory on that host where the text attached to an agent's prompts is kept. An agent profile on a remote that sets none SHALL keep attached text under that host's own cache directory. This machine's `[agent] attachments_dir` SHALL NOT be used for a remote, since a path belongs to one machine.

#### Scenario: Set for a host
- **WHEN** `[remotes.A8]` sets `type = "ssh"`, `host = "A8"` and `attachments_dir = "/data/brindle"`, an agent profile sets `remote = "A8"`, and the user sends a prompt with an attached text
- **THEN** the text is kept under `/data/brindle/` on `A8`

#### Scenario: Not set for a host
- **WHEN** an agent profile's remote sets no `attachments_dir`, and this machine's config sets `attachments_dir = "/home/me/agent-files"` under `[agent]`
- **THEN** that profile's attached text is kept under the remote user's cache directory on the host, and nothing is written to `/home/me/agent-files` there

### Requirement: A remote's attachments directory is not part of its endpoint
A remote's `attachments_dir` SHALL NOT be part of the endpoint, which is the remote's name: changing it SHALL keep the remote's identity and its connection, and the session state SHALL NOT record it. A terminal profile's remote MAY set it, and it SHALL change nothing for that profile.

#### Scenario: One connection
- **WHEN** a terminal tab on remote `A8` is open, the user changes `[remotes.A8]`'s `attachments_dir`, and opens an agent profile naming `A8`
- **THEN** the agent's zone and the terminal tab share one connection to `A8`

#### Scenario: Changed under one name
- **WHEN** an agent zone of `Claude` on remote `A8` was open at quit with a session, and `[remotes.A8]`'s `attachments_dir` is changed before the next launch
- **THEN** the next launch attaches the zone's session on `A8`

#### Scenario: On a terminal profile
- **WHEN** a terminal profile's remote sets `attachments_dir`
- **THEN** the config is valid, and the key changes nothing for that profile's tabs

### Requirement: An agent profile's remote target edit reaches new tabs
A changed remote target of an agent profile, whether the profile names another remote or the remote it names is edited, SHALL apply to new tabs of the profile. An open zone, and its splits of the same profile, SHALL stay on the endpoint the zone runs on.

#### Scenario: Remote target changed
- **WHEN** an agent zone of `Claude` runs on SSH host `A8` through remote `lab`, and the user changes `Claude`'s remote to `b9`, whose host is `B9`, and saves
- **THEN** the zone stays on `A8`, a split of it of `Claude` runs on `A8`, and a new tab of `Claude` runs on `B9`

#### Scenario: The named remote edited
- **WHEN** an agent zone of `Claude` runs on remote `lab`, whose host is `A8`, and the user changes `[remotes.lab]`'s host to `B9` in the Remotes section and saves
- **THEN** the zone stays on `A8`, and a new tab of `Claude` runs on `B9`
