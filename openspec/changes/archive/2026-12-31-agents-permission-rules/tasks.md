# Tasks

Before starting:
- The questions in design.md are answered by the user (2026-12-26), G49 included, and the design and specs follow the answers.
- `agents-remote-control` (PR #370) is on main: this change uses its footer button, its message numbers, and its pattern.
- Protocol 4, the transcript, and the checkpoint are amended in place, by the user's standing decision as their only consumer.
- Never run `cargo fmt`. Never run a real agent: fixtures and the fake ACP agent only.
- Three PRs land in order: groups 1 and 2, groups 3 to 6, and groups 7 and 8 (design, "Landing"). The change is archived in the third.

## 1. The crate (first PR)

- [x] 1.1 Add `brindle-rules` (`rules/`) with `jaq-core` (`default-features = false`) and `serde_json`: its place in the README's dependency rule and `ports R1` and `R3`, `CRATES` and `ALLOWED` in `tests/architecture.rs`, the restriction lints, its files in `PURE_MODULES` and `fcis`'s table, and a path-scoped rule in `.agents/rules/`. Put back by hand every line of `Cargo.lock` that cargo moves beside the new crates. Verify with the architecture test, `cargo metadata --locked`, and a diff of `Cargo.lock` that only adds.

## 2. Pure code (`brindle-rules`)

- [x] 2.1 Read a filter (decision 1): the pass before the parser, the parser, and the closed `Filter`, each refusal with its place and word. Verify with unit tests of each part taken and each left out, and of 4 KiB of each opening token on a thread with a 1 MiB stack, in a debug build.
- [x] 2.2 Evaluate it with counted steps (decision 1). Verify with unit tests of each operator and function, `null` in the text functions, 512 rules over a request of 64 KiB and 5,000 items inside the limit, and a fuzz test of random filters over random values that ends and never panics.
- [x] 2.3 Add the simple command, `runs`, and `mentions` (decision 4). Verify with a table of commands for bash, PowerShell, and `cmd`: each separator, redirect, substitution, quote, line break, and character outside ASCII, and every command in the captures.
- [x] 2.4 Add `inside` (decision 4). Verify with a table for each path style: `..`, `~`, relative, a sibling with the same start, hidden names, and each Windows form of the design.
- [x] 2.5 Add `Request`, `Act`, `Unclear`, and `decide` (decisions 3, 5, and 6). Verify with a unit test of each line of decision 3's table, each reason of decision 5, and a property test over random sets: with a failed `deny` or `ask` rule, a broken list, or an unclear request, the verdict is never `Allow`. An empty `.paths` under `all`, or under `any` with `not`, leads to no allow, for an edit and for a command.
- [x] 2.6 Add `lint` (decision 6) and `suggest` (decision 11). Verify with unit tests of each warning, a `deny` or `ask` filter that fails on a request with no command and one whose `inside` misses some paths among them, and that every suggestion matches its own request, has no warning but the one about an MCP server's name, and that any arguments are offered for the listed first words only.
- [x] 2.7 Fix what the first security review found (2 blockers, 10 to fix, and nits): paths seen by an `allow` for files only, a suggestion's directory, closed lists of fields, inputs and options that can't be told apart, Brindle's own files by any spelling, `runs` in doubt, and missing values in every operator. Verify with the review's probes as tests, a property test that taking a field away never makes an allow, and a test of each filter that a warning advises.
- [x] 2.8 Fix what the second security review found: a closed list of fields for each of a read, an edit, and a delete, any arguments offered only where none names a program or a file to write, Brindle's own files from a command's relative directory and behind signs and dots, `...` as a name, a patch and a diff held to the request's file by its whole path, characters that a suggestion would hide, and a bound on the number of values. Verify with the review's probes as tests, and a table of arguments that no offered filter allows.
- [x] 2.9 Fix what an automated review found next: `runs` in doubt for words in another order and for a program behind a switch, a `deny` or an `ask` in doubt that leads to the person, a request, a call, and a terminal that say two things, Brindle's own files inside a word and above a home, the warning about a part of a command beside a `runs` that needn't hold, and every line of a diff. Say in the design what finding Brindle's own files promises. Verify with a test of each that failed before, all captured requests, and a property test that moving a command's words never makes an allow.
- [x] 2.10 Fix what the review of the first PR found: a second file in a diff with Windows' line ends, a directory that only the input or only the terminal names, and the spellings of a variable, each of which is now a place that isn't known. Verify with a test of each that failed before.

## 3. Shared contracts (second PR)

- [x] 3.1 Add `PermissionOutcome::Ruled`, `RuleRef`, `Event::Rules`, `RulesState`, `ByHand`, and `Asked`'s `by_hand` to `brindle-transcript` (decision 7), with their rows in `acp/limits.rs`. An unknown `ByHand` reads as "a person decides", with no reason. Verify with event fixtures of each form and of an unknown reason, the fold, `refused()`, and the fuzz test.
- [x] 3.2 Add `SPAWN_AGENT.rules`, `AGENT_RULES`, `AGENT_RULES_PAUSE`, `WELCOME.rules`, and `SessionMeta.rules` to `brindle-remote-protocol` (decision 8), with the module's docs. Verify with transcripts of each, with and without `session`, a ready and a broken list, the welcome with and without `rules`, a meta without the field encoding as before, and the fuzz test. (`AGENT_RULE_TRY` moved to 7.6: nothing sends it before the editor.)

## 4. The server (second PR)

- [x] 4.1 Make a `Request` from an ACP request before its cuts, with the call's earlier input, kind, and MCP tool, the locations and file changes of both, and its terminal's command, in `acp/reduce/rules.rs`. The crate compares what the two say, so none is left out here. A terminal keeps whether its text is exactly what runs, and is `Reading::LeftOut` when it isn't: when the agent gave it any `env`, or when cleaning, the bound, or quoting changed its text (decision 5). Also map `Unclear` to `ByHand` there, and look for a key given twice when the session has rules. The helper starts to use `brindle-rules` here, so add it to the README's and `ports R3`'s lists and to `the_app_and_the_helper_build_on_the_shared_crates`, and add `rules/src` to the lists of the helper's sources in `scripts/linux-helper.ps1`, `scripts/run-throwaway.sh`, and `tests/common/server.rs`, so that a stale helper is noticed. Verify with a unit test for each captured request of the design's table: its `kind`, `command`, `paths`, and `mcp`, that none has a field its act's list lacks, an edit whose call holds a terminal, and a terminal with an `env`, with an argument that needs quotes, with a control character, and past the bound, none of which a rule allows.
- [x] 4.2 Decide in `Step::permission` after Brindle's own tool, and add the entry with its answer (decision 7). Verify with reducer tests: allowed, denied, a missing or a second `allow_once`, a subagent's, one while cancelling, one after the subagent ended, one for an unknown session, a second for its call, more than 16, and that no event ever shows it waiting.
- [x] 4.3 Take `Input::Rules` and the pause: the state's event, the notice of a change, and the warning that names a failed rule once, from `Decided::failed` alone. Verify with reducer tests, an `allow` about commands that meets an edit and isn't named, the same rules again, and a pending request that stays.
- [x] 4.4 Take the two messages in the core, check them in `policy.rs`, keep both in the meta within the bounds of decision 8, and step them in before the holder's tail at an adoption (decision 8). Copy the pause at a fork. Verify with real-process tests using the fake agent: a decision with no client attached, a replacement while running, detached sessions of one profile, another client's refused, a pause through a detach, SIGKILL of the core before a request is checkpointed, a meta that can't be read, and a fork.
- [x] 4.5 Write the second exception into `process R19` with its bounds, and the new message and meta into the tables of the protocol's docs. Verify by an architecture review of the diff.

## 5. The config and Brindle's client (second PR)

- [x] 5.1 Read `[[agent.rules]]` and `[[profiles.rules]]` in `src/config.rs` with their bounds and findings (decision 2). Verify with unit tests: each error with its line, the rest of the config loading, a terminal profile, and a profile saved by the settings dialog keeping its rules and comments.
- [x] 5.2 Make the form a session gets, broken lists and `own` paths included, and send it at a start, an attach, and a reload that changed it, only to a core that says `rules` (decision 8). Verify with unit tests of the pure choice, of an unreadable config and a missing profile, and against an older core's welcome.
- [x] 5.3 Say a change of the rules and the warnings on the notice line. Verify with a Workspace test in a GPUI test window.

## 6. The conversation (second PR)

- [x] 6.1 Say the rule on the call's line (trace line, as for `AllowedByBrindle`), and in the dump. Verify with unit tests of each wording, a name with control characters, and a view test.
- [x] 6.2 Add `src/agent/model/rules.rs` and draw the `Rules` button with its menu (`FooterItem::Status`, G48, Dropdown Menu, https://ui.shadcn.com/docs/components/dropdown-menu), and the two palette commands (decision 10). Verify with unit tests of each row of the design's table and view tests of pausing and resuming.
- [x] 6.3 Add the e2e case `agent-permission-rules`: a config with one rule of each decision, a detached session whose request is allowed, and the config changed while it runs, by the dump.
- [x] 6.4 Document the rules in README: the keys, the fields, the functions, what each agent does after a deny, and "What isn't protected" in the design's words. Update `docs/code-map.md`, `docs/reference/debug-hooks.md`, and the C4 component diagram. Verify every example in README by a test that reads them.

## 7. The editor (third PR)

- [x] 7.1 Add `Textarea::code_font` (Textarea, https://ui.shadcn.com/docs/components/textarea, G49), marked in its module's doc and listed in `ui/README.md`, and its gallery page. Verify with the gallery's test and the architecture test.
- [x] 7.2 Add `ConfigEdit::AddRule`. Verify with unit tests: a first rule and a later one in each list, an implicit profile, inline profiles, comments kept, a filter with both kinds of quotes, a full list, a broken list, and a file that isn't TOML.
- [x] 7.3 Add the rule editor's model and its dialog (Dialog, Field, Radio Group, Textarea, Select, and Alert) in `src/rule_editor.rs` (decision 11). Verify with unit tests of the model's states and view tests: nothing chosen at the start with saving disabled, a suggestion chosen, changed, and emptied, typing without a choice, answers of the server that come late or for an older filter, one try on its way at a time, a request that is gone or lost, a filter that only the server refuses, a suggestion whose `allows` is unknown left out, an invalid filter, a warning, a filter that doesn't match, the tab order, escape, and its accessibility tree. Add the link `Rule language and fields` by the filter (Button's `link` variant, https://ui.shadcn.com/docs/components/button), to `docs/permission-rules.md` on GitHub's `main`. Verify with a view test that it asks for that URL, keeps what was typed, and is there with an invalid filter, and with a unit test that the URL's path is a file in the repository.
- [x] 7.4 Add `Yes, and always allow in Brindle` to a pending row as an option of its own (Confirmation, https://ui.shadcn.com/docs/ai-elements/radix/confirmation, with an allow option's variant), a subagent's in the main conversation included, with the moved-request guard. Verify with view tests: its place after the options, disabled with each reason, absent on an older server, an option of the agent's that opens no editor, and a cancelled editor that leaves the request waiting.
- [x] 7.5 Save and answer. Verify with a Workspace test: the file, the answer, the next request decided by the rule, a write that fails, and a request answered while the editor is open.
- [x] 7.6 Add `AGENT_RULE_TRY` with its answer to `brindle-remote-protocol` (decision 8). Verify with transcripts of each state of the answer (`waits`, `gone`, `lost`, and `refused` with its reason), a suggestion whose `allows` is unknown, and the fuzz test.
- [x] 7.7 Keep the `Request` of each permission that waits and that a rule could allow, the 8 newest of a session, and answer `AGENT_RULE_TRY` with `suggest` and `decide` (decision 11). Hold one try for each client, a newer one in place of one not begun, and begin at most 10 a second for each, by a time that the pure part is given. Verify with reducer tests: suggestions, a filter that would allow, one that wouldn't, and one that this server refuses, a request answered meanwhile, one read before a restart, a ninth that waits, and another client's refused, and with unit tests of the pace: a burst of tries that ends with the newest answered.

## 8. Docs and integration (third PR)

- [x] 8.1 Add the option and the editor to README and `docs/code-map.md`. Verify by reading them against the code.
- [x] 8.1b Write `docs/permission-rules.md` (decision 11): the syntax, the functions, every field with what each agent sends, examples, and the limits. Move the reference there from README, which keeps the config keys, a short example, "What isn't protected", and a link. Verify by the test that reads every example, now from both files, and by a test that the document names every operator, function, and field that `brindle-rules` takes.
- [x] 8.2 Add a manual check to `docs/manual-checks/README.md`: with a real Claude profile, save a rule from a request, see the next one decided, pause the rules, and see it asked again; and with Codex, a denied command ending the turn.
- [x] 8.3 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify both pass.

## Workflow follow-up

- A security review of the first two PRs before the second lands, on decisions 3 to 5 and 9.
- Archive the change in the third PR, syncing its deltas.
- Proposal-only follow-ups, if the user wants them: the rules in Settings, compound commands by their parts, links followed for `inside`, and capture requests for a fetch and for an MCP tool's permission request from Claude, Codex, and Copilot.
