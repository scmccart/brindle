# Proposal

## Why

A local program's base environment is Brindle's own, as it was when Brindle launched. On Windows, a variable added or changed in the Environment Variables dialog, or with `setx`, never reaches a new tab, a split, or an agent until Brindle itself restarts. Brindle runs one instance for every window, so that restart closes everything. Windows Terminal avoids this by building each new tab's environment from the user's current settings.

## What Changes

- **BREAKING (Windows):** each new local start on Windows (a terminal, a split, an agent, an agent started again, and Continue conversation) builds its base environment afresh from the user's current system and user variables, as Windows builds a new sign-in's. `Path` is the system and user parts joined, and `%VAR%` references are expanded. The environment Brindle was launched with no longer leaks into programs.
- Brindle's own `BRINDLE_*` variables from its launch environment are kept over that base, so Brindle's switches and the test harness still reach the programs it starts.
- If Windows can't build that base, the start waits behind an overlay with Check again, as a start waits for a secrets unlock, and never falls back to Brindle's own environment (the user's choice, 2026-12-21).
- Brindle's terminal defaults (`TERM`, `COLORTERM`, `TERM_PROGRAM`, `TERM_PROGRAM_VERSION`), the profile's `env`, and the secrets go on top as now.
- The Antigravity limit reader is unchanged: the terminal server's core runs it over the core's own environment and the profile's `env`, so a fresh base needs a protocol change. That is the proposal-only change `agents-limit-reads-start-env` (the user's choice, 2026-12-21).
- A profile with no `command` still finds its default shell on Brindle's launch `PATH` (the user judged it an edge case, 2026-12-21).
- Linux is unchanged: a local start gets the launching Brindle's environment.
- Remote starts are unchanged: they get the endpoint's environment.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `terminal-emulation`: "Sessions get the launching Brindle's environment" becomes per platform, with the Windows base built from the user's current variables at each start.
- `agent-zones`: "An agent started again gets a new start's environment" names that base instead of Brindle's own environment.

## Impact

- `src/session_env/platform.rs` (the platform seam gains the base environment: `CreateEnvironmentBlock` on Windows, `std::env::vars_os()` elsewhere), `src/session_env/mod.rs` (the pure merge keeping `BRINDLE_*`), and the start paths in `src/terminal/mod.rs` and `src/agent/mod.rs` that call `std::env::vars_os()` today.
- `windows` crate features (the brindle crate's existing `windows` 0.61 dependency): `Win32_System_Environment`, and the token call's feature, if not already on.
- Windows e2e cases that set a variable on Brindle's own environment for its programs to see.
- `docs/code-map.md` (`session_env`), `docs/reference/windows.md`, and README.
