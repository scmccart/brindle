## MODIFIED Requirements

### Requirement: The secret subcommand
Brindle SHALL accept `secret set NAME`, `secret rm NAME` and `secret list`, which open no window and act on the store directly when they can without a prompt. `set` SHALL read the value from standard input to its end, dropping one trailing newline, and refuse a terminal or empty standard input. `list` SHALL print names only, one per line. `rm` of a name not in the store SHALL succeed.

#### Scenario: Set from a pipe
- **WHEN** the user runs `pass show openai | brindle secret set openai` while the store is open
- **THEN** the store holds the value for `openai`, without its trailing newline, and Brindle exits with status 0

#### Scenario: Interactive standard input refused
- **WHEN** the user runs `brindle secret set openai` in a terminal without redirecting standard input
- **THEN** Brindle exits with status 2 and says the value is read from standard input, for example `brindle secret set openai < file`, and nothing is stored

#### Scenario: A value as an argument
- **WHEN** the user runs `brindle secret set openai sk-123`
- **THEN** Brindle exits with status 2, says `set` takes the value only from standard input, and nothing is stored

#### Scenario: List
- **WHEN** the store holds `github` and `openai`, and the user runs `brindle secret list`
- **THEN** Brindle prints `github` and `openai`, one per line, and no value

### Requirement: The secret subcommand without a store
The `secret` subcommands SHALL NOT show an unlock prompt or search a locked Linux keyring. When the store is locked to them, `set`, `rm` and a `list` that can't read names SHALL send their request over the single-instance pipe to the running instance, which carries it out only while unlocked; otherwise they SHALL exit 1 saying "secrets are locked; unlock them in Brindle". With no store, they SHALL exit 1 with the reason. The value SHALL NOT appear in debug output.

#### Scenario: No store
- **WHEN** no Secret Service provider runs on Linux, and the user runs `brindle secret list`
- **THEN** Brindle exits with status 1 and says the secret store isn't available and why

#### Scenario: Locked with Brindle unlocked
- **WHEN** the store is locked to new processes (on Windows, always), a running Brindle has its secrets unlocked, and the user runs `pass show openai | brindle secret set openai`
- **THEN** no prompt appears, the running Brindle stores the value, and the command exits with status 0

#### Scenario: Locked everywhere
- **WHEN** the store is locked, the running Brindle's secrets are locked too, and a script runs `brindle secret rm openai`
- **THEN** no prompt appears, nothing is removed, and the command exits with status 1 saying secrets are locked and to unlock them in Brindle

#### Scenario: List while locked
- **WHEN** the Windows store is locked and holds `github`, and an agent runs `brindle secret list`
- **THEN** no prompt appears, and Brindle prints `github`

#### Scenario: List while a Linux keyring is locked
- **WHEN** the Linux keyring is locked and holds `github`, and an agent runs `brindle secret list`
- **THEN** no prompt appears and the keyring isn't searched; a running Brindle with its secrets unlocked lists its names and the command prints `github`; otherwise the command exits with status 1 saying secrets are locked and to unlock them in Brindle
