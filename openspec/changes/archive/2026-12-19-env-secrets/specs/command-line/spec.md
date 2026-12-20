## ADDED Requirements

### Requirement: The secret subcommand
Brindle SHALL accept `secret set NAME`, `secret rm NAME` and `secret list`. They SHALL act on the secret store directly, open no window, and not hand off to a running instance. `set` SHALL read the value from standard input to its end, dropping one trailing newline. It SHALL refuse a terminal or empty standard input, so a value never appears in an argument. `list` SHALL print names only, one per line. `rm` of a name not in the store SHALL succeed.

#### Scenario: Set from a pipe
- **WHEN** the user runs `pass show openai | brindle secret set openai`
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
`secret set`, `secret rm` and `secret list` SHALL ask for the store's unlock when it is locked, as Brindle does: the provider's prompt on Linux, Windows Hello on Windows. When the unlock is refused or no store is available, they SHALL exit with status 1 and the reason.

#### Scenario: No store
- **WHEN** no Secret Service provider runs on Linux, and the user runs `brindle secret list`
- **THEN** Brindle exits with status 1 and says the secret store isn't available and why
