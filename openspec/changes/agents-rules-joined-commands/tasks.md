# Tasks

Before starting:
- The design's three questions are answered (2027-01-01): a rule's words always stand below the title (G50, approved), a command's own directory may be a worktree, and known bash on Windows takes a `\` in double quotes before a letter or a digit.
- Never run `cargo fmt`, never run a real agent, and never change `Cargo.lock`. No task here adds a dependency.
- Groups 1 to 4 come first, then the security review (group 5) before anything can allow a joined command in a release. Two PRs fit: groups 1 to 5, and groups 6 to 8. The change is archived in the second.

## 1. Shared contracts

- [x] 1.1 Add `RuledBy` to `brindle-transcript` (design decision 9): `One`, and `Parts` of 2 to 32 rules that all allow, made only by its constructor, with the optional `also` on the wire. Update the fold, `refused()`, `limits.rs` with `largest_ruled`, and the dump's word. Verify that `answered-by-a-rule.json` still encodes to the same bytes; with new fixtures of several rules; with a decode of a denial by two rules, of 33 rules, and of an empty `also`; and with the fuzz test.
- [x] 1.2 Add `RuleTried::Waits.command` and `RuleAllows::Parts` to `brindle-remote-protocol`. Verify with transcripts of each, one without the new field that encodes as before, a kind that isn't known, and the fuzz test.

## 2. Pure code (`brindle-rules`)

- [x] 2.1 Add `Shell`, and `rules/src/shell.rs` with Codex's wrapper and the join of `shlex` (decisions 1 and 2), as a pure module. Verify with all 32 captured wrappers, joined again byte for byte; a round-trip property test over random lists of words with quotes, `$`, `\`, `!`, `^`, line breaks, and characters outside ASCII; and a table of every refused program, path, switch, order, and quoting in the design and the spec.
- [x] 2.2 Let words of `Shell::PowerShell` on Windows have a `\`, and words in double quotes of `Shell::Bash` there have one before a letter or a digit (decision 3), and divide at it in `names_program`, `parts`, and `program_name`. Verify with a test of each row of the design's two tables, and with `runs("rm") | not` against `env C:\bin\rm.exe x` and `env "C:\bin\rm.exe" x`.
- [x] 2.3 Add the division, `rules/src/parts.rs`, with both readings, the lists of words, and the bounds (decision 5). Verify with a test of each row of its table, every captured command, and a property test over random texts of signs, quotes, words, and line breaks: a text that is divided has each part simple, no sign in a part, and, put together again, the same text. Add an ignored test that runs random divided texts of `echo` and `true` through the bash and the PowerShell that are installed, and compares the commands that ran with the parts.
- [x] 2.4 Compare paths in one form (decision 4): `/c/…` in known bash on Windows, the words of `runs`, and `mentions` with either divider. Verify with a test of each row of both tables for both styles, and a property test over random commands and rules: a `deny` or an `ask` that matched or was in doubt before is never a plain No for a command that isn't divided.
- [x] 2.5 Add `Facts.worktrees` and `Facts.shell`, the free `cd`, where each part runs, and a command's own directory in a worktree for `runs` (decision 7). Verify with a test of each row of the directory table in both styles, `CDPATH`-like relative paths, hidden names in and below a worktree's path, and the exact rule that the editor makes after `cd` to the session's own directory.
- [x] 2.6 Add the free `head`, `tail`, and `wc` (decision 8). Verify with a table of every argument taken, and of files' names, endless options, other places, and other letters.
- [x] 2.7 Check Brindle's own files in each part, from each directory it may run in, and in Codex's inner text (decisions 2 and 7). Verify with `cd` to a directory around them and then a relative name, by `&&`, `;`, and another `cd`, with `cd` alone and `cd -`, and with every test that `own.rs` has.
- [x] 2.8 Decide by parts (decision 6): the verdict with its rules in order, no `title` and no `rawInput` for an `allow`, no whole text after a `|`, and `runs` over the parts for a `deny` and an `ask`. Verify with a test of each row of "every way in which a rule that exists now allows more"; each scenario of the spec; 512 rules over 16 parts, which either end within the steps or ask a person; and a property test over random rules and joined commands: whenever the whole is allowed, each part that isn't free is allowed when it is asked for alone, by the same rules, in the directory it runs in.
- [x] 2.9 Suggest for joined commands and for Codex (decision 11), and change `DenyWithRuns` (decision 12). Verify that every suggestion allows its own request and has no warning, that none is offered when one part isn't in today's lists, and that what the warning advises holds.

## 3. The reducer

- [x] 3.1 Say which shell a request has, from `HeardCall.tool` for Claude and from the wrapper for Codex (decisions 1 and 2), and change `a_captured_request_is_read_whole` for the `.command` that rules now see. Verify with every captured request: its shell and its `.command`; a request with no call, with a late call, with two names, and after a core's restart with the call in its checkpoint; and the same fields from another agent.
- [x] 3.2 Take `Input::Worktrees`, put the list into the request's facts, and answer with `RuledBy` (decisions 7 and 9). Verify with reducer tests: a joined command allowed by two rules, denied by one part, a list that arrives after the request, a request kept for the editor with the list it was decided by, and the tried command in the answer to `AGENT_RULE_TRY`.
- [x] 3.3 Change `process R19` for several rules, joined commands, and the wrapper. Verify by an architecture review of the diff.

## 4. The worktrees

- [x] 4.1 Add the pure `server/core/worktrees.rs`: which directories count, over a reader that is given (decision 7). Verify over a tree in memory: a main checkout, a worktree, a bare repository, a submodule, `--separate-git-dir`, relative names, a session below the top, each way to fake one in the design, a removed worktree, and every bound. Verify once over real repositories that the test makes with `git`, where it is installed.
- [x] 4.2 Add the shell `server/core/worktree_reads.rs`: when to read, its two places, one read a session and one due, and only regular files. Write the worker and its bounds into `process R8`. Verify with real-process tests using the fake agent: a worktree made by a tool call counts for the next request with no client attached; a session with no `allow` rule reads nothing; a named pipe as `commondir`; a reader held at a gate, while requests are decided, other sessions' output goes on, and the core exits; and an adoption by a new core.

## 5. Security review

- [ ] 5.1 Have a security review of groups 1 to 4 by a reader who didn't write them, with the code and the spec and without this design's list of attacks. It looks for a command that is allowed and runs something that no rule allows by itself, in bash, zsh, PowerShell 5.1 and 7, and `cmd`. Each finding gets a test that failed before its fix. (The review is done, and so are the fixes of findings 2 to 10 and of the worktrees around a main checkout. Open: finding 1, a made-up repository in the project that `git status` runs a program of, which the user is asked about.)
- [ ] 5.2 **On Windows, with no agent** (hand to the Windows session, when the user is away from it): run harmless commands in `cmd /c`, Windows PowerShell 5.1, PowerShell 7, and Git Bash for each claim that the design marks *(not run)*: a `\` in Git Bash's double quotes, handed to a native program, an MSYS one, and a `.bat` file; `;` and a line break in `cmd`, `cd C:/a` and `cd D:/a` in `cmd`, `&&` and a quoted word that ends in `\` in 5.1, and `/c/…`. From the security review too: that `cmd` runs a `head.bat` of the current directory for `head`, and that PowerShell and bash don't; and which of `//HOST/share/x`, `/\HOST/share/x`, `-Path://HOST/share/x`, and `a//b` go to another computer in PowerShell 5.1, PowerShell 7, Git Bash, and `cmd`, with this computer's own name for `HOST` and no other. Write what was found into the design's tables. Where a claim is wrong, a case is added to the property test of 2.3 before anything else.

## 6. The app

- [ ] 6.1 Say every rule in `ruled_words` and drop `RULES_NAMED` (decision 10). Verify with unit tests of one, two, and three rules, one with no name, the same rule twice, and a second answer after them.
- [ ] 6.2 Let `TraceLine` and `Tool` (AI Elements' Tool, https://ui.shadcn.com/docs/ai-elements/radix/tool) always put a rule's words on their own line below the title, from its left edge, and wrap them (decision 10), and add G50 to `ui/README.md`. Verify with view tests at 1,200 and at 300 pixels, with one rule and with five: the words below the title, nothing outside the zone, no rule's text cut, the title with its ellipsis, the icon, the chevron, and `exit 0` on the first line, and a line with no rule drawn as before. Check that Confirmation's accepted label wraps too.
- [ ] 6.3 Show the suggestion for parts with its label, and the name from the tried command, in the rule editor (Radio Group, https://ui.shadcn.com/docs/components/radio-group). Verify with the editor's view tests, an answer without the new field among them.

## 7. End to end, and the documents

- [ ] 7.1 Extend the e2e case `agent_rules` with one joined command that two rules allow, and its line. Everything else stays in the lower layers (`testing R13`).
- [ ] 7.2 Update `docs/permission-rules.md`, README ("Permission rules" and "What isn't protected"), and `docs/code-map.md` as decision 12 lists. From the security review, the document also says: that a rule by the command's text alone (`.command ==` or `startswith`) allows a part in a directory that isn't known; that a rule for `git init --separate-git-dir`, `git worktree repair`, or `git worktree add` lets the agent choose where its other rules count; that `directory` and `cwd` have no divider at the end and none twice; what `mentions` finds after a `cd`; `//` on Windows; where `head`, `tail`, and `wc` need a rule; the limit of 8 directories; and the new warning. Verify that `the_reference_names_every_field` passes, and that each example in the document is a test.
- [ ] 7.3 Update `docs/manual-checks/README.md`: with a real Claude, a joined command that two rules allow, and a worktree that Claude makes and then works in; with a real Codex on Windows, one command and one joined command.

## 8. What only a real agent shows

These don't hold the change up. Each is a capture to ask the user for.

- [ ] 8.1 Codex on Windows: a permission request for a joined command, and one with PowerShell 7 not installed, which shows the path and the switches of `powershell.exe`. Add them as fixtures, and only then decide on that path.
- [ ] 8.2 Claude on Windows: a permission request of its `PowerShell` tool for a command with a `\`, with the call before it. Add it as a fixture, and check its `.command` and its shell.
- [ ] 8.3 Run `cargo clippy --locked --workspace --all-targets -- -D warnings`, the whole workspace's tests, and an architecture review of the diff, and archive the change.
