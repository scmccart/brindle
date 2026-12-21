## MODIFIED Requirements

### Requirement: Sessions get the launching Brindle's environment
A local tab's program SHALL see a base environment, with the defaults and profile entries of "Program launch environment" applied, never the environment of the Brindle that started the server. On Linux the base SHALL be the environment of the Brindle process that opened it. On Windows the base SHALL be the user's system and user variables as they are at that start, as Windows builds them for a new sign-in, with the `BRINDLE_*` variables of the opening Brindle's environment laid over them.

#### Scenario: Second Brindle with a different environment
- **WHEN** on Linux a Brindle started with `FOO=1` is running, and a second Brindle started with `FOO=2` opens a tab
- **THEN** `echo $FOO` in the second Brindle's tab prints `2`

#### Scenario: Case-insensitive override through the server
- **WHEN** on Windows a profile sets `env = { path = "C:\\tools" }` and the server was started by another Brindle
- **THEN** programs in that profile's tabs see a single `Path` variable whose value is `C:\tools`

#### Scenario: A variable set after Brindle launched
- **WHEN** Brindle runs on Windows, and the user adds the user variable `API_URL=https://example.test` in the Environment Variables dialog and then opens a new tab
- **THEN** `echo $env:API_URL` in the new tab prints `https://example.test`, and tabs that were already open don't have it

#### Scenario: A variable removed after Brindle launched
- **WHEN** Brindle was launched on Windows while the user variable `OLD_TOKEN` existed, and the user deletes it in the Environment Variables dialog and opens a new tab
- **THEN** the new tab's program has no `OLD_TOKEN`

#### Scenario: Launch environment doesn't leak on Windows
- **WHEN** on Windows Brindle is launched from a shell that set `FOO=1` only in its own session, and the user opens a tab
- **THEN** the tab's program has no `FOO`

#### Scenario: Brindle's own variables are kept
- **WHEN** on Windows Brindle is launched with `BRINDLE_LOG=debug` in its environment, and the user opens a tab
- **THEN** the tab's program has `BRINDLE_LOG=debug`

#### Scenario: Path joined and expanded
- **WHEN** on Windows the system `Path` is `C:\Windows\system32` and the user `Path` is `%USERPROFILE%\bin`, and the user opens a tab
- **THEN** the tab's `Path` holds `C:\Windows\system32` followed by the user's profile directory's `bin`, with no `%USERPROFILE%` left in it

## ADDED Requirements

### Requirement: A start waits while the Windows environment can't be read
When Windows can't build the base environment for a local start, the start SHALL spawn nothing and SHALL wait, as a start waits for a secrets unlock (see `secrets`): its tab, split or zone SHALL show an overlay that says the user's current environment variables couldn't be read, with the reason Windows gave, and offers Check again. Check again SHALL read the base again. When a read succeeds, every start waiting for it, in every window, SHALL go on. When it fails again, the starts SHALL keep waiting and the overlay SHALL show the new reason. A restored tab SHALL wait in the same way. A start SHALL NOT fall back to Brindle's own environment. A start waiting for a secrets unlock as well SHALL show the secrets overlay first, and the environment overlay once secrets no longer hold it back.

#### Scenario: The environment can't be read
- **WHEN** on Windows the base environment can't be built, and the user opens a tab
- **THEN** no program starts in the tab, and the tab shows an overlay naming the reason, with Check again

#### Scenario: Check again after the read works
- **WHEN** two tabs in two windows wait because the base environment couldn't be read, the read now works, and the user presses Check again in one of them
- **THEN** both tabs' programs start, with the base environment as it is now

#### Scenario: Check again while the read still fails
- **WHEN** a tab waits because the base environment couldn't be read, and the user presses Check again while it still can't be read
- **THEN** no program starts, and the overlay shows the reason from the new read

#### Scenario: Never Brindle's own environment
- **WHEN** on Windows the base environment can't be built and Brindle was launched with `FOO=1`
- **THEN** no program is started with `FOO=1` from Brindle's environment
