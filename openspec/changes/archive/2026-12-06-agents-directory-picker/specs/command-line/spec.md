## ADDED Requirements

### Requirement: A launch from the command line never asks for a directory
`brindle agent` SHALL open its tab without the directory palette, whether it opens the window or is handed to the running Brindle: in `-d`, else the profile's `cwd`, else the directory the command runs in, as before; on a remote profile with neither `-d` nor a `cwd`, in the home directory there.

#### Scenario: Handed to the running Brindle
- **WHEN** Brindle runs, `Agent` sets no `cwd`, and the user runs `brindle agent Agent` in a shell in `~/src/brindle`
- **THEN** a tab opens at once whose agent session starts in `~/src/brindle`, and no directory palette opens

#### Scenario: A remote profile
- **WHEN** the SSH agent profile `A8 Claude` sets no `cwd` and the user runs `brindle agent 'A8 Claude'`
- **THEN** a tab opens whose agent session starts in the home directory on `A8`, and no directory palette opens

### Requirement: The directory palette in the dump
An open directory palette SHALL print in `--dump-screen-after` as `--- palette directory profile="…"[ host="…"] lookups=offered|not-offered|unreachable typed=none|checking|dir|missing|unchecked[ partial]`, `host` as a zone line names a remote host, followed by its rows as a palette list prints them, each row `label  detail`. `--wait-for` SHALL match these lines.

#### Scenario: Dumped
- **WHEN** the local agent profile `Fake` sets no `cwd`, the active shell is in `/tmp/w`, the user opens `Fake` from its shortcut, types `/tmp/w/s`, and `/tmp/w` holds the folder `src`, with `--dump-screen-after 3`
- **THEN** the dump holds `--- palette directory profile="Fake" lookups=offered typed=missing`, then the palette list line, then the rows `/tmp/w/s  not found` and `/tmp/w/src`
