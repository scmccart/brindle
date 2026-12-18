# Spec Delta

## MODIFIED Requirements

### Requirement: Remote target
A profile MAY name one remote Linux endpoint with `remote = "<name>"`, a remote defined under `[remotes.<name>]`, or hold one as an inline `remote = { … }` table, with the keys `remote-connections` defines ("A remote's keys"). The profile's command, arguments, working directory, environment, theme, and font size SHALL otherwise retain their local meanings on that endpoint.

#### Scenario: SSH config alias
- **WHEN** `[remotes.A8]` sets `type = "ssh"` and `host = "A8"`, and a profile sets `remote = "A8"`
- **THEN** Brindle invokes OpenSSH using `A8`, so the user's SSH configuration, agent, proxy, and host-key policy apply

#### Scenario: Existing container
- **WHEN** a profile sets `remote = { type = "container", container = "devbox" }`
- **THEN** Brindle opens the profile in the already-running `devbox` through `docker exec` and does not create or start a container

#### Scenario: Connect at launch
- **WHEN** `[remotes.devbox]` sets `type = "container"`, `container = "devbox"` and `connect_at_launch = true`
- **THEN** Brindle connects to `devbox` at launch, and still does not start it when it is stopped

### Requirement: A remote's attachments directory
A remote, named or inline, of either kind, SHALL accept an optional `attachments_dir`: the directory on that host where the text attached to an agent's prompts is kept. An agent profile on a remote that sets none SHALL keep attached text under that host's own cache directory. This machine's `[agent] attachments_dir` SHALL NOT be used for a remote, since a path belongs to one machine.

#### Scenario: Set for a host
- **WHEN** `[remotes.A8]` sets `type = "ssh"`, `host = "A8"` and `attachments_dir = "/data/brindle"`, an agent profile sets `remote = "A8"`, and the user sends a prompt with an attached text
- **THEN** the text is kept under `/data/brindle/` on `A8`

#### Scenario: Not set for a host
- **WHEN** an agent profile's remote sets no `attachments_dir`, and this machine's config sets `attachments_dir = "/home/me/agent-files"` under `[agent]`
- **THEN** that profile's attached text is kept under the remote user's cache directory on the host, and nothing is written to `/home/me/agent-files` there

#### Scenario: On an inline table
- **WHEN** an agent profile has `remote = { type = "ssh", host = "A8", attachments_dir = "/data/brindle" }` and the user sends a prompt with an attached text
- **THEN** the text is kept under `/data/brindle/` on `A8`

### Requirement: A remote's attachments directory is not part of its endpoint
A remote's `attachments_dir` SHALL NOT be part of the endpoint: remotes that differ only in it SHALL share one connection to the host, and the session state SHALL NOT record it. A terminal profile's remote MAY set it, and it SHALL change nothing for that profile.

#### Scenario: One connection
- **WHEN** two remotes name the same SSH host and differ only in `attachments_dir`
- **THEN** tabs of profiles on either share one connection to the host

#### Scenario: On a terminal profile
- **WHEN** a terminal profile's remote sets `attachments_dir`
- **THEN** the config is valid, and the key changes nothing for that profile's tabs

### Requirement: An agent profile's remote target edit reaches new tabs
A changed remote target of an agent profile, whether the profile names another remote or the remote it names is edited, SHALL apply to new tabs of the profile. An open zone, and its splits of the same profile, SHALL stay on the endpoint the zone runs on.

#### Scenario: Remote target changed
- **WHEN** an agent zone of `Claude` runs on SSH host `A8`, and the user changes `Claude`'s host to `B9` and saves
- **THEN** the zone stays on `A8`, a split of it of `Claude` runs on `A8`, and a new tab of `Claude` runs on `B9`

#### Scenario: The named remote edited
- **WHEN** an agent zone of `Claude` runs on remote `lab`, whose host is `A8`, and the user changes `[remotes.lab]`'s host to `B9` in the Remotes section and saves
- **THEN** the zone stays on `A8`, and a new tab of `Claude` runs on `B9`
