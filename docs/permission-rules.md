# Permission rules

A permission rule answers an agent's permission request for you. This page is
for writing one: the language of a rule's filter, the request that it looks
at, and the limits. Where rules live in the config, and what they don't
protect, are in the [README](../README.md#permission-rules).

The quickest way to write one is **Yes, and always allow in Brindle** on a
request that waits. It opens an editor with suggestions, and says whether your
filter matches that request. For a [joined command](#joined-commands) it
suggests the whole text first. When Brindle has a suggestion for each of its
commands, one rule for all of them comes next, such as
`runs("cargo build") or runs("cargo test")` with the same limits on their
arguments as for one command.

## How a rule decides

A rule has a `decision` (`allow`, `ask`, or `deny`) and a filter, `when`. A
`deny` that matches wins, then an `ask`, then an `allow`. **Everything else is
shown to you, as without rules.** So is every doubt:

- a `deny` or `ask` rule that fails, or that can't tell;
- a list with an error: no rule of either list allows anything until it is
  fixed, and the `deny` and `ask` rules that can be read go on;
- a request that Brindle can't read whole, or that has a field it doesn't
  know;
- one that asks for more than one thing, such as a command with a file change;
- a second request for the same call;
- a plan, a move, or a request that names Brindle's own files;
- a request that doesn't offer exactly one option to allow once (to deny,
  exactly one to reject once).

A call that a rule decided says so below its title: `Allowed by rule "tests"`,
or, for a rule with no name, its number and list, as
`Denied by rule 3 (global)`. When several rules allowed the parts of a joined
command, it names each of them: `Allowed by rules "tests" and "git reads"`.
A rule that can't be used is named on the config line, with its line in the
file.

A rule that allows chooses the agent's option to allow once, and one that
denies its option to reject once, never one that lasts. After a `deny`, Claude
goes on working. Codex, Copilot, and Antigravity end their turn, as when you
press Reject.

An `allow` rule matches when its filter gives at least one value and every
value is `true`. A `deny` or an `ask` rule matches when any value is `true`.

## Joined commands

Agents often join commands, as in `cd /w && cargo test 2>&1 | tail -20`.
Brindle divides such a command and looks at each part. In a session in `/w`,
the one rule `runs("cargo test")` allows each of these:

```sh
cargo test 2>&1 | tail -20
cd /w && cargo test
cd /w/crates/app && cargo test | head -n 5
cargo test -p app && cargo test -p lib
```

With that rule alone, each of these is shown to you:

```sh
cargo test && git push
cargo test | sort
cd /etc && cargo test
cargo test > out.txt
cargo test $(cat names)
cargo test & cargo test
```

- **Each part needs an `allow` rule.** They can be different rules: with
  `runs("git status")` too, `cargo test && git status` is allowed.
- **A `deny` or an `ask` is tried on the whole command and on each part**, and
  one match is enough. `mentions("push")` finds the `git push` above.
- A rule that names the whole text, such as `.command == "make && make test"`,
  allows exactly that command, and needs no rule for its parts.

### What needs no rule

- **A `cd` into the project.** It has to come first, with `&&` after it, and
  name a whole path: the session's directory, a worktree of its Git
  repository, or a directory below one of these. A name on the way that starts
  with a dot (`.git`) needs a rule, and so does `cd src && …`. What follows
  then runs in that directory. Read [what the directory
  decides](#the-directory-decides-what-some-commands-do) before you allow
  `git status`.
- **`head`, `tail`, and `wc` after a `|`**, with options and their numbers
  only, such as `tail -20`. They need a rule to read a file (`tail 20` reads
  one called `20`) or to go on for good (`tail -f`). On Windows they need one
  too, unless Brindle knows that PowerShell or bash runs the command: for
  `head`, `cmd` runs a `head.bat` of the project.

### What isn't divided

A command that Brindle doesn't divide is shown to you, unless a rule names its
whole text. It is divided only when:

- nothing but `&&`, `||`, `|`, `;`, or a line break joins the parts;
- each part is a simple command, as [`runs`](#runs-for-allowing) has it;
- it has at most 16 parts and 8 KiB;
- no part before the last changes what the shell runs next, as `export`,
  `alias`, `source`, and `eval` do, and no part sets a variable, as in
  `PATH=./x cargo test`. Brindle has a list of such commands. No list of them
  can be whole, so be sparing with rules for a shell's own commands.

A command that changes the directory so often that it may run in more than 8
directories is always shown to you.

### What a rule sees of a part

- `.command` is the part. `.directory` is where the part runs, when a `cd`
  that needs no rule went there. After a `cd` to the session's own directory it
  stays as the agent sent it, which is mostly `null`.
- After any other `cd`, `runs` and a test of `.directory` have no answer in an
  `allow` rule. **A rule by the text alone does.** With `runs("cd")` allowed
  too, `.command == "make"` or `.command | startswith("make")` allows
  `cd /tmp/x && make`. Use `runs`, or add a test of `.directory`.
- After a `|`, a rule has to leave the arguments open, since the part also
  reads what comes through the pipe. `runs("python")` allows the end of
  `cat a.py | python`, and `.command == "python"` doesn't.
- An `allow` rule that looks at `.title` or `.rawInput` matches no part. Both
  are about the whole command. A `deny` or an `ask` finds the part in
  `.rawInput.command` too.
- With a `;` or a line break, the rules have to allow the command in two
  readings: as parts, and as one command with more arguments, which `a; b` is
  to `cmd`. `runs` allows both. A rule for a part's exact text mostly doesn't.

## The language

A filter is written in jq's syntax, of which it can use a small part.

| Written | Means |
| --- | --- |
| `.` | the whole request |
| `.a`, `."a"`, `.["a"]`, `.a.b` | a field |
| `.[0]` | an item of a list, counted from 0 |
| `.[]` | each item of a list |
| `a \| b` | `b` of what `a` gives |
| `a, b` | what both give |
| `a // b` | `a`, or `b` where `a` has no value |
| `a and b`, `a or b`, `a \| not` | logic |
| `==`, `!=`, `<`, `<=`, `>`, `>=` | comparisons |
| `"text"`, `12`, `true`, `false`, `null` | values |
| `( … )` | grouping |

Its functions:

| Function | Is |
| --- | --- |
| `any(f)`, `all(f)` | whether `f` holds for any, or for every, item of a list |
| `length` | the length of a list or a text |
| `type` | `"null"`, `"boolean"`, `"number"`, `"string"`, `"array"`, or `"object"` |
| `ascii_downcase` | a text in small letters |
| `startswith("…")`, `endswith("…")`, `contains("…")` | a text's start, its end, or a part of it |
| `runs("…")`, `mentions("…")`, `inside(…)` | Brindle's own, below |

Nothing else of jq is there: no `def`, variables, `reduce`, `range`, `..`,
arithmetic, `test` or another regular expression, `env`, or `import`.

### Where it differs from jq

- `startswith`, `endswith`, and `contains` are `false` for `null`, where jq
  fails.
- **In an `allow` rule, a test of a value that the request doesn't have has no
  answer**, and the rule doesn't match. `.command != "rm"` doesn't allow an
  edit, which has no command. So does `any` or `all` of an empty or missing
  list: jq's `all` of nothing is `true`. Two things are answered, since the
  filter says what it means: `== null` and `!= null`, and `//`.
- `and` and `or` stop once they are settled. `.kind == "execute" and
  (.command | startswith("rm") | not)` is `false` for an edit. But
  `runs("make") or .mcp.server == "github"` has no answer for an MCP tool in
  an `allow` rule: write two rules.

### `runs`, for allowing

`runs("cargo test")` is true when the command, or a part of a joined one:

- is **one simple command**: words of letters, digits, and `_ - . / : = , @ +`,
  with spaces between them. A word after the first may be quoted. A last
  `2>&1` is taken. With `&`, `<`, `>`, `$`, a backtick, `*`, or the like, it
  isn't simple;
- starts with exactly these words. `cargo testify` doesn't;
- runs in the session's directory or below it, in a worktree of its Git
  repository or below one, or says no directory.

On Windows:

- **A `\` is simple only where Brindle knows the shell.** In PowerShell, a word
  after the first may have one, as in `Get-Content C:\w\a.txt`. In Claude's
  `Bash` tool, it may stand in double quotes before a letter or a digit, as in
  `ls "C:\w\tmp"`. Two cases name the shell: Claude's own `Bash` and
  `PowerShell` tools, and Codex's commands in PowerShell 7.
- **Two dividers side by side aren't simple**, as in `//server/share` and
  `a//b`, since Windows may sign in to another computer to read such a path. A
  URL such as `https://example.com` is fine, but not in the middle of a quoted
  text, and not with `file:`.
- `runs` takes `C:\a\b`, `C:/a/b`, and `c:\a\b` for one path, and in Claude's
  `Bash` tool `/c/a/b` too.

It is for allowing. A `deny` with `runs` finds `cd x && rm …`, but only asks
about `env rm …`, since `rm` isn't the first word there.

### `mentions`, for denying

`mentions("rm")` is true when the word stands anywhere in the command, however
compound, in any case of letters, with no letter, digit, `_`, or `-` beside
it. It takes one word. A part of a program's options is a poor thing to deny
by: `rm -r -f`, `rm -fr`, and `rm --recursive` are written in many ways.

A path is found through its directory too: `mentions("config/prod.env")` finds
`cd /w/config && cat prod.env`. Where Brindle can't know the directory, such a
command is shown to you. Either of `/` and `\` finds the other.

### `inside`, for paths

`inside(.cwd)` is true when the request names at least one path, and every
path it names is in that directory. A path with `..`, one that starts with
`~`, and one with a name below the directory that starts with a dot (`.git`,
`.envrc`) isn't. Links aren't followed.

In a doubt, such as some paths in and some out, an `allow` rule doesn't match.
So `inside` isn't for denying a directory. To deny by a directory's name, use
`.paths[] | ascii_downcase | contains("secret")`. To deny what is outside, use
`.paths[0] != null and (inside(.cwd) | not)`.

## The request

A filter looks at one object. Its fields:

| Field | Is |
| --- | --- |
| `.kind` | `execute` when the request names a command, `mcp` for a known MCP tool, else the agent's: `edit`, `read`, `delete`, `move`, `search`, `fetch`, or `other` |
| `.command` | the command's text, else `null` |
| `.directory` | the directory the command runs in, if the agent says it or a `cd` at the start went there, else `null` |
| `.paths` | every path the request names, each once |
| `.locations` | the files it names, as `[{"path": …, "line": …}]` |
| `.mcp` | `{"server": …, "tool": …}` for an MCP tool that the agent names by structure, else `null` |
| `.rawInput` | what the agent sent for the tool, in the agent's own words |
| `.title` | the title, which the model words |
| `.options` | the kinds of the options offered: `allow_once`, `allow_always`, `reject_once`, `reject_always` |
| `.profile` | the profile's name |
| `.cwd` | the session's directory |
| `.host` | `local`, or the remote's name |

For an `allow` rule, `paths` and `locations` are there only for a read, an
edit, or a delete. A command or an MCP tool may name a file beside what it
does, and `inside(.cwd)` must not allow `rm -rf ~/x` for that. So `inside`
allows no search either: go by `.rawInput.path`, with `==`.

`==`, `contains`, `startswith`, and `endswith` compare a text as the agent wrote
it: on Windows, `"C:/w/a"` isn't `"C:\\w\\a"` to them. Only `.directory` and
`.cwd` are tidied. They have no `/` or `\` at the end and none twice in a row,
so write `.directory == "/w/secret"`. **With a `/` at the end, as in
`"/w/secret/"`, that rule never matches.**

### What each agent sends

As Brindle has seen it in each agent's permission requests:

| Asked for | Claude (claude-agent-acp) | Codex (codex-acp) | Copilot | Antigravity |
| --- | --- | --- | --- | --- |
| Command | `rawInput {command, description}` | `{command, cwd}`; on Windows the command is wrapped in `pwsh.exe -Command` | `{command, commands}` | `{CommandLine, WaitMsBeforeAsync, toolSummary}` |
| Edit | `{file_path, …}` | no `rawInput`, only `locations` | `{fileName, diff}` and `locations` | `{Path, Target, Replacement}` or `{Path, Content}`, and `locations` |
| Read | `{file_path}` and `locations` | a shell command, though its kind is `read` | `{path}` and `locations` | `{Path}` and `locations` |
| Search of files | `{pattern, path, glob, output_mode, …}`, with the kind `search` | not captured | not captured | not captured |
| Search of the web | `{query, mode, allowed_domains, blocked_domains}`, with the kind `fetch` | not captured | not captured | not captured |
| Fetch | `{url, prompt, offset}` | not captured | not captured | not captured |
| MCP tool | not captured; its calls name it | not captured; `{server, tool, arguments}` | not captured, so `.mcp` is `null` | `{ServerName, ToolName, Arguments}`, with the kind `execute` |
| Plan | `{plan}`, never allowed by a rule | `{plan}`, never allowed by a rule | none | none |

What follows from it:

- Go by `.command`, `.directory`, `.paths`, and `.mcp`, which are the same for
  every agent, more than by `.rawInput`.
- **The model words some of these, so a rule on them proves nothing:**
  `.title`, `.rawInput.description`, and `.rawInput.toolSummary`.
- Only Codex says a command's directory. Others write a `cd` before it, or
  nothing. A filter that goes by it has to say what holds without one.
- On Windows, Codex wraps every command, as in
  `"C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command 'git status'`. Brindle
  takes that wrapper off, and `.command` is `git status`. What you are shown,
  and `.rawInput.command`, stay whole. A `deny` or an `ask` sees both texts.
  Any other wrapper stays on, so rules for what is in it don't allow it.
- A search of the web is a `fetch` that has a `.rawInput.query` and no
  `.rawInput.url`. **`.kind == "fetch"` alone allows both**, pages and searches.
- A search of files that says no `path` is of the session's directory. When
  that directory holds Brindle's own files, as your home directory does, you
  are asked, whatever your rules say.
- The pattern of Claude's `Grep` is a text to find, and is never taken for a
  path. Any other search's pattern may be one, so you are asked when it goes up
  (`..`), or when a folder in it has a sign other than `*` and `?`, as in
  `{src,lib}/*.rs`. `src/**/*.{ts,tsx}` is fine.
- The fields of a fetch and of both searches are known from Claude. They count
  for any agent that sends the same ones.

## Examples

Each of these can be an `allow` rule's `when`:

```jq
.command == "cargo test 2>&1 | tail -20" and (.directory == null or .directory == .cwd)
.kind == "read" and inside(.cwd)
.mcp.server == "github" and .mcp.tool == "list_issues"
.kind == "fetch" and (.rawInput.url | startswith("https://docs.rs/"))
.kind == "fetch" and .rawInput.query != null
.kind == "search" and .rawInput.path == "/usr/include"
.host == "local" and runs("make")
```

In order: one whole command, compound as it is, in the session's directory;
reading a file of the project; one tool of one MCP server (a project's own
configuration can give a server this name); any page of one site; any search of
the web; any search of the files in one folder; and `make` on this machine only.

Rules that hold back:

```toml
[[agent.rules]]
name = "no rm"
decision = "deny"
when = 'mentions("rm")'

[[agent.rules]]
name = "pushes"
decision = "ask"
when = 'mentions("push")'
```

## Risks to know

The README lists [what rules don't protect](../README.md#permission-rules).
These come with directories and joined commands.

### The directory decides what some commands do

`cargo test` runs the `build.rs` of the directory it is in. `git status` and
`git diff` read the `config` of the repository they are in, and that file can
name a program to run (`core.fsmonitor`).

So these two rules together let an agent run any program:

```jq
.kind == "edit" and inside(.cwd)
runs("git status")
```

The agent writes a folder that is laid out as a Git repository, such as
`/w/evil` with the files `HEAD` and `config` and the folders `objects` and
`refs`. Then it asks for `cd /w/evil && git status`, or Codex names `/w/evil`
as the command's directory. The rules allow it, and Git runs what
`/w/evil/config` names.

**To stop this, tell Git to refuse such folders.** It takes Git 2.38 or newer:

```
git config --global safe.bareRepository explicit
```

- Your own clones and worktrees go on working. Inside a real bare repository,
  Git then needs `--git-dir`, as in `git --git-dir=. log`.
- It is for your user on that machine. Set it on each remote too. A repository
  can't turn it off for itself.
- **It doesn't help where the folder has a `.git` of its own**, be it a folder
  or a file: Git still runs what that repository's `config` names.
  `inside(.cwd)` doesn't let an agent write one, since `.git` starts with a
  dot. Other rules do: one that allows every edit, `runs("cp")`, `runs("mv")`,
  or `runs("git init")`. With `git init --separate-git-dir=store evil`, the
  config is `store/config`, which `inside(.cwd)` lets the agent edit.
- Nor does it help where your project keeps a repository under a name without a
  dot, such as `repo.git`, and a worktree uses it. An agent that may edit
  `repo.git/config` chooses what runs in that worktree.

If you can't rule these out, don't allow `git status`, or don't allow edits.

### Rules that let an agent add a worktree

A worktree of the repository counts as the project for `cd` and `runs`,
wherever it is. An agent that may run one of these can make another directory
count, and your other rules hold there too:

- `git worktree add`, which is what it is for;
- `git worktree repair`, which writes the `.git` file of a worktree that the
  agent made up;
- `git init --separate-git-dir`, which can write the same file.

So think twice about `runs("git worktree")` and `runs("git init")`. A rule
`runs("git")` allows any program anyway, by `git -c`.

### A shell may stay where a `cd` left it

After an allowed `cd /w/sub && ls`, some agents run their next command in
`/w/sub`, and don't say so. So `.directory == null` means that the request
names no directory, and not that the command runs in the session's.

### Two allowed commands can do more together

With a rule for `curl` and one for `sh`, `curl … | sh` is allowed, and runs
what it fetched. Before you allow an interpreter (`sh`, `python`, or `node`),
think of what your other rules let an agent pipe into it.

### A search can read and can tell

- **A search of files shows what the files hold.** `.kind == "search"` alone
  lets an agent read any file you can, such as `~/.ssh/id_ed25519`. Name the
  folder.
- **Name it with `==`.** Links aren't followed: with
  `.rawInput.path | startswith("/w/")`, a link below `/w` leads a search
  elsewhere, to Brindle's own files too. (You are always asked about a search
  in `/proc`, which has links to everything.)
- A folder doesn't bound a search of file *names* (Claude's `Glob`): its
  `pattern` may start with another folder.
- **A query leaves your machine.** The agent words it, so a rule for any search
  of the web lets it send what it has read to the search engine.

## Warnings

Brindle warns of a rule that may do what you didn't mean, in the editor and,
once, on the notice line. A warning stops nothing. It warns of an `allow` that
goes by what the model words, by a command's text where `runs` would do, by
`mentions`, or by `runs` being false; that names a command and no directory;
that tells no requests apart; or that names an MCP server.

It warns too of an `allow` that goes by what a command's text doesn't hold, or
by its length. A joined command is tried part by part, so
`.command | contains("| sh") | not` allows `curl x | sh`: neither part has
`| sh` in it. Name what is allowed with `runs` instead. It warns of a
`deny` or `ask` that goes by `runs` or `inside`, or that fails for some kind
of request.

## Limits

- A list has at most 256 rules and 64 KiB in all.
- A name has at most 80 characters.
- A filter has at most 4 KiB. In it, brackets, pipes, `and`, and `or` come to
  at most 32, and commas, `//`, and comparisons to at most 128.
- All the rules of one request share 200,000 steps of work.
- A joined command has at most 16 parts and 8 KiB, and may run in at most 8
  directories. Past that, it is shown to you.
- A request with more than 64 KiB of text, more than 4,096 values in its
  inputs, or more than 1,000 paths is shown to you.

## When rules apply

Rules are decided on the terminal server, so they go on while Brindle is
closed. A conversation starts with the config's rules. A change of the config
applies at once, to later requests only, and to every conversation, a
detached one too, once Brindle is connected to its server. Each conversation
says that its rules changed.

While a conversation has rules, a `Rules` button stands after the options. It
has a dot while they decide, and its menu says how many there are, pauses
them, and opens the config. While they are paused every request is shown to
you, `deny` or not, until you resume them. (Brindle's own tool, with which an
agent shows you files, is allowed before any rule is looked at. `brindle_tools
= false` in the profile turns it off.) The command palette has Pause
Permission Rules and Resume Permission Rules (the actions `agent_pause_rules`
and `agent_resume_rules`; neither has a default key). On a server from before
the rules, everything is asked, and the button says so.

A session knows its profile by its name. When two agent profiles have one name
and either has rules, no rule allows anything for them, and nothing is allowed
for a profile or a remote that the config doesn't have any more. That holds for
a terminal server that two Brindles with two configs use too, such as a remote
that two machines connect to: when one connects whose config lacks a profile,
the other's detached conversations of it ask about everything until the other
connects again. With a profile of the same name in both, the last one to
connect says the rules.
