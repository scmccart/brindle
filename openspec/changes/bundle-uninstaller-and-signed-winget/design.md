# Design

## Context

See proposal.md. Current state:

- `scripts/uninstall.{ps1,sh}` are standalone but default to the standard prefix, so a copy installed elsewhere would remove the wrong install.
- `scripts/get.{ps1,sh}` carry their own copies of the uninstall steps; they keep them, since they must run piped, on their own.
- In `release.yml`, `sign` re-zips `brindle-windows-x64` with signed exes; `attest` and `publish` consume that artifact. `build-windows.yml` is called with `winget-validate: false`, because its zip is unsigned.
- The release-process spec forbids a WinGet manifest as a release asset. That stays.

## Goals / Non-Goals

**Goals:** an install can be removed with nothing but what it left on disk; the manifest a maintainer submits to winget-pkgs is the one for the bytes users download.

**Non-Goals:** beyond the proposal's out-of-scope list, merging the duplicated uninstall logic in `get.*` with `uninstall.*`.

## Decisions

1. **Ship the scripts in the archives.** The one-command installers already download and checksum the archive, so the script is covered by `SHA256SUMS` and provenance with no new asset. Alternatives: separate release assets (another download and checksum line); `get.*` writing the script from a heredoc (a third copy of the logic).

2. **Location.** Windows: in the prefix, which is already Brindle's own directory. Linux: `$PREFIX/share/brindle/uninstall.sh`, which keeps a generically named script off `PATH`. Alternative `$PREFIX/bin/brindle-uninstall` rejected: it adds a command to the user's shell for a rare action.

3. **Infer the prefix from the script's own location, with no stamping.** When no prefix is given: `uninstall.ps1` uses `$PSScriptRoot` if the installers' marker file `.brindle-install` is beside it (decision 4); `uninstall.sh` uses `<dir>/../..` if its own path ends in `share/brindle/uninstall.sh`; otherwise both keep today's default, except as decision 4 refuses. The same file therefore works in the checkout, the archive and the install. Alternative: rewrite a placeholder with the prefix at install time, rejected for the path-escaping it needs in two shells and because the installed file would differ from the attested one.

4. **A marker identifies our Windows installs.** `scripts/install.ps1` and `get.ps1` write an empty `.brindle-install` in the prefix, and uninstalling removes it. It is not in the zip. With no `-Prefix`, a `brindle.exe` beside the script and no marker, `uninstall.ps1` refuses before doing anything: that is WinGet's copy or an unpacked zip's, and falling back to the default prefix would remove a different install. Alternative: matching WinGet's packages path, rejected because `--location` and `portablePackageUserRoot` move it.

5. **Older releases.** `get.*` treats the script as optional in the archive, as `get.ps1` already does for `brindle-remote.exe`. On Windows it joins `$files`, so installing an older release over a newer one removes a stale copy; `get.sh` does the same.

6. **A separate `winget` job in `release.yml`** (`windows-latest`, `needs: [release-please, sign]`, checkout at the tag, no secrets): download `brindle-windows-x64`, run `scripts/winget-manifest.ps1`, assert the hash, `winget validate`, upload `brindle-winget-manifest` (90-day retention). `publish` adds it to `needs`. Alternatives: a step inside `sign` (puts unrelated work in the job holding the signing identity); a post-publish job (an invalid manifest would be found only after the release is public). `winget-validate: false` stays for the build call.

7. **Stop through the installed helper.** Order, before any file is removed: refuse if a process is running from the prefix's `brindle` binary; unless keeping the server, count sessions with the prefix's helper (`brindle-remote.exe`; on Linux `brindle-remote` or `brindle-remote-linux-x86_64`) `list --json`, confirm if there are any, run `stop`, then wait up to 20 s for the indicator to exit (it exits by itself within 15 s of the server going, per the background-indicator spec) and end it by path if it hasn't. Using `list`/`stop` keeps server-directory resolution (`BRINDLE_SERVER_DIR`, XDG, `%LOCALAPPDATA%`) in the one place that owns it. Alternatives: killing processes by name or path alone (skips the holders' hang-up of session programs, and can't count sessions); a new `brindle --uninstall` command owning all of it (less shell, but Rust surface and no help when the binary is broken or old).

8. **Outcomes.** No helper or no server → continue (no helper: warn that a server may still be running). Sessions and declined, or no TTY without force → abort with nothing changed. `stop` fails → abort with its error; `--keep-server` is the way past. The prompt reads from `/dev/tty` in the `sh` scripts, since stdin is the script under `curl | sh`, and uses `Read-Host` in the PowerShell ones only when the host is interactive.

## Layers, types and compatibility

Scripts, workflows, e2e cases and docs only. No product pure/shell/seam code, crate references, Rust types, wire messages, config keys, state files or terminal-server state change, and nothing a person sees in Brindle's UI, so the architecture-rule, enum, protocol and design-system items have nothing to cover.

## Risks / Trade-offs

- [An explicit `-Prefix` pointing at a WinGet or unpacked copy still deletes it, and `--uninstall-desktop` removes the Start Menu shortcut whichever install it points at] → Both are what `uninstall.ps1 -Prefix` does today; it deletes only Brindle's named files.
- [Windows PowerShell's default execution policy blocks running a `.ps1`] → The printed command is `powershell -ExecutionPolicy Bypass -File "<prefix>\uninstall.ps1"`.
- [A script deletes itself while running] → PowerShell reads the whole file first; the `sh` script deletes itself as its last step, inside a function or group that is fully parsed. Both are exercised in CI.
- [A `winget` outage on the runner now blocks publishing] → Rerun the failed job, as for signing.
- [The new release job first runs on a real release] → The manifest script and `winget validate` already run in CI on the unsigned zip; only the wiring is new.

- [The terminal server is per user, not per install, so uninstalling one prefix stops sessions another install (or WinGet's) is using] → The confirmation names the session count; `--keep-server` leaves them.
- [An elevated server on Windows, or another user's server on a system-wide Linux install, isn't reachable] → Not stopped; README says so.
- [A session ends the shell the uninstall is running in, when it is run from a Brindle tab] → Such a run has Brindle open or is itself a counted session; the refusal or the prompt comes first. The README says to run it from another terminal.

## Migration Plan

None. Existing installs get the script on their next install or update. Rollback is a revert.
