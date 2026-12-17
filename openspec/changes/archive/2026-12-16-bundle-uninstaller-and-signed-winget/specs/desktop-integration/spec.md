# Spec Delta

## ADDED Requirements

### Requirement: Installs include their uninstall script
Every script install SHALL leave the platform's uninstall script in the install: `uninstall.ps1` beside `brindle.exe` on Windows, and `uninstall.sh` in `$PREFIX/share/brindle/` on Linux. This applies to `scripts/install.ps1`, `scripts/install.sh` and a release's one-command installers. The installer SHALL print the command that runs it.

#### Scenario: One-command install on Windows
- **WHEN** a user installs a release with `install.ps1`
- **THEN** `%LOCALAPPDATA%\Programs\brindle\uninstall.ps1` exists, and the output names the command that runs it

#### Scenario: Source install on Linux
- **WHEN** a user runs `PREFIX=/opt/b scripts/install.sh`
- **THEN** `/opt/b/share/brindle/uninstall.sh` exists

#### Scenario: A release without the script
- **WHEN** a user installs, with `BRINDLE_VERSION`, a release whose archive has no uninstall script
- **THEN** the install succeeds without one and prints no uninstall-script command

### Requirement: An installed uninstall script removes its own install
An installed uninstall script run with no prefix given SHALL uninstall the prefix it is installed in, and SHALL remove itself. An explicit prefix (`-Prefix`, `PREFIX`) SHALL win. It SHALL need no checkout, network access or other file of the repository, and SHALL keep the user's config and state.

#### Scenario: Custom prefix on Windows
- **WHEN** Brindle was installed with `-Prefix D:\Tools\brindle` and the user runs `D:\Tools\brindle\uninstall.ps1` with no arguments
- **THEN** the files in `D:\Tools\brindle`, including `uninstall.ps1`, are removed with the directory and its `PATH` entry, and the default prefix is untouched

#### Scenario: Custom prefix on Linux
- **WHEN** the user runs `/opt/b/share/brindle/uninstall.sh` with `PREFIX` unset
- **THEN** the binary, helper, launcher entry, icons and the script are removed from `/opt/b`, and `~/.local` is untouched

#### Scenario: WinGet's copy
- **WHEN** a user runs, with no arguments, the `uninstall.ps1` that WinGet unpacked, in its default directory or one chosen with `--location`
- **THEN** nothing is stopped or removed, from that directory or the default prefix, and the script says to run `winget uninstall scmccart.brindle` or pass `-Prefix`

#### Scenario: An unpacked zip's copy
- **WHEN** a user unpacks the Windows zip and runs its `uninstall.ps1` with no arguments
- **THEN** nothing is stopped or removed

#### Scenario: One-command uninstall
- **WHEN** a user runs a release's installer with its uninstall option
- **THEN** the installed uninstall script is removed with the rest

### Requirement: Uninstall stops the terminal server and the tray
An uninstall script, and a one-command installer's uninstall option, SHALL stop the user's terminal server as `brindle-remote stop` does before it removes any file, and SHALL NOT finish while the indicator's process for that server still runs. With no server running it SHALL go on without saying so as an error.

#### Scenario: Server with no sessions attached or left
- **WHEN** no session is running and the user uninstalls
- **THEN** the uninstall completes without asking anything

#### Scenario: Tray showing
- **WHEN** Brindle has quit leaving a session, the indicator shows, and the user uninstalls and confirms
- **THEN** when the script exits, no core, holder or indicator process of that server is running

### Requirement: Uninstall asks before ending sessions
When the terminal server has sessions, an uninstall SHALL say how many it will end and go on only after the user confirms, or when `-Force` or `--force` was given. Declined, or with no terminal to ask on and no force option, it SHALL stop nothing, remove nothing and exit non-zero (or throw). `-KeepServer` or `--keep-server` SHALL uninstall and leave the server, its sessions and the indicator running.

#### Scenario: Declined
- **WHEN** two sessions are running and the user answers no
- **THEN** both sessions keep running and every installed file is still there

#### Scenario: Piped installer
- **WHEN** a session is running and the user runs `curl -fsSL …/install.sh | sh -s -- --uninstall` in a terminal
- **THEN** the question is asked on the terminal, not read from the script's stdin

#### Scenario: Unattended
- **WHEN** a session is running and the uninstall runs with no terminal and no force option
- **THEN** nothing is stopped or removed, and the message names the force option

#### Scenario: Keep the server
- **WHEN** a session is running and the user uninstalls with `--keep-server`
- **THEN** the files are removed and the session keeps running

### Requirement: Uninstall refuses while Brindle is running
An uninstall SHALL stop and remove nothing while a Brindle from the prefix being uninstalled is running, and SHALL say to quit Brindle first. The force option SHALL NOT override this.

#### Scenario: Window open
- **WHEN** a Brindle window from the prefix is open and the user uninstalls
- **THEN** the message says to quit Brindle, and its sessions and files are untouched

## MODIFIED Requirements

### Requirement: Windows release archive
Brindle SHALL be distributed on Windows as a zip, `brindle-<version>-x86_64-pc-windows-msvc.zip`, holding `brindle.exe`, `brindle-remote.exe`, the Linux remote helper, `uninstall.ps1`, and the licence texts of Brindle and of the ConPTY host. `brindle-remote.exe` SHALL carry the ConPTY host it ships, so the zip's files run from any directory with nothing else beside them.

#### Scenario: Run from the zip
- **WHEN** the user unpacks the zip into any directory and starts `brindle.exe`
- **THEN** a window opens, and its tabs run in the terminal server through the ConPTY host Brindle ships

#### Scenario: Helper missing from the directory
- **WHEN** the user copies only `brindle.exe` out of the zip into another directory and starts it
- **THEN** a window opens, and its tab shows an error saying the terminal server helper was not found
