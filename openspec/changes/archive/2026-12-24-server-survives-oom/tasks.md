# Tasks

## 1. The scopes

- [x] 1.1 In `remote-protocol/src/scope.rs`, build the scope's command with or without `OOMPolicy=continue`, the question, and `role_command`, which starts a role through `scoped`; verify with unit tests of each command's arguments
- [x] 1.2 Add the hidden `scoped` role on Linux, and have the core, a holder, and the relay start roles through it (`daemon.rs`); verify with real-process tests over a `systemd-run` of the test's own that takes the property, refuses it, or answers too late: the program runs once, in its scope, with its own arguments and exit status, and a core and its holder ask for the property
- [x] 1.3 Extend the opt-in scopes test: both scopes read back `OOMPolicy=continue`, and a program killed for want of memory in the holder's scope, limited to 64 MiB, leaves its shell and the holder running
- [x] 1.4 Have Brindle ask for itself, for at most 2 s and before its start limit (`src/server/client/unix.rs`); verify with unit tests over such a `systemd-run` and a helper without the `scoped` role

## 2. Losses

- [x] 2.1 Keep a loss as `ProgramEnd::Lost` in `Life::ExitedAwaitingOwner`, and send the returning owner `EXIT` with `lost`; verify with unit tests of the fates and a real-process tests of a lingering client whose holder is killed while it is away, with a terminal and with an agent that can't continue
- [x] 2.2 Hold what a window shows: two tabs, one in the background, whose holder is killed stay open with the lost line; verify with a window test on a real core

## 3. Docs

- [x] 3.1 Update `README.md`, `docs/code-map.md`, and `docs/c4/`; verify `openspec validate server-survives-oom --strict` passes
