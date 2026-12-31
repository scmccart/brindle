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
- **An `allow` rule is run in a strict mode** (`Mode::Strict`, 2026-12-26). There, whatever looks at a value that the request doesn't have, or at the items of a list with none, has no answer: every function, every comparison, `not`, `and`, `or`, `any`, `all`, and `.[]`. An `allow` with no answer is no match, so the person is asked. Else `.command | startswith("rm") | not` and `.command != "rm"` would allow every edit, since an edit has no command.
  - It holds for all of them, not for a text alone. `.rawInput.force != true`, `.command == .directory`, `.command | length < 20`, and `.command | not` have the same gap.
  - Two things are answered, since the filter says what it means by a missing value: `==` and `!=` with a `null` that it writes (`.command == null`), and `//`, which gives a value in its place.
  - **So taking a field away from a request never makes a match of an `allow` rule** that has neither of the two. A test checks it over random filters. It is about a field, not about an item of a list: with one path fewer, `.paths | all(…)` may match, and that is right, since the request then has one file fewer. It doesn't hold for a filter that looks at an object as a whole (`.rawInput[]`, and `any`, `all`, `length`, and `==` of one), where a field that is gone leaves no trace, nor for `directory`: a command without one runs in the session's (decision 4).
  - `and`, `or`, `any`, and `all` still stop where they are settled, so `.kind == "execute" and (.command | startswith("rm") | not)` is `false` for an edit, not a failure. But `runs("make") or .mcp.server == "github"` fails for an MCP tool. Two rules say that, or `.kind == "mcp"` before it.
  - `inside` and `runs` have no answer there when they are in doubt, either (decision 4).
  - `any` and `all` have none there for a list with nothing in it, or that is missing. In jq, `all` of an empty list is `true`, so `.paths | all(startswith("/w/"))` would allow every command, whose `paths` is empty, and `.paths | any(. == "/etc/x") | not` would too. It is closed here, and not by a check for requests without paths, because it then holds for every list, every kind of request, and any depth of `not`, `and`, and `or`.
  - All of this is ordinary: `.command == "make"` has it at each edit. So it isn't an error: `Filter::run` gives `Ok(Answer::Unanswered)` for it, and `Err(Failure)` only for what is broken. Only a `Failure` can be warned of (decision 3).
  - `deny` and `ask` rules are run in the lenient mode, as above. **A test in doubt isn't a silent no there either** (2026-12-26): `runs` and `inside` give `false`, and a filter that then gives no `true` answers `Unanswered::InDoubt`, so the person is asked (decision 3). Else `deny runs("git push --force")` would let `git push origin --force` go to an `allow`.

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

- **Bounds** (proposal decision 8): 256 rules a list, 4 KiB an expression, a name of 1 to 80 characters, none of which breaks a line, isn't drawn, or turns the text round, and, new here, **64 KiB a list in all**, since the rules are kept with each session.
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
| 5 | a `deny` or `ask` rule can't tell (`runs` or `inside` in doubt) | `Person` |
| 6 | the request isn't one plain thing (decision 5) | `Person` |
| 7 | an `allow` rule matches | `Allow(rule)` |
| 8 | nothing does | `Person` |

A `deny` and an `ask` are matched against each thing that the agent said of the request, when its call or its terminal says something else (decision 5). One match is enough.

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

**In an `allow` rule, `runs` is `false` only for what is plainly another command** (2026-12-26). It has no answer, so `runs("rm") | not` can't allow it, when the command isn't simple, when it runs in another directory, and when it may be the same by another text:
- the program stands in it in another way: by its path (`/bin/rm`), in other letters or with `.exe`, after a program that starts it (`env rm`, `FOO=1 rm`, `bash -c 'rm x'`), before a switch with no space (`del/q x`), after `cmd`'s `@`, or at the end of a switch (`cmd /cdel x`, `env -Srm x`);
- the words after the program stand in another order: for `runs("git push --force")`, `git push origin --force` and `git -C . push --force`. An option that the rule wants next, and that isn't there, may have another name (`git push -f`), so that is in doubt too. `git status` is plainly another command, since it has no `push` at all.

A test moves the words of random commands, and no negated `runs`, and no rule beside a `deny` or an `ask` of `runs`, allows one of them then. A name that no text shows, such as an alias, still passes, so `lint` warns of it (decision 6).

**`mentions("rm")`, loose.** True when the word stands anywhere in the command, however compound, with no letter, digit, `_`, or `-` beside it, in any case of letters. That holds for an end of the word that is itself one of those. An end that is another sign may have anything beside it, so `mentions("/etc")` finds `-C/etc` and `a/etc`, and not `/etcetera`: it is there to deny with, and errs towards matching. `"r"m` still escapes it, and then no rule allows that command either, since it isn't simple. It takes one word: a text with a space in it is refused when it is read, since `git  push` would escape `mentions("git push")`.

**`inside(.cwd)`, strict, for paths.** True when the request names at least one path, and every path it names, in `locations`, its file changes, and `rawInput` (`file_path`, `fileName`, `path`, `Path`), is in the directory:
- compared by whole names, after joining a relative path to the session's directory;
- **false** for any path with a `..`, since `link/..` isn't the same place, or that starts with `~`;
- **false** when a name below the directory starts with a dot. `.git/hooks`, `.github`, `.claude`, `.envrc`, and `.vscode` decide what runs later;
- on Windows: case ignored and either separator taken, but false for a device or `\\?\` path, a share the directory isn't on, `C:name`, a `:` after the drive (a stream), a short name (`PROGRA~1`), and a name that ends in a dot or a space;
- **a symbolic link isn't followed**: the reducer does no IO. See "What isn't protected".

In doubt too, and so not inside: the directory itself, a directory around it, a path that starts with `$` or `%`, a relative one with a `:` or, on Unix, a `\` (a URL, or the other style), one with a space at either end or a control character, and on Windows a wildcard, a rooted path with no drive, and a name that differs only in the case of a letter outside ASCII. A relative directory given to `inside` settles nothing.

**In an `allow` rule, `inside` answers only when it is sure** (2026-12-26): `true` when every path is in the directory, and `false` when every path is plainly elsewhere. No path, a path in doubt, and some paths in and some out fail the rule, as a missing value does (decision 1). Else `inside("/w/secret") | not` would allow an edit of `/w/a/../secret/x`, or of two files of which one is in there. In a `deny` or `ask` rule, no path is `false`, and the other two lead to the person (decision 3). So `inside` isn't for denying a directory: `deny inside("/w/secret")` asks about an edit of two files of which one is in there, and doesn't deny it. `deny .paths[] | ascii_downcase | contains("secret")` finds the directory's name in any path, a relative one included, and a little more. To deny what is outside, `deny .paths[0] != null and (inside(.cwd) | not)`: without the first part it denies every command too. `lint` says both (decision 6).

**An `allow` rule sees paths only for files** (2026-12-26). For a read, an edit, or a delete, the paths are all there is to the request. A command, an MCP call, a search, and a fetch may name one beside what they do, so there `paths` and `locations` are missing for an `allow` rule, and `inside(.cwd)` can't allow `rm -rf ~/x` because the agent gave it a location in `/w`. `deny` and `ask` rules see them.

The existing `dir_within` isn't used: it keeps `..`, so `/w/a/../../etc` is within `/w`.

### 5. What no rule allows

Before any `allow` is looked at, the request must be **one plain thing**, a closed `Act`: a command, files, a call of a named MCP tool, a fetch, or a search. `Unclear` says why it isn't, and then the person is asked, however the rule is written:

- **It couldn't be read whole:** a `toolCall` that doesn't decode, content or locations left out, a command that isn't one text, a key given twice in the line (`repeats_a_key`, now also looked at when a session has rules), more than 64 KiB of text in all, or more than 4,096 values and names of fields in its inputs (decision 11 has the reason). Matching happens before the reducer's cuts, so what is cut in the log was seen whole or isn't allowed.
- **It asks for more than one thing:** a command with a file change that isn't its output, or a raw input whose command has a field outside the list the captures pin (`command`, `CommandLine`, `commands`, `cwd`, `description`, `toolSummary`, `timeout`, `mode`, `initial_wait`, `WaitMsBeforeAsync`, `NotificationTimeoutSeconds`, `run_in_background`). `dangerouslyDisableSandbox` is such a field. The call's earlier input is held to the same list, since the request may leave a field out.
- **It has a field that no capture shows** (2026-12-27), at any depth: in a content item, a place, the call, the request, or either's `_meta`, or in what its call said before (`acp/v1/known.rs`). ACP leaves `_meta` open, and agents put what they do in it. Every captured call and request has only fields that are known, which a test reads all of them for. An agent's next version with a new field is asked about until a capture of it is added.
- **It has a known field whose value says another act** (2026-12-27): a diff's `_meta.kind` is `add` or `update`, a patch's format is `git_patch`, AIR's versions are 1, and the name of an agent's own tool is one that has the call's kind (`known::tool`). The name is held with the call, and is compared when a request comes, since the name and the kind may be in two lines. Two names are a doubt. So a diff marked `delete` isn't an edit, and neither is a call of `Bash` or of a tool that nobody knows. The tools are the ones that the captures hold, and Claude's `WebFetch`, which none does: without it, no rule could allow a fetch of Claude's.
- **It isn't the first request for its call.** By the second, what the call said first is gone.
- **Its command is compound**, unless the rule names it whole: `.command == "cargo test 2>&1 | tail -20"` is a top-level part of the filter. So even `.command | startswith("cargo test")` can't allow what follows an `&&`.
- **It approves a plan** (`switch_mode`): that is the user's opinion of a text, and one press of it leaves plan mode.
- **It names Brindle's own files** (decision 9).
- **It doesn't offer exactly one `allow_once`**, with an id that can be sent back. A `deny` needs exactly one `reject_once` in the same way, else the person is asked. No `…_always` option is ever chosen (proposal decision 5).
- **It isn't of a conversation that runs:** the agent isn't ready, the turn is being cancelled, the session named is unknown, or the subagent ended. What happens to such a request today still does.

**Added when it was built (2026-12-26), each where the request leaves a doubt:**
- **A field that no capture shows, for every act but an MCP call.** Each act has a closed list, in the request and in what its call said before. A read: the four names of a path, and which lines (`offset`, `limit`, `view_range`, `StartLine`, `EndLine`). An edit: the names of a path, and what to write (`content`, `Content`, `old_string`, `new_string`, `replace_all`, `diff`, `Target`, `Replacement`, `Overwrite`). A delete: the names of a path only. So a read or a delete that holds a text to write is unclear, and so is one that comes with a file change: the agent picks the kind, and a rule for reads must not let a file be written. A fetch: `url` and `prompt`, so one with a method or a body is never allowed. A search: `pattern` and `path`. So `{cmd: "rm …", path: "/w/a"}`, which Codex could call a read, is asked. An MCP tool's arguments are its own, and a rule for it says "any arguments".
- A call of ACP's kinds `think` and `other` that names no command and no MCP tool: there is no list for them.
- An input that isn't an object. One is known: Copilot's call of an edit is a patch in words, and the request beside it an object. It is taken when the patch adds or updates one file, and every path of the request is that file by its whole path, from the session's directory when it is relative. Anything else in the patch that looks like a head (`***`), indented or after a lone carriage return too, leaves a doubt.
- An edit whose `diff` does more than change the lines of the request's file, or make it. Copilot sends one beside the file's name. Every line has to be one that such a diff has, and all three heads (`diff --git`, `---`, and `+++`) name that file by its whole path. So a second file, a move, a deletion, a change of the mode, a link, a binary patch, and a first line that can be split in two ways are unclear.
- **Two sources that say two things.** A request and its call, and a call's terminal, each say what is done. An `allow` rule sees one of them, so where they differ, no rule allows:
  - a field that both have with two values, and, for an MCP tool and a search, one that the request leaves out. For the other acts such a field is in `rawInput`, beside the request's own. Two spellings of one path agree, as in Claude's captures (`C:/w/a` and `C:\w\a`);
  - two kinds of a call for files, a fetch, or a search, two MCP tools, and two directories of a command;
  - a terminal that runs another command than the input names, or elsewhere. With no directory in the input, the terminal's counts. An input that names a directory alone is held against the terminal's too.
  - **A command's text is the exception: the request's counts, whatever its call said.** 4 of the 38 captured requests that name a command differ so. One is Claude's, where a hook of the user's put a program before the command (`rtk ls`), and three are Codex's on Windows, which wraps it. The later one is what the agent asks for and what a person is shown. A `deny` and an `ask` see both.
- A read, an edit, or a delete that names no path, or one in doubt (decision 4).
- A move: no capture shows how an agent names both places.
- Two options with one id, whichever they are: an agent may take what is sent for either, and so for one that decides later requests.
- More than 1,000 paths. No more are looked at, for a `deny` either, and the person is asked.

The last reason, about a conversation that doesn't run, isn't in `Unclear`: the reducer answers such a request before it asks for a decision, so a `deny` doesn't decide it either.

**A call's own terminal.** When no input names a command and the call holds a terminal, that terminal's command is the request's, as for the row a person sees (`what_asked`). When an input names one, the two have to agree. `Facts::terminal` is for it. **It is `Reading::LeftOut` unless its text is exactly what runs** (2026-12-26):
- when the agent gave the terminal any `env`. `PATH`, `LD_PRELOAD`, or `CARGO_BUILD_RUSTC` make another program of the same words, and the request has no field where a rule could see them;
- when cleaning, the bound on its length, or quoting changed its text. The row shows a command made of a program and a list of arguments, so `["a b"]` and `["a", "b"]` could look the same there.

The terminal is made before the request, so it has to keep that fact beside its text.

**A terminal of the agent's own that says no command** (2026-12-26). Every command of Codex's in the captures comes with one: its `terminal_info` has only a directory. It is there to show the command that the request names, so it counts as running that, in the directory it does say, and a request that names no command is asked about. Before this, no rule could allow a command of Codex's.

**What a call said before a request is read back from the log** (2026-12-26), and is used only where the log shows that it kept it whole. Beside it the server holds 32 calls of a session that are under way (`HeardCalls`, in the checkpoint): each one's MCP tool, whether it was asked about, and whether a line of it was cut, cleaned, dropped, or replaced by less than was there. A call that the log has and that isn't held is in doubt, and a request for it is asked about.
- **A call that left the log isn't one that never was** (2026-12-27). A subagent's log keeps 624 KiB, so the entry of a call that runs can go. It stays held then, in doubt, and that it was asked about stays too.
- **A call of another conversation of the session** with the same id is a doubt as well.
- **Once a line can't be read, every call is in doubt** (`Lost::Any`, 2026-12-27), those under way and those that come later, until the conversation is another or its agent is started again: a line past the bound, a message that was cut or that is run together with other text, a batch, a call or a request that doesn't read and doesn't name its call, or the holder's tail truncated. A line that isn't a message counts only when it has `"jsonrpc"`, `"toolCallId"`, or `"sessionUpdate"` in it (`may_be_a_message`). What else an adapter prints, such as a warning of npm's or a debug print, lost nothing that a rule looks at, and changes nothing. While the session has rules, the conversation says once, as a warning notice, "Brindle couldn't read a message from the agent, so rules allow nothing more in this conversation.", and the core's log says it too.
- **The 33rd call under way pushes out the oldest** (`Lost::Unheard`). That is ordinary: an agent doesn't say of every call that it ended when its turn is stopped, so such calls stay under way. The one that was pushed out is in doubt when it comes back, by an update or in a request: the log has it and it isn't held, or the log doesn't have it and it isn't new. A new call is decided as before, so a long session keeps its rules. A request that is the first word of its call is asked about from then on, which in the captures only Codex's plans are. Only when the oldest was a call that a line had named and that nobody told of yet, every call is in doubt from then on, since it would come as a new one.
- **A line that names a call and isn't read puts that call in doubt** (2026-12-27): an update of a kind that Brindle doesn't know, or of one that tells of no call, another method's, or a request that Brindle didn't offer. It names a call by a field that starts with `toolCall`, at any depth, and that has a text in it: a count of calls is no call. A `toolCallId` that is no text may be any call's. The calls it names are in doubt whether they were told of before or are told of afterwards. Excepted are the kinds that the captures send beside calls: `async_task_spawned`, `async_task_progress`, `async_task_state_update`, and `cursor_update`.
- What is left: a call that ended, left the log, and is asked about after that counts as new. No agent does so.

**What finding Brindle's own files is for, and what it isn't** (`own.rs`, 2026-12-26). It is a second line of defence. The first is that nothing is allowed without a rule that matches, so a command that writes the config is asked about, unless a rule that the user wrote is wide enough for it.
- **It promises** that a path of the request, for a read, an edit, or a delete, is found when it names one of the directories, a place in one, or one around it, from the root or from the session's directory, in any case of letters and with any `.`, `..`, doubled separators, and Windows' trailing dots and spaces.
- **It tries** to find the same path in the words of a command, and in the texts of an MCP call, a fetch, and a search: behind an option's letters, a sign, a home, or a variable, and in a list with `:` or `@` in it. A spelling that is cheap to find and likely by accident belongs here.
- **It doesn't promise** to find every spelling in a command, and can't: a script, a link, a variable that holds all of the path, an escape or a glob in a name, a `cd` on the way, another mount, or a program that works it out. A review that finds one more of these has found no hole in the first line. One that finds a path of a read, an edit, or a delete that gets by has.

**How it finds them.** It errs towards finding them. Every path is folded first: `.`, `..`, doubled separators, and the dots and spaces at a name's end go, either separator counts, and so does any case of letters. `...` is a name, as in `go test ./...`. Then it is one of Brindle's directories, in one, or around one (`cp -r a ~/.config`), or it holds the last two names of one (`.config/brindle`), which finds `~`, `$HOME`, and `/proc/self/root` too. A `..` that climbs out of a home or a variable (`~/../u/.config`) leaves a place that isn't known, and what follows it, or a variable, is held against any names of a directory, side by side. **Any variable is such a place, however it is written** (`$X`, `${X}`, `$env:X`, `%X%`), and so is what a substitution gives, since no list of the variables that hold a home is whole. In a command, one with nothing after it (`rm -rf $X`) may be any directory, so no rule allows it (2026-12-26). It costs little: a command with a variable isn't simple, so only a rule that names it whole was ever able to allow it, and 4 of the 76 commands in the captures have one. Braces that hold more than a name (`${X:-/etc}`) may be any path, so a text with them isn't read, and counts. The directory a command runs in is read the same way. One of more than 100 names counts too, since each word of the command is seen from it: 15,000 names and 16,000 words took 5.6 s, and the core has one thread. This is asked of each path of the request, of each word of a command, with an option's letters or a sign before it or not (`-C/home/…`, `@/home/…`), of each part of a word between a `:` or an `@` and the next (`/home/…:/mnt:rw`), and of each text of an MCP call, a fetch, and a search. A command's words are seen from the directory it runs in, which is itself seen from the session's, and a command that runs in one of the directories counts as well. The text of an edit doesn't, only its paths.

### 6. The JSON a rule sees (proposal decision 10)

Format 1. It only gains fields.

| Field | Is |
| --- | --- |
| `kind` | `execute` whenever the request or its call names a command, whatever the agent calls it; `mcp` for a call whose MCP tool is known by structure; else the agent's: `edit`, `read`, `delete`, `move`, `search`, `fetch`, `other` |
| `command` | the command's text, else `null` |
| `directory` | the directory it runs in, as the agent wrote it, else `null` |
| `paths` | every path the request names, each once. `null` for an `allow` rule when the request isn't for files (decision 4) |
| `mcp` | `{"server": …, "tool": …}` by the agent's structured fields (`Pinned`), else `null` |
| `title` | the title. The model words it |
| `rawInput` | the request's own fields, and those of its call that it leaves out |
| `locations` | the request's and its call's: `[{path, line}]`. `null` as `paths` is |
| `options` | the kinds offered, in order |
| `profile`, `cwd`, `host` | the profile's name, the session's directory, and `local` or the remote's name |

`command`, `directory`, `paths`, and `mcp` are new beside the proposal's list, so that no rule has to know that Antigravity writes `CommandLine`. Copilot's MCP calls have no known structure, so `mcp` is `null` for them and `kind` is Copilot's.

**Warnings** (`lint`, pure) are shown in the editor and, for a rule in the file, once on the notice line when the config is read. They never stop a rule. What each advises is shown by a test to do what it says.

| Decision | Warned of | In short |
| --- | --- | --- |
| `allow` | reads `title`, `rawInput.description`, or `toolSummary` | The agent words this |
| `allow` | `startswith`, `endswith`, or `contains` on a command, unless it only takes away from what a `runs` allows that is joined to it by `and` | Use `runs` |
| `allow` | goes by `mentions` being true | Matches the word anywhere. Use `runs` |
| `allow` | goes by `runs` being false | Another name of the program passes this. `mentions("…") \| not` lets fewer pass, and naming what is allowed lets none |
| `allow` | names a command and not the directory | Allows it in any directory, which the agent picks. Add `.directory` and `.cwd` |
| `allow` | reads nothing that tells requests apart, `profile`, `cwd`, `host`, and `options` included | Allows everything Brindle can read whole |
| `allow` | names an MCP server | A project's own configuration can give a server this name |
| `deny` | goes by `runs` being true | Use `mentions`, or `cd x && rm …` is asked about and not denied |
| `deny`, `ask` | fails on a request with no command | Put `.kind == "execute" and` before it, or use `mentions` |
| `deny`, `ask` | fails on a request without another value | Put a test before it, such as `.directory != null and` |
| `deny`, `ask` | goes by `inside` being true | Doesn't match a request with only some paths inside, which is asked about. Use `.paths[] \| ascii_downcase \| contains("…")` |
| `deny`, `ask` | goes by `inside` being false, and matches a request with no path | Put `.paths[0] != null and` before it |

`lint` finds the failures by running the filter over an edit, a fetch, and a command.

**How the kind is said:** `think` and `switch_mode` are `other`. A request that names both a command and an MCP tool is `execute`, and no rule allows it.

### 7. The answer, the log, and a person at the same moment

- `PermissionOutcome` gains `Ruled { option, rule: RuleRef }`, and `RuleRef` is `{ list: RuleList, number, name?, decision: Allow | Deny }`. A variant of its own, as `AllowedByBrindle` is, so no reader takes it for a person's choice. `refused()` reads the decision.
- **The transcript has its own words for what the crate says.** The shared crates never name each other (`ports R1`), so `brindle-transcript` has `RuleList`, the two decisions of a `RuleRef`, and `ByHand`, a closed enum of why no rule may allow a request. `remote-agent/src/acp/reduce/rules.rs`, which knows both crates, maps `brindle_rules::Unclear` to `ByHand` in one `match` with every case, so a new one doesn't compile until it is mapped. `ByHand` says what a person needs and no more: `Unread`, `AskedAgain`, `TooLarge`, `MoreThanOne`, `UnknownField { name }`, `Paths` (none, in doubt, or a move), `Plan`, `OwnFiles`, `Options`, and `NothingToSuggest`, which isn't an `Unclear`. It is a wire form and freezes with the protocol (`process R5`); `Unclear` isn't, and may change. Its sentence is made in `src/agent/`, from `ByHand`. A value that a reader doesn't know reads as "a person decides", with no reason: the button is disabled, and nothing else changes.
- The entry is added with its answer, marked `Moment::Permission`: the checkpoint is stored before the answer goes to the agent, as today. No client is told of a request that waits, so nothing is marked, blocked, or notified, a subagent's included.
- **A person can't answer at the same moment.** The core takes one input at a time. A request is either decided as it is read, and then never offered, or it waits, and then no rule looks at it again (proposal decision 9), neither after a reload nor after Resume.
- **A subagent's request** is matched as the main conversation's. The session's rules and pause are its own.
- **A cancelled turn:** the request is answered `cancelled` before rules are looked at. A stop after a rule answered can't take the answer back, as with a person's.

### 8. Where the rules are kept, and how they get there

- `SPAWN_AGENT` gains `rules` and `rules_paused`, and `WELCOME` gains `rules: bool`. Message 84, `AGENT_RULES { req, session?, profile, rules }`, replaces the whole set, and message 85, `AGENT_RULES_PAUSE { req, session, paused }`, pauses it. `RulesForm` is `{ host, own: [path], lists: [{ list, state: "ready", rules } | { list, state: "broken", why, rules }] }`. Each rule has its number in the config's list. A broken list has the `deny` and `ask` rules that could be read (decision 3), and an `allow` in it doesn't count. A list is ready or broken, never both, and an unknown state reads as broken, with no rule. Only the client that has the session attached may send either for it.
- Message 86, `AGENT_RULE_TRY { req, session, entry, thread?, when? }`, is for the editor (decision 11), from that client too, and lands with it in the third PR. `thread` names a subagent's request, as in `AGENT_PERMISSION`. `allows` is an object, `{ kind, ... }`, with the words, names, or act that its label needs. A try that a newer one replaced gets an `ERROR`, so each is answered. A request that waits but that no rule may allow isn't kept, and reads as lost. The answer is message 53, `AGENT_RULE_TRIED`: `{ state: "waits", suggestions: [{ allows, filter }], would_allow?: bool }`, with `would_allow` when a filter was given, `{ state: "gone" }` for a request that no longer waits, `{ state: "lost" }` for one the server read before a restart or no longer keeps, or `{ state: "refused", why }` for a filter that this server can't read: two versions may take different subsets, and Brindle reads the filter with its own. `allows` is a closed set of names with the first words of a command, not a sentence. Brindle leaves out a suggestion whose `allows` it doesn't know, since it has no words for what that would allow.
- **When Brindle sends them:** at each start, at each attach (the config may have changed while Brindle was closed), and at each reload whose rules differ.
- **Detached sessions too.** Without a `session`, `AGENT_RULES` is for every detached agent session of that profile on that server. A person who takes a rule away expects it gone, also from a session nobody watches.
- **What holds for detached sessions** (2026-12-27): once a link that takes rules is up, every agent session there that no client has ends with the form that the config gives its profile now, or, when the config has no such profile or no such server, with one that allows nothing. It is kept by asking, not by remembering what was said, in one pure place, `src/server/client/server_rules.rs`:
  - Three things can leave a session with another form: a link that comes up, a config that changed, and a session that this client leaves with older rules than the config's. Each makes the server owed. It is then asked for its sessions, by a `LIST` that goes after whatever made it owed, and told the form of each profile that the answer shows a detached session of.
  - The forms come from the settings alone (`for_servers`), for any server, whether the config has it, had it once, or never did. A remote is known by its name, so one whose keys changed is the same.
  - So a lost link, a connection that ended, a core that was killed, and an `OK` that never came lose nothing, and an older form never comes after a newer one. What Brindle hadn't said as it quit is said on its next link. A property test runs random orders of link up, link lost, reload, attach, detach, and listing.
  - A server that refuses a form is told instead that nothing is allowed.
  - A server that Brindle doesn't connect to again keeps what it has.
- **A server that two Brindles use, with two configs.** Nothing tells their sessions apart today: a listing says a session's profile, and its owner only as a token of one run of Brindle, which is another after each restart. So a Brindle whose config lacks a profile leaves the other's detached sessions of it allowing nothing, until the other Brindle links again, reloads a changed config, or attaches them, and with a profile of the same name the last one to say wins. That is the safe way to fail: requests are asked, those that the other's own `deny` rules would have denied among them, and the conversation says that its rules changed. An identity that outlasts a restart could tell them apart, but one that is lost would make a Brindle take its own sessions for another's, and leave them the rules that the user took away. A session that the other Brindle leaves later keeps that one's form until this one next asks.
- **A session keeps its profile's name, and two profiles may have one.** A start has the profile that was chosen, and takes its rules. A later lookup by a name that several agent profiles have, one of them with rules, gives a broken list, and the config line names it.
- **The core keeps them in the session's `meta`** in its holder, beside the policy and the layout, as `{ rules, paused }`. They are what the client told it, not what the agent said, and there they cost no segment of the checkpoint. The holder reads nothing of it (`process R1`).
- **What a holder keeps of them is bounded** (2026-12-26): 160 KiB for a session, and 512 KiB for all of a holder's together. A holder says every session's meta in one frame of at most 1 MiB, and a core that can't read that frame adopts nothing, so long rules in many sessions could cost every session. Rules past the bound go on deciding, and are kept as lost: a new core allows nothing, with the notice, until the client sends them again, which it does as it attaches.
- **Only a person ends a pause** (2026-12-27). It is kept through a detach, a killed core, an upgrade, new rules, rules that went, and rules that were lost (`KeptRules::Lost { paused }`). When the meta can't say, the log does, and a pause that can't be read counts as one.
- The core compiles them once and steps the reducer with `Input::Rules`. The reducer holds the compiled set and emits `Event::Rules { state }` when what a client shows changed: `RulesState { allow, ask, deny, paused, broken: [RuleList] }`.

| | What happens |
| --- | --- |
| Core restart or upgrade | the new core reads the meta and steps the rules in **before** the holder's tail. A request in the tail that wasn't checkpointed is decided again by the same rules. A meta whose rules can't be read gives a broken set, with a notice |
| Brindle crash, quit, or detach | nothing: the rules go on deciding (that is the feature) |
| Continue, restart, clear, rewind | kept: they are the session's |
| Fork | the client sends the rules with the start, as for any, and the server copies the pause. The client says it too (`SPAWN_AGENT.rules_paused`), since the server remembers the pause of the last 64 forks only in memory |
| An older core reading the meta | it ignores the field, and everything is asked |

### 9. Who can change the rules

An agent that can write the config can write a rule. Three things stand against it, and none is a wall:

1. **No rule allows a request that names Brindle's own files:** the config's directory and Brindle's state directory, sent as `own` for a local session, and the server's runtime and state directories, which the core adds itself. A path in one, or a command whose text holds one, goes to the person (decision 5). A link counts by the name it was given.
2. **A change of the rules is said.** When the set a conversation has is replaced by another, its log gets a notice, with the counts and the names of up to five rules that are new: `Permission rules changed: 1 new (allow "cargo test"). Now 4 allow, 1 ask, 2 deny.` It stays in the log and shows in every window. A reload also says it on the notice line.
3. **Reloads apply at once** (proposal decision 2b), to later requests only (decision 9), a new `allow` too, and each conversation says so (user, 2026-12-26, question 3).

**What the rules guard against, and what they can't** (2026-12-27). This is the line that a review measures a finding against:
- They guard against what the model chooses: a tool's name, its arguments, and its texts.
- They guard against an adapter that changes or errs, in good faith: a new field, a new kind of update, a line that is cut or malformed, a call it describes in two ways. Whatever Brindle doesn't recognize is asked about.
- They can't guard against an adapter that is hostile itself. That program runs as the user and needn't ask at all. So a finding that needs an adapter to forge or break the protocol on purpose is outside this change.

**What isn't protected**, said in the README in these words, after the same line in plain ones:
- An allowed program can do anything the user can. `cargo test` runs the project's `build.rs`, its tests, and `.cargo/config.toml`, which the agent may be allowed to edit. Allowing edits in a project and one of its build commands is allowing any code.
- Such a program can also write the config, or answer permission requests at the server's socket itself, since it runs as the same user. That is so today, with no rules.
- `runs("cargo test")` trusts the `cargo` that the agent's shell finds. An alias or a function of that name comes before `PATH`, and on Windows `cmd` looks in the current directory first, so an allowed edit of `cargo.bat` in the project changes what the rule runs.
- **Any arguments after the words are allowed, and those of many programs run another program or write a file.** `cargo test --config FILE`, `git -c core.fsmonitor=PROGRAM status`, `git grep --open-files-in-pager=PROGRAM`, `git fetch --upload-pack=PROGRAM`, `rg --pre=PROGRAM`, `go test -exec PROGRAM`, `just --command PROGRAM`, `make SHELL=PROGRAM`, and `make CC=PROGRAM` run any program. `git diff --output=FILE`, `git log --output=FILE`, and `sort -o FILE` overwrite any file. A rule that looks as if it only reads can write. To allow one command and no other, name it whole with `.command == "…"`, and its directory.
- **`git status` runs a program too, with no argument at all**, when the repository's `config` names one (`core.fsmonitor`). Git takes any folder with `HEAD`, `config`, `objects`, and `refs` in it for a repository. `inside` refuses `.git`, but not a folder of the project with those names, so allowed edits and an allowed `git status` below them run any program.
- A fetch's `prompt` goes to a model with the page, and a rule for a URL allows any prompt. The one who writes the rule doesn't see it.
- `runs` takes a command that says no directory for one in the session's. An agent whose shell stays where a `cd` left it may not say.
- `inside` doesn't see links: `docs/notes` is inside even when `docs` links elsewhere. On Linux and in WSL it tells `/mnt/c/w/SECRET` from `/mnt/c/w/secret`, which Windows' own disks don't.
- A `deny` by a path's or a command's text finds that text only. A link, a variable, or a script reaches the same file by another name.
- What an agent does without asking never reaches a rule. A `deny` isn't a ban.

### 10. The conversation

- **The line.** A call a rule decided reads, in place of an option's name, `Allowed by rule "cargo test"`, `Denied by rule 3 (Claude)`, or `Denied by rule 2 (global)`. The words are Brindle's and the name the user's, cleaned; the title beside them is the agent's. A denied one has the rejected look a person's Reject has. A later request for the call never takes them away: the line then says both, `Allowed by rule "tests" · Cancelled` (2026-12-27). Nobody looked when the rule decided, so the line is the one sign of it.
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

### 11. "Yes, and always allow in Brindle"

An option of its own on a pending permission row, last in the same row of buttons as the agent's options, on a server that takes rules (user, 2026-12-31). It is a yes, a sibling of the agent's "Yes" and "Yes, and don't ask again", and looks as an allow option does. It never goes with a "No": each option is one press, and rejecting neither opens the editor nor saves a rule. Pressing it opens the editor, and the request waits until Save and Allow Once answers it. Cancel leaves it waiting. (Until then it was a `ghost` button below the options, "Always allow in Brindle…".) It is **disabled with the reason** when no rule could allow the request (decision 5), such as `Brindle can't read all of this request`. The reason is a line above the row of buttons, not beside the option: the row is a Confirmation's actions, with no place for words between or after them, and a long reason would squeeze the buttons in a narrow zone. The server says why: `Asked` gains `by_hand: Option<ByHand>` (decision 7), so the client never works it out again from cut text.

**The server suggests, and the server tries a filter.** Both need the whole request, and Brindle has only what the log kept. The reducer keeps the `Request` of each permission that waits and that a rule could allow until it is answered, **the 8 newest of a session**. The editor says of an older one that the request can't be read again, as it does after a core restart, since none is in the checkpoint.
- **Why 8, and why 4,096 values** (decision 5): text alone doesn't bound what is kept. A list of `0`s has two bytes of text for each value, and a value takes 32 bytes, more in an object. With both bounds a request takes about 0.5 MB at worst, so a session's take about 4 MB. A captured request has fewer than 30 values, and a person seldom has more than a few requests waiting.
- A request is kept once, and what its call says otherwise beside it. What an `allow` rule sees of it (decision 4) is made while deciding, and dropped.

When the editor opens, and when its filter changes and can be read, Brindle sends `AGENT_RULE_TRY` (decision 8). **It has one on its way at a time**, and a newer filter takes the place of one not yet sent. **The server does the same**: it holds one try for each client, a newer one replaces one it hasn't begun, and it begins at most 10 a second for each.
- **Why 10:** a try costs up to 10 ms, which is a request of 64 KiB read by `suggest` and one filter with all its steps. The core has one thread for every session, so a client that sends nothing but tries can take a tenth of it. Someone who types needs no more than an answer within 100 ms.

Brindle itself reads the filter and warns (`Filter::read`, `lint`), which need no request, so an error shows at once.

**What it offers** (`suggest(request) -> Vec<Suggestion>`, pure, the narrowest first). Each was read and decided as the server would, so it allows this request by itself. When there is none, though the request is clear, the button is disabled too ("Brindle has no rule to suggest for this"):

| Request | First, and its label | Also offered, and its label |
| --- | --- | --- |
| `ls`, `pwd`, or `wc` | `.command == "ls -la" and .directory == null and .cwd == "/w"`: This exact command, in this directory | `runs("ls")`: ls, with any arguments, in the session's directory |
| `cargo build`, `check`, `clippy`, `test`, `bench`, or `doc`, with no `--`, `/`, or `.toml` after it | the same | `runs("cargo test") and (.command \| contains("--") or contains("/") or contains(".toml") \| not)`: cargo test, with any arguments but long options and paths, in the session's directory |
| Any other simple command | the same | nothing |
| A compound command | the same, whole | nothing |
| An edit | `.kind == "edit" and (.paths \| all(. == "/w/src/a.rs"))`: Any change to this file | `.kind == "edit" and inside(.cwd)`, when it is: Any change in the session's directory |
| A read | the same with `read`: Reading this file | the same: Reading in the session's directory |
| An MCP tool | `.mcp.server == "github" and .mcp.tool == "get_issue"`: get_issue of github, with any arguments | nothing |
| A fetch | `.kind == "fetch" and .rawInput.url == "…"`: This exact URL | nothing |
| Anything else | the button is disabled | nothing |

**What the agent picks and a suggestion leaves open is in its label** (2026-12-26). The agent picks a command's directory, so an exact command names it: `.directory == "/x"` when the agent gave one, else `.directory == null` with the session's own `.cwd`, since a rule is for sessions in other directories too. A relative path has `.cwd` beside it for the same reason. A fetch with a method or a body is unclear (decision 5), so the URL is all of it, but for its `prompt`. An exact command is for the way the agent asked: when it left the directory out and names it the next time, the rule doesn't match, and the person is asked once more.

**`runs` is offered for a short list of first words only.** The first design had a list of programs *not* to offer it for (`python`, `sudo`, `rm`, …). A review found 27 that it missed, and no such list can be whole: with any arguments, `sort` writes a file and `git grep` starts a program. A list of what is offered fails the other way. An unknown program is offered exactly, and a person can still write any other `runs`.

**Every entry passes one test: no argument alone names a program to run or a file to write** (2026-12-26, a second review). The second design took what builds or tests the project, since that runs what the project holds anyway. But `go test -exec`, `make CC=…`, `just --command`, `npm test --script-shell`, `ctest -S`, `pytest PATH`, `mypy --python-executable`, `tsc --outFile`, and `dotnet build PATH` run or write what is elsewhere, and `git status` runs what a planted `config` names. They are offered exactly only. What is left:
- `ls`, `pwd`, and `wc` (`ANY_ARGUMENTS`) pass as they are.
- cargo's six (`SHORT_ARGUMENTS`) pass without `--`, `/`, and `.toml`. The first takes away `--config`, `--manifest-path`, `--target`, `--target-dir`, `--artifact-dir`, `--fix`, and all that is after a `--`, such as a test's `--logfile`. The others take away `-m ../x/Cargo.toml`, the short name of `--manifest-path`, which also hides in `-qm../x/Cargo.toml`, and `-mD:Cargo.toml`, a file elsewhere on Windows. Cargo takes no other name for a manifest. No list of options has to be kept, and the filter stays short enough to read in the dialog. It costs `cargo test --workspace`, which is then offered exactly.

A test holds each entry against arguments of both kinds. An edit of several files is offered as `all(. == "a" or . == "b")`.

**A person sees all of a filter that is offered.** A character that shows nothing, or turns round the text after it, is written by its number (`\u202e`). One above U+FFFF can't be, since jaq reads no pair of numbers for one character, and then nothing is offered.

**The dialog:** the rule's name, the suggestions as a radio group, the filter in a text area, the list to save in (this profile or every agent), and a line that says whether the filter matches this request, as the server would decide it alone. An invalid filter shows the place and the reason, and Save is disabled. Warnings show and don't disable. The user approved its look with the two changes of 2026-12-31: the option's words above, and the link below. In a window too short for it, the fields scroll between the title and the buttons, which stay. Cancel puts the focus back on the option that opened the editor.

**Enter in the filter adds a line**, as in any text area, and never saves or answers: the first line of a longer filter is often valid, and allows more than the whole. Saving takes the button, or Enter in Name, which is one line.

**Name starts as what the request is about** (the approved mockup): its command, else the path of the file it names (the file its call changes or works on, else its input's), written out as the row writes it, on one line, and cut to the 80 characters that a name may have. The title is never taken, since the model may word it. With neither, Name is empty. The user can change or empty it, and choosing a suggestion doesn't.

**Which list and which request** are settled as the editor opens. The zone's profile is left out of "Save in" only when the config was read and has no such profile: one that can't be read just then keeps the profile chosen, and the save says why it can't write there, so a doubt never ends in the wider list. Save and Allow Once answers the request the editor was opened from, by the zone's session, the conversation, and the entry, whatever conversation is shown by then. A request of a session that a new one has replaced no longer waits. When it waits and can't be answered, the link being down, the notice line says that the rule is saved and the request isn't answered.

**A link to the rule language** (user, 2026-12-31) stands by the filter, `Rule language and fields`, and opens `https://github.com/scmccart/brindle/blob/main/docs/permission-rules.md` in the browser. That file is new: the syntax a filter can use, Brindle's functions, every field of a request with what each agent sends, examples, and the limits. The reference moves there from README, which keeps the config keys, a short example, "What isn't protected", and a link, so that each fact is in one place. The link is there in every state of the dialog, an invalid filter included, takes focus in the tab order, and keeps what was typed. It goes to `main`, since a build from source has no tag to point to; the file says from which version a part can be used when that differs.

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
| `AGENT_RULES`, `AGENT_RULES_PAUSE`, `AGENT_RULE_TRY`, `RulesForm`, `WELCOME.rules`, `SessionMeta.rules` | wire | `brindle-remote-protocol` |
| `PermissionOutcome::Ruled`, `RuleRef`, `Event::Rules`, `Asked`'s fields | shared | `brindle-transcript` |
| `Request` from an ACP request, the answer, the notices, the editor's suggestions, `Unclear` as `ByHand` | pure | `remote-agent/src/acp/reduce/rules.rs`, called from `permission.rs`; `acp/v1/decode.rs` for the raw input whole |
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
| "Yes, and always allow in Brindle" on the row | an action of Confirmation, https://ui.shadcn.com/docs/ai-elements/radix/confirmation, with the variant of an allow option (`permission_variant`) | why it is off is a FieldDescription above the row: Confirmation has no place for words beside an action |
| The link to the rule language | Button's `link` variant, https://ui.shadcn.com/docs/components/button | none |
| The `Rules` button and its menu | Dropdown Menu, https://ui.shadcn.com/docs/components/dropdown-menu, by `FooterItem::Status` | approved gap G48, a second use |
| Pause and Resume | items of that menu, as Remote Control's Turn On and Turn Off | none. The proposal says "a switch"; a Switch in a menu has no counterpart |
| The editor | Dialog, https://ui.shadcn.com/docs/components/dialog, with Field, https://ui.shadcn.com/docs/components/field | in a window too short for it, the fields scroll in a Scroll Area under the title and over the footer, as that Dialog page's example with scrollable content |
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
10. **The editor's mockup.** **Approved with two changes** (user, 2026-12-31): the row's button is an option of its own, "Yes, and always allow in Brindle", and the dialog links to a document of the rule language and the fields (decision 11). Question 5 names the option by its earlier words.

## Risks / Trade-offs

- [Few of an agent's commands are simple] → Agents often add `| tail`. Those are asked, as today. The dump's `by_hand=` shows how many, before (b) of question 2 is built.
- [A `deny` or an `ask` with `runs` asks about every compound command] → It can't tell what one runs, so an `allow` that names such a command whole doesn't allow it beside that rule. `lint` advises `mentions`, which can tell. `Verdict::Person` names the rule in doubt, for whatever says why a request waits.
- [A subset that surprises someone who knows jq] → The error names the word, the README lists what there is, and the editor tries it at once.
- [jaq's parser changes its tree in a new version] → It is pinned by the lockfile, and the walk matches its enum with a refusal for what it doesn't know.
- [A `deny` stops the turn of three agents] → The README says so, and says to use `ask` where the work should wait.
- [A denied agent tries another way] → Nothing limits it. Each try is in the log.
- [A field list pinned to captures] → A new harmless field makes commands ask again. That is the safe side; a capture adds it.
- [An older Brindle on a new core] → It can't read the new event or outcome, so it can't show such a session. Accepted by the standing decision.
- [No capture of a fetch, or of an MCP request from three agents] → Their shapes here come from their tool calls. A request that differs is asked.

## Migration Plan

Nothing to migrate: no config has `rules`. Taking them out, or pausing, is the way back.
