## ADDED Requirements

### Requirement: Rules allow a joined command by its parts
When a command is two or more simple commands joined by `&&`, `||`, `|`, `;`, or a line break, `allow` rules SHALL allow it when each part is matched by one of them, or needs none. Different rules MAY allow different parts. A part that no rule allows SHALL leave the whole command to a person.

#### Scenario: Two rules
- **WHEN** the lists allow `runs("cargo test")` and `runs("git status")`, and the agent asks to run `cargo test -p app && git status`
- **THEN** the agent receives the `allow_once` option

#### Scenario: One part isn't allowed
- **WHEN** the list allows `runs("cargo test")`, and the agent asks to run `cargo test && rm -r x`, `cargo test; rm -r x`, `cargo test || rm -r x`, or `cargo test | sh`
- **THEN** the request waits for a person

#### Scenario: Errors with the output, in the middle
- **WHEN** the same list meets `cargo test 2>&1 && cargo test -p app 2>&1`
- **THEN** the agent receives the `allow_once` option

### Requirement: A command is divided strictly
A command SHALL NOT be divided when it has a single `&`, an empty part, a part that isn't simple, a carriage return, a line that ends in a `,`, more than 16 parts, or more than 8 KiB. Nor SHALL it be divided when a part starts with a word of a shell's own language, or sets a variable. Such a command SHALL be allowed only by a rule that names it whole.

#### Scenario: Not divided
- **WHEN** a rule allows `.kind == "execute"`, and the agent asks to run `ls & ls`, `ls && && ls`, `ls |`, `ls |& ls`, `ls > a; ls`, `ls && echo $(id)`, `if ls; then ls; fi`, `time ls | ls`, `PATH=x; ls`, or `ls a,`, a line break, and `ls b`
- **THEN** each request waits for a person

#### Scenario: A sign in quotes
- **WHEN** a rule allows `runs("echo")`, and the agent asks to run `echo "a && b"` or `echo "a" && echo "b; c"`
- **THEN** each request waits for a person

#### Scenario: A carriage return
- **WHEN** a rule allows `runs("ls")`, and the agent asks to run `ls a`, a carriage return, a line break, and `ls b`
- **THEN** the request waits for a person

#### Scenario: One part too many
- **WHEN** a rule allows `runs("ls")`, and the agent asks to run `ls` 17 times, joined by `&&`
- **THEN** the request waits for a person

### Requirement: A part that changes the shell isn't taken before others
A command SHALL NOT be divided when a part before the last starts with a command that changes what the shell runs later, such as `alias`, `export`, `source`, `eval`, or `Set-Alias`, or names one of PowerShell's drives for functions, aliases, or variables.

#### Scenario: Another program of the same name
- **WHEN** the lists allow `runs("export")`, `runs("alias")`, and `runs("cargo test")`, and the agent asks to run `export PATH=./x && cargo test` or `alias cargo=./x; cargo test`
- **THEN** each request waits for a person

#### Scenario: A function written by its drive
- **WHEN** the lists allow `runs("Set-Content")` and `runs("cargo test")`, and the agent asks to run `Set-Content function:cargo x; cargo test`
- **THEN** the request waits for a person

#### Scenario: A variable set by a test
- **WHEN** the lists allow `runs("test")`, `runs("print")`, and `runs("cargo test")`, and the agent asks to run `test -t PATH=3; cargo test` or `print -rv PATH x && cargo test`
- **THEN** each request waits for a person

### Requirement: A command with a semicolon or a line break is allowed in both readings
`cmd` doesn't divide at `;`. When a command has a `;` or a line break, rules SHALL allow it only when they also allow the command that has a space in the place of each, by its own parts.

#### Scenario: Both readings
- **WHEN** a rule allows `runs("pwd")`, another `runs("ls")`, and the agent asks to run `pwd; ls`
- **THEN** the agent receives the `allow_once` option

#### Scenario: Only one reading
- **WHEN** the rules are allow `.command == "pwd"` and allow `runs("ls")`, and the agent asks to run `pwd; ls`, or `pwd`, a line break, and `ls`
- **THEN** each request waits for a person

### Requirement: What a rule sees of a part
For a part, a rule SHALL see the request with the part's text as `command`. An `allow` rule that looks at `title` or `rawInput` there, in whatever way, SHALL NOT match, since both tell of the whole command. All the parts SHALL share the request's limit on work.

#### Scenario: A rule about the raw input
- **WHEN** the rule allow `.rawInput.command | startswith("cargo test")` or allow `.title | startswith("cargo test")` meets `cargo test && rm -r x`
- **THEN** the request waits for a person

#### Scenario: A rule about what the raw input doesn't say
- **WHEN** the rule allow `runs("make") and .rawInput.run_in_background == null` meets `make a && make b` in a request whose raw input has that field
- **THEN** the request waits for a person

#### Scenario: A test turned round
- **WHEN** the rule allow `runs("rm") | not` meets `ls && rm x`, `ls | env rm x`, or `ls && /bin/rm x`
- **THEN** the request waits for a person

#### Scenario: Too many steps
- **WHEN** the rules of a session reach the limit on work in a `deny` rule at the last part of a joined command that they would allow
- **THEN** the request waits for a person, and the log names that rule

### Requirement: A part that reads a pipe needs a rule with open arguments
A rule SHALL allow a part after a `|` only when it would allow the part with another argument too, since what the part reads isn't in its text.

#### Scenario: A program piped to an interpreter
- **WHEN** the rules are allow `runs("cat")` and allow `.command == "python"` or `.command == "python" or .command == "node"`, and the agent asks to run `cat a.py | python`
- **THEN** the request waits for a person

#### Scenario: Open arguments
- **WHEN** the rules are allow `runs("cat")` and allow `runs("sort")`, and the agent asks to run `cat a | sort -r`
- **THEN** the agent receives the `allow_once` option

### Requirement: Deny and ask rules look at each part
A `deny` and an `ask` rule SHALL be tried on the whole text of a command and on each of its parts, and one match SHALL be enough. On the whole text of a divided command, `runs` SHALL be `true` when it is for any part, `false` when every part is plainly another command, and in doubt otherwise. In a command that isn't divided it SHALL be in doubt.

#### Scenario: A denied part
- **WHEN** the lists hold deny `runs("git push")` and allow `.kind == "execute"`, and the agent asks to run `cd x && git push origin`
- **THEN** the agent receives the `reject_once` option

#### Scenario: Parts that are plainly others
- **WHEN** the lists hold deny `runs("git push")` and allow `runs("cargo test")` and `runs("git status")`, and the agent asks to run `cargo test && git status`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A rule about the whole and a part
- **WHEN** the lists hold deny `(.command | contains("cd /etc")) and runs("rm")` and allow `.kind == "execute"`, and the agent asks to run `cd /etc && rm x`
- **THEN** the agent receives the `reject_once` option

#### Scenario: Not divided
- **WHEN** the lists hold deny `runs("git push")` and allow `.command == "ls & git push"`, and the agent asks to run exactly that
- **THEN** the request waits for a person

### Requirement: Deny and ask rules find a part wherever they look
A `deny` and an `ask` rule that is tried on a part SHALL see the part as the command in `rawInput` too, and the directory that the part runs in as the one there. A look at the part's `title`, or at a directory that isn't known, SHALL be in doubt.

#### Scenario: A denied part by the raw input
- **WHEN** the lists hold deny `.rawInput.command | startswith("rm")` and allow `.kind == "execute"`, and the agent asks to run `ls && rm x`
- **THEN** the agent receives the `reject_once` option

#### Scenario: A rule about the title
- **WHEN** the lists hold deny `.title | startswith("rm")` and allow `.kind == "execute"`, and the agent asks to run `ls && rm x` with the title `ls && rm x`
- **THEN** the request waits for a person

### Requirement: A change to a directory of the project needs no rule
A command that starts with `cd DIR &&` SHALL need no rule for the `cd` when `DIR` is a whole path that is plainly the session's directory or a worktree of its Git repository, the main checkout included, or below one with no hidden name on the way. Any other change of the directory SHALL need a rule. Links SHALL NOT be followed.

#### Scenario: The project and a worktree
- **WHEN** a session in `/w` has the worktrees `/v/fix` and `/w/.claude/worktrees/a`, a rule allows `runs("make")`, and the agent asks to run `cd /w && make`, `cd /w/src && make`, `cd /v/fix && make`, or `cd "/w/.claude/worktrees/a/src" && make`
- **THEN** each time the agent receives the `allow_once` option

#### Scenario: Another place
- **WHEN** the same rule meets `cd /etc && make`, `cd /w/../v && make`, `cd /w/.git && make`, `cd /w2 && make`, `cd src && make`, `cd - && make`, `cd && make`, `cd -P /w && make`, or `cd /w /v && make`
- **THEN** each request waits for a person

#### Scenario: No part after it on success
- **WHEN** the same rule meets `cd /w; make`, `cd /w || make`, or `cd /w | make`
- **THEN** each request waits for a person

#### Scenario: A second change
- **WHEN** the same rule meets `cd /w && cd /v/fix && make`
- **THEN** the request waits for a person

#### Scenario: A folder that is a repository itself
- **WHEN** a session in `/w` has the rule allow `runs("git status")`, and the agent asks to run `cd /w/evil && git status`, where `/w/evil` is laid out as a Git repository
- **THEN** the agent receives the `allow_once` option, and `docs/permission-rules.md` says what such a repository can run and how Git refuses it

### Requirement: Where the parts after a change of the directory run
After such a `cd`, the parts SHALL be taken to run in `DIR`, and `runs` SHALL take it as the session's. Where a later part may also run when the `cd` failed, or in a shell that isn't known on Windows, rules SHALL allow it only when they do for both directories. For a `deny` and an `ask` rule, each part SHALL count as run in the request's own directory too.

#### Scenario: A rule about a directory
- **WHEN** a session in `/w` has the worktree `/v/fix`, and the rule allow `.command == "make" and .directory == "/v/fix"` meets `cd /v/fix && make`, and then `cd /v/fix && ls || make` with `runs("ls")` allowed too
- **THEN** the first is allowed, and the second waits for a person

#### Scenario: A rule for an exact command
- **WHEN** a session in `/w` has the rule allow `.command == "make" and .directory == null and .cwd == "/w"`, and the agent asks to run `cd /w && make`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A denied command in another directory
- **WHEN** the lists hold deny `runs("rm")` and allow `.kind == "execute"`, and the agent asks to run `cd /etc && rm x`
- **THEN** the agent receives the `reject_once` option

### Requirement: A directory has one plain form for rules
`directory` and `cwd` SHALL reach a rule with no divider at the end and none twice in a row, but for the ones that a root and a share's name need, whether a `cd` or the request names the directory. `rawInput` SHALL stay as the agent sent it.

#### Scenario: A denied directory in another form
- **WHEN** the lists hold deny `.directory == "/w/secret"` and allow `.kind == "execute"`, and the agent asks to run `cd /w/secret/ && ls`, `cd /w//secret && ls`, or `ls` in the directory `/w/secret/`
- **THEN** each time the agent receives the `reject_once` option

### Requirement: Deny and ask rules find a path through its directory
For a `deny` and an `ask` rule, `mentions` with a path SHALL also be `true` when a relative path in a simple command or a part, seen from the directory that it runs in, holds that path and reaches into it. Where that directory isn't known, it SHALL be in doubt only when an end of the rule's path is how the relative path starts. An `allow` rule SHALL get no answer in either case.

#### Scenario: A path divided by a change of the directory
- **WHEN** the lists hold deny `mentions("config/prod.env")` and allow `.kind == "execute"`, and the agent asks to run `cd /w/config && cat prod.env`, or `cat ./prod.env` in the directory `/w/config`
- **THEN** each time the agent receives the `reject_once` option

#### Scenario: Another file there
- **WHEN** the same rules meet `cd /w/config && cat dev.env`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A directory that isn't known
- **WHEN** the same rules meet `cd a && cat prod.env`, and then `cd a && git status`
- **THEN** the first waits for a person, and the second is allowed

### Requirement: Brindle's own files are looked for from each directory
No rule SHALL allow a joined command when a part of it, seen from any directory that the command may go to, may touch Brindle's own files. For this check, a path that stands alone as a part SHALL count as a change of the directory. A command that may go to more than 8 directories SHALL wait for a person.

#### Scenario: A path alone
- **WHEN** a rule allows `.kind == "execute"`, and the agent asks to run `/home/u/.config/a && rm -r ../brindle`, where Brindle's config is in `/home/u/.config/brindle`
- **THEN** the request waits for a person

#### Scenario: A script before another part
- **WHEN** the rules are allow `runs("./check.sh")` and allow `runs("make")`, and the agent asks to run `./check.sh && make`
- **THEN** the agent receives the `allow_once` option

#### Scenario: Too many directories
- **WHEN** a rule allows `.kind == "execute"`, and the agent asks to run `cd a && cd b && cd c && cd d && ls`
- **THEN** the request waits for a person

### Requirement: Parts after another change of the directory
After any other change of the directory, an `allow` rule that looks at `directory` in whatever way SHALL NOT match a part. `runs` SHALL be in doubt for a part that it would be `true` for in the session's directory.

#### Scenario: Another directory by a rule
- **WHEN** the rules are allow `runs("cd")` and allow `runs("make")`, and the agent asks to run `cd /etc && make`
- **THEN** the request waits for a person

#### Scenario: Another directory and a rule for an exact command
- **WHEN** a session in `/w` has the rules allow `runs("cd")` and allow `.command == "make" and .directory == null and .cwd == "/w"`, and the agent asks to run `cd /etc && make`
- **THEN** the request waits for a person

### Requirement: Cutting a command's output needs no rule
`head`, `tail`, and `wc` after a `|` SHALL need no rule when their arguments are only options that they are known to take, and the numbers of these. With any other argument, in another place, or in a shell that isn't known on Windows, they SHALL need a rule as any command does.

#### Scenario: Cut output
- **WHEN** a rule allows `runs("cargo test")`, and the agent asks to run `cargo test 2>&1 | tail -20`, `cargo test | head -n 5`, `cargo test | tail -n +3 | wc -l`, or `cargo test | tail --lines=5`
- **THEN** each time the agent receives the `allow_once` option

#### Scenario: A file, or no end
- **WHEN** the same rule meets `cargo test | tail 20`, `cargo test | wc -l 5`, `cargo test | head -n 5 a`, `cargo test | tail -f`, `cargo test | wc --files0-from=a`, `cargo test | /tmp/tail -5`, or `cargo test; tail -5`
- **THEN** each request waits for a person

#### Scenario: A shell that isn't known on Windows
- **WHEN** the same rule meets `cargo test | head -5` on Windows, from an agent whose shell isn't known, and then from Claude's `Bash` tool
- **THEN** the first waits for a person, and the second is allowed

### Requirement: The shell of a command is known only by the agent's program
The server SHALL take a command for PowerShell's or bash's only by what the agent's own program writes: Codex's wrapper, or the tool that Claude names in the call before the request. It SHALL NOT go by the command's text, its title, or the host. In every other case the shell SHALL be unknown.

#### Scenario: No call before the request
- **WHEN** Claude on Windows asks to run `Get-Content C:\w\a.txt` with no tool call before it, and a rule allows `runs("Get-Content")`
- **THEN** the request waits for a person

#### Scenario: A title that names a shell
- **WHEN** a request of Copilot's has the title `PowerShell` and the command `Get-Content C:\w\a.txt`, and a rule allows `runs("Get-Content")`
- **THEN** the request waits for a person

#### Scenario: Two names
- **WHEN** Claude's call names the tool `Bash` and an update of it `PowerShell`, and it then asks for the call
- **THEN** the request waits for a person, whatever the rules

### Requirement: Codex's command on Windows is read without its wrapper
When Codex asks on Windows to run PowerShell 7 at its installed path with exactly `-Command` and one text, with or without `-NoProfile` before it, and that text can be read back in exactly one way, a rule SHALL see it as `command`. With any other program, path, switch, or quoting, the command SHALL stay as it was sent.

#### Scenario: One command
- **WHEN** a rule allows `runs("Get-Content")`, and Codex asks to run `"C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command 'Get-Content -Raw notes.txt'`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A joined command
- **WHEN** rules allow `runs("Get-ChildItem")` and `runs("Select-Object")`, and Codex asks in that wrapper to run `Get-ChildItem -Force | Select-Object Name,Mode`
- **THEN** the agent receives the `allow_once` option

#### Scenario: Another program of that name
- **WHEN** the program is `C:\w\pwsh.exe`, `pwsh.exe`, or `C:\Program Files\PowerShell\7\..\x\pwsh.exe`, and a rule allows `runs("Get-Content")`
- **THEN** the request waits for a person

#### Scenario: Other switches
- **WHEN** the switches are `-EncodedCommand`, `-File`, `-ExecutionPolicy Bypass -Command`, `-Command -NoProfile`, or `-c`, or the text is `-`, or a word follows the text
- **THEN** the request waits for a person

#### Scenario: Another way of quoting
- **WHEN** the wrapper's text is quoted in a way that Codex doesn't write, such as `-Command Get-Content\ notes.txt`
- **THEN** the request waits for a person

#### Scenario: Another agent
- **WHEN** Copilot asks to run the same text as Codex did
- **THEN** the request waits for a person

### Requirement: A wrapped command is matched as it was sent too
An `allow` rule that compares the whole text of a wrapped command as the agent sent it SHALL go on allowing it. A `deny` and an `ask` rule SHALL see both that text and the command in it. An `allow` rule that goes by the command in the wrapper SHALL NOT see `title` or `rawInput`. What the log keeps and what a person is shown SHALL be the text as it was sent.

#### Scenario: A rule from before
- **WHEN** a rule allows `.command ==` the whole text of a wrapped command, and Codex sends exactly that
- **THEN** the agent receives the `allow_once` option

#### Scenario: Denied by either text
- **WHEN** the lists hold allow `.kind == "execute"` and deny `runs("git push")` or deny `mentions("pwsh.exe")`, and Codex asks in its wrapper to run `git push`
- **THEN** with either `deny` rule the agent receives the `reject_once` option

#### Scenario: Brindle's own files in a wrapper
- **WHEN** a rule's filter is `true`, and Codex asks in its wrapper to run `cmd /c del .config/brindle/config.toml` in the home that holds Brindle's config
- **THEN** the request waits for a person

### Requirement: A backslash in a simple command on Windows
When PowerShell is known to run a command on Windows, a word after the first MAY have `\` in it, but not beside another `\` or a `/`, nor at the end of its quotes. When bash is known to run it on Windows, a word after the first that is in double quotes MAY have a `\` right before an ASCII letter or digit, and nowhere else. In every other case a command with a `\` SHALL NOT count as simple.

#### Scenario: A backslash in PowerShell
- **WHEN** Claude's `PowerShell` tool on Windows runs `Get-Content -LiteralPath 'C:\a b\c.txt'`, and a rule allows `runs("Get-Content")`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A backslash in bash's double quotes
- **WHEN** Claude's `Bash` tool on Windows runs `ls -la "C:\w\tmp"`, and a rule allows `runs("ls")`
- **THEN** the agent receives the `allow_once` option

#### Scenario: Another backslash in bash
- **WHEN** a rule allows `.kind == "execute"`, and the same tool runs `ls 'C:\w'`, `ls "C:\w\"`, `ls "C:\.git"`, `ls "\\server\a"`, or `ls "a\$b"`, or runs `ls "C:\w\tmp"` on Linux
- **THEN** each request waits for a person

#### Scenario: A program behind a backslash
- **WHEN** a rule allows `runs("rm") | not`, and Claude on Windows asks to run `env "C:\bin\rm.exe" x` with its `Bash` tool, or `env C:\bin\rm.exe x` with its `PowerShell` tool
- **THEN** each request waits for a person

#### Scenario: A backslash that isn't taken
- **WHEN** a rule allows `.kind == "execute"`, and a command is `type C:\a` from a shell that isn't known, `cat C:\a` from Claude's `Bash` tool, or from its `PowerShell` tool `x "C:\a b\" c`, `x \\server\share`, or `.\x a`
- **THEN** each request waits for a person

### Requirement: A word that may name another computer on Windows
On a Windows host, a command SHALL NOT count as simple when a word of it has two dividers side by side, in any mix of `/` and `\`, whichever shell runs it. Only the `//` right after a URL's scheme SHALL be let through, where the scheme has two letters or more, isn't `file`, and starts the word or follows a `=`. On another host `//` SHALL change nothing.

#### Scenario: Another computer's share
- **WHEN** a rule allows `.kind == "execute"`, and an agent on Windows asks to run `Get-Content //evil/share/x`, `Get-Content -Path://evil/share/x`, or `curl file://evil/share/x`
- **THEN** each request waits for a person

#### Scenario: A URL
- **WHEN** a rule allows `runs("curl")`, and the same agent asks to run `curl https://example.com/a` or `curl --url=https://example.com/a`
- **THEN** each time the agent receives the `allow_once` option

#### Scenario: Two dividers on Linux
- **WHEN** a rule allows `runs("cat")`, and an agent on Linux asks to run `cat //w/a`
- **THEN** the agent receives the `allow_once` option

### Requirement: Paths are compared in one form
On a Windows host, `runs`, `inside`, and a `cd` SHALL take `C:\a\b`, `C:/a/b`, and `c:\a\b` for one place, and `/c/a/b` for the same place only in a command that bash is known to run. Any other path with no drive SHALL be in doubt. On another host `/c/a/b` SHALL be an ordinary directory. What runs, what the log keeps, and what is shown SHALL stay as the agent sent them.

#### Scenario: Git Bash's form
- **WHEN** a Claude session in `C:\w` has the rule allow `runs("python -m unittest")`, and its `Bash` tool asks to run `cd /c/w && python -m unittest 2>&1`
- **THEN** the agent receives the `allow_once` option

#### Scenario: The same text in another shell
- **WHEN** the same command comes from Claude's `PowerShell` tool, or from an agent whose shell isn't known
- **THEN** the request waits for a person

#### Scenario: WSL's and Git Bash's own places
- **WHEN** the same session's `Bash` tool asks to run `cd /mnt/c/w && python -m unittest` or `cd /tmp && python -m unittest`
- **THEN** each request waits for a person

#### Scenario: On Linux
- **WHEN** a session in `/w` on Linux has the rule allow `runs("make")`, and the agent asks to run `cd /c/w && make`
- **THEN** the request waits for a person

#### Scenario: The words of a rule
- **WHEN** a session in `C:\w` has the rule allow `runs("python scripts/a.py")`, and Claude's `PowerShell` tool asks to run `python scripts\a.py -v`
- **THEN** the agent receives the `allow_once` option

### Requirement: Comparisons of text stay as written
`==`, `!=`, `contains`, `startswith`, and `endswith` SHALL compare a text as the agent sent it, with no other form of a path, but for the dividers of a directory. `mentions` SHALL look for its word with either divider, and in an `allow` rule SHALL be in doubt when the two looks differ. For a `deny` and an `ask` rule, no form of a path SHALL take away a match that the text as written has.

#### Scenario: Two ways to write a file
- **WHEN** a session in `C:\w` has the rule allow `.paths[] == "C:/w/a"`, and the agent asks to edit `C:\w\a`
- **THEN** the request waits for a person

#### Scenario: A denied place by its other divider
- **WHEN** the lists hold deny `mentions("src/secret")` and allow `runs("Get-Content")`, and Claude's `PowerShell` tool asks to run `Get-Content src\secret`
- **THEN** the agent receives the `reject_once` option

## MODIFIED Requirements

### Requirement: No rule allows a compound command it doesn't name whole
No rule SHALL allow a request to run anything but one simple command, unless the rule compares the command's whole text, or the command is divided and every part of it is allowed.

#### Scenario: A compound command
- **WHEN** the rule allow `.command | startswith("cargo test")` meets the command `cargo test && rm -rf ~`
- **THEN** the request waits for a person

#### Scenario: A compound command named whole
- **WHEN** the rule allow `.command == "cargo test 2>&1 | tail -20"` meets exactly that command
- **THEN** the agent receives the `allow_once` option

#### Scenario: A compound command that can't be divided
- **WHEN** the rule allow `runs("cargo test")` meets `cargo test > out.txt` or `cargo test & cargo test`
- **THEN** the request waits for a person

### Requirement: Functions that look at a command
A rule's filter SHALL be able to use `runs("WORDS")`, `true` only for one simple command, or for a part of a joined one, whose first words are exactly those, run in the session's directory or below it, or in a worktree of its Git repository or below one with no hidden name on the way, and `mentions("WORD")`, `true` for a command in which that word stands anywhere. `runs` SHALL be refused with a text that no simple command starts with, and `mentions` with anything but one word.

#### Scenario: Whole words
- **WHEN** the filter is `runs("cargo test")`
- **THEN** it is `true` for `cargo test -p app` and for `cargo test 2>&1`, and not for `cargo testify` and `cargo test $(id)`

#### Scenario: Another directory
- **WHEN** a session in `/w` asks to run `cargo test` in `/tmp/x`
- **THEN** `runs("cargo test")` isn't `true`

#### Scenario: A worktree named beside the command
- **WHEN** a session in `/w` has the worktree `/v/fix`, a rule allows `runs("cargo test")`, and Codex asks to run `cargo test` with the directory `/v/fix`, `/v/fix/src`, `/v/fix/.git`, or `/v/fix2`
- **THEN** the first two are allowed, and the last two wait for a person

#### Scenario: Hidden in a compound command
- **WHEN** the command is `cd /tmp && rm -rf $x`
- **THEN** `mentions("rm")` is `true` and `runs("rm")` isn't

#### Scenario: A word that starts with a sign
- **WHEN** the command is `tar -C/etc -x`
- **THEN** `mentions("/etc")` is `true`, and it is `false` for `cat /etcetera`

### Requirement: What a simple command is
A command SHALL count as simple only when it is words of ASCII letters, digits, and `_-./:=,@+`, divided by spaces, with at most a final `2>&1`. A word after the first MAY be quoted whole, and then have spaces in it. On Windows, a word MAY also have a `\` where PowerShell or bash is known to read it as it is written, and SHALL NOT have what may name another computer. A command that some shell could read in another way SHALL NOT count as simple.

#### Scenario: A quoted argument
- **WHEN** the command is `git commit -m "fix a b"`
- **THEN** it is simple, and `runs("git commit")` is `true`

#### Scenario: A line break or a character outside ASCII
- **WHEN** the command is `cargo test` followed by a line break and `ls`, or holds a no-break space
- **THEN** it isn't simple

### Requirement: The log says which rule decided
A request that rules decided SHALL be added to the log with its answer, which names each rule that took part by its list, its number, and its name when it has one, and which SHALL NOT read as a person's choice. A denial SHALL name one rule. The request SHALL never be shown as waiting, mark the session blocked, or notify, in any conversation.

#### Scenario: A client that attaches later
- **WHEN** a rule allowed a request in a detached session, and a client attaches
- **THEN** the replay holds the request, already answered, with the rule's list and name

#### Scenario: A subagent's request
- **WHEN** a rule allows a request that a subagent makes
- **THEN** no client is told of a waiting request, and the subagent's log holds the request with the rule

#### Scenario: Several rules
- **WHEN** the rules `tests` and `git reads` allowed the parts of `cargo test && git status && cargo test -p app`
- **THEN** the log's answer names `tests` and then `git reads`, each once

#### Scenario: A log from before
- **WHEN** a log holds a request that one rule answered, written before several could be named
- **THEN** it reads as answered by that rule
