# Proposal

**Depends on:** `agents-sessions` (permission requests wait in the terminal server's log for a client's choice), `agents-profiles` and `agents-option-defaults` (an agent profile's settings travel to the server in `SPAWN_AGENT`), and `agents-mcp-server` (the server answers requests for its own tool), all archived, and `agents-remote-control` (PR #370, the footer's status button).
**Next:** nothing depends on it.

**Status: planned (2026-12-25), every question answered (user, 2026-12-26), the crate built.** The user raised this while dogfooding: permission rules set in Brindle, written as jq expressions, that approve or deny a permission prompt without asking. The user settled the proposal's open questions on 2026-12-08 (below). design.md, the specs, and tasks.md were written on 2026-12-25 against main at 5d2b3424 and PR #370. They keep the twelve decisions, but for two that no longer worked as written, which the user has settled since:

- **Decision 1:** jaq's interpreter can't be held to any budget inside the server: a rule of 13 characters ends the process. The design keeps jq's syntax, as a subset, with jaq's parser (design.md, decision 1 and question 1).
- **Decision 8:** "no match" for a `deny` that failed could let an `allow` through. The design keeps its purpose, that the request is shown, and says it exactly (design.md, decision 3).

Two things are named differently since: the config file is `config.toml`, not `settings.toml`, and protocol 4 is amended in place, by the user's standing decision, in place of a new protocol version.

## Why

An agent asks before each command or edit it isn't sure about, and most of those requests get the same answer every time. `cargo test` is always fine; `rm -rf` outside the project never is. Today every request stops the turn until a person clicks (`agent-zones`, "Nothing is answered for the user"). That is true even in a background tab or a detached session that no one is watching (`agent-sessions`, "Permission requests wait for the client's choice"). Each agent keeps its own allow-lists, in its own format and files, and those lists don't cover what Brindle sees across agents. Rules kept in Brindle would apply to every agent in the same way, and could decide while no client is attached.

## What Changes

- **Rules in Brindle's config.** Each rule is a filter in jq's syntax over the permission request's JSON and a decision: `allow`, `deny` or `ask`. `ask` shows the request as Brindle does today, so a narrower rule can make an exception to a broader `allow`.
- **What a rule sees.** The request as the agent sent it, before the log's cuts, so nothing that was cut is allowed unseen:
  - what the call does (`execute`, `edit`, `read`, `mcp`, …) by its structure, its command, its paths, its MCP tool, its title, `rawInput`, and locations;
  - the options offered, by kind (`allow_once`, `allow_always`, `reject_once`, `reject_always`);
  - the session's context: the profile's name, the working directory, and `.host`, which is `local` or the remote endpoint's name.
- **Functions that make the safe rule the easy one:** `runs("cargo test")` is true for that one simple command and never for `cargo test && rm -rf ~`; `mentions("rm")` finds a word anywhere, to deny with; `inside(.cwd)` holds only when every path is in the directory.
- **Failing safely.** Whatever a rule can't read, or fails on, goes to the person. A request that asks for more than one thing, a compound command that no rule names whole, a plan, and Brindle's own files are never allowed by a rule.
- **Where they run: the terminal server.** The request is reduced in `remote-agent/src/acp/reduce/permission.rs`, which already answers for Brindle's own tool.
  - Matching there, as a pure function the reducer calls (`fcis R1`), decides before the request is shown. It works the same in a detached session, and it keeps in one place the rule that the log's pending requests are exactly the ones the agent waits on.
  - The rules reach the server with each agent in `SPAWN_AGENT`, as starting `options` do, and again whenever the config changes (decision 2).
  - Matching in the app was rejected: detached sessions would still wait, and two attached clients could send two answers.
- **Which option is sent.** An `allow` sends the request's `allow_once` option, and a `deny` sends its `reject_once` option. When the request offers no option of the needed kind, the request is shown to the user.
- **Shown, not hidden.** A request a rule decided leaves no pending row. The tool call's line says what was chosen and by which rule (the rule's name, or its number and the list it came from), the same way a person's choice is shown today. The transcript records that a rule decided the outcome, so a replay and a second client show the same thing. A change of the rules is said in each conversation that has them.
- **Safety.** A rule that doesn't parse is a config error at its line. While a list has one, no rule of either list allows anything, since what was lost may have been a denial. The `deny` and `ask` rules that can be read go on. Nothing is approved automatically unless a rule says so.
- **What it isn't:** a sandbox. An allowed program can do anything the user can, `cargo test` included (design.md, "What isn't protected").

**Decided (user, 2026-12-08):**
1. **The matcher is the `jaq` crate:** real jq syntax over the request's JSON. A rule matches when its filter yields `true`. `jaq` is a new dependency, so it must be vetted against AGENTS.md's `Cargo.lock` rule: no broad `cargo update`, and a check of every crate it pulls in and every version it would move.
2. **Rules live in both places:** a global list in `settings.toml` and a list on each agent profile, and both lists apply to a request.
   - (2b) **They reload live.** Saving the config sends the new rules to the terminal server for running sessions, through a new client message under the same new negotiated version.
3. **Every matching rule counts,** with `deny` over `ask` over `allow`, whatever their order or their list.
4. **Rules apply on every host,** local and remote. The request's JSON carries `.host`, so a rule can limit itself to one host.
5. **A rule never chooses an `allow_always` or `reject_always` option,** only `allow_once` or `reject_once`, so Brindle's rules stay in charge and the agent doesn't remember a choice Brindle can later take back.
6. **A switch pauses rules for one conversation,** and the zone shows an indicator while its rules are active or paused.
7. **The first version includes "Always allow in Brindle…"** on permission prompts. It opens a rule editor holding a jq rule filled in from the request (its kind, and its command or path), which the user can edit and save to the profile's list or the global one. The editor and the indicator from decision 6 follow `design-system.md`: they start from a shadcn/ui counterpart, such as a dialog with a code input and a select for the list, and a part with no counterpart is a gap the user answers before it is built.
8. **Fixed limits:** about 256 rules per list, 4 KiB per expression, and a budget for matching each request (steps, or about 10 ms). A rule that goes over the budget counts as no match, so the request is shown to the user, and a notice names the rule.

**Decided (user, 2026-12-08), on the questions those decisions raised:**
9. **A reload applies to later requests only.** New rules are not matched against requests already pending; those stay with the user.
10. **The request's JSON is a versioned, documented format.** It holds `kind`, `title`, `rawInput`, `locations`, `options`, `profile`, `cwd` and `host`. It only gains fields: renaming or removing one needs an announced version bump.
11. **"Always allow in Brindle…" lets the user choose where to save:** the profile's entry or the global list. The rule is written through `config_edit`, which keeps the file's comments and layout.
12. **The terminal server holds the per-conversation pause,** so it survives a detach and reattach, and every attached window shows the same state.

The question these left open, vetting `jaq` and its budget, is answered in design.md, decision 1.

**Decided (user, 2026-12-26), on the design's questions** (design.md, "Questions for the user"):
- The matcher is jq's syntax, a subset, run by Brindle. This replaces decision 1.
- A command joined to another is allowed only by a rule that names the whole text. Splitting it into its parts is a later change, with its own security review.
- A new rule in the config applies at once, a new `allow` too, and each conversation says so.
- Rules by path are offered with `inside`, and its limitation about symbolic links is documented.
- "Always allow in Brindle…" opens the editor with nothing chosen and an empty filter, and saving is off until the user chooses. This replaces "holding a jq rule filled in" in decision 7.
- One button, Save and Allow Once.
- While either list has an error, nothing is allowed by either. The `deny` and `ask` rules that can be read keep working.
- Detached sessions get the new rules too.
- G49, a text area in the code font, is approved.
- (2026-12-31) The option on the prompt reads "Yes, and always allow in Brindle", beside the agent's own options and apart from each of them. This replaces the words "Always allow in Brindle…" throughout. The editor links to `docs/permission-rules.md` on GitHub, which documents the rule language and the fields.

Out of scope, each for a later change: the rules listed and edited in Settings, compound commands allowed by their parts, links followed for `inside`, "Always deny", regular expressions, and rules for questions or plans.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-sessions`: the server answers a request a rule decided, and records the rule. "Permission requests wait for the client's choice" gains that exception, and the server takes new rules for running sessions and holds each conversation's pause.
- `agent-zones`: "Nothing is answered for the user" gains an exception for the rules the user wrote. The tool call's line names the rule that decided it, and the zone gets the `Rules` button, its pause, and "Always allow in Brindle…" with its editor.
- `profiles` and `configuration`: the global and per-profile rule lists, their limits, their config errors, and their warnings.
- `terminal-server`: the core says whether it takes rules.
- `ui-components`: a text area in the code font (G49, approved).

## Impact

- `rules/`: a new pure shared crate, `brindle-rules`, with the filter's reader, its evaluator, and every decision. Its one new dependency is `jaq-core`, for its parser, which brings `typed-arena`.
- `remote-agent/src/acp/reduce/` (matching and answering) and `remote-agent/src/server/core/` (the messages, and the rules kept with the session in its holder).
- `remote-protocol/`: `SPAWN_AGENT`'s `rules`, `AGENT_RULES`, `AGENT_RULES_PAUSE`, `WELCOME`'s `rules`, and the session's meta, amending protocol 4 in place.
- `transcript/`: an outcome decided by a rule, the state of a session's rules, and what a request keeps for the editor.
- `src/config.rs` and `src/config_edit.rs` (the lists, their errors, and writing a rule), `src/agent/` (the line, the button, and the row), and a rule editor.
- `docs/architecture/process-architecture.md`: `process R19` gains a second exception, for a rule the user wrote.
