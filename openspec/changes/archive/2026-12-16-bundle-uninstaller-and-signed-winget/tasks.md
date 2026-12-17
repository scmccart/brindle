# Tasks

## 1. Uninstall scripts

- [x] 1.1 `scripts/uninstall.ps1`: default the prefix to `$PSScriptRoot` when `.brindle-install` is beside it, refuse with no `-Prefix` when `brindle.exe` is beside it without the marker, and remove `uninstall.ps1` and the marker from the prefix before the empty-directory check. Verify against scratch prefixes (one with spaces): no-argument run removes it, `-Prefix` wins, a copy beside a `brindle.exe` with no marker removes nothing there or in the default prefix.
- [x] 1.2 `scripts/uninstall.sh`: infer `PREFIX` from a `share/brindle/uninstall.sh` location when `PREFIX` is unset, and remove itself and an empty `share/brindle/`. Verify against scratch prefixes on Linux: no-argument run removes it, `PREFIX` wins, a copy outside `share/brindle` keeps `~/.local` (with a scratch `HOME`).

- [x] 1.3 `scripts/uninstall.ps1`: refuse while the prefix's `brindle.exe` runs, then confirm and stop the server and wait out the tray per design decisions 7-8, with `-Force` and `-KeepServer`, all before any removal. Verify with an e2e case `uninstall-stops-server` in `tests/e2e/cases/win.rs` (private `BRINDLE_SERVER_DIR`, scratch prefix): unforced non-interactive run changes nothing, `-KeepServer` leaves the session, `-Force` leaves no core, holder or tray process, and a run with Brindle open refuses.
- [x] 1.4 `scripts/uninstall.sh`: the same with `--force` and `--keep-server`, prompting on `/dev/tty`. Verify against scratch prefixes on Linux with a stub helper (refused with no terminal, `n` and `y` on a pty, keep-server, Brindle running); the e2e case of the same name is registered for Linux CI. Add the real-keys prompt to the manual checks.

## 2. Archives

- [x] 2.1 `scripts/package-windows.ps1` packs `scripts/uninstall.ps1` at the zip's root; add it to the expected list in `build-windows.yml`'s "Release zip contents". Verify that step's comparison passes on a locally built zip.
- [x] 2.2 `scripts/package-linux.sh` packs `scripts/uninstall.sh`; add it to the expected list in `build-linux.yml`'s "Release archive contents". Verify that step's comparison passes on a locally built archive.

## 3. One-command installers

- [x] 3.1 `scripts/get.ps1`: install `uninstall.ps1` when the zip has it, write `.brindle-install`, print the run command, remove both on `-Uninstall`. Extend `build-windows.yml`'s round-trip to assert it is installed, and add a second install that is removed by running the installed script with no arguments under `powershell.exe`. Verify the step passes.
- [x] 3.2 `scripts/get.sh`: install `share/brindle/uninstall.sh` when the archive has it (through `as_owner`), print the run command, remove it on `--uninstall` and when the chosen release lacks it. Extend `build-linux.yml`'s round-trip the same way, running the installed script with `PREFIX` unset. Verify the step passes.
- [x] 3.3 Check an archive without the script (built by deleting it from a test archive) still installs with each script, and record the runs in the PR.
- [x] 3.4 Give `get.ps1` and `get.sh` the same running check, confirmation, stop and force/keep-server options in their own uninstall steps (`$env:BRINDLE_FORCE`, `$env:BRINDLE_KEEP_SERVER` for the `iex` form). Verify in `uninstall-stops-server`, which runs the one-command uninstall option against a live session and asserts it is refused unforced.
- [x] 3.5 Update README's Installing sections (both platforms: where the script is, how to run it, that WinGet's and an unpacked zip's copy refuse, what gets stopped, the force and keep-server options, servers it can't reach) and drop the stale "Releases aren't code-signed yet" sentence. Verify the documented commands run as written.

## 4. Source installers

- [x] 4.1 `scripts/install.ps1` copies `scripts/uninstall.ps1` into the prefix, writes `.brindle-install` and prints the run command. Verify with `-Prefix <scratch> -RemoteAgent <helper>`, then uninstall with the installed script.
- [x] 4.2 `scripts/install.sh` installs `scripts/uninstall.sh` to `$PREFIX/share/brindle/` (with `$sudo` as for the binaries) and prints the run command. Verify with a scratch `PREFIX` on Linux, then uninstall with the installed script.

## 5. Signed WinGet manifest

- [x] 5.1 Add the `winget` job to `release.yml` per design decision 6 and add it to `publish.needs`; update the workflow's header comment. Verify the job's script body succeeds locally against a zip named like a release asset (`scripts/lint-workflows` runs in CI).
- [x] 5.2 Update `docs/reference/ci.md`'s `release.yml` section and README's WinGet text (where to get the manifest to submit). Verify both name the job and the `brindle-winget-manifest` artifact.

## 6. Integration

- [x] 6.1 `openspec validate bundle-uninstaller-and-signed-winget --strict` passes, and clippy on the e2e target and the architecture test pass.

## Workflow follow-up

- On the PR, check that workflow lint and the Linux and Windows build jobs (which run the extended round-trips) are green.
- On the next release, download `brindle-winget-manifest` from the run and compare its `InstallerSha256` with the zip's line in the published `SHA256SUMS`.
