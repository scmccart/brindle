# Spec Delta

## ADDED Requirements

### Requirement: The breadcrumb's first segment
The first segment of the dock's line SHALL hold the directory and, just after it, the git badges, with no separator between them. When the width takes the directory, the badges left SHALL stay first in the line, before the separator. With neither, the line SHALL start with the conversation and no separator. The right end of the line SHALL stay empty.

#### Scenario: Directory and badges
- **WHEN** a zone in `~/src/brindle` on `main`, with a worktree `paste`, 2 ahead, with 19 lines added and 4 removed and 3 changed files, has a subagent and 1 task
- **THEN** the line reads `~/src/brindle`, `main`, `wt paste`, `↑2`, `+19 −4`, `● 3`, a separator, `Main conversation`, a separator and `1 task`, in that order, with nothing after them

#### Scenario: A narrow zone
- **WHEN** that zone is narrowed until the directory reads `…/brindle` and the badges are down to `main`
- **THEN** the line reads `…/brindle`, `main`, a separator, `Main conversation` and `1`

#### Scenario: The directory is gone
- **WHEN** the zone is so narrow that the directory is gone and the branch is kept
- **THEN** the line starts with `main`, then a separator and the conversation

#### Scenario: Neither
- **WHEN** a zone with no git row has its directory taken by the width
- **THEN** the line starts with the conversation, with no separator before it

#### Scenario: The card
- **WHEN** the user hovers the badges
- **THEN** their hover card opens above them from their left end, inside the zone

## MODIFIED Requirements

### Requirement: An agent zone shows its repository's state
When an agent zone's directory is in a git repository, the dock's line SHALL show the git row just after the directory, in the breadcrumb's first segment, in order: the repository's name, unless the zone is at its top level; the branch, or `detached` and the short commit; the linked worktree's name when it is one; commits ahead and behind when nonzero; lines added and removed against `HEAD` when nonzero; and a changed-files mark with its count when any file changed, each file counted once.

#### Scenario: A branch with work
- **WHEN** an agent zone works in `~/src/api` on branch `main`, 2 commits ahead of its upstream, with 5 changed files adding 120 lines and removing 34
- **THEN** the breadcrumb starts with `~/src/api`, and the git row right after it reads `main`, `↑2`, `+120 −34` and `● 5`, with no repository name since the directory ends with it

#### Scenario: A subdirectory
- **WHEN** an agent zone works in `~/src/brindle/remote-agent`, in the repository whose top level is `~/src/brindle`, on branch `main`, 2 ahead, with 5 changed files adding 40 lines and removing 12
- **THEN** the git row reads `brindle`, `main`, `↑2`, `+40 −12` and `● 5`

#### Scenario: A file staged and changed again
- **WHEN** the zone's only change is `a.txt`, staged and then changed again
- **THEN** the git row's changed-files mark reads `● 1`, and its hover card says staged 1 and unstaged 1

#### Scenario: A clean checkout
- **WHEN** the zone's directory is its repository's top level, on `main`, level with its upstream, with no changes
- **THEN** the git row shows `main` and nothing else

#### Scenario: A detached worktree
- **WHEN** the zone works in `~/wt/feature-x`, the top level of linked worktree `feature-x`, checked out at commit `a1b2c3d` with no branch
- **THEN** the git row shows `detached a1b2c3d` and `wt feature-x`, with no repository name

#### Scenario: In a linked worktree's subdirectory
- **WHEN** the zone works in `~/wt/feature-x/src`, inside linked worktree `feature-x` on branch `fix`
- **THEN** the git row shows `feature-x`, `fix` and `wt feature-x`, the name being the worktree's top-level directory

### Requirement: The repository's details
Hovering the git row, or focusing it with the keyboard, SHALL open a hover card naming the repository's top-level path, the branch and commit, the upstream (or that it is gone), both worktrees' paths, the staged, unstaged, untracked and conflicted counts, the lines added and removed, how long ago the state was read, and whether untracked files weren't counted. The row SHALL be one keyboard stop.

#### Scenario: Details
- **WHEN** the user hovers the git row of a zone on branch `main` tracking `origin/main`, with 1 staged, 2 unstaged and 1 untracked file, read 12 s ago
- **THEN** a hover card shows the repository's top-level path, branch `main`, the commit, `origin/main`, staged 1, unstaged 2, untracked 1, conflicted 0, and "read 12 s ago"

#### Scenario: Keyboard
- **WHEN** focus moves with tab from the prompt input to the git row
- **THEN** the hover card opens, and a screen reader reads the repository's name when the row shows it, the branch, the ahead and behind counts and the changed-files count

### Requirement: The dock's one line
An agent zone SHALL show, on one line directly above the prompt input, or as the dock's last row when no input shows, a breadcrumb of its directory with the git badges after it, the shown conversation, and its background tasks when it has any. The line SHALL be present in every phase, below every other dock row, SHALL NOT scroll with the conversation, and SHALL hold the directory and git badges of the zone whichever conversation shows.

#### Scenario: Everything on it
- **WHEN** a zone in `~/src/api` on `main`, with no subagents and two running tasks, shows its main conversation
- **THEN** one line above the prompt input reads `~/src/api`, `main`, `Main conversation`, and `2 tasks`

#### Scenario: A subagent shown
- **WHEN** that zone shows subagent `Explore`'s conversation
- **THEN** the line reads `~/src/api`, `main`, `Explore`, and `2 tasks`, and is the dock's last row

### Requirement: The dock line's keyboard stops
The git badges, the conversation button, and the tasks button SHALL each be one keyboard stop while they show and can be pressed, in that order, just before focus comes round to the prompt input or the shown subagent's conversation. A screen reader SHALL read the line in the same order. Enter, space, or down on a button SHALL open its menu, and closing the menu without a choice SHALL return focus to the button.

#### Scenario: From the prompt
- **WHEN** the session has a subagent and a task, the zone is in a repository, focus is on the empty prompt input, and the user presses shift-tab three times
- **THEN** focus goes to the tasks button, the conversation button, and the git badges in turn

#### Scenario: Reading order
- **WHEN** a screen reader reads that line
- **THEN** it reads the directory, the git badges, the conversation button, and the tasks button, in that order
