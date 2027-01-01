# Rules allow a joined command when they allow every part

**Depends on:** `agents-permission-rules` (landed in #373, #374, and #375).

**Status: the decisions below are answered (2027-01-01),** and so are the design's three questions. Codex on Windows and one form for paths were added the same day, at the user's word. The change gets its own security review before it lands.

## Why

Agents join commands all the time: `cargo test 2>&1 | tail -20`, `cd /project && make`, `pwd; ls`. Today a rule allows one of these only when it names the whole text, so a person who allowed `cargo test` is still asked each time the agent cuts its output another way.

## What Changes

- **A joined command is taken apart,** and is allowed when an `allow` rule matches each part. Different rules may allow different parts.
- **The division is strict.** It is made only when bash, PowerShell, and `cmd` would all run nothing but the parts. Everything else stays as it is: allowed only by a rule that names the whole text.
- **`ask` and `deny` rules look at the whole and at each part.** `runs("git push")` in a `deny` then also catches `cd x && git push`. One part that is denied denies the whole.
- **Codex's commands on Windows are read.** Codex wraps every command there, as in `"C:\Program Files\PowerShell\7\pwsh.exe" -Command 'Get-Content notes.txt'`, so no rule allows even a single one today. Brindle takes that wrapper off when it can read it back exactly, and rules see `Get-Content notes.txt`. Any other wrapper stays as it is.
- **The shell counts where the agent's program names it:** PowerShell for Codex's wrapper and for Claude's `PowerShell` tool, bash for Claude's `Bash` tool, and unknown for everything else. In PowerShell on Windows, a `\` may stand in a word, so `Get-Content C:\w\a.txt` is a simple command. In Claude's bash on Windows it may stand in double quotes, right before a letter or a digit, so `ls "C:\w\tmp"` is one too.
- **Paths have one form when they are compared.** On a Windows host `C:\a\b`, `C:/a/b`, `c:\a\b`, and, in Git Bash, `/c/a/b` are one place to `runs`, `inside`, and `cd`. What runs, what the log keeps, and what you are shown stay as the agent wrote them, and `==` and `contains` compare the text as it is written.

## How a command is divided

It is divided at `&&`, `||`, `|`, `;`, and a line break, and each part has to be a simple command by today's reading (`simple_words`). That reading already refuses `$`, backticks, `*`, parentheses, braces, and redirections, and it refuses any of the joining signs in quotes. So no sign that one shell divides at is text to another. It refuses `\` too, but for the words of a command that PowerShell or bash is known to run on Windows, and there only where it is read as it is written.

A command in Codex's wrapper is divided after the wrapper is off, by the same strict reading. That its shell is known loosens nothing but the `\`.

Not divided, so a person is asked:

- a single `&`, which leaves a program running in bash and PowerShell;
- an empty part, as in `a && && b` or a trailing `|`;
- a part that starts with a word of the shell's own language (`if`, `then`, `for`, `do`, `while`, `time`, …);
- a redirection to a file. `2>&1` at the end of a part is taken, as today;
- a part before the last that changes what the later ones do (`alias`, `export`, `source`, `PATH=…`);
- a carriage return, which bash keeps as a part of the word before it;
- a line that ends in `,`, which PowerShell goes on with in the next line;
- more than 16 parts, or more than 8 KiB of text.

**`;` means something else to `cmd`.** There `a; b` is one command, which runs `a` with the rest as its arguments. A command with `;` is therefore allowed only when the rules also allow that reading: `a b` as one command. `runs("pwd")` allows both, and `.command == "pwd"` doesn't. The same goes for a line break, though `cmd` runs the first line only, as a try on Windows showed.

## What a rule sees of a part

The same request with the part's text as `.command`. So `runs`, `.command ==`, and `contains` mean for a part what they mean for a command of its own. All the parts share the request's one budget of steps.

An `allow` rule that looks at `title` or `rawInput` doesn't match a part: both tell of the whole command, so a rule about how `.rawInput.command` starts would otherwise allow every part after the first. A part that reads from a `|` needs a rule that leaves its arguments open, such as `runs`, and not one that names its whole text: `python` alone is harmless, and `cat a.py | python` runs `a.py`.

## Decisions

1. **`cd` at the start** (answered 2027-01-01: no rule inside the project, *and its worktrees*). `cd DIR && …` needs no rule for the `cd` when `DIR` is plainly one of these, or below one with no hidden name on the way:
   - the session's directory;
   - a worktree of the session's Git repository, wherever it is, the main checkout included. A hidden name in the worktree's own path (`.claude/worktrees/a`) is fine.

   `DIR` is then the directory of the parts after it, and `runs` takes it as the session's. Any other `cd` needs a rule like any command. As for `inside`, links aren't followed.

   A command whose own `.directory` is such a worktree counts for `runs` in the same way (answered 2027-01-01). Codex names the directory beside the command and never writes `cd`.

   This stays so for a folder that the agent made up as a Git repository, where an allowed `git status` runs a program that the agent names (the security review's first finding; answered 2027-01-01: keep it, and document it with Git's own remedy).

   The server reads the worktrees from Git's own files on the session's host, since `brindle-rules` reads no disk. A worktree counts only when the repository and the worktree name each other, and a repository that can't be read has none. They are read when the session starts and after each tool call, and no request waits for a read.
2. **Cutting output** (answered 2027-01-01: as recommended). `head`, `tail`, and `wc` after a `|` need no rule when they have only options and numbers (`tail -20`, `head -n 5`, `wc -l`), so that they read nothing but the pipe. Every other program after a `|` needs a rule.
3. **What the call's line says** (answered 2027-01-01: every rule, and the line wraps). Every rule that took part, each once, in the order of the parts: `Allowed by rules "tests" and "git reads"`. With one rule it reads as today. These words always stand on their own line below the call's title, in a wide zone and with a single rule too. They wrap over as many lines as they need, and are never cut (answered 2027-01-01, gap G50).
4. **What the editor offers for a joined command** (answered 2027-01-01: as recommended). The whole text first, as today. Then one rule that covers the parts that need one, `runs("cargo build") or runs("cargo test")`, with the same limits on arguments as today's suggestions. It is offered only when each of those parts is a command that Brindle suggests with its arguments open.

## Out of scope

- Redirections to files and to `/dev/null`, `$( )`, globs, and a single `&`.
- Codex's wrappers other than PowerShell 7 at its installed path: `bash.exe -lc`, Windows PowerShell 5.1, and an encoded command. No request with one was captured.
- WSL's `/mnt/c/…` and Git Bash's `/tmp` as names of a Windows place.
- A `\` in bash anywhere but in double quotes before a letter or a digit.

## Impact

- `brindle-rules`: the division, the shell, Codex's wrapper, one form for paths, and `decide`, whose verdict names more than one rule.
- The server: it reads a repository's worktrees from Git's files, on a worker of its own (`process R8`).
- The server's log and protocol: a permission's outcome names a list of rules.
- The agent zone: the call's line and the rule editor's suggestions.
- `docs/permission-rules.md`.
- Existing `allow` rules allow more than before: a joined command of parts that each were allowed alone, and Codex's commands on Windows, which none allowed.
- Existing `deny` and `ask` rules with `runs` match more: a part of a joined command, and the command in Codex's wrapper.
