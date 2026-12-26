# Design

## Context

See proposal.md for why, and for the user's twelve decisions of 2026-12-08, cited here as "proposal decision N". This design sits on `agents-remote-control` (PR #370), whose shape it follows: a state of the session on the server, a client message, and a status button in the prompt input's footer. What it rests on, checked on main at 5d2b3424 and that branch:

- **The reducer already answers one kind of request by itself.** `Step::own_permission` (`acp/reduce/own_calls.rs`, `agents-mcp-server` decision 8) allows a call of Brindle's own `send_files`, from the request before any of it is cut. It adds the entry with its answer, so no copy of the log shows it waiting, and records `AllowedByBrindle`, never a person's `Selected`. Rules use the same place and the same order.
- **`process R19` forbids the rest:** the core "MUST NOT answer a `session/request_permission` … on its own", with that one exception. This change needs a second one, written into R19.
- **The config is `config.toml`** (the proposal said `settings.toml`). One that can't be read is replaced whole by the defaults, profiles included.
- **Protocol 4, the transcript, and the checkpoint are amended in place**, by the user's standing decision as their only consumer. So the "new negotiated version" of proposal decision 2b is a field of `WELCOME`, as for `remote`.

### What a request really says

From every permission request in `remote-agent/tests/fixtures/acp/`:

| Asked for | Claude (claude-agent-acp) | Codex (codex-acp) | Copilot | Antigravity |
| --- | --- | --- | --- | --- |
| Command | `rawInput {command, description}`; no `kind` in the request, the call's is `execute` | `{command, cwd}`; on Windows the request's command is wrapped (`"…pwsh.exe" -Command '…'`) and the call's isn't | `{command, commands}`; the call's `description`, `mode`, and `initial_wait` are left out | `{CommandLine, WaitMsBeforeAsync, toolSummary}` |
| Edit | `{file_path, …}`; the newer adapter leaves out the texts and `locations` | **no `rawInput`**, only `locations`, titled `Editing files` | `{fileName, diff}` and `locations`; the call's input is a patch text | `{Path, Target, Replacement}` or `{Path, Content}`, `locations`, a diff |
| Read | `{file_path}` and `locations` | **a shell command** whose call has the kind `read` | `{path}`, `locations`, titled `Access paths outside trusted directories` | `{Path}` and `locations` |
| Fetch | not captured | not captured | not captured | not captured |
| MCP tool | no request captured; its calls name it in `_meta` (`v1/mcp.rs`) | no request captured; `{server, tool, arguments}` | not captured, and how it names one isn't known | kind `execute`, `{ServerName, ToolName, Arguments}` |
| Plan | `switch_mode`, `{plan}`; its `allow_always` options turn asking off | `switch_mode`, `{plan}` | none | none |
| `allow_once`, `reject_once` | one of each | one of each | one of each | one of each |

What follows from it:
- **The model words these freely, so a rule on them proves nothing:** `title`, AIR's title and description, `rawInput.description`, `toolSummary`, and an MCP tool's arguments as text. An option's name is the agent program's, and may quote the model.
- **`kind` isn't proof either.** Codex calls a PowerShell command `read`, and Antigravity calls an MCP tool `execute`. A rule "allow reads" would run commands.
- **A request can leave out what its call said** (Copilot always does; `agents-permission-earlier-input`), so a field that changes what runs may be on the call alone.
- **A deny ends the turn for three of the four.** After `reject_once` the captures show Claude going on, and Codex (`cancelled`), Copilot, and Antigravity (`end_turn`) stopping. ACP has no way to give a reason.

## Goals / Non-Goals

**Goals:**
- A rule the user wrote answers a request with nobody there, and the log says which.
- Whatever fails, is missing, or isn't understood ends with the person, never with an allow.
- The rule that is easy to write is one that is safe.

**Non-Goals:**
- A sandbox. A rule decides whether Brindle answers. It doesn't limit what an allowed program does ("What isn't protected").
- Rules for questions, plans, logins, or an agent's own allow-lists.
- Every program jq can express (decision 1).

## Decisions

### 1. The matcher: jq's syntax, read by jaq's parser, run by a small evaluator of ours

**`jaq` can't be run inside the server.** Measured on 2026-12-25 with jaq-core 3.1.2, jaq-std 3.0.4, and jaq-json 2.0.3, under a 1 GiB and 3 s limit set by the kernel:

| Filter | What happened |
| --- | --- |
| `def f: f; f`, `last(repeat(1))`, `range(1e12) \| empty` | ran until killed, giving nothing |
| `reduce range(64) as $x (9; . * .)` | ran until killed, in one multiplication |
| `[range(1e12)]`, `"x" \| until(length > 1e10; . + .)` | `memory allocation failed`: the process aborts |
| `def f: [f]; f`, `def f: 1 + f; f` | `stack overflow`: the process aborts |
| `"a" * 1000000000 \| length` | 1 GB taken and an answer in 0.46 s |
| `halt` | the process exits |
| `import "/etc/passwd" as $d; $d` | a panic in `filter.rs`, on an `unwrap` |

- Counting outputs stops none of these, and a deadline that the reducer checks is never reached. The interpreter has no step hook, and a thread can't be killed.
- An abort isn't a panic: `catch_unwind` doesn't hold it, so it ends the core, and with it the handling of every session. The next core reads the same request from the holder's tail and dies again (`process R2`, `R3`).

So the budget of proposal decision 8 can't be held around jaq's interpreter. What can be kept is the language:

- **`brindle-rules`** (`rules/`), a new pure shared crate, since both sides need it: Brindle to check the config and try a rule in the editor, the server to decide. It alone names `jaq-core`, with `default-features = false`, for its lexer and parser only.
- **Before the parser runs**, one pass over the text refuses more than 4 KiB, a `\(` in a string, and more than 32 in all of `(`, `[`, `{`, `|`, prefix `-`, and jq's keywords. The parser recurses, and 1 KiB of brackets overflows a 1 MiB stack, which is what Windows gives a main thread.
- **The parsed tree becomes a closed `Filter`** or is refused with the place and the word: `` `def` isn't something a rule can use ``. It holds:
  - literals, `.a.b`, `.[0]`, `.[]`, `|`, `,`, `//`, `and`, `or`, `not`, `==`, `!=`, `<`, `<=`, `>`, `>=`;
  - `any(f)`, `all(f)`, `length`, `type`, `startswith("…")`, `endswith("…")`, `contains("…")` for a text in a text, `ascii_downcase`;
  - Brindle's own `runs("…")`, `mentions("…")`, and `inside(…)` (decision 4).
  
  Left out: `def`, variables, `reduce`, `foreach`, `range`, `..`, `recurse`, arithmetic, objects, assignment, `try`, `?`, `test`, `env`, `$ENV`, `input`, `now`, `debug`, `halt`, `import`, and formats. Nothing in it recurses, loops, reads the outside, or makes a text longer than one it was given.
- **The evaluator counts steps**: one for each node, each list item, and each 64 bytes of a text looked at. **200,000 steps are for one request, all its rules together**, which is about 2 ms measured, never the wall clock (`fcis R2`). A budget for each rule would let 512 rules take 117 ms over a list of 5,000.
- **Differences from jq**, documented: `null` in `startswith`, `endswith`, and `contains` is `false` in place of an error, so a deny rule about commands doesn't fail on every edit.
- **An `allow` rule is run in a strict mode** (`Mode::Strict`, 2026-12-26). There, a test of a value that the request doesn't have fails the rule: `startswith`, `endswith`, `contains`, `runs`, and `mentions` on `null`, and `==` or `!=` with a missing value on either side. A failed `allow` is no match, so the person is asked. Else `.command | startswith("rm") | not` and `.command != "rm"` would allow every edit, since an edit has no command.
  - It holds whatever the other side of `==` or `!=` is, not for a text alone. That is the simpler rule, and `.rawInput.force != true` and `.command == .directory` have the same gap.
  - A `null` that the filter writes is a question about the missing value, and is answered: `.command == null`.
  - `and`, `or`, `any`, and `all` still stop where they are settled, so `.kind == "execute" and (.command | startswith("rm") | not)` is `false` for an edit, not a failure. But `runs("make") or .mcp.server == "github"` fails for an MCP tool. Two rules say that, or `.kind == "mcp"` before it.
  - `inside` has no answer there for a request with no path, and for one whose paths are in doubt (decision 4).
  - `any` and `all` have none there for a list with nothing in it, or that is missing. In jq, `all` of an empty list is `true`, so `.paths | all(startswith("/w/"))` would allow every command, whose `paths` is empty, and `.paths | any(. == "/etc/x") | not` would too. It is closed here, and not by a check for requests without paths, because it then holds for every list, every kind of request, and any depth of `not`, `and`, and `or`.
  - All of this is ordinary: `.command == "make"` has it at each edit. So it isn't an error: `Filter::run` gives `Ok(Answer::Unanswered)` for it, and `Err(Failure)` only for what is broken. Only a `Failure` can be warned of (decision 3).
  - `deny` and `ask` rules are run in the lenient mode, as above.

A prototype of 150 lines took 14 µs to read a rule and 0.1 ms for 512 over an ordinary request, and five million random programs gave no panic, the slowest 0.1 ms.

**Vetting:** jaq-core, jaq-std, jaq-json, and hifijson are MIT, forbid `unsafe`, and ask for Rust 1.70 at most.

| | Crates new in `Cargo.lock` | `unsafe` | `brindle-remote`, release |
| --- | --- | --- | --- |
| Parser only (this design) | 2: jaq-core, typed-arena | typed-arena, a small and old arena, MIT | +161 KB (1.3%) |
| All of jaq | 7: also jaq-std, jaq-json, hifijson, bstr, and foldhash 0.1.5; more with its default features (regular expressions, dates, mathematics) | also bstr and foldhash | +2.0 MB (16%), with those features |

Neither moves a pinned version. But adding **any** crate makes cargo point nine existing crates (`tempfile`, `rustix`, `errno`, …) at other versions of `windows-sys`, `windows-core`, and `getrandom` that the lockfile already holds. Putting those lines back by hand passes `--locked`, and the task says so.

*Rejected:*
- **All of jaq in a locked-down process**, as the thumbnails have (`process R8`). It works on Linux, at 1.3 ms a process and more for each rule, but `seccomp` has no counterpart in Brindle on Windows. A request would then be held while undecided, a state that a cancel, a restart, and a person would each have to know. Brindle's own process needs a second such program for the editor. That is a lot of machinery for `reduce` in a permission rule.
- **A matcher in TOML keys** (`command = "cargo test"`). It has no dependency and no parser. It is the fallback if the parser disappoints, and the evaluator's functions are the same. It would drop proposal decision 1.

This changes proposal decision 1 from "real jq" to "jq's syntax, a subset", so it was question 1. The user chose the subset on 2026-12-26.

### 2. What a rule is, in the config

```toml
[[agent.rules]]
name = "cargo test"            # optional
decision = "allow"             # allow, ask, or deny
when = 'runs("cargo test")'

[[profiles]]
name = "Claude"
type = "agent"
command = "claude-agent-acp"

[[profiles.rules]]
decision = "deny"
when = 'mentions("rm") and .host == "local"'
```

- **Bounds** (proposal decision 8): 256 rules a list, 4 KiB an expression, a name of 1 to 80 characters with no control character, and, new here, **64 KiB a list in all**, since the rules are kept with each session.
- **A rule matches** by what its filter yields. An `allow` needs at least one output and **every** output `true`. A `deny` or an `ask` needs **any** output `true`. So `.paths[] | startswith("/w/")` doesn't allow an edit of two files of which one is elsewhere. Only `true` counts, never another truthy value.
- **A rule that can't be used is a finding** on the config line that names its list, its number or name, its line, and why. The rest of the config loads. `rules` on a terminal profile is `ConfigFinding::AgentOnly`, as `options` is.

### 3. Deciding, and what a failure does

`decide(rules: &RuleSet, request: &Request) -> Verdict`, pure, takes the first line that holds:

| | Holds when | Verdict |
| --- | --- | --- |
| 1 | a `deny` rule matches | `Deny(rule)` |
| 2 | a `deny` or `ask` rule failed (an error, or the budget ran out) | `Person` |
| 3 | a list is broken | `Person` |
| 4 | an `ask` rule matches | `Person` |
| 5 | the request isn't one plain thing (decision 5) | `Person` |
| 6 | an `allow` rule matches | `Allow(rule)` |
| 7 | nothing does | `Person` |

The rules run in that order, `deny` first, so a budget spent on `allow` rules can't take a `deny` away.

**How this squares with proposal decision 8**, which counts a rule over its budget as no match, "so the request is shown to the user". Its two halves disagree in one case: a `deny` that fails beside an `allow` that matches. "No match" would allow the request. The purpose it states is kept, and the wording is made exact:
- A failed `allow` is no match. Another `allow` may still match.
- A failed `deny` or `ask` is no match either, so it denies nothing, but no rule may then allow that request. It is shown.

**The same for a list.** The proposal says a list with a rule that doesn't parse applies no rules at all. The global list may hold the denials and a profile's the allowances, so dropping one alone could allow. So **nothing is allowed by either list** while one is broken. Every `deny` and `ask` rule that can be read goes on, those of the broken list too (user, 2026-12-26, question 7): they only take away.

A failing rule is named once in a warning in the conversation, until the rules are replaced, not at each request. An `allow` rule that has no answer for a request (`Answer::Unanswered`, decision 1) isn't named: it says nothing of such a request, and nothing is wrong with it. `decide` gives the failed rules beside its verdict (`Decided::failed`), and such a rule can't be among them. When the steps run out, only the rule they ran out in is.

| Failure | What applies |
| --- | --- |
| The config can't be read on a reload (Brindle uses its defaults) | both lists are sent as broken, with no rule: everything is asked, but nothing changes for an answered request |
| The profile is gone from the config | its list is broken |
| The rules never reached the server | it has none: everything is asked |
| An older server (no `rules` in `WELCOME`) | none are sent. The button says that this server doesn't take rules |
| The server refuses a rule Brindle accepted (two versions of the subset) | that list is broken there, never the earlier rules kept, which could hold an allowance the user took away |
| A restarted core | the rules are read from the holder before any output is (decision 8) |

### 4. The functions that make the safe rule the easy one

`startswith("cargo test")` also matches `cargo test && rm -rf ~`. So Brindle's functions look at the whole request, whatever is before them in a pipe, and there is a strict one to allow with and a loose one to deny with.

**`runs("cargo test")`, strict.** True when all of these hold:
- the request has a command, and it is **one simple command**: words of `A-Z a-z 0-9 _ - . / : = , @ +`, divided by spaces. A word after the first may be in quotes, with the same characters and spaces in it; the first may not, since PowerShell reads a quoted one as a text and `cmd` takes `'` as a part of the name. A quote beside another character of a word (`car"go"`), and an empty one, make it not simple. A last `2>&1` is taken. Any other character makes it not simple: `;`, `&`, `|`, `<`, `>`, `$`, a backtick, `\`, `%`, `!`, `*`, `?`, `~`, `(`, `{`, `#`, `^`, a line break, or anything that isn't ASCII. One list serves bash, PowerShell, and `cmd`, since the request doesn't say which shell it is for;
- its first words are exactly those given. Whole words: `runs("cargo test")` doesn't match `cargo testify`;
- it runs in the session's directory or below it, or says no directory. The directory is compared by its names, as `inside` does, but a relative one is not in it, since it may start from another directory. One below it by a hidden name is.

The text given to `runs` must be the words of a simple command itself, else the rule is refused when it is read.

**`mentions("rm")`, loose.** True when the word stands anywhere in the command, however compound, with no letter, digit, `_`, or `-` beside it, in any case of letters. That holds for an end of the word that is itself one of those. An end that is another sign may have anything beside it, so `mentions("/etc")` finds `-C/etc` and `a/etc`, and not `/etcetera`: it is there to deny with, and errs towards matching. `"r"m` still escapes it, and then no rule allows that command either, since it isn't simple. It takes one word: a text with a space in it is refused when it is read, since `git  push` would escape `mentions("git push")`.

**`inside(.cwd)`, strict, for paths.** True when the request names at least one path, and every path it names, in `locations`, its file changes, and `rawInput` (`file_path`, `fileName`, `path`, `Path`), is in the directory:
- compared by whole names, after joining a relative path to the session's directory;
- **false** for any path with a `..`, since `link/..` isn't the same place, or that starts with `~`;
- **false** when a name below the directory starts with a dot. `.git/hooks`, `.github`, `.claude`, `.envrc`, and `.vscode` decide what runs later;
- on Windows: case ignored and either separator taken, but false for a device or `\\?\` path, a share the directory isn't on, `C:name`, a `:` after the drive (a stream), a short name (`PROGRA~1`), and a name that ends in a dot or a space;
- **a symbolic link isn't followed**: the reducer does no IO. See "What isn't protected".

In doubt too, and so not inside: the directory itself, a directory around it, a path that starts with `$` or `%`, a relative one with a `:` or, on Unix, a `\` (a URL, or the other style), one with a space at either end or a control character, and on Windows a wildcard, a rooted path with no drive, and a name that differs only in the case of a letter outside ASCII. A relative directory given to `inside` settles nothing.

**In an `allow` rule, `inside` answers only when it is sure** (2026-12-26): `true` when every path is in the directory, and `false` when every path is plainly elsewhere. No path, a path in doubt, and some paths in and some out fail the rule, as a missing value does (decision 1). Else `inside("/w/secret") | not` would allow an edit of `/w/a/../secret/x`, or of two files of which one is in there. In a `deny` or `ask` rule each of these is `false`, so a `deny` had better be written `inside(.cwd) | not`, not `inside("/w/secret")`, and `lint` says so (decision 6).

The existing `dir_within` isn't used: it keeps `..`, so `/w/a/../../etc` is within `/w`.

### 5. What no rule allows

Before any `allow` is looked at, the request must be **one plain thing**, a closed `Act`: a command, files, a call of a named MCP tool, or something else with its raw input whole. `Unclear` says why it isn't, and then the person is asked, however the rule is written:

- **It couldn't be read whole:** a `toolCall` that doesn't decode, content or locations left out, a command that isn't one text, a key given twice in the line (`repeats_a_key`, now also looked at when a session has rules), or more than 64 KiB of text in all. Matching happens before the reducer's cuts, so what is cut in the log was seen whole or isn't allowed.
- **It asks for more than one thing:** a command with a file change that isn't its output, or a raw input whose command has a field outside the list the captures pin (`command`, `CommandLine`, `commands`, `cwd`, `description`, `toolSummary`, `timeout`, `mode`, `initial_wait`, `WaitMsBeforeAsync`, `NotificationTimeoutSeconds`, `run_in_background`). `dangerouslyDisableSandbox` is such a field. The call's earlier input is held to the same list, since the request may leave a field out.
- **It isn't the first request for its call.** By the second, what the call said first is gone.
- **Its command is compound**, unless the rule names it whole: `.command == "cargo test 2>&1 | tail -20"` is a top-level part of the filter. So even `.command | startswith("cargo test")` can't allow what follows an `&&`.
- **It approves a plan** (`switch_mode`): that is the user's opinion of a text, and one press of it leaves plan mode.
- **It names Brindle's own files** (decision 9).
- **It doesn't offer exactly one `allow_once`**, with an id that can be sent back. A `deny` needs exactly one `reject_once` in the same way, else the person is asked. No `…_always` option is ever chosen (proposal decision 5).
- **It isn't of a conversation that runs:** the agent isn't ready, the turn is being cancelled, the session named is unknown, or the subagent ended. What happens to such a request today still does.

**Added when it was built (2026-12-26), each where the request leaves a doubt:**
- A read, an edit, or a delete that names no path, that names one in doubt (decision 4), or that has a field with `path` in its name which no capture shows, such as `notebook_path`.
- A move: no capture shows how an agent names both places.
- A command or a fetch with no raw input, so with nothing but the title to go by.
- More than 1,000 paths.

The last reason, about a conversation that doesn't run, isn't in `Unclear`: the reducer answers such a request before it asks for a decision, so a `deny` doesn't decide it either.

**How Brindle's own files are found.** A path is compared by its names, as for `inside`. A command names them when its text holds the last two names of such a directory (`.config/brindle`, so `~` and `$HOME` are found too), when one of its words leads there as a path, or when it runs there. An MCP call and anything else name them by those two names in any text of their raw input. The text of an edit doesn't count, only its paths.

### 6. The JSON a rule sees (proposal decision 10)

Format 1. It only gains fields.

| Field | Is |
| --- | --- |
| `kind` | `execute` whenever the request or its call names a command, whatever the agent calls it; `mcp` for a call whose MCP tool is known by structure; else the agent's: `edit`, `read`, `delete`, `move`, `search`, `fetch`, `other` |
| `command` | the command's text, else `null` |
| `directory` | the directory it runs in, as the agent wrote it, else `null` |
| `paths` | every path the request names, each once |
| `mcp` | `{"server": …, "tool": …}` by the agent's structured fields (`Pinned`), else `null` |
| `title` | the title. The model words it |
| `rawInput` | the request's own, else its call's |
| `locations` | as sent: `[{path, line}]` |
| `options` | the kinds offered, in order |
| `profile`, `cwd`, `host` | the profile's name, the session's directory, and `local` or the remote's name |

`command`, `directory`, `paths`, and `mcp` are new beside the proposal's list, so that no rule has to know that Antigravity writes `CommandLine`. Copilot's MCP calls have no known structure, so `mcp` is `null` for them and `kind` is Copilot's.

**Warnings** (`lint`, pure) are shown in the editor and, for a rule in the file, once on the notice line when the config is read. They never stop a rule: an `allow` that reads `title`, `rawInput.description`, or `toolSummary` ("The agent words this"), that uses `startswith` or `contains` on a command ("Use `runs`"), whose filter reads nothing of the request ("Allows everything Brindle can read whole"), or that names an MCP server ("A project's own configuration can give a server this name"); and a `deny` that uses `runs` ("Use `mentions`, or `cd x && rm …` isn't denied"). A `deny` or an `ask` whose filter fails on a request with no command is warned of too, such as `.command | ascii_downcase | contains("rm")`: it fails at every edit, and then no rule allows that edit ("Fails on a request with no command, so each is asked. Put `.kind == \"execute\" and` before it, or use `mentions`"). `lint` finds it by running the filter over an edit and a fetch. So is a `deny` or an `ask` that goes by `inside` being `true`, such as `inside("/w/secret")`: it is `false` for a request with only some of its paths there ("Misses a request with only some of its paths inside. Use `.paths[] | startswith(\"…\")`, or `inside(…) | not`"). An `allow` that reads only `profile`, `cwd`, `host`, or `options` counts as one that reads nothing, since those are the same for every request of a session.

**How the kind is said:** `think` and `switch_mode` are `other`. A request that names both a command and an MCP tool is `execute`, and no rule allows it.

### 7. The answer, the log, and a person at the same moment

- `PermissionOutcome` gains `Ruled { option, rule: RuleRef }`, and `RuleRef` is `{ list: RuleList, number, name?, decision: Allow | Deny }`. A variant of its own, as `AllowedByBrindle` is, so no reader takes it for a person's choice. `refused()` reads the decision.
- The entry is added with its answer, marked `Moment::Permission`: the checkpoint is stored before the answer goes to the agent, as today. No client is told of a request that waits, so nothing is marked, blocked, or notified, a subagent's included.
- **A person can't answer at the same moment.** The core takes one input at a time. A request is either decided as it is read, and then never offered, or it waits, and then no rule looks at it again (proposal decision 9), neither after a reload nor after Resume.
- **A subagent's request** is matched as the main conversation's. The session's rules and pause are its own.
- **A cancelled turn:** the request is answered `cancelled` before rules are looked at. A stop after a rule answered can't take the answer back, as with a person's.

### 8. Where the rules are kept, and how they get there

- `SPAWN_AGENT` gains `rules`, and `WELCOME` gains `rules: bool`. Message 84, `AGENT_RULES { req, session?, profile, rules }`, replaces the whole set, and message 85, `AGENT_RULES_PAUSE { req, session, paused }`, pauses it. `RulesForm` is `{ host, own: [path], lists: [{ list, state: "ready", rules } | { list, state: "broken", why, rules }] }`. Each rule has its number in the config's list. A broken list has the `deny` and `ask` rules that could be read (decision 3), and an `allow` in it doesn't count. A list is ready or broken, never both, and an unknown state reads as broken, with no rule. Only the client that has the session attached may send either for it.
- **When Brindle sends them:** at each start, at each attach (the config may have changed while Brindle was closed), and at each reload whose rules differ.
- **Detached sessions too.** Without a `session`, `AGENT_RULES` is for every detached agent session of that profile on that server. A person who takes a rule away expects it gone, also from a session nobody watches. Two machines with a same-named profile on one remote share its detached sessions' rules; the last one to say wins.
- **The core keeps them in the session's `meta`** in its holder, beside the policy and the layout, as `{ rules, paused }`. They are what the client told it, not what the agent said, and there they cost no segment of the checkpoint. The holder reads nothing of it (`process R1`).
- The core compiles them once and steps the reducer with `Input::Rules`. The reducer holds the compiled set and emits `Event::Rules { state }` when what a client shows changed: `RulesState { allow, ask, deny, paused, broken: [RuleList] }`.

| | What happens |
| --- | --- |
| Core restart or upgrade | the new core reads the meta and steps the rules in **before** the holder's tail. A request in the tail that wasn't checkpointed is decided again by the same rules. A meta whose rules can't be read gives a broken set, with a notice |
| Brindle crash, quit, or detach | nothing: the rules go on deciding (that is the feature) |
| Continue, restart, clear, rewind | kept: they are the session's |
| Fork | copied, paused or not |
| An older core reading the meta | it ignores the field, and everything is asked |

### 9. Who can change the rules

An agent that can write the config can write a rule. Three things stand against it, and none is a wall:

1. **No rule allows a request that names Brindle's own files:** the config's directory and Brindle's state directory, sent as `own` for a local session, and the server's runtime and state directories, which the core adds itself. A path in one, or a command whose text holds one, goes to the person (decision 5). A link counts by the name it was given.
2. **A change of the rules is said.** When the set a conversation has is replaced by another, its log gets a notice, with the counts and the names of up to five rules that are new: `Permission rules changed: 1 new (allow "cargo test"). Now 4 allow, 1 ask, 2 deny.` It stays in the log and shows in every window. A reload also says it on the notice line.
3. **Reloads apply at once** (proposal decision 2b), to later requests only (decision 9), a new `allow` too, and each conversation says so (user, 2026-12-26, question 3).

**What isn't protected**, said in the README in these words:
- An allowed program can do anything the user can. `cargo test` runs the project's `build.rs`, its tests, and `.cargo/config.toml`, which the agent may be allowed to edit. Allowing edits in a project and one of its build commands is allowing any code.
- Such a program can also write the config, or answer permission requests at the server's socket itself, since it runs as the same user. That is so today, with no rules.
- `runs("cargo test")` trusts the `cargo` that the agent's `PATH` finds, and any arguments after it.
- `inside` doesn't see links: `docs/notes` is inside even when `docs` links elsewhere.
- What an agent does without asking never reaches a rule. A `deny` isn't a ban.

### 10. The conversation

- **The line.** A call a rule decided reads, in place of an option's name, `Allowed by rule "cargo test"`, `Denied by rule 3 (Claude)`, or `Denied by rule 2 (global)`. The words are Brindle's and the name the user's, cleaned; the title beside them is the agent's. A denied one has the rejected look a person's Reject has.
- **The button.** `Rules` in the prompt input's footer, after `Remote`, by the same `FooterItem::Status` (G48). Its look and menu come from a pure model, `src/agent/model/rules.rs`:

| State | Button | Menu |
| --- | --- | --- |
| No rules in either list | not drawn | |
| Active | `Rules`, with the dot | "4 allow, 1 ask, 2 deny": Pause Rules, Open Config |
| Paused | `Rules paused`, muted | "Paused. Every request is shown": Resume Rules, Open Config |
| A list is broken | `Rules off`, muted | "The global list has an error, so nothing is allowed": Open Config |
| An older server | `Rules off`, muted | "This server doesn't take permission rules": Open Config |

- **Paused** means that no rule decides, `deny` included: every request is shown, which is what the user asked for by pausing. The agent's own prompts are then as before.
- The palette gets Pause Permission Rules and Resume Permission Rules, each when it applies. The dump says `rules=active|paused|broken|none` and `outcome=rule:allow:NAME`.

### 11. "Always allow in Brindle…"

A last button on a pending permission row, after the agent's own options, on a server that takes rules. It answers nothing; it opens the editor. It is **disabled with the reason** when no rule could allow the request (decision 5), such as `Brindle can't read all of this request`. The server says why: `Asked` gains `mcp`, `paths`, and `by_hand: Option<Unclear>`, so the client never works it out again from cut text.

**What it offers** (`suggest(request) -> Vec<Suggestion>`, pure, the narrowest first). Each was read and decided as the server would, so it allows this request by itself. When there is none, though the request is clear, the button is disabled too ("Brindle has no rule to suggest for this"):

| Request | First | Also offered |
| --- | --- | --- |
| A simple command | `.command == "cargo test -p brindle"` | `runs("cargo test")`, with any arguments |
| A compound command | `.command == "…"`, whole | nothing |
| An edit | `.kind == "edit" and (.paths \| all(. == "/w/src/a.rs"))` | `.kind == "edit" and inside(.cwd)`, when it is |
| A read | the same with `read` | the same |
| An MCP tool | `.mcp.server == "github" and .mcp.tool == "get_issue"` | nothing |
| Anything else | `.kind == "fetch" and .rawInput.url == "…"` for a URL, else the button is disabled | nothing |

`runs` is offered with the program and its first argument when that is a plain word, else with the program alone. It isn't offered for a program that runs what it is given: shells, `sudo`, `env`, `xargs`, `find`, `ssh`, `python`, `node`, `perl`, `ruby`, `npx`, `eval`, `exec`, and `rm`, and others of these kinds, with a version or `.exe` after the name or not. The list is in one place, and it only narrows what is suggested. An edit of several files is offered as `all(. == "a" or . == "b")`.

**The dialog:** the rule's name, the suggestions as a radio group, the filter in a text area, the list to save in (this profile or every agent), and a line that says whether the filter matches this request, as the server would decide it alone. An invalid filter shows the place and the reason, and Save is disabled. Warnings show and don't disable.

**It opens with nothing chosen** (user, 2026-12-26, question 5): no suggestion is marked, the filter is empty, and Save is disabled, so a rule is only ever one the user picked.
- Choosing a suggestion puts its text in the filter, in place of what is there, and enables Save.
- Typing without choosing works too: Save is enabled as soon as the filter can be read, and no suggestion is marked. Someone who writes a filter has chosen as much as one who presses a radio button.
- Changing a suggestion's text unmarks it. A suggestion is marked only while the filter is its text.
- An empty filter disables Save and shows no error.

**Save and Allow Once** writes the rule through `config_edit` (proposal decision 11), then answers this request with its `allow_once`, as the user's own choice, recorded `Selected`. No rule is matched against a pending request (proposal decision 9), so without this the user would have to press twice. A write that fails shows why in the dialog and answers nothing. If the request was answered meanwhile, the button reads Save, and only saves.

`ConfigEdit::AddRule { list, rule }` appends one table, keeps comments and layout, and finds the profile as `SaveProfile` does. It refuses a full list, or one that is broken now, naming the rule at fault.

## Layers

| Part | Kind | Where |
| --- | --- | --- |
| Reading a filter, the evaluator, commands, paths, `decide`, `lint`, `suggest` | pure, shared | `brindle-rules` (`rules/`), new: `jaq-core` and `serde_json` only (`ports R1`, `R3`) |
| `AGENT_RULES`, `AGENT_RULES_PAUSE`, `RulesForm`, `WELCOME.rules`, `SessionMeta.rules` | wire | `brindle-remote-protocol` |
| `PermissionOutcome::Ruled`, `RuleRef`, `Event::Rules`, `Asked`'s fields | shared | `brindle-transcript` |
| `Request` from an ACP request, the answer, the notices | pure | `remote-agent/src/acp/reduce/rules.rs`, called from `permission.rs`; `acp/v1/decode.rs` for the raw input whole |
| The meta, the message, detached sessions, the order at adoption | shell | `server/core/{sessions, agents, clients}.rs`, `policy.rs` |
| The lists and their findings, `AddRule` | pure | `src/config.rs`, `src/config_edit.rs` |
| When to send, what the button and the line say | pure | `src/agent/model/rules.rs`, `src/agent/spawn.rs` |
| The row's button, the footer, the dialog | view | `src/agent/view.rs`, `src/rule_editor.rs` (band 3, opened by the workspace as `link_confirm` is) |

No platform seam changes: a path's style is a value (`ports R4`).

**Closed types and what they rule out** (`types R1`): `Decision` (allow, ask, deny); `Verdict` (`Allow(rule)`, `Deny(rule)`, `Person(Why)`), so an answer always has its rule; `RuleSet`, which only `compile` makes, so an unread rule can't be matched; `Act` or `Unclear`, so an unclear request has no act to allow; and a list that is ready or broken.

**Rules of the docs:** relies on `fcis R1`–`R3`, `railway R1`, `R3`, and `R5`, `types R1` and `R6`, `process R1`, `R2`, `R4`–`R6`, `R9`, `R13`, and `R15`, and `design R1`–`R8`. **Changes one:** `process R19` gains a second exception, for a rule the user wrote, with decision 3's order and decision 5's list as its bounds. `ports R1` and `R3`, the README's dependency diagram, and `tests/architecture.rs` gain the crate.

## Design system

| Part | Follows | Difference |
| --- | --- | --- |
| "Always allow in Brindle…" on the row | an action of Confirmation, https://ui.shadcn.com/docs/ai-elements/radix/confirmation, `ghost` | none: Button's variant |
| The `Rules` button and its menu | Dropdown Menu, https://ui.shadcn.com/docs/components/dropdown-menu, by `FooterItem::Status` | approved gap G48, a second use |
| Pause and Resume | items of that menu, as Remote Control's Turn On and Turn Off | none. The proposal says "a switch"; a Switch in a menu has no counterpart |
| The editor | Dialog, https://ui.shadcn.com/docs/components/dialog, with Field, https://ui.shadcn.com/docs/components/field | none |
| The suggestions | Radio Group, https://ui.shadcn.com/docs/components/radio-group | none |
| The filter | Textarea, https://ui.shadcn.com/docs/components/textarea | **approved gap G49** (user, 2026-12-26): `Textarea::code_font`, the text in the code font. shadcn does it with a class (`font-mono`), which a component here must offer |
| Where to save | Select, https://ui.shadcn.com/docs/components/select | none |
| Matches, or not | FieldDescription; an error is FieldError | none |
| A warning | Alert, https://ui.shadcn.com/docs/components/alert | none |
| The decided line | today's trace line, as `AllowedByBrindle` | none |
| Notices | today's notice line | none |

## Landing

One change, three PRs that land in order. Each is safe alone:
1. **The matcher:** `brindle-rules`, with its tests and docs. Nothing uses it.
2. **Rules from the config decide:** the lists, the wire, the core, the log, the line, the button, and the notices. Rules are written by hand.
3. **The editor:** the row's button, the dialog, and `AddRule`.

Proposal decision 7 puts the editor in the first version, so the change is archived with the third.

**Left for later**, each its own proposal: a list of the rules in Settings, with edit and delete; compound commands whose every part a rule allows (`cargo test 2>&1 | tail -20`, which agents write often); links followed on the host for `inside`; "Always deny"; how often each rule decided; regular expressions; Codex's PowerShell wrapper on Windows; and a rule that tells a subagent's request apart.

## Questions for the user

All are answered (user, 2026-12-26), and the decisions and the specs follow the answers.

1. **The matcher.** (a) jq's syntax, a subset, run by Brindle; (b) all of jq in a separate locked-down program, on Linux first; (c) plain keys such as `command = "cargo test"`, with no jq. **Answered: (a)** (user, 2026-12-26).
2. **Compound commands.** (a) Allowed only when a rule names the whole text; (b) split, each part allowed by a rule, in this change. **Answered: (a)** (user, 2026-12-26). (b) is a later change with its own security review.
3. **A new `allow` rule that appears in the file.** (a) Applies at once and is said in each conversation; (b) waits for a press in Brindle. **Answered: (a)** (user, 2026-12-26).
4. **Edits by path, with links not seen.** (a) Offer `inside`, saying so; (b) no path rules for `allow` until links are followed. **Answered: (a)** (user, 2026-12-26), with the limitation about symbolic links documented.
5. **What "Always allow in Brindle…" has selected first.** (a) This exact command; (b) the command with any arguments. **Answered: neither** (user, 2026-12-26). Nothing is chosen, and saving is off until the user chooses (decision 11).
6. **After saving.** (a) Save and Allow Once, one press; (b) Save only, and the request still waits. **Answered: (a)** (user, 2026-12-26).
7. **While a list has an error.** (a) Nothing is allowed by either list; (b) the other list goes on. **Answered: (a)** (user, 2026-12-26). The `deny` and `ask` rules that can be read keep working.
8. **Detached sessions at a change of the config.** (a) They get the new rules too; (b) they keep theirs until opened. **Answered: (a)** (user, 2026-12-26).
9. **G49**, a text area in the code font. **Approved** (user, 2026-12-26).

## Risks / Trade-offs

- [Few of an agent's commands are simple] → Agents often add `| tail`. Those are asked, as today. The dump's `by_hand=` shows how many, before (b) of question 2 is built.
- [A subset that surprises someone who knows jq] → The error names the word, the README lists what there is, and the editor tries it at once.
- [jaq's parser changes its tree in a new version] → It is pinned by the lockfile, and the walk matches its enum with a refusal for what it doesn't know.
- [A `deny` stops the turn of three agents] → The README says so, and says to use `ask` where the work should wait.
- [A denied agent tries another way] → Nothing limits it. Each try is in the log.
- [A field list pinned to captures] → A new harmless field makes commands ask again. That is the safe side; a capture adds it.
- [An older Brindle on a new core] → It can't read the new event or outcome, so it can't show such a session. Accepted by the standing decision.
- [No capture of a fetch, or of an MCP request from three agents] → Their shapes here come from their tool calls. A request that differs is asked.

## Migration Plan

Nothing to migrate: no config has `rules`. Taking them out, or pausing, is the way back.
