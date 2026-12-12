## ADDED Requirements

### Requirement: A file search's ignore files are bounded
A file search SHALL read an ignore file only when it is a regular file, never through a symbolic link. It SHALL pass over, as if it weren't there, an ignore file larger than 256 KiB, holding more than 4,096 patterns, with a line longer than 1,024 bytes, or that can't be read. It SHALL hold at most 16,384 patterns in force for one path, passing over a deeper ignore file that would take it past that.

#### Scenario: A huge ignore file
- **WHEN** the session's directory is a git repository holding a `.gitignore` of 300 KiB that says `*.log`, and a file `main.log`, and a client searches for `main`
- **THEN** `main.log` is listed

#### Scenario: A linked ignore file
- **WHEN** the session's directory is a git repository whose `.gitignore` is a symbolic link to a file saying `*.rs`, and a client searches for `main`
- **THEN** `src/main.rs` is listed

### Requirement: A file search's ignore files are bounded across the search
Across one whole search, a file search SHALL keep at most 2 MiB and 65,536 patterns of ignore files, every directory's together. It SHALL pass over an ignore file that would take it past either, and once either is spent it SHALL read no more ignore files. An answer SHALL NOT be `partial` for a file passed over.

#### Scenario: Many large ignore files
- **WHEN** the session's directory is a git repository with twelve sibling directories, each holding `x.log` and a `.gitignore` of 256 KiB that says `x.log`, and a client searches with an empty query
- **THEN** the first eight directories' `.gitignore` files are read and their `x.log` left out, the last four's are never read and their `x.log` listed, and the answer is not `partial`

### Requirement: One path's ignore matching is bounded
Matching one path against the ignore patterns in force SHALL cost a bounded amount of work, counted rather than timed, and a path whose matching would cost more SHALL be listed as if no pattern matched it.

#### Scenario: Patterns too costly to match
- **WHEN** the session's directory is a git repository whose `.gitignore` says `*.log` on its first line and then holds lines of `*a*a*a…b` as long and as many as its bounds allow, it holds a file whose name is 200 `a`s and `.log`, and a client searches with an empty query
- **THEN** the answer lists that file, and it is not `partial`

### Requirement: Where a file search reads ignore files
To find the repository the session's directory is in, a file search SHALL look at most 32 directories above it. Above the session's directory it SHALL read only the `.gitignore` and `.ignore` files of the directories up to the repository's root and that repository's `.git/info/exclude`. Reading ignore files and looking above SHALL count against the search's 250 ms, and SHALL stop when it is spent, and its answer SHALL still hold only paths inside the session's directory.

#### Scenario: The repository above the session's directory
- **WHEN** the session's directory is `crates/core` in a repository whose root `.gitignore` says `*.gen.rs`, and a client searches for `lib`
- **THEN** the answer holds `lib.rs`, not `lib.gen.rs`, and no path outside `crates/core`
