# Tasks

## 1. Pure merge and the seam

- [x] 1.1 Add `session_env::base_with_own(base, own, ignore_case)`, which lays `BRINDLE_*` variables of `own` over `base` (design 3). Add unit tests for kept switches, dropped launch variables, and a case-insensitive name on Windows rules. Verify with `cargo test -p brindle session_env`.
- [x] 1.2 Add `base_environment()` and `BaseEnvError` to `src/session_env/platform.rs`: `CreateEnvironmentBlock` with `bInherit = FALSE` on Windows (design 1), and `std::env::vars_os()` elsewhere. Parse the block's NUL-separated pairs in a pure function, with unit tests on a built block (the `=C:` drive entries skipped, an empty block, a value holding `=`). Add the `windows` crate features it needs (features only, so `Cargo.lock` keeps its versions). Verify with `cargo test -p brindle session_env` and `cargo clippy --locked --workspace --all-targets -- -D warnings`.

## 2. Starts read the base off the UI thread

- [x] 2.1 Make the terminal's local start get its base from the seam on the session's thread, and drop the `std::env::vars_os()` call from the UI thread's request building (`src/terminal/mod.rs`) (design 2). Update the request tests to give the base as a value. Verify with `cargo test -p brindle terminal`.
- [x] 2.2 Do the same for the agent's three local start paths (`src/agent/mod.rs`), on the session's thread and, for a restart, the background executor. Verify with `cargo test -p brindle agent`. (The limit reader is out of scope: it runs in the core over the core's environment; follow-up `agents-limit-reads-start-env`.)
- [x] 2.3 On a `BaseEnvError`, hold the start behind the waiting overlay with Check again instead of falling back (design 4), for tabs, splits, restored tabs, new agent zones, agent restarts and Continue conversation; remove the fallback and its notice line. Add unit tests for the decision and the overlay text, and Workspace tests with a failing seam stand-in: a tab waits and spawns nothing; Check again with the read still failing keeps it waiting with the new reason; Check again once the read works starts the waiting tabs of two windows; a start held by secrets shows the secrets overlay first. Verify with `cargo test -p brindle`.
- [x] 2.4 Add the debug-only `BRINDLE_TEST_BASE_ENV` stand-in (design 4) and an e2e case that opens a waiting tab, makes the read work, presses Check again, and checks the program started; it runs on Linux and Windows. Verify with `BRINDLE_E2E=1 scripts/with-xvfb cargo test --test e2e` for the case, in a `systemd-run --user --scope`.

## 3. Windows cases and docs

- [ ] 3.1 Rename the variables the Windows e2e cases pass through Brindle's launch environment to `BRINDLE_TEST_…`, or move them to the case's config `env` (design 5). Add the case that writes and then removes a `BRINDLE_E2E_` user variable and checks a new tab sees it without a restart, skipped off Windows and off CI's throwaway runner (no switch to run it elsewhere; the `testing R4` exception row is in `docs/architecture/README.md`). Verify it by CI's `windows-e2e` run on the branch, not on the Windows peer.
- [x] 3.2 Update `docs/code-map.md` (`session_env`), `docs/reference/windows.md`, `docs/reference/e2e.md` (the registry case), and README (where a Windows tab's variables come from). Verify that the README's statement matches the `terminal-emulation` delta.
- [x] 3.3 Add a manual check to `docs/manual-checks/README.md`: set a user variable in the Environment Variables dialog, open a new tab, and see it; delete it, open another tab, and see it gone. Verify that the entry names its steps and expected result.
- [ ] 3.4 Run `cargo test --workspace` and clippy on Linux, and have the brindle-windows session build, test, and run the Windows e2e cases on the branch; verify all pass.

## Workflow follow-up

- Archive the change on the implementation PR, syncing its delta specs.
