# Spec Delta

## MODIFIED Requirements

### Requirement: The core says which optional requests it takes
When a client connects with client protocol 4, the core SHALL say in its answer whether it takes file searches of agent sessions, whether it takes directory lookups, and whether it reads git state. A client SHALL send a file search, a directory lookup or a git state read only to a core that said it takes them, and a core speaking an older protocol SHALL say nothing of them.

#### Scenario: A core that searches
- **WHEN** a client that speaks protocols 1 to 4 connects to a core of this release
- **THEN** the core's answer says it takes file searches and directory lookups

#### Scenario: A core that doesn't
- **WHEN** a client connects to a core whose answer doesn't say it takes file searches
- **THEN** the client sends that core no file search, and its sessions work as before

#### Scenario: A core without directory lookups
- **WHEN** a client connects to a core whose answer doesn't say it takes directory lookups
- **THEN** the client sends that core no directory lookup, and its sessions work as before

#### Scenario: Protocol 3
- **WHEN** a client and a core agree on client protocol 3
- **THEN** the core's answer says nothing of file searches or directory lookups

#### Scenario: A core that reads git state
- **WHEN** a client that speaks protocols 1 to 4 connects to a core of this release
- **THEN** the core's answer says it reads git state

#### Scenario: A core without git state
- **WHEN** a client connects to a core whose answer doesn't say it reads git state
- **THEN** the client asks that core for no git state, and its sessions work as before

## ADDED Requirements

### Requirement: A client can read a directory's git state
A client on protocol 4 SHALL be able to ask the core, outside any session, for the git state of an absolute directory on its host: whether it is in a repository, and if so its top level and the path below it, its branch or detached commit, its upstream with commits ahead and behind, a linked worktree, staged, unstaged, untracked, conflicted and changed-file counts, and lines added and removed against `HEAD`. The answer SHALL say when `git` isn't there, refused the directory, or was too slow.

#### Scenario: A repository
- **WHEN** a client asks about `/srv/app`, a checkout of branch `main` one commit ahead of `origin/main`, with one staged and two unstaged files changing 12 lines added and 3 removed
- **THEN** the answer gives top level `/srv/app` with nothing below it, branch `main`, upstream `origin/main` ahead 1 behind 0, staged 1, unstaged 2, untracked 0, conflicted 0, 3 changed files, and lines 12 and 3

#### Scenario: A file staged and changed again
- **WHEN** a client asks about a repository whose only change is `a.txt`, staged and then changed again
- **THEN** the answer gives staged 1, unstaged 1 and 1 changed file

#### Scenario: A linked worktree
- **WHEN** a client asks about `/srv/app-wt`, a worktree named `feature-x` added from `/srv/app`
- **THEN** the answer names worktree `feature-x` at `/srv/app-wt` with main worktree `/srv/app`, and top level `/srv/app-wt`

#### Scenario: A subdirectory
- **WHEN** a client asks about `/srv/app/src/lib`, inside the repository at `/srv/app`
- **THEN** the answer gives top level `/srv/app` and `src/lib` below it

#### Scenario: Not a repository
- **WHEN** a client asks about `/tmp`, which is in no repository
- **THEN** the answer says it isn't a repository

#### Scenario: No git
- **WHEN** a client asks about a directory on a host where `git` can't be run
- **THEN** the answer says git isn't installed

#### Scenario: Refused
- **WHEN** a client asks about a repository owned by another user, which git refuses as dubious ownership
- **THEN** the answer says git refused it, with git's message

### Requirement: A git state read runs the client's command
A client's ask for git state MAY name the command its reads run: a program and words to put before each git command's own arguments, at most 16 words. Left out, it SHALL be `git`. The core SHALL refuse an ask whose command names no program or breaks those bounds, and SHALL answer a program it can't start as git not being there.

#### Scenario: A command named
- **WHEN** a client asks about `/srv/app` naming the command `git -c core.fsmonitor=false`
- **THEN** each git command of the read runs as `git -c core.fsmonitor=false` followed by its own arguments, and the answer gives the repository's state

#### Scenario: A command the host hasn't got
- **WHEN** a client asks about `/srv/app` naming the command `/opt/missing/git`
- **THEN** the answer says git isn't installed

#### Scenario: An empty command
- **WHEN** a client asks about `/srv/app` naming an empty command
- **THEN** the core answers with an error saying the command names no program

### Requirement: The core reads a directory's git state again as the agent works
The core SHALL read a directory's git state again when one of its agents' tool calls finishes, completed or failed, when a turn ends, and when a client asks, and SHALL send each answer to every client watching that directory. It SHALL start at most one read of a directory every 5 s and never two at once; a trigger inside that time or during a read SHALL bring one more read, not be dropped.

#### Scenario: A burst of tool calls
- **WHEN** an agent in `/srv/app` finishes three tool calls within 2 s, the first 10 s after the last read
- **THEN** the core reads `/srv/app` at the first, once more 5 s after that read started, and no other time

#### Scenario: A trigger during a read
- **WHEN** a turn ends while a read of the agent's directory is running
- **THEN** the core reads it once more after the running read ends, at least 5 s after that read started

#### Scenario: Two clients, one directory
- **WHEN** two clients watch `/srv/app` and an agent's tool call there finishes
- **THEN** the core reads `/srv/app` once and sends the answer to both

### Requirement: Git state reads are bounded
Each git command a read runs SHALL be stopped after 2 s and its output read only up to 1 MiB. A status that takes longer SHALL be read once more without untracked files, the answer saying untracked files weren't counted; one that is slow again SHALL be answered as too slow. At most two such reads SHALL run at once, apart from file searches. Reads SHALL NOT take git's index lock; one in flight when the core restarts or loses the directory's last watcher SHALL be dropped.

#### Scenario: A large repository
- **WHEN** a client asks about a repository whose status with untracked files takes 5 s and without them 1 s
- **THEN** the answer comes within about 3 s with the staged and unstaged counts and says untracked files weren't counted

#### Scenario: The agent's own commit
- **WHEN** a read runs while the agent runs `git commit` in the same repository
- **THEN** the commit doesn't fail for a lock the read holds

#### Scenario: A relative path
- **WHEN** a client asks about `src/app`
- **THEN** the core answers with an error saying the path must be absolute
