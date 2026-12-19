# Spec Delta

## ADDED Requirements

### Requirement: An agent zone shows its repository's state
When an agent zone's directory is in a git repository, the zone's git row SHALL show, in order: the repository's top-level directory name, unless the zone's directory is that top level; the branch, or `detached` and the short commit; the linked worktree's name when it is one; commits ahead and behind the upstream when nonzero; lines added and removed against `HEAD` when nonzero; and a changed-files mark with its count when any file changed, each changed file counted once.

#### Scenario: A branch with work
- **WHEN** an agent zone works in `~/src/api` on branch `main`, 2 commits ahead of its upstream, with 5 changed files adding 120 lines and removing 34
- **THEN** the breadcrumb's row reads `~/src/api`, and the git row below it reads `main`, `↑2`, `+120 −34` and `● 5`, with no repository name since the breadcrumb ends with it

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

### Requirement: The git row's place
The git row SHALL be a dock row of its own, directly below the breadcrumb's row and directly above the prompt input, and SHALL NOT scroll with the conversation. It SHALL be the same whichever conversation the zone shows, since it describes the zone's directory; while no prompt input shows, it SHALL be the dock's last row. While it shows nothing it SHALL take no height.

#### Scenario: Below the breadcrumb
- **WHEN** an agent zone in a repository on `main` shows its main conversation
- **THEN** the dock's rows read, from the top, the breadcrumb's row, the git row and the prompt input

#### Scenario: A subagent shown
- **WHEN** the zone shows subagent `Explore`'s conversation
- **THEN** the breadcrumb's row reads `api › Explore`, the git row below it shows `main` as before, and the git row is the dock's last row

### Requirement: The git row stays one line
In a zone too narrow for the git row, the row SHALL stay one line, cut from its end: the changed-files mark goes first, then the lines, the ahead and behind counts, the worktree and the repository's name, and only then SHALL the branch's text end in an ellipsis. The hover card SHALL still hold every detail.

#### Scenario: Narrow zone
- **WHEN** the zone is narrowed until the git row doesn't fit
- **THEN** the row stays one line, dropping the changed-files mark, the counts and then the repository's name before it cuts the branch's name

### Requirement: The repository's details
Hovering the git row, or focusing it with the keyboard, SHALL open a hover card naming the repository's top-level path, the branch and commit, the upstream (or that it is gone), the worktree's and the main worktree's paths, the staged, unstaged, untracked and conflicted counts, the lines added and removed, how long ago the state was read, and whether untracked files weren't counted. The row SHALL be one keyboard stop, after the breadcrumb's row and before the prompt input.

#### Scenario: Details
- **WHEN** the user hovers the git row of a zone on branch `main` tracking `origin/main`, with 1 staged, 2 unstaged and 1 untracked file, read 12 s ago
- **THEN** a hover card shows the repository's top-level path, branch `main`, the commit, `origin/main`, staged 1, unstaged 2, untracked 1, conflicted 0, and "read 12 s ago"

#### Scenario: Keyboard
- **WHEN** focus moves with tab from the breadcrumb's row to the git row
- **THEN** the hover card opens, and a screen reader reads the repository's name when the row shows it, the branch, the ahead and behind counts and the changed-files count

### Requirement: When an agent zone's repository state is read
An agent zone's git row SHALL be refreshed when the zone opens, when each of the agent's tool calls finishes, completed or failed, when a turn ends, when the zone's directory changes, and when the zone gains focus. Reads of one directory SHALL start at least 5 s apart, a trigger inside that time bringing one read at its end. There SHALL be no timed read and no file system watch; a zone whose host is disconnected SHALL keep its last state.

#### Scenario: After a tool call
- **WHEN** the agent's tool call that edits a file finishes, more than 5 s after the last read
- **THEN** the git row shows the new changed-files count without the user doing anything

#### Scenario: A burst of tool calls
- **WHEN** the agent finishes four tool calls and then its turn within 3 s, the first more than 5 s after the last read
- **THEN** the state is read once at the first, once more 5 s later, and the git row ends on the state after the last

#### Scenario: A commit made elsewhere
- **WHEN** the user commits in a terminal while the agent is idle, then focuses the agent zone
- **THEN** the git row shows the new ahead count

#### Scenario: An idle zone
- **WHEN** the agent zone is idle and unfocused for five minutes
- **THEN** no read is made meanwhile

### Requirement: A repository state that can't be read
The git row SHALL be absent for a directory that isn't in a repository, for a host whose terminal server can't read git state, and until the first read is answered. It SHALL show a muted badge, its reason in the hover card, when `git` isn't installed on the host, when git refuses the directory, and when git is too slow and nothing was read before; when git is too slow after an earlier read, the earlier state SHALL stay, marked stale.

#### Scenario: No repository
- **WHEN** an agent zone works in `/tmp`
- **THEN** no git row shows, and the breadcrumb's row is directly above the prompt input

#### Scenario: No git on the host
- **WHEN** an agent zone on `A8` works in `/srv/app` and `A8` has no `git`
- **THEN** the git row shows a muted `no git`, and its hover card says git isn't installed on `A8`

#### Scenario: Dubious ownership
- **WHEN** git refuses the zone's directory because the repository is owned by another user
- **THEN** the git row shows a muted `git error`, and its hover card shows git's message

#### Scenario: Too slow
- **WHEN** an earlier read showed `main`, and git takes over 2 s on the next read even without untracked files
- **THEN** the git row still shows `main`, marked stale, and its hover card says git status took over 2 s

#### Scenario: An older host
- **WHEN** the zone's host runs a terminal server that doesn't read git state
- **THEN** no git row shows, and the zone works as before

### Requirement: The command the git row's reads run
The config file's `[agent]` table SHALL have `git_command`, a list of strings: the program the zone's git reads run, then words to put before each read's own arguments. Left out, it SHALL be `["git"]`. It SHALL apply to every host from the next read, with no settings dialog row. The repository's own config SHALL apply to the reads as to any `git status`.

#### Scenario: The default
- **WHEN** the config sets no `git_command` and the zone's directory is a repository with `core.fsmonitor` set
- **THEN** each read runs `git` from the host's terminal server's `PATH`, and the repository's fsmonitor hook runs as for any `git status`

#### Scenario: A wrapper
- **WHEN** the config sets `git_command = ["git", "-c", "core.fsmonitor=false"]` and the zone's directory is a repository with `core.fsmonitor` set
- **THEN** each read runs `git -c core.fsmonitor=false` before its own arguments, the fsmonitor hook doesn't run, and the git row shows the repository's state

#### Scenario: A program the host hasn't got
- **WHEN** the config sets `git_command = ["/opt/git/bin/git"]` and the zone's host has no such program
- **THEN** the git row shows a muted `no git`, as for a host without git

### Requirement: An invalid git command is a config error
A `git_command` that names no program, names a program as a relative path (a program with a `/` or `\` in it that isn't absolute, a Windows drive-relative `C:git` included; a bare name looked up on `PATH` or an absolute path, Unix or Windows, is allowed), has more than 16 words, or has a word over 4096 bytes or holding a NUL SHALL be refused when the config is read, the config line saying why while the defaults apply.

#### Scenario: An invalid value
- **WHEN** the config sets `git_command = []`
- **THEN** the config line starts "Config error (using defaults): " and says `agent.git_command` names no program, and the zone's reads run `git`

#### Scenario: A relative program path
- **WHEN** the config sets `git_command = ["./git"]` or `["bin/git-safe"]`
- **THEN** the config line starts "Config error (using defaults): " and says `agent.git_command`'s program is a relative path, and the zone's reads run `git`; `["git"]`, `["/opt/git/bin/git"]` and `['C:\Git\cmd\git.exe']` are accepted

## MODIFIED Requirements

### Requirement: An agent zone shows its directory
An agent zone SHALL show the directory its agent works in, from its first frame and in every phase. A breadcrumb in a row of the dock above the prompt input SHALL show it as its first item, and the prompt input SHALL NOT show it. The home directory SHALL be written `~`. A path longer than 40 characters SHALL keep only its last two components after `…/`. A remote host SHALL be named first. The full path SHALL be the label's tooltip.

#### Scenario: A local directory
- **WHEN** the user opens a Claude zone in `/home/u/src/api`, which isn't in a git repository
- **THEN** the breadcrumb directly above the prompt input reads `~/src/api` as its only item, its tooltip reads `/home/u/src/api`, and the prompt input's bottom row holds no directory

#### Scenario: A remote, long directory
- **WHEN** the user opens `A8 Claude` in `/srv/projects/customer-portal/services/billing-api`
- **THEN** the label reads `A8:…/services/billing-api`

#### Scenario: Shown while starting
- **WHEN** the agent is still starting
- **THEN** the label already shows the directory

### Requirement: The directory is the breadcrumb's current item
While the zone shows its main conversation, the directory SHALL be the breadcrumb's current page: in the foreground colour, not a link, with no separator after it. The breadcrumb's row SHALL be present in every phase, directly above the git row when that shows, else directly above the prompt input when it shows, and below the plans, the alert, the login row and the suggestion when they show, and SHALL NOT scroll with the conversation.

#### Scenario: The only item
- **WHEN** an agent zone shows its main conversation
- **THEN** the breadcrumb holds one item, the directory, drawn as the current page, with no separator and nothing to press

#### Scenario: Below a suggestion
- **WHEN** the agent predicts a prompt and its suggestion shows, in a directory that isn't in a git repository
- **THEN** the suggestion is above the breadcrumb's row, and the row is directly above the prompt input

#### Scenario: Above the git row
- **WHEN** the agent predicts a prompt and the zone's directory is in a repository on `main`
- **THEN** the dock's rows read, from the top, the suggestion, the breadcrumb's row, the git row and the prompt input

#### Scenario: A long conversation
- **WHEN** the conversation is scrolled up by several pages
- **THEN** the breadcrumb and the git row are still above the prompt input, in the same place

### Requirement: The breadcrumb keeps the conversation's end in view
In a zone too narrow for the crumb, its text SHALL stay on one line and end in an ellipsis inside the row. When the breadcrumb's row or the git row changes height, appears or goes, a conversation following its end SHALL stay at its end, and one scrolled away SHALL keep the items it shows.

#### Scenario: Narrowed while following the end
- **WHEN** the conversation is at its end and the zone is narrowed until the crumb's label no longer fits
- **THEN** the breadcrumb's row is still one line, the crumb ends inside it, and the conversation's last item is still fully in view above the dock

#### Scenario: The git row appears while following the end
- **WHEN** the conversation is at its end and the zone's first git read is answered with a repository on `main`
- **THEN** the git row shows, and the conversation's last item is still fully in view above the dock

### Requirement: No prompt input in a subagent's conversation
While a zone shows a subagent's conversation, the prompt input SHALL be hidden, and so SHALL the predicted prompt's button, since it sends to the main conversation, and focus SHALL go to the conversation. A permission request in the shown subagent's conversation SHALL be answered there as in the main conversation.

#### Scenario: Hidden
- **WHEN** the zone shows subagent `Explore`'s conversation
- **THEN** no prompt input shows, the git row is the dock's last row when it shows and the breadcrumb's row otherwise, and the conversation has focus

#### Scenario: No predicted prompt
- **WHEN** the agent predicted the prompt `Run the tests` and the zone shows subagent `Explore`'s conversation
- **THEN** no predicted prompt's button shows, and it shows again once the main conversation is shown

#### Scenario: A subagent's request
- **WHEN** subagent `Explore`'s conversation is shown and holds a pending permission request
- **THEN** the request's options show in its place in the conversation, and choosing one answers it
