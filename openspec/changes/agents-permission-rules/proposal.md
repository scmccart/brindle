# Proposal

**Depends on:** `agents-sessions` (permission requests wait in the terminal server's log for a client's choice), `agents-profiles` and `agents-option-defaults` (an agent profile's settings travel to the server in `SPAWN_AGENT`), all archived.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-08).** The user raised this while dogfooding: permission rules set in Brindle, written as jq expressions, that approve or deny a permission prompt without asking. The user settled the proposal's open questions the same day (below). This change has no design, specs or tasks yet.

## Why

An agent asks before each command or edit it isn't sure about, and most of those requests get the same answer every time. `cargo test` is always fine; `rm -rf` outside the project never is. Today every request stops the turn until a person clicks (`agent-zones`, "Nothing is answered for the user"). That is true even in a background tab or a detached session that no one is watching (`agent-sessions`, "Permission requests wait for the client's choice"). Each agent keeps its own allow-lists, in its own format and files, and those lists don't cover what Brindle sees across agents. Rules kept in Brindle would apply to every agent in the same way, and could decide while no client is attached.

## What Changes (to design)

- **Rules in Brindle's config.** Each rule is a jq filter over the permission request's JSON and a decision: `allow`, `deny` or `ask`. `ask` shows the request as Brindle does today, so a narrower rule can make an exception to a broader `allow`.
- **What a rule sees.** The request as the server's reducer holds it after its bounds:
  - the tool call's kind (`execute`, `edit`, `read`, `fetch`, …), title, `rawInput`, locations and file change paths;
  - the options offered, by kind (`allow_once`, `allow_always`, `reject_once`, `reject_always`);
  - the session's context: the profile's name, the working directory, and `.host`, which is `local` or the remote endpoint's name.
- **Where they run: the terminal server.** The request is reduced in `remote-agent/src/acp/reduce/permission.rs`. Today that code only adds the request to the log and waits for a client.
  - Matching there, as a pure function the reducer calls (`fcis R1`), decides before the request is shown. It works the same in a detached session, and it keeps in one place the rule that the log's pending requests are exactly the ones the agent waits on.
  - The rules reach the server with each agent in `SPAWN_AGENT`, as starting `options` do, and again whenever the config changes (decision 2). That needs a new negotiated client protocol version and transcript tests (`process R4`–`R6`).
  - Matching in the app was rejected: detached sessions would still wait, and two attached clients could send two answers.
- **Which option is sent.** An `allow` sends the request's `allow_once` option, and a `deny` sends its `reject_once` option. When the request offers no option of the needed kind, the request is shown to the user.
- **Shown, not hidden.** A request a rule decided leaves no pending row. The tool call's line says what was chosen and by which rule (the rule's name, or its number and the list it came from), the same way a person's choice is shown today. The transcript records that a rule decided the outcome, so a replay and a second client show the same thing. That needs a new variant beside `PermissionOutcome::Selected`, added without breaking older clients.
- **Safety.** A rule that doesn't parse is a config error at its line, and the list it belongs to then applies no rules at all rather than some of them. An error while matching counts as no match and never panics (`railway R5`). Nothing is approved automatically unless a rule says so.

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

Still open, for the design:
1. **Vetting `jaq`.** Which `jaq` crates and version to take (`jaq-core`, `jaq-std`, `jaq-json`), what they add to `Cargo.lock`, and whether any of them would move a crate pinned there. Also how to enforce the budget from decision 8, since `jaq` evaluates lazily and has no step limit of its own: count the outputs taken, or run under a deadline the reducer checks.

## Capabilities

### Modified Capabilities
- `agent-sessions`: the server answers a request a rule decided, and records the rule. "Permission requests wait for the client's choice" gains that exception, and the server takes new rules for running sessions and holds each conversation's pause.
- `agent-zones`: "Nothing is answered for the user" gains an exception for the rules the user wrote. The tool call's line names the rule that decided it, and the zone gets the pause switch, the indicator and "Always allow in Brindle…".
- `profiles` and `configuration`: the global and per-profile rule lists, their limits and their config errors.
- `terminal-server`: the client protocol version that carries rules in `SPAWN_AGENT`, and the message that replaces them.
- `ui-components`: the rule editor and the indicator, if they need parts `brindle-ui` lacks.

## Impact

- `remote-agent/src/acp/reduce/permission.rs` (matching and answering), a new pure matcher module beside it over `jaq`, and `remote-agent/src/server/core/policy.rs` for the protocol check.
- `remote-protocol/src/client.rs` (`SPAWN_AGENT`, the new rules message and a new negotiated version), and `transcript/src/event.rs` (an outcome decided by a rule).
- `src/settings.rs` and profile parsing (rule lists and their config errors, and writing a rule back), `src/agent/spawn.rs`, the permission and tool rows in `src/agent/view/`, and `brindle-ui` for the editor.
- New dependency: `jaq` (decision 1), vetted before it is added.
- Tests:
  - unit tests of the matcher over requests, including the budget and `deny` over `ask` over `allow` (`fcis R1`);
  - reducer tests that a matched request is never shown as pending and sends the right option id;
  - transcript round trips for the new outcome and the rules message;
  - a fake ACP agent case (`brindle-fake-acp-agent`) for a request decided while no client is attached, and for rules replaced in a running session;
  - a view test of "Always allow in Brindle…" filling in its rule.
