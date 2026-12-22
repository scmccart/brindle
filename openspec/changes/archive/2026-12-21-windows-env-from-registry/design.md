# Design

## Context

Every local start builds its environment from `std::env::vars_os()`: the terminal's request (`src/terminal/mod.rs`, `server_env`), and the agent's three start paths (`src/agent/mod.rs`). (The limit reader runs in the core over the core's environment and is out of scope: see proposal.md.) That is Brindle's own environment, fixed at launch. The pure merge (`session_env::merged_env`, `merge_environment`, `child_env`) lays Brindle's defaults and the profile's `env` over it, case-insensitively on Windows (`LOCAL_ENV_IGNORES_CASE`). The SPAWN request carries the complete environment, so the terminal server's own environment never matters. See proposal.md for why this change is needed.

## Goals / Non-Goals

**Goals:**
- A new local start on Windows sees the user's variables as they are now.
- No work on the UI thread (`process R13`), and no platform `cfg` outside the seam (`ports R4`).

**Non-Goals:**
- No change to programs already running (impossible; see the conversation of 2026-12-21).
- No listener for `WM_SETTINGCHANGE`: the registry is read at each start, so nothing needs a notification (decision 2).
- No change on Linux or for remote endpoints.
- No change to the environment of the terminal server's own processes (core, holders), nor to what the core runs itself (git reads).

## Decisions

### 1. The base comes from `CreateEnvironmentBlock`

On Windows the seam calls `OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE)`, then `CreateEnvironmentBlock(&block, token, FALSE)`, then `DestroyEnvironmentBlock`. With `bInherit = FALSE`, Windows builds the block that a new sign-in gets. It holds the system variables, then the user's, with `Path` joined, `REG_EXPAND_SZ` values expanded, and the volatile per-session variables (`USERPROFILE`, `APPDATA`, `LOCALAPPDATA`, `HOMEDRIVE`, `HOMEPATH`, `LOGONSERVER`) included. This is the documented API that Windows Terminal uses for new tabs. Reading the registry keys by hand would mean redoing Windows' own joining and expansion rules.

On other platforms the seam returns `std::env::vars_os()`, as now.

The seam's function is `base_environment() -> Result<Vec<(OsString, OsString)>, BaseEnvError>`, in `src/session_env/platform.rs`. That file is already the `session_env` seam on `ports R4`'s list in `tests/architecture.rs`.

### 2. Read at each start, on the start's thread

The block is built for each start, so every start is current and no cache can go stale. A call takes a few milliseconds (a registry read and an expansion), so it runs where each start already runs off the UI thread: the terminal session's thread (beside `OnThread::fill` for secrets), and the agent's spawn task on the background executor. The UI thread passes no environment; the start's thread asks the seam.

Alternative considered: cache the block and refresh it on `WM_SETTINGCHANGE` with `"Environment"`, as Windows Terminal does. Rejected: that needs a top-level hidden window, since message-only windows get no broadcasts. It also misses programs that write the registry without broadcasting. The per-start read costs too little to need a cache.

### 3. Brindle's own `BRINDLE_*` variables are kept

The pure `session_env::base_with_own(base, own)` lays every variable of Brindle's own environment whose name starts with `BRINDLE_` (case-insensitively on Windows) over the block. This carries Brindle's switches (`BRINDLE_LOG`, `BRINDLE_NOTIFY_LOG`) and the test harness's `BRINDLE_TEST_*` fault switches to the programs Brindle starts, as today. Nothing else from the launch environment is kept (the user's choice, 2026-12-21). Unit tests run on every platform with given lists, with no environment read (`fcis R2`).

### 4. A failed block holds the start, as a secrets lock does

`BaseEnvError` is a closed enum (`Token(io::Error)`, `Block(io::Error)`). On a failure, the start spawns nothing and waits, shown and resumed the way a start waiting for a secrets unlock is (`secrets-editors-and-global-switch`, decisions 2 and 3): its zone holds the waiting start's id, an overlay (the same composing view as the secrets wait, `src/terminal_view/waiting.rs`) names the reason and offers Check again (`railway R1`, `R2`). Check again reads the base once more, off the UI thread. A success starts every start waiting on the base, in every window. A failure keeps them waiting and shows the new reason. Where the waiting starts are kept (beside the secrets waits in `Secrets`, or in a sibling entity) is the implementer's choice, so long as each zone reads its wait from one place and `render` reads only state. A start held by secrets takes its secrets first and reads the base after, so it shows the secrets overlay first. There is no fallback to `std::env::vars_os()`: the user chose to block (2026-12-21), judging a start with the wrong variables worse than a wait. This failure isn't expected on a signed-in desktop, but a service context could hit it. On Linux the base can't fail, so a Linux start reads it inline on its session's thread and neither waits nor asks the UI thread, as before (the stand-in turns the wait on for a debug build). A start held by secrets reads the base once the secrets no longer hold it back, and the program gets the variables as they are at that moment (the user, 2026-12-21). Check again, or an ask made while a read runs, never goes unread: a read that fails while one was asked for is followed by another.

For tests, the seam takes a stand-in source (`BaseSource`). For e2e, a debug-only `BRINDLE_TEST_BASE_ENV` (as `BRINDLE_TEST_SECRET_STORE` is) makes the seam fail its first `n` reads (`BRINDLE_TEST_BASE_ENV=1`: the first), so a case can open a waiting tab, press Check again (the overlay's `@unlock-waiting`), and see the program start, with nothing ordered by a delay (`testing R9`). It is read only in debug builds.

### 5. Windows e2e cases pass variables the new way

Cases that set a variable on Brindle's launch environment for a program to see now name it `BRINDLE_TEST_…`, or set it in the case's config `env`. A new Windows e2e case sets a user variable, and checks it reaches a new tab without a restart. It writes `HKCU\Environment` in the case's own user, through `reg add` with `/f`, and removes the variable after the case. This touches the real user's registry, which `testing R4` forbids, so the case runs only on CI's throwaway Windows runner (`GITHUB_ACTIONS` is `true`), never on a person's machine, and has no switch to run it elsewhere. It is skipped elsewhere, named in `docs/reference/e2e.md`, and recorded as an exception to `testing R4` in `docs/architecture/README.md`, which ends with a registry seam the case could fake, or with dropping the case. It fails if its variable is already in the test's own environment, since a `BRINDLE_*` variable there would reach the new tab without the registry read.

## Risks / Trade-offs

- **[A launcher's variables no longer reach tabs]** A shell, a script, or a `.lnk` that launches Brindle with extra variables expecting tabs to inherit them now loses them. → That is the change the user chose. The README says to put such variables in a profile's `env` or the user's variables.
- **[Elevated Brindle]** An elevated process's token gives the elevated user's block, which matches what an elevated Windows Terminal does. → Accepted.
- **[Real registry writes in an e2e case]** → One variable with a `BRINDLE_E2E_` prefix, removed in the case's cleanup, run only on Windows CI and the peer.

## Migration Plan

None. Windows users who relied on a launch-time variable reaching tabs move it to a profile's `env` or to their user variables.

## Open Questions

None.
