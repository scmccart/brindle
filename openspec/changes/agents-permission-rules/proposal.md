# Proposal

**Depends on:** `agents-sessions` (permission requests wait in the terminal server's log for a client's choice), `agents-profiles` and `agents-option-defaults` (an agent profile's settings travel to the server in `SPAWN_AGENT`), all archived.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-08).** The user raised this while dogfooding: permission rules set in Brindle, written as jq-like expressions or similar, that approve or deny a permission prompt without asking. This change has no design, specs or tasks yet.

## Why

An agent asks before each command or edit it isn't sure about, and most of those requests get the same answer every time. `cargo test` is always fine; `rm -rf` outside the project never is. Today every request stops the turn until a person clicks (`agent-zones`, "Nothing is answered for the user"). That is true even in a background tab or a detached session that no one is watching (`agent-sessions`, "Permission requests wait for the client's choice"). Each agent keeps its own allow-lists, in its own format and files, and those lists don't cover what Brindle sees across agents. Rules kept in Brindle would apply to every agent in the same way, and could decide while no client is attached.

## What Changes (to design)

- **Rules in Brindle's config.** An ordered list of rules. Each rule is a matcher over the permission request and a decision: `allow`, `deny` or `ask`. `ask` shows the request as Brindle does today, so a narrower rule can make an exception to a broader one.
- **What a rule sees.** The request as the server's reducer holds it after its bounds:
  - the tool call's kind (`execute`, `edit`, `read`, `fetch`, …), title, `rawInput`, locations and file change paths;
  - the options offered, by kind (`allow_once`, `allow_always`, `reject_once`, `reject_always`);
  - the session's context: the profile's name, the working directory, and whether the server is local or on a remote host.
- **Where they run: the terminal server.** The request is reduced in `remote-agent/src/acp/reduce/permission.rs`. Today that code only adds the request to the log and waits for a client.
  - Matching there, as a pure function the reducer calls (`fcis R1`), decides before the request is shown. It works the same in a detached session, and it keeps in one place the rule that the log's pending requests are exactly the ones the agent waits on.
  - The rules reach the server with each agent: `SPAWN_AGENT` carries them, as it already carries starting `options`. That needs a new negotiated client protocol version and transcript tests (`process R4`–`R6`).
  - Matching in the app instead would be simpler, but detached sessions would still wait, and two attached clients could send two answers.
- **Which option is sent.** An `allow` sends the request's `allow_once` option, and a `deny` sends its `reject_once` option. A rule never sends an `*_always` option, for two reasons: Brindle's rules stay in charge, and the agent doesn't remember a choice that Brindle can later take back. When the request offers no option of the needed kind, the rule doesn't apply and the request is shown to the user.
- **Shown, not hidden.** A request a rule decided leaves no pending row. The tool call's line says what was chosen and by which rule (the rule's name, or its number and the file it came from), the same way a person's choice is shown today. The transcript records that a rule decided the outcome, so a replay and a second client show the same thing. That needs a new variant beside `PermissionOutcome::Selected`, added without breaking older clients.
- **Safety.**
  - A `deny` always wins over an `allow` that also matches, whatever their order.
  - A rule that doesn't parse is a config error at its line. The list it belongs to then applies no rules at all, rather than some of them.
  - An error while matching, such as a path that isn't there or a type mismatch, counts as no match and never panics (`railway R5`).
  - Nothing is approved automatically unless a rule says so.

Open questions, to answer before a design:
1. **The matcher's language.** There are three options:
   - (a) A jq subset that Brindle parses itself: paths, `==`, `!=`, `and`, `or`, `not`, `test("regex")`, `startswith`, and `any`/`all` over arrays. It is familiar and covers most rules, but Brindle would own a parser and evaluator and have to bound them.
   - (b) A crate that implements jq, such as `jaq`. It is complete, but it brings a large new dependency tree. `Cargo.lock` is seeded from gpui's lockfile and must not be broadly updated (AGENTS.md), so the crate needs vetting first.
   - (c) A small TOML predicate table, such as `{ kind = "execute", command = "cargo test*", path = "src/**" }`, using globs (`globset` is already in `Cargo.lock`) and regexes (`regex` is too). It has no expression language and is easy to check and explain, but it can say less.

   The user's starting idea was (a) or (b).
2. **Where rules live.** In `settings.toml` for every agent, on each agent profile, or both, with a profile's rules checked before the global ones. Rules on a profile follow the profile's existing requirement that changed settings apply to agents started afterwards. The answer also has to say whether a running agent picks up changed rules, since the server would need them sent again.
3. **Order and combination.** Either the first matching rule wins, with `deny` overriding (as above), or every matching rule counts, with `deny` over `ask` over `allow`. The first is easier to read; the second is harder to get wrong.
4. **Remote hosts.** Whether rules apply by default to agents on a remote server, or only when the rule, the profile or the connection says so. A rule written for a local path may match something else on another machine.
5. **Allow always.** Whether a rule may choose an `allow_always` option at all, for agents whose own memory of the choice is wanted.
6. **A way out.** Whether there is a switch to turn rules off for one conversation in a zone, and whether the zone's header shows that rules are on and how many requests they decided this turn.
7. **Adding a rule from a request.** Whether a permission row gets an "Always allow this in Brindle" action that writes a rule from the request (its kind, and its command or path), or whether rules are written only by hand at first.
8. **Bounds.** How many rules, how long an expression, and how much work matching one request may take (steps, regex size), so that a rule can't stall the server's loop.

## Capabilities

### Modified Capabilities
- `agent-sessions`: the server answers a request a rule decided, and records the rule. "Permission requests wait for the client's choice" gains that exception.
- `agent-zones`: "Nothing is answered for the user" gains an exception for the rules the user wrote, and the tool call's line names the rule that decided it.
- `profiles` and `configuration`: where rules are written, and their config errors.
- `terminal-server`: the client protocol version that carries rules in `SPAWN_AGENT`.

## Impact

- `remote-agent/src/acp/reduce/permission.rs` (matching and answering), a new pure matcher module beside it, and `remote-agent/src/server/core/policy.rs` if a protocol check is needed.
- `remote-protocol/src/client.rs` (`SPAWN_AGENT` and a new negotiated version), and `transcript/src/event.rs` (an outcome decided by a rule).
- `src/settings.rs` and profile parsing (rules and their config errors), `src/agent/spawn.rs`, and the permission and tool rows in `src/agent/view/`.
- Possibly one new dependency (open question 1).
- Tests:
  - unit tests of the matcher over requests (`fcis R1`);
  - reducer tests that a matched request is never shown as pending and sends the right option id;
  - transcript round trips for the new outcome;
  - a fake ACP agent case (`brindle-fake-acp-agent`) for a request decided while no client is attached.
