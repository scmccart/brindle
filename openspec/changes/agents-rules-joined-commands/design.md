# Design

## Context

`agents-permission-rules` reads a command as simple or compound. A simple one is matched by rules, and a compound one is allowed only by a rule that names its whole text (`names_whole`). This change lets rules allow a compound command part by part, and reads the command in Codex's wrapper on Windows.

It lets commands run that a person was asked about before. So **the first aim is that nothing is allowed that the rules wouldn't allow part by part**, and every doubt below ends with a person.

What was looked at:

- the 88 commands in `rules/tests/fixtures/captured-commands.json`, and the ACP captures of Claude, Codex, Copilot, and Antigravity;
- the source of codex-acp 2.12.0 and of the Rust crate `shlex` 2.0.1;
- bash 5.3, zsh, PowerShell 7.7 on Linux, and Git 2.53, each run on harmless examples;
- Microsoft's documents for `cmd` and for Windows PowerShell 5.1, neither of which could be run here;
- the source of MSYS2's runtime 3.5.7, of which Git Bash's is a build, for how it starts a program and reads a path.

What is from documents or memory only is marked *(not run)*. No decision to allow rests on one of those alone.

## Goals / Non-Goals

**Goals:** the proposal's "What Changes" and its four decisions.

**Non-goals:** the proposal's "Out of scope"; a shell parser; following links; guarding against an agent program that is itself hostile ("What the rules guard against", decision 9 of `agents-permission-rules`).

## Decisions

### 1. The shell is a closed type, and the agent's program names it

```rust
/// Which shell runs a request's command, as far as the agent's own program says.
pub enum Shell { PowerShell, Bash, Unknown }

/// What the caller knows of the shell, one of `Facts`.
pub enum ShellSaid {
    /// The agent is Codex, whose wrapper says it, if the text has one.
    ByCodexsWrapper,
    /// The agent's program named the tool that runs the command.
    ByTheTool(Shell),
}
```

The crate takes the wrapper off itself, so that the client and the server can't read one in two ways. The caller says only that the agent is Codex.

| From | Shell |
| --- | --- |
| Codex's wrapper, when it is taken off (decision 2) | `PowerShell` |
| Claude (`Pinned::Claude`), when the request's call names the tool `PowerShell` in `_meta.claudeCode.toolName` | `PowerShell` |
| Claude, when it names `Bash` | `Bash` |
| Everything else | `Unknown` |

**Checked in the captures.** All 21 of Claude's permission requests come after a `tool_call` with their `toolCallId`. That call, or an update of it, names the tool each time. The request itself never does. No call changes its tool's name in any capture. Of the 21, 4 are for `Bash` and 2 for `PowerShell`.

**Can the model word it?** It picks the tool, not the text. The adapter writes the name of the tool that runs. An MCP tool's name there starts with `mcp__`. The title and `description` are the model's words and are never looked at.

**What can go wrong:**

- *The call is missing, came later, or was lost:* `HeardCall` has no tool, and the shell is `Unknown`. Most such requests are a person's already (`HeardCall.doubt`).
- *A later update names another tool:* today's `hear_call` keeps the first name and marks the call as doubtful, so no rule allows it. That stays, and gets a test for `Bash` and then `PowerShell`.
- *Another agent sends Claude's field:* only `Pinned::Claude` counts.

`PowerShell` doesn't say which version, so what is allowed for it must hold in 5.1 and in 7. `Bash` stands for bash or another shell that reads as it does, since Claude may use zsh on Linux. It is used for two things, both on a Windows host only: `/c/…` (decision 4), and a `\` in double quotes (decision 3).

*Rejected:* inferring the shell from the host or the command's text (`Get-` at the start), which the model chooses. A `.shell` field for filters: nobody asked for it, and the request's format can gain it later.

### 2. Codex's wrapper

**How Codex quotes, and why one reading is certain.** Codex joins the argument list that it runs with the crate `shlex`. Its `join` is one fixed function from a list to a text. All 32 wrapped commands in the captures, split as POSIX words and joined again by that algorithm, give the same bytes. So:

> Split the text by POSIX quoting, join the words again as `shlex` does, and go on only when the result is the text, byte for byte.

A text that passes is what Codex writes for that list and for no other. The join is written in `brindle-rules` (about 40 lines, no new dependency) and tested against the 32 captures. A later Codex that quotes in another way fails the comparison, and a person is asked.

No request holds the argument list itself. `rawInput` is `{command, cwd}` with a text in `command`.

**What is accepted**, all of it:

1. The agent is Codex (`Pinned::Codex`).
2. The session's directory is a Windows one.
3. The words are exactly `[program, "-Command", text]` or `[program, "-NoProfile", "-Command", text]`, in these letters.
4. The program is `C:\Program Files\PowerShell\7\pwsh.exe`, in any case of letters.
5. The text has more than spaces in it, and its first character after them isn't a `-`. `-Command -` reads the commands from standard input.

**Why the whole path.** Codex's shell tool has a parameter that the model fills in, "Shell binary to launch. Defaults to the user's default shell" (found in the 2.12.0 binary). So `C:\w\pwsh.exe` may be a program that the agent wrote. An ordinary account can't write below `C:\Program Files`.

**Refused, so a person is asked:** `-EncodedCommand`, `-File`, `-ExecutionPolicy`, `-c`, and every other switch or order; `powershell.exe`; PowerShell from the Store; and `bash.exe -lc`. In the captures `C:\Windows\system32\bash.exe` is one of those, which is WSL: another file system, with other paths. None of them was captured in a permission request. `powershell.exe` is one more entry in a closed list once it is.

**Why Codex only, and not any agent with such a text.** The text has one reading because Codex made it from a list. Another agent hands its text to a shell, and `cmd` reads `"…\pwsh.exe" -Command 'a && b'` as two commands, since `'` quotes nothing there.

**On Linux** codex-acp takes `bash -lc` off before it asks, so those commands already reach the rules bare. A script that it can't take off cleanly arrives still quoted, and isn't simple. See "Risks" for what that hides.

**What a rule sees**, with *sent* for the text as it came and *inner* for the text in the wrapper:

| | `allow` | `deny` and `ask` |
| --- | --- | --- |
| `.command` | inner. A rule that names the whole of *sent* goes on allowing it | each of inner, sent, the same two of the earlier call, and every part |
| `.title` | no answer, as for a part (decision 6) | as sent |
| `.rawInput` | no answer | as sent, and beside inner its `.command` is inner too (decision 6) |
| `.directory` | as sent | as sent |

- `deny` and `ask` never see less than today, since *sent* stays among what they are tried on.
- **`runs` on *sent*** is in doubt only for a rule about the wrapper's own program (`runs("pwsh")`), and else No. *Sent* is no simple command, so `runs` was in doubt on it, and one `deny runs("git push")` would have gone on asking about every command of Codex's. What the wrapper holds is *inner*, which the same rule is tried on beside it: a Yes there denies, and a doubt there asks. When a wrapper can't be taken off, `runs` is in doubt as today.
- The check for Brindle's own files looks at sent, at inner, and at each part.
- **The editor's "exact command" is inner:** `.command == "Get-Content notes.txt" and .directory == …`. It is shorter, says what runs, and goes on holding when Codex's wrapper changes.
- **The row, the call's line, and the log keep the text as sent.** The rule's filled-in name is inner, because 80 characters of `"C:\Program Files\…` name nothing. The server's answer to `AGENT_RULE_TRY` carries it in a new optional field (decision 9), so that the client doesn't read wrappers.

**What becomes allowable.** Of 30 different PowerShell commands that Codex ran in the captures: 12 are simple once the wrapper is off, 5 can be divided, 7 more are simple with decision 3, and 6 stay a person's (two here-strings, two scripts with `$`, one backtick, and one `!`). That is 24 of 30, and 6 of the 7 commands in Codex's permission requests. The rules that would do it are `runs("Get-Content")`, `runs("Get-ChildItem")`, `runs("Select-Object")`, `runs("Set-Content")`, `runs("python -m unittest")`, `runs("ping")`, and `runs("cmd")`. The user has to write these, since Brindle suggests none of them with open arguments.

*Rejected:* reading the text with Windows' own rules (`CommandLineToArgvW`), which the captures contradict. A loose search for `-Command`. Unwrapping in the client as well.

### 3. A backslash on Windows

#### In PowerShell

With `Shell::PowerShell` **and** a Windows session, a `\` may stand in a word after the first, bare or in quotes. PowerShell's documents say that the backslash "isn't recognized as an escape character", and every example run here agrees.

| Attack | What was found | So |
| --- | --- | --- |
| `a\;b`, `a\"b"` | PowerShell divides at the `;` into `a\` and `b`, and the `"` opens a text | the division and the quotes are read as if the `\` were a letter |
| `"C:\a b\" x` | PowerShell 7 passes `C:\a b\` and `x`. 5.1 builds the command line without doubling the last `\`, so the program sees one argument, `C:\a b" x` *(documented as `Legacy` passing, not run)*. 7 does the same for `.bat` and `.cmd` files | a **quoted** word that ends in `\` isn't simple |
| `C:\a\ x`, bare | no quotes are added to it, so nothing is joined | simple |
| `\\server\share`, `\\?\C:\a`, `\\.\pipe\a`, `--to=\\server\a`, `\/server/a`, `/\server\a` | `?` is refused already. A share makes Windows log on to a server that the agent names, and it may stand after a sign, or with either divider | a `\` right beside another `\` or a `/` isn't taken, wherever it stands in a word. None was captured. (`//server/a` has no `\` and is simple today) |
| `sub\x` as the program | PowerShell looks for the module `sub` | no `\` in the first word |
| `\"` in the text as sent | It belongs to Codex's quoting, which is undone first | decision 2's comparison settles it |
| PowerShell on Linux | its own commands read `a\b` as `a/b`, and programs get `a\b` | Windows sessions only |

#### In known bash

With `Shell::Bash` **and** a Windows session, a `\` may stand in a word in **double quotes**, and only right before an ASCII letter or digit (the user, 2027-01-01). 2 of the 88 captured commands have such a path. In double quotes, bash takes a `\` for an escape only before `$`, a backtick, `"`, `\`, and a line break, none of which is a letter or a digit.

| Attack | What was found | So |
| --- | --- | --- |
| `"C:\a\1"` | bash 5.3, zsh, dash, and fish all pass `C:\a\1` (run) | simple |
| `C:\a` bare | the `\` goes: the program gets `C:a` | refused |
| `"C:\a\"`, `"a\" b"` | the `\` takes the closing quote into the text, so the word goes on | refused: what follows a `\` has to be a letter or a digit. So no word ends in one |
| `"\\server\a"`, `"a\\b"` | bash makes one `\` of two, so the program gets another text than the rule saw | refused, as above |
| `"a\$b"`, ``"a\`b"`` | an escape | refused, as above, and by the alphabet |
| `"C:\.git"`, `"a\_b"`, `"a\-b"` | bash keeps the `\` here too | refused all the same: letters and digits are what the user decided |
| `'C:\a'` in single quotes | every character stands for itself, so it is as safe | refused: no captured command of bash has one, and a second form is one more to attack |
| A native Windows program | MSYS2's runtime writes the command line (`winf.cc`, read): an argument with a space or a quote stands in quotes, a `\` is doubled only before a `"` or at the argument's end, and every other one is left alone. Windows' own reading undoes just that | the program gets the text that the rule saw. Our word has no `"` and doesn't end in `\` |
| The same, and the runtime's change of Unix paths | `C:\a`, `\a\b`, and `x\y` are copied as they are (`msys2_path_conv.cc`, read). `/c\w` starts with a `/` and is converted | `/c\w` isn't the drive `C:` (decision 4) |
| A `.bat` or `.cmd` file | `cmd` reads the line again, and a `\` is nothing to it *(not run)* | nothing new |
| An MSYS program (`ls`, `grep`) | the runtime hands it the list of arguments itself, not a command line *(from memory, not run)*. It reads `C:\a` as a Windows path (`path.cc`, read) | the same text again |
| `printf "\x72\x6d" \| sh`, `echo -e "\n"`, `grep "\bx"` | the program reads the `\` in its own way, after the shell | the rule's author left the arguments of `printf` and `sh` open. The text is still the one that the rule saw |
| How the whole text reaches `bash.exe` | Claude's program starts it by a Windows command line, whose rules are as above. Its captures have such a path, and `ls` found the file | nothing that is new with a `\`. Task 5.2 looks at it |
| On Linux | `"a\b"` is a name with a `\` in it | Windows sessions only |

In `Unknown` nobody knows, so there every `\` stays refused.

#### What looks inside words

Where a word may hold `\`, whatever looks inside words has to divide at it too, for both shells: `names_program`, `parts`, and `program_name` in `command.rs`. Else `runs("rm") | not` would allow `env C:\bin\rm.exe x`, or `env "C:\bin\rm.exe" x` in bash.

So does what a suggestion takes away. `cargo test` with short arguments is offered with "no paths", and its filter looked for a `/`. It looks for a `\` as well now.

### 4. One form for paths, for comparison only

`path.rs` already reads both dividers, either case of a drive's letter and of ASCII names, and refuses streams, devices, and short names. What was missing:

- **`/c/a/b` in Git Bash.** With `Shell::Bash` and a Windows session, `/x/NAME…`, where `x` is one letter, is the drive `X:`. Claude's captures have `cd /c/Users/… && python -m unittest 2>&1`.
- **The words that `runs` compares.** They were compared as written only.

| Written | On a Windows session | On a Linux session |
| --- | --- | --- |
| `C:\a\b`, `C:/a/b`, `c:\A\b` | one place | doubtful, as today |
| `/c/a/b` | `C:/a/b` in known bash, else doubtful | the directory `/c/a/b` |
| `/mnt/c/a` (WSL) | doubtful: in Git Bash and for Windows programs it is another place | the directory `/mnt/c/a`, and never `C:\a` |
| `/tmp/a`, `/usr/a` (Git Bash's own mounts) | doubtful | that directory |
| `/c` alone | doubtful: it is also a switch | that directory |
| `/c\a`, `/c/a\b` | doubtful, in known bash too: with a `\` in it, MSYS2's runtime takes the path for a Windows one, and that is `\c\a` on the current drive (`path.cc`, read) | the directory `/c\a` |
| `\a`, `C:a`, `\\?\C:\a`, `a\..\b`, `PROGRA~1` | doubtful, as today | as today |

**Where it applies:**

| Place | Compared |
| --- | --- |
| `cd DIR`, `.directory` in `runs`, a worktree | in one form |
| `inside(DIR)` and the paths of a request | as `path.rs` does today. A request for files names no shell, so `/c/…` stays doubtful there |
| The words in `runs("…")` | in one form, as below |
| Brindle's own files | in one form, and read towards yes: `/c/…` and `/c/` are the drive whatever the shell. `/c` alone isn't, or every `cmd /c …` would be a person's |
| `mentions("…")` | both ways, as below |
| `==`, `!=`, `contains`, `startswith`, `endswith` | **as written** |

**A rule's own texts.** `==` and `contains` mean what they say. A filter is jq, and a comparison that quietly folds `\` would also change `.title == "a\\b"`. `.paths[] == "C:/w/a"` therefore doesn't match `C:\w\a`. `docs/permission-rules.md` says so, and names `inside`.

*`runs`*, on a Windows session, takes two words for one when they are written the same, when both are whole paths with a drive that `path::is_same` finds the same, or when they differ only by `\` for `/` and neither starts with a divider nor holds a `:` or a space. A word with a space may be a text for another shell, where `\` is an escape. So `runs("python scripts/a.py")` matches `python scripts\a.py`. No file's name on Windows holds a `\`, so the two can't be two files. Switches (`/c`) and URLs are left out by the last condition. A rule's text may hold `\` in the words where PowerShell's commands may. On another host a `\` is a part of a name, and words are one only as they are written.

Two words that may be one in the widest reading, and aren't by the rule above, leave `runs` in doubt: in other letters, as `/c/…` in any shell, or where one starts with a divider or holds a `:` or a space. A plain No there would let `runs("python scripts/a.py") | not` allow `python Scripts\a.py`.

*`mentions`* gains a second look with `/` for `\` in both texts. In a `deny` or an `ask` either look is enough, so it matches no less than today. In an `allow`, two looks that differ are in doubt.

Every change here can only turn a No into a Yes or a doubt for a `deny` or an `ask`. A property test holds that (task 2.4).

*Rejected:* giving filters a normalized `.command` or `.paths`, which would change what existing filters say and hide what runs. Resolving paths on the disk.

### 5. The division

`parts(text, shell)` in the new, pure `rules/src/parts.rs` gives `Option<Parts>`. It goes through the text once:

1. **Bounds:** more than 8 KiB, or more than 16 parts, isn't divided. The longest captured division has 3 parts.
2. **Signs:** `&&`, `||`, `|`, `;`, and `\n`, the longest first. `2>&1` is known before `&` is looked at.
3. **Each part** has to pass `simple_words`, with today's alphabet.
4. **No part** starts with a word of the lists below, and no line ends in a `,`.

**Why splitting the raw text can't cut a text in quotes.** `simple_words` refuses an unclosed quote and any sign inside quotes. So at each sign every quote before it is closed, or its part is refused, and then all of it is. By induction the signs found are those that the shells see.

Each sign, and what was found:

| Written | bash, zsh | PowerShell | `cmd` *(not run)* | So |
| --- | --- | --- | --- | --- |
| `a && b`, `a \|\| b` | as expected | 7: as expected. 5.1: a syntax error, and nothing runs | as expected | divided |
| `a \| b` | as expected | as expected | as expected | divided |
| `a; b` | two commands | two | `a` with the argument `b`: `;` divides arguments | divided, with a second reading |
| a line break | two | two | not documented for `cmd /c` | divided, with the same second reading |
| `a x,\nb` | two | **one command**, `a x, b` (run). In `a x,\nb\nc` that is the first two lines and not the third, which is neither reading | not known | a part that ends in `,` before a line break refuses |
| `\r\n` | **the `\r` stays in the word before it**: `echo a\r\n` prints `a\r` | two | not known | any `\r` refuses |
| `a & b`, `a &` | runs `a` in the background | the same | two commands | refuses |
| `\|&`, `&>`, `&&&`, `\|\|\|`, `;;` | a sign of its own, or an error | an error | not known | each leaves a single `&` or an empty part, which refuses |
| `a 2>&1 && b`, `a 2>&1 \| b` | `2>&1` belongs to `a` | the same | the same | taken at the end of any part |
| `a 2>&1 b` | the redirection is taken out of the middle | the same | the same | refuses, as today |
| `a &&`, `\| a`, `a \|` | an error, or goes on in the next line | the same | not known | an empty part refuses |
| `a &&\nb`, a blank line, a last line break | differs: PowerShell reads `a\n\| b` as a pipe, and bash as an error | | | an empty part refuses |

**The second reading.** A text with `;` or a line break also counts as the text with a space in their place and without a `2>&1` before them, divided at the other signs. Both readings have to be allowed. The proposal said that a line break ends the text for `cmd`. Nothing in Microsoft's documents says so, and with the second reading nothing rests on it: `cmd` runs the first part, all parts, or one joined command, and the rules allow each.

The second reading stays when the shell is known to be PowerShell or bash. No capture needs it gone: of the two captured Codex commands with a `;` and no other trouble, `runs("Get-Content")` and `runs("Set-Content")` allow both readings. It costs only rules that name a part exactly.

**Words that refuse a part**, in any case of letters. `cmd` ends the name of a command of its own at a sign, and takes an `@` before it: `@set x`, `set/p x`, `cd..`. So a first word counts by itself, by what is before its first sign, and by what is after its last `/` without the end of a program's name (`subst.exe`), each without an `@` at the start.

- *A shell's language* (bash, zsh, fish, PowerShell's `about_Reserved_Words`, and `cmd`), as the first word: `if then else elif elseif fi case esac for foreach select while until do done in function time coproc repeat noglob nocorrect and or not begin process end clean switch try catch finally trap return exit throw break continue param dynamicparam filter class enum data using workflow parallel sequence inlinescript configuration rem goto call`, and a `-` alone, which is a word of zsh's.
- *What changes the shell for later parts*, as the first word of any part **but the last**: `. source eval exec builtin command export alias unalias abbr set unset setenv unsetenv setopt unsetopt shopt enable disable emulate zmodload autoload typeset declare local readonly integer float read mapfile readarray vared let hash rehash umask ulimit prompt path doskey setlocal endlocal subst assoc ftype pathext getopts wait sched private nameref limit unlimit zparseopts getln functions unfunction unhash fish_add_path __fish_macos_set_env`, and PowerShell's `Enter-PSHostProcess Remove-Alias Set-Alias sal New-Alias nal Import-Alias ipal Set-Variable sv New-Variable nv Set-Item si Import-Module ipmo New-Module nmo Remove-Module rmo Import-PSSession ipsn Enter-PSSession etsn New-PSDrive ndr mount Add-Type Update-TypeData Invoke-Expression iex`. `printf` and `print` count when an argument starts with `-v`, which sets a variable (run in bash: `printf -v PATH …`). `getopts a PATH -a` makes the `PATH` the directory `a` in bash, zsh, and dash (run). The words after `pathext` were found by going through every builtin that bash, zsh, fish, and PowerShell 7 list.
- *A variable set:* a first word with `=` in it, as in `PATH=./x`, in any part.
- *PowerShell's other drives:* any word with `env:`, `function:`, `alias:`, `variable:`, or `::` in it, in any part but the last. `Set-Content function:cargo x` makes a function that the next part runs.

The second list is stricter than the proposal's first text, which left such parts to their rules. Alone, `export PATH=./x` did nothing, because the shell ended with it. In front of `cargo test` it chooses the program. A rule that allows each alone says nothing about the two together, so a person is asked. The list can't be whole, and `docs/permission-rules.md` says so.

*Rejected:* a real shell parser (`tree-sitter-bash` and the like). It reads one shell, and the shell is mostly unknown. A list of programs that may stand together. Dividing at a single `&`.

### 6. Deciding

`request.act()` stays as it is. `CommandForm::Compound` gains the parts:

```rust
pub enum CommandForm { Simple, Joined(Joined), Compound }
/// At least two parts, and the second reading when there is one.
pub struct Joined { parts: Vec<Part>, as_one: Vec<Part> }
struct Part { text: Value, needs: Needs, runs_in: RunsIn }
enum Needs { Rule, RuleWithOpenArguments /* after a `|` */, Nothing(Free) }
enum Free { Cd, CutsOutput }
enum RunsIn { AsSent, There(Value), Either(Value), Unknown }
```

The texts are held as JSON values, since a filter's outputs borrow those.

**`allow`:**

1. A simple command is matched as today.
2. Else a rule that names the whole text, sent or inner, allows it as today, and alone.
3. Else, for a joined command, each part that `Needs` a rule takes the first `allow` rule that matches it in strict mode. All parts of both readings need one.

At least one rule takes part by construction: a free `cd` has a part after it, and a free `tail` has one before it. The verdict is `Allow { rule, also, option }`, so that one rule is always there, with the rules each once, in the order of the parts of the first reading and then of the second.

**What an `allow` rule sees of a part:** the request with the part as `.command`, `.directory` by decision 7, and **no answer for `.title` and `.rawInput`**. Without that, `.rawInput.command | startswith("cargo test")` would match every part of `cargo test && rm -r x`, since each part's request would hold the whole text.

*Missing isn't enough.* A `null` in their place would be answered by `== null` and by `//`: `runs("x") and .rawInput.run_in_background == null` would allow a part of a request that has that field. So a look at either ends the rule with no answer, whatever is made of it, and so does a look at the request as a whole (`.[]`, `any`, `all`, and a comparison of it). Then a rule that matches a part has looked at nothing that the part alone wouldn't have shown it in the same way.

**A part after a `|` gets input that the rule's author may not have thought of.** `.command == "python"` is harmless alone, and `cat a.py | python` runs `a.py`. So a rule counts for such a part only when it leaves the arguments open. That is tried, and not read off the filter: the rule has to match the part **with one more argument** too, a word that says nothing. `names_whole` knows `.command == "…"` beside an `and` only, and would have let `.command == "python" or .command == "node"`, or `.command | . == "python"`, through. A `runs` leaves the arguments open, so its author has allowed `python a.py` already.

**`deny` and `ask`** are tried on each text (sent, inner, the earlier call's), and on each part of both readings, in lenient mode. A match anywhere counts.

*A part has to be found as it would be alone*, wherever the rule looks for it. With `.title` and `.rawInput` as sent, `deny .rawInput.command | startswith("rm")` beside `allow true` would deny `rm x` and let `ls && rm x` run, which a person was asked about before this change. So on a part, `.rawInput.command` and `.rawInput.CommandLine` are the part, and `.rawInput.cwd` is the directory that the part runs in, also where the agent left the field out. It is in doubt where that directory isn't known. What the title of a part alone would be isn't known either, so a look at it is in doubt. All the rest of the request is as sent.

New is what `runs` says for the whole text of a divided command: Yes when it is Yes for any part, No when it is plainly No for every part, and in doubt otherwise. So `deny runs("git push")` no longer leaves `cargo test && git status` in doubt, and denies `cd x && git push`. It is the answer of the function that changes, not of the rule: `contains("cd /etc") and runs("rm")` still matches `cd /etc && rm x`, which trying the parts alone would miss. A compound command that isn't divided is in doubt, as today.

**The budget** of 200,000 steps is one for the request. Running out in a `deny` or an `ask` is a failure, so a person is asked. The texts bound the work: 16 parts, two readings, and 8 KiB.

**Every way in which a rule that exists now allows more:**

| Rule | New |
| --- | --- |
| `runs("x")`, `startswith`, `contains`, `.kind == "execute"`, `true` | each part that it would allow alone |
| `runs("rm") \| not`, `mentions("rm") \| not`, `.command != "rm"`, `length < 20` | each part, one by one. The part with `rm` still fails |
| `.command == "ls"` | the part `ls`, but not after a `\|` |
| Any of these | Codex's commands on Windows |
| `.title`, `.rawInput`, in any form (`== null`, `//`) | nothing |
| `.directory == null` | a part that runs where the request says, and none after a `cd` to another place |
| `any(…)`, `a or b` | as their parts do. They are evaluated for one part at a time, so no answer of one part reaches another |
| A `deny` or an `ask` with `runs` | no longer holds up a joined command whose parts are plainly others |

*Rejected:* one rule for all parts (the user decided otherwise). Matching parts without the whole for `deny`, as above. A `.piped` field in the request.

### 7. `cd`, and the worktrees

**A free `cd`** is the first part, the word `cd` and exactly one argument, with `&&` after it. Its argument is a **whole** path that `path::place` finds to be `Same` or `Below`, seen from the session's directory or from one of its worktrees.

- **Whole paths only.** A relative one goes by `CDPATH` (checked: `CDPATH=/usr; cd lib` ends in `/usr/lib`), and starts wherever the agent's shell was left: Claude's shell keeps its directory between calls, and the request doesn't say so. All captured `cd`s with an argument have a whole path. So `cd src && cargo test` needs a rule for `cd src`.
- `cd`, `cd -`, `cd ~`, `cd /d C:/a`, `cd -P /w`, and `cd a b` have no whole path, or more than one argument, so they need a rule.
- `cd` beside a `|` isn't free. bash forgets it, and zsh and PowerShell may keep it (checked).

**Where the later parts run** (`RunsIn`), after a free `cd DIR`:

| Between the `cd` and the part | Directory |
| --- | --- |
| only `&&` and `\|` | `There(DIR)`: if the `cd` fails, the part doesn't run (checked in bash and PowerShell 7) |
| a `\|\|`, a `;`, or a line break | `Either`: the session's own or `DIR`. Every check has to hold for both |
| anything, with an unknown shell on Windows | `Either`: `cmd` needs `/d` for another drive and may read `/a` as a switch *(not run)*, and then goes on where it was |

When `DIR` is the session's directory and the request names no other, `.directory` stays as it was sent, mostly `null`. So the rule that the editor makes for an exact command (`.directory == null and .cwd == "/w"`) goes on matching its part after `cd /w &&`.

After any other `cd`, `chdir`, `pushd`, `popd`, `Set-Location`, `sl`, `Push-Location`, or `Pop-Location`, after fish's `cdh`, `prevd`, and `nextd`, in `cmd`'s forms too (`cd..`, `cd/d`), after a drive alone (`D:`), and beside one in the same pipe, the directory is `Unknown`. For an `allow` rule a look at `.directory` then has no answer, and `runs` is in doubt where it would be Yes. For a part that is plainly another command it stays No, as it is today for one in another directory. *Missing isn't enough* here either: the editor's own rule for an exact command has `.directory == null`, and would have allowed `cd /etc && make` beside `runs("cd")`. A rule for the `cd` and one that doesn't go by the directory can still allow all of it, as decision 1 of the proposal says.

For a `deny` and an `ask`, a `cd` takes nothing away: each part is tried in the request's own directory too, whatever `RunsIn` says. So `deny runs("rm")` denies `cd /etc && rm x`, where a doubt about the directory would only ask. Where the directory is `Unknown`, each part is tried that way as well, and a look at `.directory` is in doubt: `deny .directory == "/etc"` asks about `cd /etc && make`.

**A command's own directory** (the user, 2027-01-01): `runs` takes a `.directory` for the session's when it is at or below a worktree, by the same test as `cd`: no hidden name below the worktree. Codex names it beside the command, and never writes `cd`. A hidden name below the session's own directory still counts, as today.

**Brindle's own files** are looked for in each part from every directory that any `cd` of the command leads to, one after another (`cd /home && cd u`), whether the `cd` is before the part or after it. That is more than can happen, and needs no order. A `cd` alone goes home, which `own.rs` reads as `~`. One whose argument is no path (`cd -`, `popd`, `pushd` alone, `D:`, `-Path:x`) leads to a place that isn't known. That counts as Brindle's, so a person is asked, unless it is the last part, after which nothing runs. So do more than 64 directories. This closes the gap that `own.rs` names (`cd ~ && rm -r .config`) for every command that can be divided.

**The worktrees.** `brindle-rules` takes them as values: `Facts.worktrees: Vec<String>`. The server reads them.

*What is read*, as files and never by running `git`, whose `config` can name programs:

1. From the session's directory upwards, at most 64 levels, the first `.git`. Whatever it is, nothing above it is looked at.
2. If it is a **directory**, that is the repository's, `C`, and the directory it is in is the main checkout.
3. If it is a **file** with `gitdir: G`, then `G/commondir` names the repository's directory `C`. `G` has to be `C/worktrees/NAME`, and `G/gitdir` has to name that same `.git` file. Else there are no worktrees. The main checkout is the directory of `C` when `C` is called `.git`.
4. `C/HEAD` has to be a file with `ref: refs/…` or a commit's id, as Git asks too. Else `mkdir /home/u/.git` would make `/home/u` a main checkout.
5. For each `C/worktrees/NAME/gitdir`, at most 64: it names `W/.git`, and that has to be a file whose `gitdir:` is `C/worktrees/NAME`. Then `W` counts.

*How it is read.* This is stricter than the first draft, which took two names for one when the disk resolves them to one place:

- **No link is followed**, in any part of a path, the session's own directory included. With links followed, an agent makes `.git/worktrees/x` a link to another repository's real entry. Then that one's two sides name each other, and its worktree counts, with nothing written outside the project. The same goes for a link at `.git`, at `worktrees`, and at `gitdir`.
- **Names are compared as texts**, after `.` and `..` are taken off them, and on Windows without the case of ASCII letters. Since no name on the way may be a link, that is where the disk goes too. What is compared is what was opened, and what the rules get. Nothing can be put between a check and a read.
- **Only files of this user** are read, on Windows or of Administrators, as Git itself asks (`safe.directory`). In a directory that all may write (`/tmp`, `C:\`), somebody else could make a repository around the session's.
- **No other computer is looked at.** A path starts at `/` or at a drive's letter. Looking at a `\\host\share` that the agent wrote would sign in there. `follow_links` refuses a network drive.

Checked with Git 2.53: its files have these forms. It writes real paths with no link in them, also when the worktree is added through a link. With `worktree.useRelativePaths` both are relative, each to its own place.

| Case | What comes of it |
| --- | --- |
| Bare repository | its worktrees count. `C` isn't called `.git`, so there is no main checkout |
| Submodule | its `.git` names `…/modules/sub`, which has no `commondir`, so only the session's directory |
| `--separate-git-dir` | the same |
| Removed, locked, or on a disk that is gone | its `.git` can't be read, so it doesn't count |
| A worktree made in WSL and read from Windows, or the other way | its path isn't one here, so it doesn't count |
| Session in `/w/app`, repository in `/w` | the main checkout is `/w`, so `cd /w` is free. That is the proposal's decision |
| A bare repository that is called `.git` | the directory it is in counts as the main checkout. Only its `config` says that it is bare, and that isn't read |
| The session's directory goes through a link, or a `subst` drive | no worktrees. A person is asked about a `cd` to one |
| Another user's repository | the same |

**Faking one.** The agent can write in its project, and so in the repository's own directory. A directory outside counts only when a file in it, `W/.git`, names the project's entry back. So writes in the project alone make nothing outside it count:

- *An entry* that names `/home/u/other/.git` has nothing that names it back.
- *A `.git` file* in the project that points to a made-up `G`, with `commondir` set to another repository, fails step 3: `G` isn't in that repository's `worktrees`. One that points to another repository's real entry fails too, since that entry names another `.git`.
- *A link or a copy* of another repository's files: a link isn't followed, and the names in a copy, or in a hard link, are the other one's.
- *A worktree that Git forgot*, whose directory is still there with its `.git` file, counts again when its entry is written again. It was the user's, of this repository.

What an agent can still do needs a write outside the project, and so a rule, a person, or the agent's own settings that allow one:

- *Write `W/.git` itself.* It may write in `W` then.
- *Have Git write it.* `git worktree add DIR` does, which is what it is for. **`git worktree repair` does too** (run, Git 2.53): it writes a `.git` file into every directory that an entry names, also one that had none. So an agent that writes an entry for `/home/u/notes`, and then runs that harmless-looking command by a rule such as `runs("git worktree")` or with a person's yes, makes `/home/u/notes` a worktree. Nothing in the files tells it from a real one.

Such a directory gains the agent a `cd` and nothing else: each part that runs there still needs its rule, and Brindle's own files stay a person's. A rule for `git worktree`, or for all of `git`, lets the agent choose where its other rules count, and `docs/permission-rules.md` is to say so (decision 12).

Inside the project an agent can make a directory with a hidden name on the way count, such as `/w/.git/hooks`. It writes there anyway.

The rules themselves look at no disk. So a link that is put *below* a worktree, or in the place of one after it was read, is followed by the `cd`, as `inside` has it, and documented.

**When.** A read starts when a session with at least one `allow` rule starts, is adopted, or is given other rules, and whenever a tool call or a turn ends (`git::ends_work`). A session has one read at a time and at most one more due. The result comes to the reducer as `Input::Worktrees`, and replaces the list.

- *A request never waits for a read.* It is decided by the list there is. With none yet, a `cd` to a worktree needs a rule.
- *A worktree that the agent just made* counts once the read after that tool call is done. That takes milliseconds, and the model's next request takes longer. If it doesn't, a person is asked once.
- *A stuck disk* holds its worker and nothing else. The list stays as it was. A worktree that was removed since is a directory that isn't there, so the `cd` fails.

The worker follows `process R8`: two places of its own in the core, apart from the searches', at most one a session; 250 ms, looked at before each name of a path; 64 levels, 64 worktrees, 4 KiB a file; only regular files, opened by `follow_links` with every link refused; under `catch_unwind`; and never joined. One that is too slow, or fails, keeps the last list, and the log says so once for each session and reason. The log also says when a session's list changed, with how many there are and no path. Two sessions on a dead file server stop the reads of the others, whose lists then go stale, so a person is asked more often. R8 gets a sentence with these bounds.

*Rejected:* reading at the request, which would hold the reducer or the request on a disk. `git worktree list`, which needs a process and trusts the repository's `config`. The git state's reader (`git_reads.rs`), which reads only for a client that watches. Keeping the list in the checkpoint: it is read again in a moment.

### 8. `head`, `tail`, and `wc`

After a `|` only, as the part's first word exactly, with nothing but these:

| Program | Arguments |
| --- | --- |
| `head`, `tail` | `-N`; `-n N`, `-nN`, `-c N`, `-cN`; `--lines=N`, `--bytes=N`; `-q`, `-v`. In the long forms and after `-n` or `-c`, `N` may have a `+` or a `-` before it |
| `wc` | `-l`, `-w`, `-c`, `-m`, `-L`, or several in one (`-lw`); `--lines`, `--words`, `--bytes`, `--chars` |

`N` is 1 to 9 digits. A last `2>&1` is taken. A number alone is **a file's name**: `tail 20` and `wc -l 5` look for files called `20` and `5` (checked), so a bare number counts only right after `-n` or `-c`. Not taken: `tail +5`, which is a file in newer versions; `-f`, `-F`, `--follow`, and `--pid`, which never end; and `--files0-from`, which reads files.

A `head.bat` in the project could be run by `cmd`, which looks in the current directory first. The same is so for the `cargo` of a rule (README, "What isn't protected"), and the part before the `|` always has one. So this gains an agent nothing that the rule hadn't given it. It is added to that text.

### 9. The outcome, the log, and the protocol

A `RuledBy` that is one rule holds an `allow` or a `deny`. `PermissionOutcome::Ruled` isn't in v0.4.0: #373 landed after it. So it may change in place. Yet the additive form costs nothing and lets logs from development builds read on:

```rust
Ruled { option: String, by: RuledBy }
/// One rule, or the two or more that allowed a command's parts.
pub enum RuledBy { One(RuleRef), Parts(AllowedParts) }
```

On the wire it is today's `rule`, and with more than one a list `also` of the rest: `{"option": "a", "rule": {…}, "also": [{…}]}`.

- One rule encodes to the same bytes as today, and the fixture `answered-by-a-rule.json` stays.
- `AllowedParts` has 2 to 32 rules (16 parts in two readings), all with `decision: allow`. Only its constructor makes one, so a denial by several rules can't be written. A decoder that meets one, or more than 32, refuses the event as any malformed one (`railway R5`).
- A client from before this change reads `rule` and ignores `also`. It names the first rule only. That is additive under `process R4` and needs no new version.
- `acp/limits.rs`: `RULE_REF` counts 32 times in the two events that hold an outcome. The fold, `refused()`, the fuzz test, and the dump's word (`rule:allow:tests,git reads`) follow.

`RuleTried::Waits` gains an optional `command`, the text that `.command` is for this request, sent only when it isn't the one in the log. `RuleAllows` gains `parts`: `{"kind": "parts", "each": [{"words": "cargo build", "short": true}]}`. An older client drops a kind that it doesn't know, which it does today.

**Core restart, crash, and upgrade** (`process R1`–`R3`, `R12`): the outcome is in the log and its checkpoint, as today. A checkpoint by an older core has no `also`. The worktrees are in memory only: a new core reads them again when it adopts the session, and asks a person until then. `HeardCalls` is in the checkpoint with the tool's name, so the shell is known after a restart too. When it can't be read, the call is a person's, as today. A crash or a quit of Brindle changes nothing, since the server decides.

### 10. What the line says

`ruled_words` takes `RuledBy`:

- one rule: as today, `Allowed by rule "tests"`;
- several: `Allowed by rules "tests" and "git reads"`, and `Allowed by rules "a", "b", and 3 (global)` with one that has no name.

Each rule stands once, in the order of the parts. `RULES_NAMED` and "and by N more" go, since the user decided that every rule is named. Names are at most 80 characters and come from the user's config, so nothing that the agent sends is in these words.

**The wrap (gap G50, approved 2027-01-01).** A trace line draws its description whole and on one line (`flex_none`, `whitespace_nowrap` in `ui/src/components/trace.rs`), so a long one runs out of a narrow zone. The line gets a second form: a rule's words **always** stand on a line of their own below the title, from the title's left edge, over as many lines as they need. That is so in a wide zone and with a single rule too, so that a line doesn't change its form with the zone's width. The title goes on being cut with an ellipsis, the icon and the chevron stay on the first line, and a summary such as `exit 0` stays beside the title.

### 11. Suggestions

For a joined command:

1. The whole text, as today: `.command == "…"` and where it runs. For Codex, inner.
2. One filter for the parts that need a rule, when `any_arguments` has one for **each**: these, each once, joined with `or`. Two or more with limits on their arguments share one copy of the limit:
   `(runs("cargo build") or runs("cargo test")) and (.command | contains("--") or contains("/") or contains("\\") or contains(".toml") | not)`. Its label: `cargo build and cargo test, with any arguments but long options and paths`.

Each is offered only if `decide` allows the request by that rule alone, as today. This also covers the second reading and the parts after a `|`. When all parts need the same one, it is today's suggestion for a single command.

A `cd` that isn't free, and any program outside today's two lists, leave the first suggestion only. The lists don't grow.

### 12. Warnings and the documents

- `DenyWithRuns` says today that "`cd x && rm …` is asked about and not denied", which isn't true any more. New: "Use `mentions`, or `env rm …` is asked about and not denied". The test of what a warning advises follows.
- New, for an `allow` that reads `.rawInput` and names a command by it: no warning. It matches nothing of a joined command, which is the safe side, and the document says it.
- `NotRuns`, `PartOfACommand`, `AnyDirectory`, and `Everything` stay true, and keep their words.
- `docs/permission-rules.md`: how a joined command is decided, with what isn't divided; `runs` for paths and parts; `mentions` and `\`; `.command`, `.directory`, `.title`, and `.rawInput` for a part; Codex's row in "What each agent sends"; what `==` compares; `head`, `tail`, and `wc`; the worktrees, that a rule for `git worktree` or for all of `git` lets the agent make others (decision 7), and that a shell may keep the directory of a `cd` for later calls; and the limits of 16 parts and 8 KiB. An example: `cargo test 2>&1 | tail -20` with `runs("cargo test")`.
- README, "What isn't protected": two programs that are each allowed may do together what neither does alone (`curl … | sh` with a rule for each), the lists of decision 5 aren't whole, and `head` as above.

## Layers

| Part | Kind | Where |
| --- | --- | --- |
| The division, free parts | pure, shared | `rules/src/parts.rs`, new |
| `Shell`, Codex's wrapper, the join | pure, shared | `rules/src/shell.rs`, new |
| Words with `\`, `runs`, `mentions`, one form for paths | pure, shared | `rules/src/{command, path, run}.rs` |
| The request's texts and parts, own files, `decide`, `suggest`, `lint` | pure, shared | `rules/src/{request, own, decide, suggest, lint}.rs` |
| `RuledBy` | shared, wire | `brindle-transcript` |
| `RuleTried.command`, `RuleAllows::Parts` | wire | `brindle-remote-protocol` |
| Which shell a request has, `Input::Worktrees`, the outcome | pure | `remote-agent/src/acp/reduce/rules.rs` |
| Which worktrees count, over a reader that it is given | pure | `remote-agent/src/server/core/worktrees.rs`, new, as `dirs.rs` is |
| When to read, the worker, the files | shell | `remote-agent/src/server/core/worktree_reads.rs`, new |
| The words of the line, the labels | pure | `src/agent/model/rules.rs`, `src/rule_editor.rs` |
| The wrapped line | component | `ui/src/components/{trace, tool}.rs` |

The rules this rests on: `fcis R1`–`R3` (pure decisions, time and files given in), `types` (closed `Shell`, `Needs`, `RunsIn`, and `RuledBy`), `railway R3` and `R5`, `ports R3` (no new dependency) and `R4` (no new `cfg`: the style of a path comes from the session's directory), `process R4`–`R6`, `R8`, and `R19`. R8 and R19 change in their document, in the commits that need it: R8 by the worker above, and R19's "by a rule that the user wrote" to "by rules", with a joined command and Codex's wrapper in its list of what is one plain thing. Neither is an exception with an end, beyond those that stand.

**Expected failures, and where they show:** a wrapper, a part, a worktree, or a shell that can't be read isn't an error. The request waits for a person, as it does today. A read that fails or takes too long is one line in the server's log for each session and reason. Running out of steps names the rule in the conversation, as today.

## Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The decided line | the trace line, AI Elements' Tool, https://ui.shadcn.com/docs/ai-elements/radix/tool | **gap G50, approved 2027-01-01:** a rule's words stand below the title, always, and wrap |
| An answered request with no call | Confirmation, https://ui.shadcn.com/docs/ai-elements/radix/confirmation | none if its accepted label wraps, which task 6.2 checks |
| The second suggestion | an item of today's Radio Group, https://ui.shadcn.com/docs/components/radio-group | none |

## What the user decided on the design's questions (2027-01-01)

1. **Where a rule's words stand (G50).** Always on their own line below the call's title, also in a wide zone and with a single rule, wrapping over as many lines as they need (decision 10).
2. **A command whose own directory is a worktree.** It counts for `runs`, as `cd WORKTREE && …` does (decision 7).
3. **`"C:\a\b"` in Claude's Bash on Windows.** Taken: in double quotes, before a letter or a digit only (decision 3).

## Risks / Trade-offs

- **[Two parts do together what neither does alone]** → parts that change the shell aren't taken before others, a part after a `|` needs a `runs`, and the document says what is left.
- **[A shell reads a text in a way that nobody tried]** → one strict reading for all, no sign in quotes, a fuzz test against bash and PowerShell (task 2.3), and a security review.
- **[On Linux, codex-acp hides which shell runs a command]** It takes `/any/path/bash -lc` off before it asks, and the model can name that path. So a simple command may already be read by a program the agent wrote. That is so today, and this change neither widens nor closes it. Brindle can't see it from the request.
- **[Claude's `toolName` changes its meaning]** → its names are pinned in `known.rs`, and a wrong one could at most let a `\` into a word.
- **[Claude's shell keeps its directory between calls]** After an allowed `cd /w/sub && ls`, a later `make` may run in `/w/sub`, and its request doesn't say so. So a rule with `.directory == null` and `.cwd == "/w"` holds for the project and its worktrees, and not for `/w` alone. The same was so after a `cd` that a person allowed. `docs/permission-rules.md` says it (decision 12).
- **[fish takes a directory's name for a `cd`]** (run: `fish -c '/usr && pwd'`; bash and zsh don't when they run a text.) A rule would have to allow the directory as a command, as `runs("rm") | not` does. A first word that ends in `/` or `..` leaves the directory `Unknown`. A plain `/usr` can't be told from a program.
- **[A list of worktrees is a moment old]** → what is in it was named by both sides, and a directory that isn't there makes the `cd` fail.
- **[More texts to try cost more steps]** → bounds on the parts and the text, and running out asks a person.

## Migration Plan

Nothing to migrate. Rules stay as they are written, and more requests are decided by them. The change note says that existing rules allow joined commands, and Codex's commands on Windows. Going back to an older build reads the newer logs, and names the first rule only.
