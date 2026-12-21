# Tasks

## 1. Pure merge and the seam

- [x] 1.1 Add `session_env::base_with_own(base, own, ignore_case)`, which lays `BRINDLE_*` variables of `own` over `base` (design 3). Add unit tests for kept switches, dropped launch variables, and a case-insensitive name on Windows rules. Verify with `cargo test -p brindle session_env`.
- [x] 1.2 Add `base_environment()` and `BaseEnvError` to `src/session_env/platform.rs`: `CreateEnvironmentBlock` with `bInherit = FALSE` on Windows (design 1), and `std::env::vars_os()` elsewhere. Parse the block's NUL-separated pairs in a pure function, with unit tests on a built block (the `=C:` drive entries skipped, an empty block, a value holding `=`). Add the `windows-sys` features it needs (features only, so `Cargo.lock` keeps its versions). Verify with `cargo test -p brindle session_env` and `cargo clippy --locked --workspace --all-targets -- -D warnings`.

## 2. Starts read the base off the UI thread

- [x] 2.1 Make the terminal's local start get its base from the seam on the session's thread, and drop the `std::env::vars_os()` call from the UI thread's request building (`src/terminal/mod.rs`) (design 2). Update the request tests to give the base as a value. Verify with `cargo test -p brindle terminal`.
- [ ] 2.2 Do the same for the agent's three local start paths and the limit reader (`src/agent/mod.rs`, `src/agent/model/quota.rs`), on their background tasks. Verify with `cargo test -p brindle agent`. (Done for the three agent paths, which build on the session's thread and, for a restart, the background executor. Not done for the limit reader: it runs in the core with the core's environment under the profile's `env` (`remote-agent/src/usage/agy.rs`, `run_env`), and the client sends only that `env`, so it reads no Brindle environment to replace; see the implementation report.)
- [x] 2.3 On a `BaseEnvError`, fall back to Brindle's own environment and show the notice line with the reason (design 4). Add a unit test for the notice text and a Workspace test with a failing seam stand-in. Verify with `cargo test -p brindle`.

## 3. Windows cases and docs

- [ ] 3.1 Rename the variables the Windows e2e cases pass through Brindle's launch environment to `BRINDLE_TEST_…`, or move them to the case's config `env` (design 5). Add the case that writes and then removes a `BRINDLE_E2E_` user variable and checks a new tab sees it without a restart, skipped off Windows. Verify on the brindle-windows peer with its Windows e2e run.
- [x] 3.2 Update `docs/code-map.md` (`session_env`), `docs/reference/windows.md`, `docs/reference/e2e.md` (the registry case), and README (where a Windows tab's variables come from). Verify that the README's statement matches the `terminal-emulation` delta.
- [x] 3.3 Add a manual check to `docs/manual-checks/README.md`: set a user variable in the Environment Variables dialog, open a new tab, and see it; delete it, open another tab, and see it gone. Verify that the entry names its steps and expected result.
- [ ] 3.4 Run `cargo test --workspace` and clippy on Linux, and have the brindle-windows session build, test, and run the Windows e2e cases on the branch; verify all pass.

## Workflow follow-up

- Archive the change on the implementation PR, syncing its delta specs.
