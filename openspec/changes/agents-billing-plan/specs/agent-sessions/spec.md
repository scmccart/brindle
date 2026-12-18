# Spec Delta

## ADDED Requirements

### Requirement: The server keeps how the agent's login is paid for
When an agent sends `auth/status_update` or `_auth/status_update`, the server SHALL keep for its agent process the active login's kind (a subscription account, an API key, an external cloud, a gateway, or none), its plan and its label, and send it with the conversation of every agent session the process serves. An update it can't read SHALL change nothing, and a later one SHALL replace it.

#### Scenario: A subscription
- **WHEN** a fake ACP agent sends `_auth/status_update` with `authStatus` kind `account`, label `Claude Max` and account plan `max`
- **THEN** the client receives the conversation holding a subscription login with plan `max` and label `Claude Max`

#### Scenario: The stable message
- **WHEN** the agent sends `auth/status_update` with one active account labelled `Anthropic API key` whose `_meta.claudeCode.kind` is `api_key`
- **THEN** the conversation holds an API key login labelled `Anthropic API key`

#### Scenario: Unreadable
- **WHEN** the conversation holds a subscription login and the agent sends `auth/status_update` with params `"busy"`
- **THEN** the conversation keeps the subscription login, and the session goes on

### Requirement: The server never keeps a login's email or organization
The server SHALL drop a login's email and organization, and any key so named within it, as it reads an auth status, and SHALL NOT log, keep, count or send them.

#### Scenario: An account with an email
- **WHEN** the agent sends `_auth/status_update` whose account has plan `max`, email `a@example.com` and organization `Acme`
- **THEN** the conversation holds the plan, and nothing the client receives, the checkpoint or the ledger holds the email or the organization

### Requirement: The server sends the conversation's total cost
The server SHALL send with each conversation its cost as its host's ledger counts it, every agent process of the conversation included, per currency and by how it was paid for, and send it again when the ledger's count of it changes.

#### Scenario: A continued conversation
- **WHEN** a conversation's first agent process reported 0.30 USD billed, and the conversation is continued in a new process that reports 0.12 USD billed
- **THEN** the client receives the conversation holding a total of 0.42 USD billed

#### Scenario: A host without a ledger
- **WHEN** the host keeps no ledger
- **THEN** the conversation holds no total
