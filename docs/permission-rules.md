# Permission rules

A permission rule answers an agent's permission request for you. This page is
for writing one: the language of a rule's filter, the request that it looks
at, and the limits. Where rules live in the config, and what they don't
protect, are in the [README](../README.md#permission-rules).

The quickest way to write one is **Yes, and always allow in Brindle** on a
request that waits. It opens an editor with suggestions, and says whether your
filter matches that request.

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

A call that a rule decided says so on its line: `Allowed by rule "tests"`, or,
for a rule with no name, its number and list, as `Denied by rule 3 (global)`.
A rule that can't be used is named on the config line, with its line in the
file.

A rule that allows chooses the agent's option to allow once, and one that
denies its option to reject once, never one that lasts. After a `deny`, Claude
goes on working. Codex, Copilot, and Antigravity end their turn, as when you
press Reject.

An `allow` rule matches when its filter gives at least one value and every
value is `true`. A `deny` or an `ask` rule matches when any value is `true`.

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

`runs("cargo test")` is true when the command:

- is **one simple command**: words of letters, digits, and `_ - . / : = , @ +`,
  with spaces between them. A word after the first may be quoted. A last
  `2>&1` is taken. With `;`, `&`, `|`, `<`, `>`, `$`, a backtick, `\`, `*`, a
  line break, or the like, it isn't simple;
- starts with exactly these words. `cargo testify` doesn't;
- runs in the session's directory or below it, or says no directory.

It is for allowing. Don't deny with `runs`: `cd x && rm …` isn't one simple
command, so it is asked about and not denied.

### `mentions`, for denying

`mentions("rm")` is true when the word stands anywhere in the command, however
compound, in any case of letters, with no letter, digit, `_`, or `-` beside
it. It takes one word. A part of a program's options is a poor thing to deny
by: `rm -r -f`, `rm -fr`, and `rm --recursive` are written in many ways.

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
| `.directory` | the directory the command runs in, as the agent wrote it, else `null` |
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
does, and `inside(.cwd)` must not allow `rm -rf ~/x` for that.

### What each agent sends

As Brindle has seen it in each agent's permission requests:

| Asked for | Claude (claude-agent-acp) | Codex (codex-acp) | Copilot | Antigravity |
| --- | --- | --- | --- | --- |
| Command | `rawInput {command, description}` | `{command, cwd}`; on Windows the command is wrapped in `pwsh.exe -Command` | `{command, commands}` | `{CommandLine, WaitMsBeforeAsync, toolSummary}` |
| Edit | `{file_path, …}` | no `rawInput`, only `locations` | `{fileName, diff}` and `locations` | `{Path, Target, Replacement}` or `{Path, Content}`, and `locations` |
| Read | `{file_path}` and `locations` | a shell command, though its kind is `read` | `{path}` and `locations` | `{Path}` and `locations` |
| Fetch | not captured | not captured | not captured | not captured |
| MCP tool | not captured; its calls name it | not captured; `{server, tool, arguments}` | not captured, so `.mcp` is `null` | `{ServerName, ToolName, Arguments}`, with the kind `execute` |
| Plan | `{plan}`, never allowed by a rule | `{plan}`, never allowed by a rule | none | none |

What follows from it:

- Go by `.command`, `.directory`, `.paths`, and `.mcp`, which are the same for
  every agent, more than by `.rawInput`.
- **The model words some of these, so a rule on them proves nothing:**
  `.title`, `.rawInput.description`, and `.rawInput.toolSummary`.
- Only Codex says a command's directory. A filter that goes by it has to say
  what holds without one.

## Examples

Each of these can be an `allow` rule's `when`:

```jq
.command == "cargo test 2>&1 | tail -20" and (.directory == null or .directory == .cwd)
.kind == "read" and inside(.cwd)
.mcp.server == "github" and .mcp.tool == "list_issues"
.kind == "fetch" and (.rawInput.url | startswith("https://docs.rs/"))
.host == "local" and runs("make")
```

In order: one whole command, compound as it is, in the session's directory;
reading a file of the project; one tool of one MCP server (a project's own
configuration can give a server this name); any page of one site; and `make`
on this machine only.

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

## Warnings

Brindle warns of a rule that may do what you didn't mean, in the editor and,
once, on the notice line. A warning stops nothing. It warns of an `allow` that
goes by what the model words, by a command's text where `runs` would do, by
`mentions`, or by `runs` being false; that names a command and no directory;
that tells no requests apart; or that names an MCP server. It warns of a
`deny` or `ask` that goes by `runs` or `inside`, or that fails for some kind
of request.

## Limits

- A list has at most 256 rules and 64 KiB in all.
- A name has at most 80 characters.
- A filter has at most 4 KiB. In it, brackets, pipes, `and`, and `or` come to
  at most 32, and commas, `//`, and comparisons to at most 128.
- All the rules of one request share 200,000 steps of work.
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
