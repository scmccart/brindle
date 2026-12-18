# Spec Delta

## ADDED Requirements

### Requirement: An agent zone shows its repository's state
When an agent zone's directory is in a git repository, the breadcrumb's row SHALL show after the directory: the branch, or `detached` and the short commit; the linked worktree's name when it is one; commits ahead and behind the upstream when nonzero; lines added and removed against `HEAD` when nonzero; and a changed-files mark with its count when any file changed.

#### Scenario: A branch with work
- **WHEN** an agent zone works in `~/src/api` on branch `main`, 2 commits ahead of its upstream, with 5 changed files adding 120 lines and removing 34
- **THEN** the breadcrumb's row reads `~/src/api`, then `main`, `↑2`, `+120 −34` and `● 5`

#### Scenario: A clean checkout
- **WHEN** the zone's repository is on `main`, level with its upstream, with no changes
- **THEN** the row shows `main` after the directory and nothing else

#### Scenario: A detached worktree
- **WHEN** the zone works in a linked worktree `feature-x` checked out at commit `a1b2c3d` with no branch
- **THEN** the row shows `detached a1b2c3d` and `wt feature-x`

#### Scenario: Narrow zone
- **WHEN** the zone is narrowed until the row doesn't fit
- **THEN** the row stays one line, dropping the changed-files mark and the counts before it cuts the branch's name

### Requirement: The repository's details
Hovering the repository badges, or focusing them with the keyboard, SHALL open a hover card naming the branch and commit, the upstream (or that it is gone), the worktree's and the main worktree's paths, the staged, unstaged, untracked and conflicted counts, the lines added and removed, how long ago the state was read, and whether untracked files weren't counted.

#### Scenario: Details
- **WHEN** the user hovers the badges of a zone on branch `main` tracking `origin/main`, with 1 staged, 2 unstaged and 1 untracked file, read 12 s ago
- **THEN** a hover card shows branch `main`, the commit, `origin/main`, staged 1, unstaged 2, untracked 1, conflicted 0, and "read 12 s ago"

#### Scenario: Keyboard
- **WHEN** focus moves with tab from the breadcrumb to the repository badges
- **THEN** the hover card opens, and a screen reader reads the branch, the ahead and behind counts and the changed-files count

### Requirement: When an agent zone's repository state is read
An agent zone SHALL read its repository's state when it opens, when a turn ends, when its directory changes, when it gains focus, and every 30 s while it is visible, with at most one read in flight and no read on focus or timer within 5 s of the last. It SHALL NOT watch the file system, and a zone whose host is disconnected SHALL keep the state it last read.

#### Scenario: After a turn
- **WHEN** the agent commits during a turn and the turn ends
- **THEN** the row shows the new ahead count without the user doing anything

#### Scenario: Hidden zone
- **WHEN** the zone's tab isn't shown for five minutes
- **THEN** no timed read is made meanwhile, and showing the tab reads at once

### Requirement: A repository state that can't be read
The breadcrumb's row SHALL show nothing for a directory that isn't in a repository or a host whose terminal server can't read git state. It SHALL show a muted badge with its reason in the hover card when `git` isn't installed on the host, when git refuses the directory, and when git is too slow and no earlier state was read; when git is too slow after an earlier read, the earlier state SHALL stay, marked stale.

#### Scenario: No repository
- **WHEN** an agent zone works in `/tmp`
- **THEN** the breadcrumb's row shows only the directory

#### Scenario: No git on the host
- **WHEN** an agent zone on `A8` works in `/srv/app` and `A8` has no `git`
- **THEN** the row shows a muted `no git`, and its hover card says git isn't installed on `A8`

#### Scenario: Dubious ownership
- **WHEN** git refuses the zone's directory because the repository is owned by another user
- **THEN** the row shows a muted `git error`, and its hover card shows git's message

#### Scenario: Too slow
- **WHEN** an earlier read showed `main`, and git takes over 2 s on the next read even without untracked files
- **THEN** the row still shows `main`, marked stale, and its hover card says git status took over 2 s

#### Scenario: An older host
- **WHEN** the zone's host runs a terminal server that doesn't read git state
- **THEN** the row shows only the directory, and the zone works as before
