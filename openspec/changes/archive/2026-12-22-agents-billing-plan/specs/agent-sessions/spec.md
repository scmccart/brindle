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

### Requirement: A login is its agent process's
An update that names no kind, and no label but the kept login's, SHALL leave that login as it is. A new agent process SHALL start with no login known, whatever an earlier process of the conversation reported.

#### Scenario: A login said again without its kind
- **WHEN** a Codex agent sends `_auth/status_update` with kind `account`, label `ChatGPT Free` and plan `free`, then `auth/status_update` with one active account labelled `ChatGPT Free` that names no kind
- **THEN** the conversation still holds a subscription login with plan `free` and label `ChatGPT Free`

#### Scenario: Continued by a process that reports none
- **WHEN** a conversation whose agent process reported a subscription login is continued in a new process that reports no login
- **THEN** the conversation holds no login

### Requirement: The server never keeps a login's email or organization
Of an auth status the server SHALL keep only the login's kind, plan and label. It SHALL drop everything else as it reads it, the email, the organization and the user's name among it, SHALL drop a kind, plan or label that holds one of them, however it is spaced or punctuated, or that holds the email's login name, a word of it or a word of the user's name, and SHALL NOT log, keep, count or send what it drops.

#### Scenario: An account with an email
- **WHEN** the agent sends `_auth/status_update` whose account has plan `max`, email `a@example.com` and organization `Acme`
- **THEN** the conversation holds the plan, and nothing the client receives, the checkpoint or the ledger holds the email or the organization

#### Scenario: A label that names the user
- **WHEN** the agent sends `auth/status_update` with one active account labelled `a@example.com`, with email `a@example.com` and `_meta.claudeCode.kind` `account`
- **THEN** the conversation holds a subscription login with no label

#### Scenario: A label that names the user in part
- **WHEN** the agent sends `_auth/status_update` with kind `account` and label `jdoe (Max)`, whose account has `emailAddress` `jdoe@example.com`
- **THEN** the conversation holds a subscription login with no label

#### Scenario: A label that names part of a dotted login
- **WHEN** the agent sends `_auth/status_update` with kind `account` and label `Jane's Max`, whose account has `emailAddress` `jane.doe@example.com` and no name
- **THEN** the conversation holds a subscription login with no label

#### Scenario: A plan under a plan key
- **WHEN** the agent sends `_auth/status_update` with label `Claude Max`, whose account has `planName` `Claude Max` and `emailAddress` `a@example.com`
- **THEN** the conversation holds the label `Claude Max`

#### Scenario: An ordinary label
- **WHEN** the agent sends `_auth/status_update` with kind `account` and label `Claude Max`, whose account has email `jdoe@example.com`, name `Jane Doe` and organization `Acme`
- **THEN** the conversation holds a subscription login labelled `Claude Max`

### Requirement: The server sends the conversation's total cost
The server SHALL send with each conversation its cost as its host's ledger counts it, every agent process of the conversation included, per currency and by how it was paid for, and send it again when the ledger's count of it changes.

#### Scenario: A continued conversation
- **WHEN** a conversation's first agent process reported 0.30 USD billed, and the conversation is continued in a new process that reports 0.12 USD billed
- **THEN** the client receives the conversation holding a total of 0.42 USD billed

#### Scenario: A host without a ledger
- **WHEN** the host keeps no ledger
- **THEN** the conversation holds no total
