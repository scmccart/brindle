## MODIFIED Requirements

### Requirement: Which files a mention lists
A mention's list SHALL leave out hidden files and directories (a name starting with `.`, and on Windows one marked hidden) unless what follows the `@` starts with `.`, SHALL never look inside version-control and build directories (`.git`, `.hg`, `.svn`, `.jj`, `node_modules`, `target`, `__pycache__`), SHALL list a symbolic link that leads to a file by its own path and never follow one, and SHALL list no directories. It SHALL also leave out what the project's ignore files leave out.

#### Scenario: Hidden files
- **WHEN** the session's directory holds `.env/main.txt` and `src/main.rs`, and the user types `@main`
- **THEN** the list shows `src/main.rs` and not `.env/main.txt`

#### Scenario: Asking for hidden files
- **WHEN** the user types `@.env`
- **THEN** the list shows `.env/main.txt`

#### Scenario: Build output
- **WHEN** the session's directory holds `target/debug/main.rs` and `node_modules/main.js`, and the user types `@main`
- **THEN** neither is listed

#### Scenario: Files the repository ignores
- **WHEN** the session's directory is a git repository whose `.gitignore` says `dist/` and `*.log`, it holds `dist/main.js`, `main.log` and `src/main.rs`, and the user types `@main`
- **THEN** the list shows `src/main.rs` and neither `dist/main.js` nor `main.log`

## ADDED Requirements

### Requirement: Which ignore files a mention reads
In a git repository, a mention's list SHALL honour the `.gitignore` of each directory from the repository's root down, including directories above the session's directory, and the repository's `.git/info/exclude`; a repository nested inside another SHALL honour only its own. Outside a repository it SHALL NOT honour `.gitignore`.

#### Scenario: The session in a subdirectory of a repository
- **WHEN** the repository's root `.gitignore` says `*.gen.rs`, the session's directory is the repository's `crates/core`, which holds `lib.rs` and `lib.gen.rs`, and the user types `@lib`
- **THEN** the list shows `lib.rs` and not `lib.gen.rs`

#### Scenario: A nested repository
- **WHEN** the repository's `.gitignore` says `*.tmp`, and its directory `vendor/lib` is a repository of its own holding `a.tmp`, and the user types `@a.tmp`
- **THEN** the list shows `vendor/lib/a.tmp`

### Requirement: Which `.ignore` files a mention reads
Inside a repository or not, a mention's list SHALL honour the `.ignore` of each directory from the session's directory down, and in a repository also of each directory above it up to the repository's root. It SHALL NOT honour an `.ignore` above the session's directory outside a repository, nor one above the repository's root.

#### Scenario: Outside a repository
- **WHEN** the session's directory is in no git repository and holds a `.gitignore` saying `*.txt` and an `.ignore` saying `*.md`, with `a.txt` and `a.md`, and the user types `@a`
- **THEN** the list shows `a.txt` and not `a.md`

#### Scenario: An `.ignore` above the session's directory outside a repository
- **WHEN** the session's directory is in no git repository, its parent directory holds an `.ignore` saying `*.md`, the session's directory holds `a.md`, and the user types `@a`
- **THEN** the list shows `a.md`

### Requirement: How ignore patterns decide
Ignore patterns SHALL be read as git reads them: the last matching pattern of a file decides, a deeper directory's file decides before a shallower one's, and a pattern starting with `!` takes a file back. An `.ignore` pattern SHALL decide before any `.gitignore` pattern. Nothing inside a directory left out SHALL be listed. On a Windows host patterns SHALL match without regard to case. A query starting with `.` SHALL NOT bring back an ignored file.

#### Scenario: A pattern taken back
- **WHEN** the repository's `.gitignore` says `*.log` and `src/.gitignore` says `!keep.log`, and the user types `@log`
- **THEN** the list shows `src/keep.log` and no other `.log` file

#### Scenario: Inside an ignored directory
- **WHEN** the repository's `.gitignore` says `build/` and `!build/keep.rs`, and the user types `@keep`
- **THEN** `build/keep.rs` is not listed
