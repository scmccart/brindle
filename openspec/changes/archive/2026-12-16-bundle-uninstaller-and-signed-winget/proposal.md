# Proposal

## Why

Uninstalling also leaves the tray and the terminal server running, since both outlive Brindle. Neither the source installers nor a release's one-command installers leave an uninstall script behind, so removing Brindle needs a checkout or a network round trip to the installer. Separately, a release signs the Windows executables after the build, which changes the zip's hash, and no job writes a WinGet manifest for the signed zip: the only validated manifest is CI's, for an unsigned build that is never shipped.

## What Changes

- The Windows zip carries `uninstall.ps1` and the Linux archive carries `uninstall.sh` (the existing `scripts/` files).
- `scripts/install.ps1` and the release's `install.ps1` put `uninstall.ps1` in the install directory, beside `brindle.exe`.
- `scripts/install.sh` and the release's `install.sh` put `uninstall.sh` in `$PREFIX/share/brindle/`.
- An installed uninstall script, run with no prefix given, uninstalls the prefix it sits in, and removes itself. A copy in a checkout or an unpacked Linux archive keeps today's default. On Windows the installers write a marker file, and a copy beside a `brindle.exe` with no marker (WinGet's, wherever it installed, or an unpacked zip's) removes nothing unless given `-Prefix`.
- The one-command installers' uninstall option removes the installed script too.
- An install prints the command that uninstalls it.
- Uninstalling, by script or by a one-command installer's uninstall option, first stops the user's terminal server and waits for the tray to exit. With sessions running it asks before ending them; with no one to ask it refuses unless forced. It refuses while Brindle itself is running, and can be told to leave the server running.
- The release run writes the WinGet manifest from the signed zip, validates it with `winget validate`, checks its `InstallerSha256` against the zip being published, and uploads it as a workflow artifact. A failure leaves the release a draft.

Out of scope: submitting to `microsoft/winget-pkgs`, registering in Add/Remove Programs, stopping anything on `winget uninstall`, and signing `uninstall.ps1`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `desktop-integration`: installs include an uninstall script that works from where it was installed; the Windows zip's contents gain it.
- `release-process`: the Linux archive's contents gain the script; a release run produces a validated WinGet manifest for the signed zip.

## Impact

- `scripts/`: `install.ps1`, `install.sh`, `uninstall.ps1`, `uninstall.sh`, `get.ps1`, `get.sh`, `package-windows.ps1`, `package-linux.sh`.
- `.github/workflows/`: `release.yml` (new job, `publish` waits for it), `build-windows.yml` and `build-linux.yml` (archive contents lists, installer round-trip steps), and CI coverage of the source scripts.
- Docs: `README.md`, `docs/reference/ci.md`.
- End-to-end cases in `tests/e2e/` for both platforms.
- No product Rust code, wire protocol, config or state changes. No new dependencies or secrets.
