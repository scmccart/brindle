## ADDED Requirements

### Requirement: File mentions
When the word around the prompt input's cursor starts with `@`, at the start of the text or after whitespace, and the rest holds only letters, digits and `.`, `_`, `-`, `/`, `\`, `~` or `+`, an agent zone SHALL list above the input the files of the session's working directory, on the agent's host, whose paths match what follows the `@`, by their paths relative to that directory with `/` between names. The list SHALL follow the text as the user types, and SHALL NOT show when no file matches.

#### Scenario: Typing a mention
- **WHEN** the session's directory holds `src/main.rs`, `docs/main.md` and `README.md`, and the user types `look at @mai`
- **THEN** the list shows `src/main.rs` and `docs/main.md`, the first highlighted, and not `README.md`

#### Scenario: An e-mail address
- **WHEN** the user types `mail me@main`
- **THEN** no list shows

#### Scenario: No match
- **WHEN** the user types `@zzzz` and no path matches it
- **THEN** no list shows

#### Scenario: Slash commands first
- **WHEN** the agent offers the command `compact` and the user types `/co`
- **THEN** the slash command list shows, and no file is looked for

### Requirement: Choosing a mentioned file
While the file list shows, up and down SHALL move its highlight, enter and tab SHALL attach the highlighted file as a link, exactly as Attach File attaches the same path, and remove the `@` word from the text, and escape SHALL close the list until the text stops being that word. None of these SHALL send the prompt, move keyboard focus or stop a turn. A press on a row SHALL choose that file.

#### Scenario: Enter attaches
- **WHEN** the list for `look at @mai` shows `src/main.rs` highlighted and the user presses enter
- **THEN** the prompt input shows a link attachment `main.rs`, its text is `look at `, nothing is sent, and the list is closed

#### Scenario: Then the prompt carries the link
- **WHEN** the user types `please` and presses enter
- **THEN** the agent receives the prompt `look at please` with a link to `src/main.rs` in the session's directory

#### Scenario: Escape closes the list
- **WHEN** the file list shows and the user presses escape
- **THEN** the list closes, the text is unchanged, and nothing is attached

#### Scenario: A ninth attachment
- **WHEN** the prompt input holds 8 attachments and the user chooses a mentioned file
- **THEN** the notice line says a prompt takes at most 8 attachments, 8 remain, and the text keeps its `@` word

### Requirement: Nothing is attached without a choice
A file SHALL be attached from a mention only when the user chooses it from the list. A prompt sent with an `@` word in its text SHALL be sent with that text as typed, and with no attachment for it.

#### Scenario: A path typed out
- **WHEN** the user types `see @src/main.rs` and presses enter while no list shows
- **THEN** the agent receives the prompt `see @src/main.rs` with no attachment

### Requirement: Which files a mention lists
A mention's list SHALL leave out hidden files and directories (a name starting with `.`, and on Windows one marked hidden) unless what follows the `@` starts with `.`, SHALL never look inside version-control and build directories (`.git`, `.hg`, `.svn`, `.jj`, `node_modules`, `target`, `__pycache__`), SHALL list a symbolic link that leads to a file by its own path and never follow one, and SHALL list no directories.

#### Scenario: Hidden files
- **WHEN** the session's directory holds `.env/main.txt` and `src/main.rs`, and the user types `@main`
- **THEN** the list shows `src/main.rs` and not `.env/main.txt`

#### Scenario: Asking for hidden files
- **WHEN** the user types `@.env`
- **THEN** the list shows `.env/main.txt`

#### Scenario: Build output
- **WHEN** the session's directory holds `target/debug/main.rs` and `node_modules/main.js`, and the user types `@main`
- **THEN** neither is listed

### Requirement: The order of mentioned files
A mention's list SHALL put first the files whose names start with what follows the `@`, then those whose paths hold it, then those whose paths hold its characters in order, and within each the shorter paths first.

#### Scenario: Names first
- **WHEN** the session's directory holds `docs/domain.md` and `src/main.rs`, and the user types `@main`
- **THEN** `src/main.rs` is listed before `docs/domain.md`

#### Scenario: Shorter first
- **WHEN** the session's directory holds `a/b/main.rs` and `main.rs`, and the user types `@main`
- **THEN** `main.rs` is listed before `a/b/main.rs`

### Requirement: Mentions on a server that can't search
When the terminal server the zone's session runs on doesn't offer file searches, typing `@` SHALL show no list and no error, and the `@` word SHALL stay plain text in the prompt.

#### Scenario: An older server
- **WHEN** the zone's session runs on a server that doesn't offer file searches, and the user types `look at @mai`
- **THEN** no list shows, nothing is attached, and the text is `look at @mai`
