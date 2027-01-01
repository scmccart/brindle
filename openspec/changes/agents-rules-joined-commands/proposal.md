# Rules allow a joined command when they allow every part

**Depends on:** `agents-permission-rules` (landed in #373, #374, and #375).

**Status: every decision answered (2027-01-01).** The change gets its own security review before it lands.

## Why

Agents join commands all the time: `cargo test 2>&1 | tail -20`, `cd /project && make`, `pwd; ls`. Today a rule allows one of these only when it names the whole text, so a person who allowed `cargo test` is still asked each time the agent cuts its output another way.

## What Changes

- **A joined command is taken apart,** and is allowed when an `allow` rule matches each part. Different rules may allow different parts.
- **The division is strict.** It is made only when bash, PowerShell, and `cmd` would all run nothing but the parts. Everything else stays as it is: allowed only by a rule that names the whole text.
- **`ask` and `deny` rules look at the whole and at each part.** `runs("git push")` in a `deny` then also catches `cd x && git push`. One part that is denied denies the whole.

## How a command is divided

It is divided at `&&`, `||`, `|`, `;`, and a line break, and each part has to be a simple command by today's reading (`simple_words`). That reading already refuses `$`, backticks, `\`, `*`, parentheses, braces, and redirections, and it refuses any of the joining signs in quotes. So no sign that one shell divides at is text to another.

Not divided, so a person is asked:

- a single `&`, which leaves a program running in bash and PowerShell;
- an empty part, as in `a && && b` or a trailing `|`;
- a part that starts with a word of the shell's own language (`if`, `then`, `for`, `do`, `while`, `time`, …);
- a redirection to a file. `2>&1` at the end of a part is taken, as today.

**`;` means something else to `cmd`.** There it divides arguments, so `a; b` runs `a` with `b` as an argument. A command with `;` is therefore allowed only when the rules also allow that reading: `a b` as one command. `runs("pwd")` allows both, and `.command == "pwd"` doesn't.

**A line break ends the text for `cmd`,** which runs the first part only. That is fewer parts than were allowed, never others.

## What a rule sees of a part

The same request with the part's text as `.command`. So `runs`, `.command ==`, and `contains` mean for a part what they mean for a command of its own. All the parts share the request's one budget of steps.

A part can change what a later one does (`alias`, `export PATH=…`). Each such part needs a rule that allows it, as it does alone.

## Decisions

1. **`cd` at the start** (answered 2027-01-01: no rule inside the project, *and its worktrees*). `cd DIR && …` needs no rule for the `cd` when `DIR` is plainly one of these, or below one with no hidden name on the way:
   - the session's directory;
   - a worktree of the session's Git repository, wherever it is, the main checkout included. A hidden name in the worktree's own path (`.claude/worktrees/a`) is fine.

   `DIR` is then the directory of the parts after it, and `runs` takes it as the session's. Any other `cd` needs a rule like any command. As for `inside`, links aren't followed.

   The server reads the worktrees from Git's own files on the session's host, since `brindle-rules` reads no disk. A worktree counts only when the repository and the worktree name each other, and a repository that can't be read has none. To settle in the design: when they are read, so that one the agent has just made counts and a slow disk holds nothing up.
2. **Cutting output** (answered 2027-01-01: as recommended). `head`, `tail`, and `wc` after a `|` need no rule when they have only options and numbers (`tail -20`, `head -n 5`, `wc -l`), so that they read nothing but the pipe. Every other program after a `|` needs a rule.
3. **What the call's line says** (answered 2027-01-01: every rule, and the line wraps). Every rule that took part, each once, in the order of the parts: `Allowed by rules "tests" and "git reads"`. The text wraps in a narrow zone and is never cut. With one rule it reads as today.
4. **What the editor offers for a joined command** (answered 2027-01-01: as recommended). The whole text first, as today. Then one rule that covers the parts that need one, `runs("cargo build") or runs("cargo test")`, with the same limits on arguments as today's suggestions. It is offered only when each of those parts is a command that Brindle suggests with its arguments open.

## Out of scope

- **Codex on Windows,** which wraps every command in `pwsh.exe -Command "…"`. The wrapper isn't a simple command, so nothing in it is divided. Taking it off safely needs PowerShell's and Windows's quoting, and is a change of its own.
- Redirections to files and to `/dev/null`, `$( )`, globs, and a single `&`.

## Impact

- `brindle-rules`: the division, and `decide`, whose verdict names more than one rule.
- The server's log and protocol: a permission's outcome names a list of rules.
- The agent zone: the call's line and the rule editor's suggestions.
- `docs/permission-rules.md`.
- Existing `allow` rules allow more than before: a joined command of parts that each were allowed alone.
