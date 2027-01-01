## ADDED Requirements

### Requirement: The core knows a session's worktrees
For an agent session with an `allow` rule, the core SHALL read the worktrees of the repository that holds the session's directory from Git's own files, and SHALL NOT run a program for it. It SHALL read them when the session starts or is adopted, when its first such rule arrives, and when a tool call or a turn ends. A repository that can't be read SHALL have none, and a read that takes too long SHALL leave the last ones.

#### Scenario: A worktree that the agent made
- **WHEN** an agent in `/w` makes the worktree `/v/fix` with a tool call, and then asks to run `cd /v/fix && make`, which a rule allows
- **THEN** the agent receives the `allow_once` option, with no client attached

#### Scenario: After a restart of the core
- **WHEN** the core restarted, and the agent in `/w` asks to run `cd /v/fix && make` once the new core has read the worktrees
- **THEN** the agent receives the `allow_once` option

#### Scenario: Forms of a repository
- **WHEN** the repository is bare, its worktrees name each other by relative paths, or the session itself is in a worktree
- **THEN** its worktrees are known, and its main checkout too when it has one

### Requirement: A worktree counts only when both sides name each other
A directory SHALL count as a worktree only when the repository's entry names the directory's `.git` file and that file names the entry, and the entry lies in the repository's own list. The session's own directory SHALL be held to the same before any other counts. A directory that the repository's main checkout lies in SHALL NOT count.

#### Scenario: A repository that names another's directory
- **WHEN** an agent writes an entry in its own repository that names `/home/u/other/.git`, which is another repository
- **THEN** `/home/u/other` isn't a worktree of the session's

#### Scenario: A session that names another repository
- **WHEN** an agent puts a `.git` file in its directory whose target it made itself, with another repository as its common directory
- **THEN** no worktree of that repository counts

#### Scenario: A worktree around the repository
- **WHEN** an agent in `/home/u/w` writes an entry that names `/home/u/.git`, and `git worktree repair` writes that file
- **THEN** `/home/u` isn't a worktree of the session's

#### Scenario: A worktree in another worktree
- **WHEN** a session runs in the worktree `/v/fix/.claude/worktrees/b` of the repository in `/w`, which has the worktree `/v/fix` too
- **THEN** `/v/fix` is a worktree of the session's

#### Scenario: A submodule
- **WHEN** the session's directory is a submodule
- **THEN** it has no worktrees, and the repository around it isn't one

### Requirement: Git's files are read where they are named
To find a session's worktrees, the core SHALL follow no link, and SHALL look at no other computer. It SHALL take a directory for a repository's only when it has a `HEAD` as Git writes one, and SHALL read no file that belongs to another user, other than an administrator's on Windows.

#### Scenario: A link to another repository's entry
- **WHEN** an agent makes `.git/worktrees/x` in its project a link to an entry of another repository, whose worktree is `/o/wt`
- **THEN** `/o/wt` isn't a worktree of the session's

#### Scenario: A directory that is only called .git
- **WHEN** a session runs in `/home/u/a`, and `/home/u/.git` is an empty directory
- **THEN** `/home/u` isn't a worktree of the session's

#### Scenario: A share that the agent names
- **WHEN** an agent on Windows writes an entry in its repository that names `//host/share/.git`
- **THEN** the core doesn't connect to `host`

### Requirement: No request waits for the worktrees
A permission request SHALL be decided at once by the worktrees that are known then. A read SHALL be bounded in its time, the files and the directories it looks at, and the size of each, and a session SHALL have one at a time. One that hangs SHALL hold up no request, no other agent's output, and not the core's exit.

#### Scenario: A disk that doesn't answer
- **WHEN** a read of a session's worktrees hangs, and its agent asks to run `make`, which a rule allows, and then `cd /v/fix && make`, a worktree that no read has found
- **THEN** the first is allowed at once, and the second waits for a person at once

#### Scenario: A pipe in a file's place
- **WHEN** a repository's `commondir` is a named pipe
- **THEN** the read ends, and the repository has no worktrees

## MODIFIED Requirements

### Requirement: The core suggests rules and tries a filter
The client that has an agent session attached SHALL be able to ask what rules the core suggests for a permission request that waits, and whether a filter would allow that request by itself. The core SHALL answer from the whole request, not its log, and SHALL say what a rule sees as the command when that isn't the text sent. It SHALL say so when the request no longer waits, when it no longer has it whole, and when it can't read the filter, with why. Asking SHALL NOT decide the request.

#### Scenario: A long command
- **WHEN** a request to run a command of 20 KiB waits, whose text the log cut, and the client asks about the filter `mentions("rm")` with `rm` in the part that was cut
- **THEN** the core's answer is by the whole command, and the request still waits

#### Scenario: A filter for one part
- **WHEN** a request to run `cargo test && git push` waits, and the client asks about the filter `runs("cargo test")`, and then about `runs("cargo test") or runs("git push")`
- **THEN** the core says that the first wouldn't allow it, and that the second would

#### Scenario: After a restart
- **WHEN** the core restarted while the request waited, and the client asks for suggestions
- **THEN** the core says that it no longer has the whole request

#### Scenario: A filter from a newer Brindle
- **WHEN** a client asks about a filter with a function that this core doesn't have
- **THEN** the core answers that it refuses the filter and why, and the request still waits
